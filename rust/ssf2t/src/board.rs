//! The CPS2 board as the 68000 sees it: memory, inputs, EEPROM, interrupts. The picture
//! is drawn if `Board::video` is set, and the sound CPU runs after `Board::add_sound`; without it a stand-in only answers.
use crate::eeprom::Eeprom;
use crate::sound::Sound;
use crate::video::{a, Source, Video};
use m68k::{Bus, Cpu, Fault};
use std::path::Path;

/// 16 MHz, slowed by 0.7375 as in MAME to make up for RAM wait states.
pub const CPU_HZ: f64 = 11.8e6;
/// 262 lines of 64 us, 755.2 cycles each. Cycle 0 is the start of line 240 (vertical blank).
pub const LINES: u64 = 262;
const VBLANK: u64 = 240;
/// Cycles the sound stand-in takes to pick a command up (the Z80 polls every 4 ms).
const SOUND_DELAY: u64 = 47_200;

/// The cycle in which scanline number `n` (counted from power-on) starts.
fn line_start(n: u64) -> u64 {
    n * 3776 / 5
}

/// Player inputs, active low: the words at 804000, 804010 and 804020.
pub mod input {
    /// Player 1 in 804000; player 2 is the same shifted left by 8.
    pub const RIGHT: u16 = 1;
    pub const LEFT: u16 = 2;
    pub const DOWN: u16 = 4;
    pub const UP: u16 = 8;
    pub const LP: u16 = 0x10;
    pub const MP: u16 = 0x20;
    pub const HP: u16 = 0x40;
    /// Player 1 kicks in 804010; player 2's LK and MK are shifted by 4, HK is 804020 bit 14.
    pub const LK: u16 = 1;
    pub const MK: u16 = 2;
    pub const HK: u16 = 4;
    /// In 804020.
    pub const TEST: u16 = 2;
    pub const SERVICE: u16 = 4;
    pub const START1: u16 = 0x100;
    pub const START2: u16 = 0x200;
    pub const COIN1: u16 = 0x1000;
    pub const COIN2: u16 = 0x2000;
}

/// Called for every hardware read with the address, the byte mask and the value the board
/// gives; returns the value the CPU gets.
pub type ReadHook = Box<dyn FnMut(u32, u16, u16) -> u16 + Send>;

/// Keeps a trial run from leaving traces: what memory held before each write, and the
/// hardware accesses, which writes do not reach and reads are answered from `replay`.
#[derive(Default)]
pub struct Journal {
    /// (address, word before), in order.
    pub undo: Vec<(u32, u16)>,
    /// (address, value, mask) of each hardware write.
    pub out: Vec<(u32, u16, u16)>,
    /// (address, mask, value) of each hardware read.
    pub seen: Vec<(u32, u16, u16)>,
    /// Reads an earlier trial made; this one must make the same.
    pub replay: Option<std::vec::IntoIter<(u32, u16, u16)>>,
    /// The first read that was not the same.
    pub strayed: Option<u32>,
    /// If wanted: the memory words read, in order.
    pub reads: Option<Vec<u32>>,
}

pub struct Board {
    /// Decrypted view (instructions) and plain view (data) of the program ROM.
    op: Vec<u8>,
    data: Vec<u8>,
    pub ram: Vec<u8>,
    pub gfxram: Vec<u8>,
    /// Object RAM, two banks; `obj_bank` is the one behind 700000, the other is at 708000.
    pub objram: [Vec<u8>; 2],
    pub obj_bank: usize,
    /// Objects shown: latched at vertical blank.
    pub obj_latched: Vec<u8>,
    /// 400000-40000B: object base and layer priorities.
    pub output: [u16; 8],
    pub cps_a: [u16; 32],
    pub cps_b: [u16; 32],
    /// 618000: bytes shared with the sound CPU.
    pub shared: Vec<u8>,
    pub sound: Option<Box<Sound>>,
    sound_at: Option<u64>,
    extra: Vec<u8>,
    pub eeprom: Eeprom,
    /// 804000, 804010, 804020 (bit 0 of the last is the EEPROM's).
    pub inputs: [u16; 3],
    raster: [u16; 2],
    raster_hits: u32,
    /// Interrupt lines held until acknowledged, level 2 and level 4, and when each rose.
    lines: u8,
    rose: [u64; 2],
    /// Scanlines since power-on.
    pub line: u64,
    next_line: u64,
    /// Cycle count at the start of the current instruction.
    now: u64,
    pub hook: Option<ReadHook>,
    pub video: Option<Video>,
    pub journal: Option<Journal>,
    /// Accesses the board does not know, (write, address); the first 16.
    pub unknown: Vec<(bool, u32)>,
}

