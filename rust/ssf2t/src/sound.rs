//! The sound board: a Z80 that takes commands from the RAM it shares with the 68000 and plays
//! music and sounds on the QSound chip.
use crate::board::CPU_HZ;
use crate::qsound::Qsound;
use std::io::{Error, Result};
use z80::{Bus, Cpu};

pub const Z80_HZ: u64 = 8_000_000;
/// The Z80's clock: 4 ms between interrupts.
const IRQ: u64 = Z80_HZ / 250;

/// A write to the QSound chip: Z80 cycle, register, value.
pub type Write = (u64, u8, u16);

pub struct Sound {
    pub cpu: Cpu,
    rest: Rest,
    irqs: u64,
    /// Held by the 68000.
    pub reset: bool,
}

/// All but the Z80.
struct Rest {
    rom: Vec<u8>,
    ram: Vec<u8>,
    shared: Vec<u8>,
    bank: usize,
    latch: u16,
    chip: Qsound,
    /// Samples made so far, and those not yet fetched.
    made: u64,
    out: Vec<[i16; 2]>,
    log: Option<Vec<Write>>,
    now: u64,
}

impl Rest {
    /// The chip makes a sample every 1248 * 2 cycles of 60 MHz: 332.8 of the Z80's.
    fn catch_up(&mut self) {
        while self.made * 3328 < self.now * 10 {
            self.out.push(self.chip.step());
            self.made += 1;
        }
    }
}

impl Bus for Rest {
    fn read(&mut self, a: u16) -> u8 {
        let i = a as usize;
        match a {
            0..0x8000 => self.rom[i],
            0x8000..0xc000 => self.rom[0x8000 + self.bank * 0x4000 + i - 0x8000],
            0xc000..0xd000 => self.shared[i & 0xfff],
            0xd007 => {
                self.catch_up();
                (self.chip.ready as u8) << 7
            }
            0xf000.. => self.ram[i & 0xfff],
            _ => 0,
        }
    }
    fn write(&mut self, a: u16, v: u8) {
        let i = a as usize;
        match a {
            0xc000..0xd000 => self.shared[i & 0xfff] = v,
            0xd000 => self.latch = self.latch & 0xff | (v as u16) << 8,
            0xd001 => self.latch = self.latch & 0xff00 | v as u16,
            0xd002 => {
                self.catch_up();
                self.chip.write(v, self.latch);
                if let Some(l) = &mut self.log { l.push((self.now, v, self.latch)) }
            }
            // 14 banks; MAME takes 0 for a number beyond.
            0xd003 => self.bank = if v & 0xf < 14 { v as usize & 0xf } else { 0 },
            0xf000.. => self.ram[i & 0xfff] = v,
            _ => {}
        }
    }
}

impl Sound {
    /// The file made by tools/snd.py.
    pub fn load(path: &str) -> Result<Sound> {
        let v = std::fs::read(path).map_err(|e| Error::new(e.kind(), format!("{path}: {e}")))?;
        if v.len() != 0x44_0000 && v.len() != 0x44_2000 { return Err(Error::other(format!("{path}: not made by tools/snd.py"))) }
        let chip = Qsound::new(v[0x4_0000..0x44_0000].to_vec(), v.get(0x44_0000..).filter(|t| !t.is_empty()));
        let rest = Rest { rom: v[..0x4_0000].to_vec(), ram: vec![0; 0x1000], shared: vec![], bank: 0, latch: 0, chip, made: 0, out: vec![], log: None, now: 0 };
        let mut cpu = Cpu::default();
        cpu.reset();
        Ok(Sound { cpu, rest, irqs: 1, reset: false })
    }

    /// Runs up to a cycle of the 68000.
    pub fn run(&mut self, shared: &mut Vec<u8>, until: u64) {
        let end = (until as u128 * Z80_HZ as u128 / CPU_HZ as u128) as u64;
        std::mem::swap(shared, &mut self.rest.shared);
        while self.cpu.cycles < end {
            if self.cpu.cycles >= self.irqs * IRQ {
                self.irqs += 1;
                self.cpu.irq = true;
            }
            if self.reset {
                let next = end.min(self.irqs * IRQ);
                self.cpu.cycles = self.cpu.cycles.max(next);
                continue;
            }
            let taken = self.cpu.irq && self.cpu.iff[0] && !self.cpu.ei;
            self.rest.now = self.cpu.cycles;
            self.cpu.step(&mut self.rest);
            if taken { self.cpu.irq = false }
        }
        self.rest.now = self.cpu.cycles;
        self.rest.catch_up();
        std::mem::swap(shared, &mut self.rest.shared);
    }

    /// The line from the 68000's 804041, bit 3.
    pub fn set_reset(&mut self, on: bool) {
        if on && !self.reset { self.cpu.reset() }
        self.reset = on;
    }

    /// The samples made since the last time: left and right, `qsound::RATE` a second.
    pub fn take(&mut self) -> Vec<[i16; 2]> {
        std::mem::take(&mut self.rest.out)
    }
    /// What was written to the chip since the last time; the first call starts the noting.
    pub fn writes(&mut self) -> Vec<Write> {
        self.rest.log.replace(vec![]).unwrap_or_default()
    }
}
