//! The game's own code, rewritten function by function. Each entry in the tables below ties a
//! rewrite to the address of the original; the `natcheck` program runs both from the same state
//! whenever the game gets there and compares what they leave behind.
use crate::board::Board;
use m68k::{Bus, Cpu};

mod hud;
mod input;
mod object;
mod palette;
pub mod vars;

/// The machine as a rewrite sees it. Memory goes by the original's addresses, so rewrites and
/// originals can be mixed freely.
pub struct Ctx<'a> {
    pub c: &'a mut Cpu,
    pub b: &'a mut Board,
    /// An original called from here did not return.
    pub lost: bool,
}

#[allow(dead_code)]
impl Ctx<'_> {
    pub fn rb(&mut self, a: u32) -> u8 {
        self.b.read8(a & 0xff_ffff)
    }
    pub fn rw(&mut self, a: u32) -> u16 {
        self.b.read16(a & 0xff_ffff)
    }
    pub fn rl(&mut self, a: u32) -> u32 {
        (self.rw(a) as u32) << 16 | self.rw(a.wrapping_add(2)) as u32
    }
    pub fn wb(&mut self, a: u32, v: u8) {
        self.b.write8(a & 0xff_ffff, v)
    }
    pub fn ww(&mut self, a: u32, v: u16) {
        self.b.write16(a & 0xff_ffff, v)
    }
    pub fn wl(&mut self, a: u32, v: u32) {
        self.ww(a, (v >> 16) as u16);
        self.ww(a.wrapping_add(2), v as u16);
    }
    /// A word of a table the original reads relative to the program counter: those are encrypted
    /// with the code. Tables reached through an address register are not, even next to code.
    pub fn code_w(&mut self, a: u32) -> u16 {
        self.b.fetch(a)
    }
    pub fn code_l(&mut self, a: u32) -> u32 {
        (self.code_w(a) as u32) << 16 | self.code_w(a + 2) as u32
    }

    // The original's registers, for the entries that tie a rewrite to it.
    pub fn d(&self, n: usize) -> u32 {
        self.c.d[n]
    }
    pub fn dw(&self, n: usize) -> u16 {
        self.c.d[n] as u16
    }
    pub fn a(&self, n: usize) -> u32 {
        self.c.a[n]
    }
    pub fn set_d(&mut self, n: usize, v: u32) {
        self.c.d[n] = v
    }
    pub fn set_dw(&mut self, n: usize, v: u16) {
        self.c.d[n] = self.c.d[n] & 0xffff_0000 | v as u32
    }
    pub fn set_a(&mut self, n: usize, v: u32) {
        self.c.a[n] = v
    }
    /// Sets the Z flag as a result.
    pub fn set_z(&mut self, z: bool) {
        self.c.sr = self.c.sr & !m68k::Z | if z { m68k::Z } else { 0 };
    }

    /// Calls the function at `f` in the original's way: its rewrite if there is one, else the
    /// original. Arguments and results are in the registers.
    pub fn call(&mut self, f: u32) {
        if let Some(e) = find(f) {
            return (e.run)(self);
        }
        self.c.a[7] = self.c.a[7].wrapping_sub(4);
        let sp = self.c.a[7];
        self.wl(sp, RETURN);
        self.c.pc = f;
        self.lost |= !run_to(self.c, self.b, RETURN, sp.wrapping_add(4));
    }
}

/// Where originals called from a rewrite return to; no code there.
const RETURN: u32 = 0x3f_fff0;

/// Runs the original until it is at `pc` with stack pointer `sp`. No interrupts come.
/// False if it did not get there.
pub fn run_to(c: &mut Cpu, b: &mut Board, pc: u32, sp: u32) -> bool {
    c.irq = 0;
    for _ in 0..400_000 {
        if c.pc == pc && c.a[7] == sp { return true }
        // A task switch leaves the function in a way that cannot be followed here.
        if c.step(b).is_err() || c.stopped { return false }
    }
    false
}

/// What the original leaves in a register that its callers do not use: not compared.
pub const D0: u32 = 1;
pub const D1: u32 = 2;
pub const D2: u32 = 4;
pub const D3: u32 = 8;
pub const D4: u32 = 0x10;
pub const D5: u32 = 0x20;
pub const D6: u32 = 0x40;
pub const D7: u32 = 0x80;
pub const A0: u32 = 0x100;
pub const A1: u32 = 0x200;
pub const A2: u32 = 0x400;
pub const A3: u32 = 0x800;
pub const A4: u32 = 0x1000;
pub const A6: u32 = 0x4000;
/// The result is (also) in the Z flag. Otherwise flags are not compared.
pub const ZF: u32 = 0x1_0000;

pub struct Entry {
    pub at: u32,
    pub name: &'static str,
    pub run: fn(&mut Ctx),
    /// D0-A6 bits for registers left as rubbish, and ZF.
    pub junk: u32,
}

/// `ADDRESS => name(junk) adapter;`
macro_rules! entries {
    ($($at:literal => $name:ident($junk:expr) $run:expr;)*) => {
        pub const ENTRIES: &[$crate::game::Entry] = &[$($crate::game::Entry { at: $at, name: stringify!($name), run: $run, junk: $junk }),*];
    };
}
use entries;

pub fn all() -> impl Iterator<Item = &'static Entry> {
    [hud::ENTRIES, input::ENTRIES, object::ENTRIES, palette::ENTRIES].into_iter().flatten()
}

/// The rewrite of the function at `at`.
pub fn find(at: u32) -> Option<&'static Entry> {
    static MAP: std::sync::OnceLock<std::collections::HashMap<u32, &'static Entry>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| all().map(|e| (e.at, e)).collect()).get(&at).copied()
}