pub(crate) fn be(m: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([m[i], m[i + 1]])
}
fn put(m: &mut [u8], i: usize, v: u16, mask: u16) {
    if mask & 0xff00 != 0 { m[i] = (v >> 8) as u8 }
    if mask & 0xff != 0 { m[i + 1] = v as u8 }
}
fn put16(w: &mut u16, v: u16, mask: u16) {
    *w = *w & !mask | v & mask;
}

impl Board {
    /// `prefix`.op.bin and `prefix`.data.bin are the 4 MB views from tools/dump.lua.
    pub fn load(prefix: &str) -> std::io::Result<Board> {
        let f = |k: &str| {
            let p = format!("{prefix}.{k}.bin");
            let v = std::fs::read(Path::new(&p)).map_err(|e| std::io::Error::new(e.kind(), format!("{p}: {e}")))?;
            if v.len() != 0x40_0000 {
                return Err(std::io::Error::other(format!("{p}: {} bytes, expected 4 MB", v.len())));
            }
            Ok(v)
        };
        Ok(Board {
            op: f("op")?,
            data: f("data")?,
            ram: vec![0; 0x1_0000],
            gfxram: vec![0; 0x3_0000],
            objram: [vec![0; 0x2000], vec![0; 0x2000]],
            obj_bank: 0,
            obj_latched: vec![0; 0x2000],
            output: [0; 8],
            cps_a: { let mut r = [0; 32]; r[..5].copy_from_slice(&[0x9200, 0x9000, 0x9040, 0x9080, 0x9100]); r },
            cps_b: [0; 32],
            // The sound program writes 77 to its last byte as soon as it starts.
            shared: { let mut v = vec![0; 0x1000]; v[0xfff] = 0x77; v },
            sound: None,
            sound_at: None,
            extra: vec![0; 0x4002],
            eeprom: Eeprom::default(),
            inputs: [0xffff; 3],
            raster: [262; 2],
            raster_hits: 0,
            lines: 0,
            rose: [0; 2],
            line: 0,
            next_line: 0,
            now: 0,
            hook: None,
            video: None,
            journal: None,
            unknown: vec![],
        })
    }

    /// Puts a real sound board in, before the first step.
    pub fn add_sound(&mut self, s: Sound) {
        self.shared.fill(0);
        self.sound = Some(Box::new(s));
    }

    /// A word of the decrypted program.
    pub fn op_word(&self, a: u32) -> u16 {
        if a < 0x40_0000 { be(&self.op, a as usize) } else { 0 }
    }

    pub fn frame(&self) -> u64 {
        self.line / LINES
    }

    /// Runs the timers up to the CPU's time, then one interrupt or instruction.
    pub fn step(&mut self, cpu: &mut Cpu) -> Result<(), Fault> {
        self.tick(cpu);
        cpu.step(self)
    }

    /// Brings scanline events up to the CPU's time and sets its interrupt pins.
    pub fn tick(&mut self, cpu: &mut Cpu) {
        self.now = cpu.cycles;
        while cpu.cycles >= self.next_line {
            self.scanline((self.line + VBLANK) % LINES);
            self.line += 1;
            self.next_line = line_start(self.line);
        }
        let seen = cpu.cycles.saturating_sub(cpu.irq_lead as u64);
        cpu.irq = if self.lines == 0 { 0 } else { self.lines & (2 * (self.rose[0] <= seen) as u8 | 4 * (self.rose[1] <= seen) as u8) };
    }

    /// True if no interrupt is waiting or due before cycle `end`.
    pub fn quiet_until(&self, end: u64) -> bool {
        self.lines == 0 && (self.line..).take_while(|&l| line_start(l) <= end).all(|l| {
            let y = (l + VBLANK) % LINES;
            y != VBLANK && self.raster.iter().all(|&r| r as u64 > y)
        })
    }

    fn raise(&mut self, level: u8) {
        if self.lines & level == 0 { self.rose[level as usize / 4] = self.next_line }
        self.lines |= level;
    }

    fn draw(&mut self, f: impl FnOnce(&mut Video, &Source)) {
        if let Some(v) = &mut self.video {
            f(v, &Source { ram: &self.gfxram, objects: &self.obj_latched, output: &self.output, cps_a: &self.cps_a, cps_b: &self.cps_b });
        }
    }

