//! The QSound chip: 16 sample voices, 3 ADPCM voices, an echo, and the filters that place sounds beyond the
//! speakers. Follows MAME's qsoundhle.cpp, which superctr and Valley Bell wrote from the chip's program.
//! The chip's own tables are in dl-1425.bin; without it a plain stereo mix stands in for them.

/// Samples a second: 60 MHz / 2 / 1248.
pub const RATE: f64 = 60e6 / 2.0 / 1248.0;

const PAN: usize = 0x110;
const ADPCM: usize = 0x9dc;
const FILTERS: usize = 0xd53;
/// From a pan table to the one for the filtered side, and to the right channel's.
const WET: usize = 98;
const RIGHT: usize = 196;

/// The chip's registers; what it changes while playing is kept in them too.
mod r {
    /// 8 to a voice. The bank is that of the voice after it.
    pub const BANK: usize = 0;
    pub const ADDR: usize = 1;
    pub const RATE: usize = 2;
    pub const PHASE: usize = 3;
    pub const LOOP: usize = 4;
    pub const END: usize = 5;
    pub const VOLUME: usize = 6;
    /// 16 + 3.
    pub const PAN: usize = 0x80;
    pub const FEEDBACK: usize = 0x93;
    pub const ECHO: usize = 0xba;
    /// 4 to an ADPCM voice: start, end, bank, volume.
    pub const ADPCM: usize = 0xca;
    pub const ADPCM_ON: usize = 0xd6;
    pub const ECHO_END: usize = 0xd9;
    /// Two to a channel from here on: the filtered side, the plain side.
    pub const FILTER: usize = 0xda;
    pub const DELAY: usize = 0xde;
    pub const SET_DELAYS: usize = 0xe2;
    pub const STATE: usize = 0xe3;
    pub const GAIN: usize = 0xe4;
}

/// Where the chip's program is: the values are its addresses.
const INIT2: u16 = 0x61a;
const REFRESH1: u16 = 0x039;
const REFRESH2: u16 = 0x04f;
const NORMAL1: u16 = 0x314;
const NORMAL2: u16 = 0x6b2;

#[derive(Clone, Copy, Default)]
struct Adpcm {
    volume: i16,
    step: i16,
    at: u16,
}

#[derive(Clone, Default)]
struct Filter {
    taps: Vec<i16>,
    line: Vec<i16>,
    at: usize,
}
impl Filter {
    fn set(&mut self, taps: &[u16]) {
        self.taps = taps.iter().map(|&v| v as i16).collect();
        self.line.resize(taps.len() - 1, 0);
        self.at = 0;
    }
    fn apply(&mut self, v: i16) -> i32 {
        let (last, taps) = self.taps.split_last().unwrap();
        let (late, early) = self.line.split_at(self.at);
        let sum = taps.iter().zip(early.iter().chain(late)).fold(0i32, |s, (&t, &v)| s.wrapping_sub(t as i32 * v as i32 * 4));
        self.line[self.at] = v;
        self.at = (self.at + 1) % self.line.len();
        sum.wrapping_sub(*last as i32 * v as i32 * 4)
    }
}

#[derive(Clone, Copy)]
struct Delay {
    line: [i16; 51],
    write: usize,
    read: usize,
}
impl Delay {
    fn apply(&mut self, v: i32, gain: i16) -> i32 {
        self.line[self.write] = (v >> 16) as i16;
        self.write = (self.write + 1) % 51;
        let out = self.line[self.read] as i32 * gain as i32;
        self.read = (self.read + 1) % 51;
        out
    }
    fn set(&mut self, delay: i16) {
        self.read = (self.write as i32 - delay as i32).rem_euclid(51) as usize;
    }
}

pub struct Qsound {
    regs: [u16; 256],
    samples: Vec<u8>,
    tables: Vec<u16>,
    state: u16,
    count: u8,
    out: [i16; 19],
    adpcm: [Adpcm; 3],
    /// The filtered and the plain side of each channel.
    filters: [[Filter; 2]; 2],
    delays: [[Delay; 2]; 2],
    echo: Vec<i16>,
    echo_at: usize,
    echo_last: i16,
    pub ready: bool,
}

