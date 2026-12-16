//! MC68000 interpreter: one instruction per `step`, with the cycle counts and the
//! data-bus access order of the real chip (checked with examples/sst.rs against the
//! SingleStepTests suite, which MAME's microcoded core generated).
//!
//! Instruction words and PC-relative operands go through `Bus::fetch`, all else
//! through read/write: on CPS2 the two see different contents (decrypted / plain).
//!
//! Not emulated: the trace bit (T is stored, no trace exception), and the address
//! error exception: an odd word access ends the step with `Fault::AddressError`.

mod ops;

pub const C: u16 = 1;
pub const V: u16 = 2;
pub const Z: u16 = 4;
pub const N: u16 = 8;
pub const X: u16 = 16;
pub const S: u16 = 0x2000;
const SR_MASK: u16 = 0xA71F;

/// The system bus. Addresses are 24 bits; word addresses are even.
pub trait Bus {
    /// Instruction stream and PC-relative operands (program space).
    fn fetch(&mut self, addr: u32) -> u16;
    fn read8(&mut self, addr: u32) -> u8;
    fn read16(&mut self, addr: u32) -> u16;
    fn write8(&mut self, addr: u32, data: u8);
    fn write16(&mut self, addr: u32, data: u16);
    /// Interrupt acknowledge: the vector number, or None for autovector (the default).
    fn irq_ack(&mut self, _level: u8) -> Option<u8> {
        None
    }
    /// The RESET instruction.
    fn reset_devices(&mut self) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Word access at an odd address. The instruction may be half done.
    AddressError { pc: u32, addr: u32 },
}

#[derive(Clone, Debug)]
pub struct Cpu {
    pub d: [u32; 8],
    /// a[7] is the active stack pointer.
    pub a: [u32; 8],
    /// The inactive stack pointer (USP in supervisor mode, SSP in user mode).
    pub other_sp: u32,
    pub pc: u32,
    /// Address of the instruction being (or last) executed.
    pub ppc: u32,
    pub sr: u16,
    pub cycles: u64,
    pub stopped: bool,
    /// How long before the end of the last instruction (or interrupt entry) the interrupt pins
    /// were last looked at: a level raised later than `cycles - irq_lead` is not seen before
    /// the next instruction. From MAME's microcoded core, which notices its pins at the end of
    /// a bus access and samples them once more before the last prefetch.
    pub irq_lead: u8,
    /// Level on the interrupt pins (0-7), set by the machine.
    pub irq: u8,
    nmi_taken: bool,
    pub(crate) odd: Option<u32>,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    pub fn new() -> Self {
        Cpu { d: [0; 8], a: [0; 8], other_sp: 0, pc: 0, ppc: 0, sr: 0x2700, cycles: 0, stopped: false, irq_lead: 4, irq: 0, nmi_taken: false, odd: None }
    }
    /// Reset: SSP and PC come from the program space (CPS2 decrypts them).
    pub fn reset(&mut self, bus: &mut impl Bus) {
        *self = Cpu::new();
        self.a[7] = (bus.fetch(0) as u32) << 16 | bus.fetch(2) as u32;
        self.pc = (bus.fetch(4) as u32) << 16 | bus.fetch(6) as u32;
        self.cycles = 34; // MAME's count at the first instruction
    }
    pub fn supervisor(&self) -> bool {
        self.sr & S != 0
    }
    pub fn usp(&self) -> u32 {
        if self.supervisor() { self.other_sp } else { self.a[7] }
    }
    pub fn ssp(&self) -> u32 {
        if self.supervisor() { self.a[7] } else { self.other_sp }
    }
    pub fn set_usp(&mut self, v: u32) {
        if self.supervisor() { self.other_sp = v } else { self.a[7] = v }
    }
    /// Writes SR, swapping the stack pointers when S changes.
    pub fn set_sr(&mut self, v: u16) {
        if (self.sr ^ v) & S != 0 {
            std::mem::swap(&mut self.a[7], &mut self.other_sp);
        }
        self.sr = v & SR_MASK;
    }

    /// Takes a pending interrupt or executes one instruction.
    pub fn step(&mut self, bus: &mut impl Bus) -> Result<(), Fault> {
        if self.irq != 0 && self.take_irq(bus) {
            return self.check();
        }
        if self.irq != 7 {
            self.nmi_taken = false;
        }
        if self.stopped {
            self.cycles += 4;
            return Ok(());
        }
        self.ppc = self.pc;
        self.irq_lead = 4;
        if self.pc & 1 != 0 {
            return Err(Fault::AddressError { pc: self.pc, addr: self.pc });
        }
        let op = self.next(bus);
        self.exec(bus, op);
        self.check()
    }

    fn check(&mut self) -> Result<(), Fault> {
        if self.pc & 1 != 0 && self.odd.is_none() {
            self.odd = Some(self.pc);
        }
        match self.odd.take() {
            Some(addr) => Err(Fault::AddressError { pc: self.ppc, addr }),
            None => Ok(()),
        }
    }