    /// MAME's cps2_interrupt.
    fn scanline(&mut self, y: u64) {
        if y == 0 { self.raster_hits = 0 }
        for i in 0..2 {
            let r = self.raster[i] as u64;
            if r == y || (r < y && self.raster_hits == 0) {
                self.cps_b[8 + i] = 0;
                self.raise(4);
                self.draw(|v, s| v.draw_to(s, y as usize));
                self.raster_hits += 1;
            }
        }
        if y == VBLANK {
            self.cps_b[8] = self.raster[0];
            self.cps_b[9] = self.raster[1];
            if self.sound.is_some() { self.sound() }
            self.raise(2);
            self.draw(|v, s| v.finish(s));
            self.obj_latched.copy_from_slice(&self.objram[self.obj_bank]);
        }
    }

    /// The sound CPU's side of the shared RAM: once the game has put FF in the last byte, a
    /// command (61801F) is taken and the byte set back to FF.
    fn sound(&mut self) {
        if let Some(s) = &mut self.sound { return s.run(&mut self.shared, self.now) }
        if self.sound_at.is_some_and(|t| self.now >= t) && self.shared[0xfff] == 0xff {
            self.shared[0xf] = 0xff;
            self.sound_at = None;
        }
    }

    pub fn read(&mut self, a: u32, mask: u16) -> u16 {
        let i = a as usize;
        if a >= 0x70_0000 {
            if let Some(r) = self.journal.as_mut().and_then(|j| j.reads.as_mut()) { r.push(a) }
        }
        match a {
            0..0x40_0000 => return be(&self.data, i),
            0xff_0000.. => return be(&self.ram, i & 0xffff),
            0x90_0000..0x93_0000 => return be(&self.gfxram, i - 0x90_0000),
            _ => {}
        }
        if let Some(j) = &mut self.journal {
            if (0x70_0000..0x71_0000).contains(&a) { return self.peek(a) }
            if let Some(r) = &mut j.replay {
                return match r.next() {
                    Some((ra, rm, v)) if (ra, rm) == (a, mask) => v,
                    _ => {
                        j.strayed.get_or_insert(a);
                        0xffff
                    }
                };
            }
        }
        let v = match a {
            0x40_0000..0x40_000c => self.output[i >> 1 & 7],
            0x61_8000..0x61_a000 => {
                self.sound();
                0xff00 | self.shared[(i & 0x1fff) >> 1] as u16
            }
            0x66_0000..0x66_4002 => be(&self.extra, i & 0x7fff),
            0x70_8000..0x71_0000 => be(&self.objram[self.obj_bank ^ 1], i & 0x1fff),
            0x80_4000 => self.inputs[0],
            0x80_4010 => self.inputs[1],
            0x80_4020 => self.inputs[2] & !1 | self.eeprom.read(self.now) as u16,
            // Volume at its highest, no extra RAM adapter, no link board.
            0x80_4030 => 0xe021,
            0x80_4150 | 0x80_4152 => self.cps_b[(i & 0x3f) >> 1],
            0x80_4140..0x80_4180 => 0xffff,
            _ => {
                self.note(false, a);
                0xffff
            }
        };
        let v = match &mut self.hook {
            Some(h) => h(a, mask, v),
            None => v,
        };
        if let Some(j) = &mut self.journal { j.seen.push((a, mask, v)) }
        v
    }

    /// Where a word of RAM, graphics RAM or object RAM is kept.
    fn cell(&mut self, a: u32) -> Option<(&mut Vec<u8>, usize)> {
        let i = a as usize;
        let bank = self.obj_bank;
        Some(match a {
            0xff_0000.. => (&mut self.ram, i & 0xffff),
            0x90_0000..0x93_0000 => (&mut self.gfxram, i - 0x90_0000),
            0x70_0000..0x70_2000 => (&mut self.objram[bank], i & 0x1fff),
            0x70_8000..0x71_0000 => (&mut self.objram[bank ^ 1], i & 0x1fff),
            _ => return None,
        })
    }
    /// A word of memory (not hardware), without side effects.
    pub fn peek(&mut self, a: u32) -> u16 {
        self.cell(a & !1).map_or(0xffff, |(m, i)| be(m, i))
    }
    /// Changes a word of memory (not hardware) behind the game's back.
    pub fn poke(&mut self, a: u32, v: u16) {
        if let Some((m, i)) = self.cell(a & !1) { put(m, i, v, 0xffff) }
    }
    /// Takes back every memory write since the journal was opened, and closes it.
    pub fn roll_back(&mut self) -> Journal {
        let j = self.journal.take().expect("no journal");
        for &(a, v) in j.undo.iter().rev() {
            let (m, i) = self.cell(a).unwrap();
            put(m, i, v, 0xffff);
        }
        j
    }