/// Tables that only pan, with the same loudness everywhere, and filters that change nothing.
fn plain_tables() -> Vec<u16> {
    let mut t = vec![0u16; 0x1000];
    for i in 0..=32usize {
        let v = (-16384.0 * (i as f64 / 32.0 * std::f64::consts::FRAC_PI_2).cos()).round() as i16 as u16;
        for group in [0, 0x30] {
            t[PAN + group + i] = v;
            t[PAN + RIGHT + group + 32 - i] = v;
        }
    }
    for (i, v) in [154u16, 154, 128, 102, 77, 58, 58, 58, 58, 58, 58, 58, 77, 102, 128, 154].into_iter().enumerate() { t[ADPCM + i] = v }
    for k in 0..5 { t[FILTERS + 95 * k + 47] = -16384i16 as u16 }
    for k in [0xf73, 0xfa4] { t[k + 22] = -16384i16 as u16 }
    t
}

impl Qsound {
    /// `tables`: the first 8 KB of dl-1425.bin, if at hand.
    pub fn new(samples: Vec<u8>, tables: Option<&[u8]>) -> Qsound {
        Qsound {
            regs: [0; 256],
            samples,
            tables: tables.map_or_else(plain_tables, |t| t.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect()),
            state: 0,
            count: 0,
            out: [0; 19],
            adpcm: Default::default(),
            filters: Default::default(),
            delays: [[Delay { line: [0; 51], write: 0, read: 0 }; 2]; 2],
            echo: vec![0; 1024],
            echo_at: 0,
            echo_last: 0,
            ready: false,
        }
    }

    pub fn write(&mut self, reg: u8, v: u16) {
        self.regs[reg as usize] = v;
        self.ready = false;
    }

    fn table(&self, a: usize) -> i16 {
        self.tables[a & 0xfff] as i16
    }
    fn sample(&self, bank: u16, at: u16) -> u8 {
        self.samples.get((bank as usize & 0x7fff) << 16 | at as usize).copied().unwrap_or(0)
    }

    /// One pair of output samples.
    pub fn step(&mut self) -> [i16; 2] {
        match self.state {
            REFRESH1 | REFRESH2 => {
                let first = self.state == REFRESH1;
                for ch in 0..2 {
                    for (side, taps) in if first { [95, 0] } else { [45, 44] }.into_iter().enumerate() {
                        if taps == 0 { continue }
                        let at = self.regs[r::FILTER + 2 * ch + side] as usize;
                        let t: Vec<u16> = (0..taps).map(|i| self.table(at + i) as u16).collect();
                        self.filters[ch][side].set(&t);
                    }
                }
                self.state = if first { NORMAL1 } else { NORMAL2 };
                self.regs[r::STATE] = self.state;
                [0; 2]
            }
            NORMAL1 | NORMAL2 => self.normal(),
            _ => {
                self.init();
                [0; 2]
            }
        }
    }

    fn init(&mut self) {
        match self.count {
            0 => {}
            1 => return self.count = 2,
            _ => {
                self.count = 0;
                self.state = self.regs[r::STATE];
                return;
            }
        }
        let second = self.state == INIT2;
        self.regs = [0; 256];
        self.out = [0; 19];
        self.adpcm = Default::default();
        self.filters = Default::default();
        self.delays = [[Delay { line: [0; 51], write: 0, read: 0 }; 2]; 2];
        self.echo.fill(0);
        (self.echo_at, self.echo_last) = (0, 0);
        for i in 0..16 { self.regs[8 * i + r::BANK] = 0x8000 }
        for i in 0..3 { self.regs[r::ADPCM + 4 * i + 2] = 0x8000 }
        self.regs[r::PAN..r::PAN + 19].fill(PAN as u16 + 0x10);
        let (filters, delays, echo, next) = if second {
            ([0xf73, 0xf73, 0xfa4, 0xfa4], [1, 0, 0, 0], 0x542, REFRESH2)
        } else {
            ([FILTERS as u16 + 95, 0, FILTERS as u16 + 190, 0], [0, 46, 0, 48], 0x55a, REFRESH1)
        };
        self.regs[r::FILTER..][..4].copy_from_slice(&filters);
        self.regs[r::DELAY..][..4].copy_from_slice(&delays);
        self.regs[r::GAIN..][..4].fill(0x3fff);
        self.regs[r::ECHO_END] = echo;
        self.regs[r::STATE] = next;
        self.regs[r::SET_DELAYS] = 1;
        self.ready = false;
        self.count = 1;
    }