    /// Accepts the interrupt on the pins if SR allows it. The caller minds `irq_lead`.
    pub fn take_irq(&mut self, bus: &mut impl Bus) -> bool {
        let level = self.irq;
        let mask = (self.sr >> 8 & 7) as u8;
        if level <= mask && !(level == 7 && !self.nmi_taken) {
            return false;
        }
        self.nmi_taken = level == 7;
        self.stopped = false;
        let sr = self.sr;
        let (vector, cycles) = match bus.irq_ack(level) {
            Some(v) => (v, 44),
            None => {
                // An autovector acknowledge (10 cycles in) waits for the E clock, which
                // runs at a tenth of the CPU clock: MAME's m68000_device::vpa_sync.
                let phase = self.cycles % 10;
                (24 + level, 45 + if phase < 7 { 10 - phase } else { 20 - phase })
            }
        };
        self.exception(bus, vector, cycles);
        self.sr = (sr | S) & 0x7fff & !0x700 | (level as u16) << 8;
        true
    }

    /// Pushes PC and SR and jumps through a vector (group 1 and 2 exceptions).
    pub(crate) fn exception(&mut self, bus: &mut impl Bus, vector: u8, cycles: u64) {
        let sr = self.sr;
        self.set_sr((sr | S) & 0x7fff);
        let sp = self.a[7].wrapping_sub(6);
        self.a[7] = sp;
        self.w16(bus, sp.wrapping_add(4), self.pc as u16);
        self.w16(bus, sp, sr);
        self.w16(bus, sp.wrapping_add(2), (self.pc >> 16) as u16);
        self.pc = self.r32(bus, vector as u32 * 4);
        self.cycles += cycles;
        self.irq_lead = 6;
    }

    // Bus helpers. An odd word address is recorded and the access left out.
    #[inline]
    pub(crate) fn next(&mut self, bus: &mut impl Bus) -> u16 {
        let w = bus.fetch(self.pc & 0xff_fffe);
        self.pc = self.pc.wrapping_add(2);
        w
    }
    #[inline]
    pub(crate) fn next32(&mut self, bus: &mut impl Bus) -> u32 {
        let h = self.next(bus) as u32;
        h << 16 | self.next(bus) as u32
    }
    #[inline]
    fn aligned(&mut self, a: u32) -> bool {
        if a & 1 != 0 && self.odd.is_none() {
            self.odd = Some(a);
        }
        // After a fault the rest of the instruction touches nothing.
        self.odd.is_none()
    }
    #[inline]
    pub(crate) fn r8(&mut self, bus: &mut impl Bus, a: u32) -> u32 {
        bus.read8(a & 0xff_ffff) as u32
    }
    #[inline]
    pub(crate) fn r16(&mut self, bus: &mut impl Bus, a: u32) -> u32 {
        if self.aligned(a) { bus.read16(a & 0xff_ffff) as u32 } else { 0 }
    }
    #[inline]
    pub(crate) fn r32(&mut self, bus: &mut impl Bus, a: u32) -> u32 {
        let h = self.r16(bus, a);
        h << 16 | self.r16(bus, a.wrapping_add(2))
    }
    #[inline]
    pub(crate) fn w8(&mut self, bus: &mut impl Bus, a: u32, v: u32) {
        if self.odd.is_none() {
            bus.write8(a & 0xff_ffff, v as u8)
        }
    }
    #[inline]
    pub(crate) fn w16(&mut self, bus: &mut impl Bus, a: u32, v: u16) {
        if self.aligned(a) {
            bus.write16(a & 0xff_ffff, v)
        }
    }
    /// High word first.
    #[inline]
    pub(crate) fn w32(&mut self, bus: &mut impl Bus, a: u32, v: u32) {
        self.w16(bus, a, (v >> 16) as u16);
        self.w16(bus, a.wrapping_add(2), v as u16);
    }
    /// Low word first (read-modify-write and predecrement).
    #[inline]
    pub(crate) fn w32_low_first(&mut self, bus: &mut impl Bus, a: u32, v: u32) {
        self.w16(bus, a.wrapping_add(2), v as u16);
        self.w16(bus, a, (v >> 16) as u16);
    }
    pub(crate) fn push32(&mut self, bus: &mut impl Bus, v: u32) {
        self.a[7] = self.a[7].wrapping_sub(4);
        self.w32(bus, self.a[7], v);
    }
    pub(crate) fn pop16(&mut self, bus: &mut impl Bus) -> u32 {
        let v = self.r16(bus, self.a[7]);
        self.a[7] = self.a[7].wrapping_add(2);
        v
    }
    pub(crate) fn pop32(&mut self, bus: &mut impl Bus) -> u32 {
        let v = self.r32(bus, self.a[7]);
        self.a[7] = self.a[7].wrapping_add(4);
        v
    }
}