    pub fn write(&mut self, a: u32, v: u16, mask: u16) {
        let i = a as usize;
        if self.journal.is_some() {
            let old = self.cell(a).map(|(m, i)| {
                let old = be(m, i);
                put(m, i, v, mask);
                old
            });
            let j = self.journal.as_mut().unwrap();
            match old {
                Some(old) => j.undo.push((a, old)),
                None => j.out.push((a, v & mask, mask)),
            }
            return;
        }
        match a {
            0xff_0000.. => put(&mut self.ram, i & 0xffff, v, mask),
            0x90_0000..0x93_0000 => put(&mut self.gfxram, i - 0x90_0000, v, mask),
            0x40_0000..0x40_000c => put16(&mut self.output[i >> 1 & 7], v, mask),
            0x61_8000..0x61_a000 => {
                if mask & 0xff != 0 {
                    if self.sound.is_some() { self.sound() }
                    self.shared[(i & 0x1fff) >> 1] = v as u8;
                    if i & 0x1fff == 0x1e { self.sound_at = Some(self.now + SOUND_DELAY) }
                }
            }
            0x66_0000..0x66_4002 => put(&mut self.extra, i & 0x7fff, v, mask),
            0x70_0000..0x70_2000 => put(&mut self.objram[self.obj_bank], i & 0x1fff, v, mask),
            0x70_8000..0x71_0000 => put(&mut self.objram[self.obj_bank ^ 1], i & 0x1fff, v, mask),
            0x80_4040 => {
                if mask & 0xff00 != 0 {
                    let now = self.now;
                    self.eeprom.write(v & 0x1000 != 0, v & 0x2000 != 0, v & 0x4000 != 0, now);
                }
                // Low byte: coin counters and locks, bit 3 the sound CPU's reset.
                if mask & 0xff != 0 && self.sound.is_some() {
                    self.sound();
                    self.sound.as_mut().unwrap().set_reset(v & 8 == 0);
                }
            }
            0x80_40a0 => {}
            0x80_40e0 => if mask & 0xff != 0 { self.obj_bank = (v & 1) as usize },
            0x80_4100..0x80_4140 | 0x80_0100..0x80_0140 => {
                let r = (i & 0x3f) >> 1;
                put16(&mut self.cps_a[r], v, mask);
                if r == a::PALETTE_BASE { self.draw(|v, s| v.copy_palette(s)) }
            }
            0x80_4140..0x80_4180 | 0x80_0140..0x80_0180 => {
                let r = (i & 0x3f) >> 1;
                put16(&mut self.cps_b[r], v, mask);
                if r == 8 || r == 9 { self.raster[r - 8] = self.cps_b[r] & 0x1ff }
            }
            _ => self.note(true, a),
        }
    }
    fn note(&mut self, write: bool, a: u32) {
        if self.unknown.len() < 16 && !self.unknown.contains(&(write, a)) { self.unknown.push((write, a)) }
    }
}

impl Bus for Board {
    #[inline]
    fn fetch(&mut self, a: u32) -> u16 {
        if a < 0x40_0000 { be(&self.op, a as usize) } else { self.read(a, 0xffff) }
    }
    #[inline]
    fn read16(&mut self, a: u32) -> u16 {
        self.read(a, 0xffff)
    }
    #[inline]
    fn read8(&mut self, a: u32) -> u8 {
        if a & 1 == 0 { (self.read(a, 0xff00) >> 8) as u8 } else { self.read(a & !1, 0xff) as u8 }
    }
    #[inline]
    fn write16(&mut self, a: u32, v: u16) {
        self.write(a, v, 0xffff)
    }
    #[inline]
    fn write8(&mut self, a: u32, v: u8) {
        self.write(a & !1, v as u16 * 0x101, if a & 1 == 0 { 0xff00 } else { 0xff })
    }
    fn irq_ack(&mut self, level: u8) -> Option<u8> {
        self.lines &= !level;
        None
    }
}