    fn voice(&mut self, i: usize, echo: &mut i32) {
        let bank = self.regs[8 * ((i + 15) % 16) + r::BANK];
        let sends = self.regs[r::ECHO + i] as i16;
        let v = 8 * i;
        let at = self.regs[v + r::ADDR];
        let s = ((self.sample(bank, at) as i8 as i32) << 8) * self.regs[v + r::VOLUME] as i16 as i32 >> 14;
        self.out[i] = s as i16;
        *echo = echo.wrapping_add(s as i16 as i32 * sends as i32 * 4);
        // 12 bits of fraction; the top four bits of the phase register do not count.
        let mut p = self.regs[v + r::RATE] as i32 + ((at as i16 as i32) << 12 | (self.regs[v + r::PHASE] >> 4) as i32);
        if p >> 12 >= self.regs[v + r::END] as i16 as i32 { p -= (self.regs[v + r::LOOP] as i16 as i32) << 12 }
        let p = p.clamp(-0x800_0000, 0x7ff_ffff);
        self.regs[v + r::ADDR] = (p >> 12) as u16;
        self.regs[v + r::PHASE] = (p << 4) as u16;
    }

    fn adpcm(&mut self, i: usize, low: bool) {
        let g = r::ADPCM + 4 * i;
        let (bank, end) = (self.regs[g + 2], self.regs[g + 1]);
        let mut v = self.adpcm[i];
        let mut last = self.out[16 + i] as i32;
        if !low {
            if v.at == end { v.volume = 0 }
            if std::mem::take(&mut self.regs[r::ADPCM_ON + i]) != 0 {
                last = 0;
                v = Adpcm { volume: self.regs[g + 3] as i16, step: 10, at: self.regs[g] };
            }
        }
        let b = self.sample(bank, v.at) as i8;
        let step = if low { b << 4 >> 4 } else { b >> 4 } as i32;
        if low { v.at = v.at.wrapping_add(1) }
        let by = (1 + 2 * step.abs()) * v.step as i32 >> 1;
        let now = (last + if step <= 0 { -by } else { by }).clamp(-32768, 32767);
        v.step = (self.table((ADPCM as i32 + 8 + step) as usize) as i32 * v.step as i32 >> 6).clamp(1, 2000) as i16;
        self.out[16 + i] = (now * v.volume as i32 >> 16) as i16;
        self.adpcm[i] = v;
    }

    /// The echo averages two samples from its line.
    fn echo(&mut self, input: i32, length: usize) -> i16 {
        let old = self.echo[self.echo_at];
        let v = (old as i32 + std::mem::replace(&mut self.echo_last, old) as i32) >> 1;
        let new = input.wrapping_add(v * self.regs[r::FEEDBACK] as i16 as i32 * 4);
        self.echo[self.echo_at] = (new >> 16) as i16;
        self.echo_at += 1;
        if self.echo_at >= length { self.echo_at = 0 }
        v as i16
    }

    fn normal(&mut self) -> [i16; 2] {
        self.ready = true;
        let second = self.state == NORMAL2;
        let length = self.regs[r::ECHO_END].wrapping_sub(if second { 0x53c } else { 0x554 }) as i16;
        let mut input = 0;
        for i in 0..16 { self.voice(i, &mut input) }
        // One of these at a time: two samples of it, one for each half of a byte, in six.
        self.adpcm(self.count as usize % 3, self.count >= 3);
        let echo = self.echo(input, length.clamp(0, 1024) as usize) as i32;
        let set = std::mem::take(&mut self.regs[r::SET_DELAYS]) != 0;
        let out = [0, 1].map(|ch| {
            // The echo is on the plain side on the left, and on the filtered side on the right.
            let mut sum = if ch == 0 { [0, echo << 14] } else { [echo << 14, 0] };
            for i in 0..19 {
                let at = self.regs[r::PAN + i] as usize + ch * RIGHT;
                for (s, more) in sum.iter_mut().zip([WET, 0]) { *s = s.wrapping_sub(self.out[i] as i32 * self.table(at + more) as i32) }
            }
            let mut all = 0i32;
            for side in 0..2 {
                let mut v = sum[side].clamp(-0x1fff_ffff, 0x1fff_ffff) << 2;
                if side == 0 || second { v = self.filters[ch][side].apply((v >> 16) as i16) }
                all = all.wrapping_add(self.delays[ch][side].apply(v, self.regs[r::GAIN + 2 * ch + side] as i16));
                if set { self.delays[ch][side].set(self.regs[r::DELAY + 2 * ch + side] as i16) }
            }
            (all.wrapping_add(0x2000) >> 14).clamp(-0x7fff, 0x7fff) as i16
        });
        self.count += 1;
        if self.count > 5 {
            self.count = 0;
            self.state = self.regs[r::STATE];
        }
        out
    }
}
