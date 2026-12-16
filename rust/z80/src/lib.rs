//! A Z80: every documented and undocumented instruction, flag and cycle count, one instruction per step.

pub trait Bus {
    fn read(&mut self, a: u16) -> u8;
    fn write(&mut self, a: u16, v: u8);
    fn input(&mut self, _port: u16) -> u8 {
        0xff
    }
    fn output(&mut self, _port: u16, _v: u8) {}
}

pub const CF: u8 = 1;
pub const NF: u8 = 2;
pub const PF: u8 = 4;
const XF: u8 = 8;
pub const HF: u8 = 0x10;
const YF: u8 = 0x20;
pub const ZF: u8 = 0x40;
pub const SF: u8 = 0x80;
const XY: u8 = XF | YF;

const H: usize = 4;
const L: usize = 5;
const F: usize = 6;
const A: usize = 7;

#[derive(Clone, Debug, Default)]
pub struct Cpu {
    /// B C D E H L F A.
    pub r: [u8; 8],
    /// The other set: AF BC DE HL.
    pub alt: [u16; 4],
    /// HL, IX, IY; the first is kept in `r`.
    pub ix: [u16; 3],
    pub sp: u16,
    pub pc: u16,
    /// The internal address register, seen in two flags.
    pub wz: u16,
    pub i: u8,
    pub rr: u8,
    pub iff: [bool; 2],
    pub im: u8,
    /// The flags if the last instruction set them, else 0.
    pub q: u8,
    /// The last instruction was EI: no interrupt yet.
    pub ei: bool,
    pub halted: bool,
    /// The interrupt pin.
    pub irq: bool,
    pub cycles: u64,
}

fn parity(v: u8) -> u8 {
    if v.count_ones() & 1 == 0 { PF } else { 0 }
}
fn szxy(v: u8) -> u8 {
    v & (SF | XY) | if v == 0 { ZF } else { 0 }
}

/// One step: the registers, the bus, the cycles, and what HL means (0 HL, 1 IX, 2 IY).
struct Run<'a, B: Bus> {
    c: &'a mut Cpu,
    b: &'a mut B,
    x: usize,
}

impl Cpu {
    pub fn reset(&mut self) {
        *self = Cpu { cycles: self.cycles, ..Cpu::default() };
        self.sp = 0xffff;
        self.r[A] = 0xff;
        self.r[F] = 0xff;
    }
    pub fn pair(&self, n: usize) -> u16 {
        u16::from_be_bytes([self.r[2 * n], self.r[2 * n + 1]])
    }
    pub fn set_pair(&mut self, n: usize, v: u16) {
        [self.r[2 * n], self.r[2 * n + 1]] = v.to_be_bytes();
    }
    pub fn af(&self) -> u16 {
        u16::from_be_bytes([self.r[A], self.r[F]])
    }
    pub fn set_af(&mut self, v: u16) {
        [self.r[A], self.r[F]] = v.to_be_bytes();
    }

    /// One instruction (with its prefixes), or the start of an interrupt.
    pub fn step(&mut self, b: &mut impl Bus) {
        let late = std::mem::take(&mut self.ei);
        let mut s = Run { c: self, b, x: 0 };
        if s.c.irq && s.c.iff[0] && !late { return s.interrupt() }
        if s.c.halted {
            s.c.cycles += 4;
            s.refresh();
            return;
        }
        let mut op = s.op();
        while op == 0xdd || op == 0xfd {
            s.x = if op == 0xdd { 1 } else { 2 };
            op = s.op();
        }
        // A prefix counts as an instruction that set no flags.
        let q = std::mem::take(&mut s.c.q) * (s.x == 0) as u8;
        match op {
            0xcb => s.cb(),
            0xed => {
                s.x = 0;
                s.ed()
            }
            _ => s.main(op, q),
        }
    }
}

impl<B: Bus> Run<'_, B> {
    fn refresh(&mut self) {
        self.c.rr = self.c.rr & 0x80 | self.c.rr.wrapping_add(1) & 0x7f;
    }
    fn idle(&mut self, n: u64) {
        self.c.cycles += n;
    }
    fn op(&mut self) -> u8 {
        self.refresh();
        self.idle(1);
        self.imm()
    }
    fn imm(&mut self) -> u8 {
        let v = self.rd(self.c.pc);
        self.c.pc = self.c.pc.wrapping_add(1);
        v
    }
    fn imm16(&mut self) -> u16 {
        u16::from_le_bytes([self.imm(), self.imm()])
    }
    fn rd(&mut self, a: u16) -> u8 {
        self.idle(3);
        self.b.read(a)
    }
    fn wr(&mut self, a: u16, v: u8) {
        self.idle(3);
        self.b.write(a, v)
    }
    fn rd16(&mut self, a: u16) -> u16 {
        u16::from_le_bytes([self.rd(a), self.rd(a.wrapping_add(1))])
    }
    fn wr16(&mut self, a: u16, v: u16) {
        self.wr(a, v as u8);
        self.wr(a.wrapping_add(1), (v >> 8) as u8);
    }
    fn input(&mut self, a: u16) -> u8 {
        self.idle(4);
        self.b.input(a)
    }
    fn output(&mut self, a: u16, v: u8) {
        self.idle(4);
        self.b.output(a, v)
    }
    fn push(&mut self, v: u16) {
        self.c.sp = self.c.sp.wrapping_sub(1);
        self.wr(self.c.sp, (v >> 8) as u8);
        self.c.sp = self.c.sp.wrapping_sub(1);
        self.wr(self.c.sp, v as u8);
    }
    fn pop(&mut self) -> u16 {
        let v = self.rd16(self.c.sp);
        self.c.sp = self.c.sp.wrapping_add(2);
        v
    }
    fn interrupt(&mut self) {
        self.c.halted = false;
        self.c.iff = [false; 2];
        self.c.q = 0;
        self.refresh();
        self.idle(7);
        self.push(self.c.pc);
        self.c.pc = if self.c.im == 2 { self.rd16((self.c.i as u16) << 8 | 0xff) } else { 0x38 };
        self.c.wz = self.c.pc;
    }

    fn f(&self) -> u8 {
        self.c.r[F]
    }
    fn set_f(&mut self, f: u8) {
        self.c.r[F] = f;
        self.c.q = f;
    }
    fn a(&self) -> u8 {
        self.c.r[A]
    }
    fn hl(&self) -> u16 {
        if self.x == 0 { self.c.pair(2) } else { self.c.ix[self.x] }
    }
    fn set_hl(&mut self, v: u16) {
        if self.x == 0 { self.c.set_pair(2, v) } else { self.c.ix[self.x] = v }
    }
    /// BC DE HL SP.
    fn pair(&self, n: u8) -> u16 {
        match n {
            2 => self.hl(),
            3 => self.c.sp,
            _ => self.c.pair(n as usize),
        }
    }
    fn set_pair(&mut self, n: u8, v: u16) {
        match n {
            2 => self.set_hl(v),
            3 => self.c.sp = v,
            _ => self.c.set_pair(n as usize, v),
        }
    }
    /// The address in (HL), or (IX+d), which takes `more` cycles to add up.
    fn at(&mut self, more: u64) -> u16 {
        if self.x == 0 { return self.c.pair(2) }
        let d = self.imm() as i8 as u16;
        self.idle(more);
        self.c.wz = self.hl().wrapping_add(d);
        self.c.wz
    }
    /// Register `n`, not (HL); H and L may be halves of IX or IY.
    fn reg(&self, n: u8) -> u8 {
        match n as usize {
            6 => unreachable!(),
            H if self.x != 0 => (self.hl() >> 8) as u8,
            L if self.x != 0 => self.hl() as u8,
            n => self.c.r[n],
        }
    }
    fn set_reg(&mut self, n: u8, v: u8) {
        match n as usize {
            H if self.x != 0 => self.c.ix[self.x] = self.hl() & 0xff | (v as u16) << 8,
            L if self.x != 0 => self.c.ix[self.x] = self.hl() & 0xff00 | v as u16,
            n => self.c.r[n] = v,
        }
    }
    fn cond(&self, n: u8) -> bool {
        let f = self.f() & [ZF, CF, PF, SF][n as usize >> 1];
        (f != 0) == (n & 1 != 0)
    }

    fn add8(&mut self, v: u8, carry: u8) {
        let a = self.a();
        let r = a as u16 + v as u16 + carry as u16;
        let w = r as u8;
        let over = (a ^ w) & (v ^ w) & 0x80;
        self.c.r[A] = w;
        self.set_f(szxy(w) | (a ^ v ^ w) & HF | over >> 5 | (r >> 8) as u8);
    }
    /// A - v: the result and the flags.
    fn sub8(&self, v: u8, carry: u8) -> (u8, u8) {
        let a = self.a();
        let r = (a as u16).wrapping_sub(v as u16).wrapping_sub(carry as u16);
        let w = r as u8;
        let over = (a ^ v) & (a ^ w) & 0x80;
        (w, szxy(w) | (a ^ v ^ w) & HF | over >> 5 | NF | (r >> 8) as u8 & CF)
    }
    fn alu(&mut self, n: u8, v: u8) {
        let carry = self.f() & CF;
        match n {
            0 => self.add8(v, 0),
            1 => self.add8(v, carry),
            2 | 3 => {
                let (w, f) = self.sub8(v, if n == 3 { carry } else { 0 });
                self.c.r[A] = w;
                self.set_f(f);
            }
            7 => {
                let (_, f) = self.sub8(v, 0);
                self.set_f(f & !XY | v & XY);
            }
            _ => {
                let w = match n { 4 => self.a() & v, 5 => self.a() ^ v, _ => self.a() | v };
                self.c.r[A] = w;
                self.set_f(szxy(w) | parity(w) | if n == 4 { HF } else { 0 });
            }
        }
    }
    fn inc(&mut self, v: u8) -> u8 {
        let w = v.wrapping_add(1);
        self.set_f(self.f() & CF | szxy(w) | if w & 0xf == 0 { HF } else { 0 } | if w == 0x80 { PF } else { 0 });
        w
    }
    fn dec(&mut self, v: u8) -> u8 {
        let w = v.wrapping_sub(1);
        self.set_f(self.f() & CF | NF | szxy(w) | if w & 0xf == 0xf { HF } else { 0 } | if w == 0x7f { PF } else { 0 });
        w
    }
    fn add_hl(&mut self, v: u16) {
        let a = self.hl();
        let r = a as u32 + v as u32;
        self.c.wz = a.wrapping_add(1);
        self.set_hl(r as u16);
        self.set_f(self.f() & (SF | ZF | PF) | (r >> 8) as u8 & XY | ((a ^ v ^ r as u16) >> 8) as u8 & HF | (r >> 16) as u8);
        self.idle(7);
    }
    fn jr(&mut self, go: bool) {
        let d = self.imm() as i8 as u16;
        if go {
            self.idle(5);
            self.c.pc = self.c.pc.wrapping_add(d);
            self.c.wz = self.c.pc;
        }
    }
    fn call(&mut self, go: bool) {
        self.c.wz = self.imm16();
        if go {
            self.idle(1);
            self.push(self.c.pc);
            self.c.pc = self.c.wz;
        }
    }
    fn ret(&mut self) {
        self.c.pc = self.pop();
        self.c.wz = self.c.pc;
    }
    /// RLC RRC RL RR SLA SRA SLL SRL.
    fn shift(&mut self, n: u8, v: u8) -> u8 {
        let c = self.f() & CF;
        let (w, out) = match n {
            0 => (v.rotate_left(1), v >> 7),
            1 => (v.rotate_right(1), v & 1),
            2 => (v << 1 | c, v >> 7),
            3 => (v >> 1 | c << 7, v & 1),
            4 => (v << 1, v >> 7),
            5 => (v >> 1 | v & 0x80, v & 1),
            6 => (v << 1 | 1, v >> 7),
            _ => (v >> 1, v & 1),
        };
        self.set_f(szxy(w) | parity(w) | out);
        w
    }

    fn main(&mut self, op: u8, q: u8) {
        let (y, z) = (op >> 3 & 7, op & 7);
        let p = y >> 1;
        match op {
            0x00 => {}
            0x08 => {
                let v = self.c.af();
                self.c.set_af(self.c.alt[0]);
                self.c.alt[0] = v;
            }
            0x10 => {
                self.idle(1);
                self.c.r[0] = self.c.r[0].wrapping_sub(1);
                self.jr(self.c.r[0] != 0)
            }
            0x18 => self.jr(true),
            0x20 | 0x28 | 0x30 | 0x38 => {
                let go = self.cond(y - 4);
                self.jr(go)
            }
            0x01 | 0x11 | 0x21 | 0x31 => {
                let v = self.imm16();
                self.set_pair(p, v)
            }
            0x09 | 0x19 | 0x29 | 0x39 => self.add_hl(self.pair(p)),
            0x02 | 0x12 => {
                let (a, v) = (self.pair(p), self.a());
                self.wr(a, v);
                self.c.wz = a.wrapping_add(1) & 0xff | (v as u16) << 8;
            }
            0x0a | 0x1a => {
                let a = self.pair(p);
                self.c.r[A] = self.rd(a);
                self.c.wz = a.wrapping_add(1);
            }
            0x22 => {
                let a = self.imm16();
                self.wr16(a, self.hl());
                self.c.wz = a.wrapping_add(1);
            }
            0x2a => {
                let a = self.imm16();
                let v = self.rd16(a);
                self.set_hl(v);
                self.c.wz = a.wrapping_add(1);
            }
            0x32 => {
                let (a, v) = (self.imm16(), self.a());
                self.wr(a, v);
                self.c.wz = a.wrapping_add(1) & 0xff | (v as u16) << 8;
            }
            0x3a => {
                let a = self.imm16();
                self.c.r[A] = self.rd(a);
                self.c.wz = a.wrapping_add(1);
            }
            0x03 | 0x13 | 0x23 | 0x33 | 0x0b | 0x1b | 0x2b | 0x3b => {
                self.idle(2);
                let v = self.pair(p);
                self.set_pair(p, if y & 1 == 0 { v.wrapping_add(1) } else { v.wrapping_sub(1) })
            }
            0x34 | 0x35 => {
                let a = self.at(5);
                let v = self.rd(a);
                self.idle(1);
                let w = if z == 4 { self.inc(v) } else { self.dec(v) };
                self.wr(a, w)
            }
            0x36 => {
                let a = self.at(0);
                let v = self.imm();
                if self.x != 0 { self.idle(2) }
                self.wr(a, v)
            }
            0x07 | 0x0f | 0x17 | 0x1f => {
                let keep = self.f() & (SF | ZF | PF);
                let w = self.shift(y, self.a());
                self.c.r[A] = w;
                self.set_f(keep | w & XY | self.f() & CF);
            }
            0x27 => {
                let (a, f) = (self.a(), self.f());
                let mut by = 0;
                let mut carry = f & CF;
                if f & HF != 0 || a & 0xf > 9 { by = 6 }
                if carry != 0 || a > 0x99 {
                    by |= 0x60;
                    carry = CF;
                }
                let w = if f & NF != 0 { a.wrapping_sub(by) } else { a.wrapping_add(by) };
                self.c.r[A] = w;
                self.set_f(szxy(w) | parity(w) | f & NF | carry | (a ^ w) & HF);
            }
            0x2f => {
                self.c.r[A] = !self.a();
                self.set_f(self.f() & (SF | ZF | PF | CF) | HF | NF | self.a() & XY);
            }
            0x37 | 0x3f => {
                let f = self.f();
                let c = if op == 0x37 { CF } else if f & CF != 0 { HF } else { CF };
                self.set_f(f & (SF | ZF | PF) | ((q ^ f) | self.a()) & XY | c);
            }
            0x76 => self.c.halted = true,
            0x00..=0x3f => match z {
                4 => {
                    let v = self.inc(self.reg(y));
                    self.set_reg(y, v)
                }
                5 => {
                    let v = self.dec(self.reg(y));
                    self.set_reg(y, v)
                }
                _ => {
                    let v = self.imm();
                    self.set_reg(y, v)
                }
            },
            0x40..=0x7f => {
                if z == 6 {
                    let a = self.at(5);
                    self.c.r[y as usize] = self.rd(a);
                } else if y == 6 {
                    let a = self.at(5);
                    self.wr(a, self.c.r[z as usize]);
                } else {
                    self.set_reg(y, self.reg(z))
                }
            }
            0x80..=0xbf => {
                let v = if z == 6 {
                    let a = self.at(5);
                    self.rd(a)
                } else {
                    self.reg(z)
                };
                self.alu(y, v)
            }
            0xc3 => {
                self.c.pc = self.imm16();
                self.c.wz = self.c.pc;
            }
            0xc9 => self.ret(),
            0xcd => self.call(true),
            0xd3 => {
                let (n, a) = (self.imm() as u16, self.a() as u16);
                self.output(a << 8 | n, a as u8);
                self.c.wz = a << 8 | (n + 1) & 0xff;
            }
            0xdb => {
                let port = self.imm() as u16 | (self.a() as u16) << 8;
                self.c.r[A] = self.input(port);
                self.c.wz = port.wrapping_add(1);
            }
            0xd9 => {
                for n in 0..3 {
                    let v = self.c.pair(n);
                    self.c.set_pair(n, self.c.alt[n + 1]);
                    self.c.alt[n + 1] = v;
                }
            }
            0xe3 => {
                let v = self.rd16(self.c.sp);
                self.idle(1);
                self.wr16(self.c.sp, self.hl());
                self.idle(2);
                self.set_hl(v);
                self.c.wz = v;
            }
            0xe9 => self.c.pc = self.hl(),
            0xeb => {
                let (d, h) = (self.c.pair(1), self.c.pair(2));
                self.c.set_pair(1, h);
                self.c.set_pair(2, d);
            }
            0xf3 => self.c.iff = [false; 2],
            0xfb => {
                self.c.iff = [true; 2];
                self.c.ei = true;
            }
            0xf9 => {
                self.idle(2);
                self.c.sp = self.hl()
            }
            _ => match z {
                0 => {
                    self.idle(1);
                    if self.cond(y) { self.ret() }
                }
                1 => {
                    let v = self.pop();
                    if p == 3 { self.c.set_af(v) } else { self.set_pair(p, v) }
                }
                2 => {
                    self.c.wz = self.imm16();
                    if self.cond(y) { self.c.pc = self.c.wz }
                }
                4 => {
                    let go = self.cond(y);
                    self.call(go)
                }
                5 => {
                    self.idle(1);
                    let v = if p == 3 { self.c.af() } else { self.pair(p) };
                    self.push(v)
                }
                6 => {
                    let v = self.imm();
                    self.alu(y, v)
                }
                _ => {
                    self.idle(1);
                    self.push(self.c.pc);
                    self.c.pc = op as u16 & 0x38;
                    self.c.wz = self.c.pc;
                }
            },
        }
    }

    fn cb(&mut self) {
        let mut a = None;
        let op = if self.x != 0 {
            a = Some(self.at(0));
            self.idle(2);
            self.imm()
        } else {
            self.op()
        };
        let (y, z) = (op >> 3 & 7, op & 7);
        if a.is_none() && z == 6 { a = Some(self.c.pair(2)) }
        let v = match a {
            Some(a) => {
                self.idle(1);
                self.rd(a)
            }
            None => self.c.r[z as usize],
        };
        let w = match op >> 6 {
            0 => self.shift(y, v),
            1 => {
                let t = v & 1 << y;
                let xy = if a.is_some() { (self.c.wz >> 8) as u8 } else { v };
                self.set_f(self.f() & CF | HF | t & SF | if t == 0 { ZF | PF } else { 0 } | xy & XY);
                return;
            }
            2 => v & !(1 << y),
            _ => v | 1 << y,
        };
        if let Some(a) = a { self.wr(a, w) }
        // With an index the result goes to the register as well.
        if z != 6 { self.c.r[z as usize] = w }
    }

    fn ed(&mut self) {
        let op = self.op();
        let (y, z) = (op >> 3 & 7, op & 7);
        let p = y >> 1;
        match op {
            0x40..=0x7f => match z {
                0 => {
                    let bc = self.c.pair(0);
                    let v = self.input(bc);
                    self.c.wz = bc.wrapping_add(1);
                    if y != 6 { self.c.r[y as usize] = v }
                    self.set_f(self.f() & CF | szxy(v) | parity(v));
                }
                1 => {
                    let bc = self.c.pair(0);
                    self.output(bc, if y == 6 { 0 } else { self.c.r[y as usize] });
                    self.c.wz = bc.wrapping_add(1);
                }
                2 => {
                    let (a, v) = (self.c.pair(2), self.pair(p));
                    let c = (self.f() & CF) as u32;
                    let r = if y & 1 == 0 { (a as u32).wrapping_sub(v as u32).wrapping_sub(c) } else { a as u32 + v as u32 + c };
                    let w = r as u16;
                    let over = if y & 1 == 0 { (a ^ v) & (a ^ w) } else { (a ^ w) & (v ^ w) };
                    self.c.wz = a.wrapping_add(1);
                    self.c.set_pair(2, w);
                    let f = (w >> 8) as u8 & (SF | XY) | if w == 0 { ZF } else { 0 } | ((a ^ v ^ w) >> 8) as u8 & HF;
                    self.set_f(f | (over >> 13) as u8 & PF | if y & 1 == 0 { NF } else { 0 } | (r >> 16) as u8 & CF);
                    self.idle(7);
                }
                3 => {
                    let a = self.imm16();
                    if y & 1 == 0 {
                        self.wr16(a, self.pair(p))
                    } else {
                        let v = self.rd16(a);
                        self.set_pair(p, v)
                    }
                    self.c.wz = a.wrapping_add(1);
                }
                4 => {
                    let v = std::mem::take(&mut self.c.r[A]);
                    let (w, f) = self.sub8(v, 0);
                    self.c.r[A] = w;
                    self.set_f(f);
                }
                5 => {
                    self.c.iff[0] = self.c.iff[1];
                    self.ret()
                }
                6 => self.c.im = [0, 0, 1, 2][y as usize & 3],
                _ => match y {
                    0 | 1 => {
                        self.idle(1);
                        if y == 0 { self.c.i = self.a() } else { self.c.rr = self.a() }
                    }
                    2 | 3 => {
                        self.idle(1);
                        let v = if y == 2 { self.c.i } else { self.c.rr };
                        self.c.r[A] = v;
                        self.set_f(self.f() & CF | szxy(v) | if self.c.iff[1] { PF } else { 0 });
                    }
                    4 | 5 => {
                        let (a, h) = (self.a(), self.c.pair(2));
                        let v = self.rd(h);
                        self.idle(4);
                        let (w, m) = if y == 4 { (a & 0xf0 | v & 0xf, a << 4 | v >> 4) } else { (a & 0xf0 | v >> 4, v << 4 | a & 0xf) };
                        self.wr(h, m);
                        self.c.r[A] = w;
                        self.set_f(self.f() & CF | szxy(w) | parity(w));
                        self.c.wz = h.wrapping_add(1);
                    }
                    _ => {}
                },
            },
            0xa0..=0xbf if z < 4 => self.block(y & 1 != 0, y & 2 != 0, z),
            _ => {}
        }
    }

    /// LDI CPI INI OUTI and their kin.
    fn block(&mut self, down: bool, repeat: bool, what: u8) {
        let by = if down { 0xffff } else { 1u16 };
        let hl = self.c.pair(2);
        let mut f;
        let again = match what {
            0 => {
                let v = self.rd(hl);
                let de = self.c.pair(1);
                self.wr(de, v);
                self.idle(2);
                self.c.set_pair(1, de.wrapping_add(by));
                let bc = self.c.pair(0).wrapping_sub(1);
                self.c.set_pair(0, bc);
                let n = v.wrapping_add(self.a());
                f = self.f() & (SF | ZF | CF) | n & XF | n << 4 & YF | if bc != 0 { PF } else { 0 };
                bc != 0
            }
            1 => {
                let v = self.rd(hl);
                self.idle(5);
                let bc = self.c.pair(0).wrapping_sub(1);
                self.c.set_pair(0, bc);
                let (w, g) = self.sub8(v, 0);
                let n = w.wrapping_sub(if g & HF != 0 { 1 } else { 0 });
                f = self.f() & CF | g & (SF | ZF | HF) | NF | n & XF | n << 4 & YF | if bc != 0 { PF } else { 0 };
                self.c.wz = self.c.wz.wrapping_add(by);
                bc != 0 && w != 0
            }
            _ => {
                self.idle(1);
                let (v, k);
                if what == 2 {
                    let bc = self.c.pair(0);
                    v = self.input(bc);
                    self.c.wz = bc.wrapping_add(by);
                    self.c.r[0] = self.c.r[0].wrapping_sub(1);
                    self.wr(hl, v);
                    k = v as u16 + self.c.r[1].wrapping_add(by as u8) as u16;
                } else {
                    v = self.rd(hl);
                    self.c.r[0] = self.c.r[0].wrapping_sub(1);
                    let bc = self.c.pair(0);
                    self.output(bc, v);
                    self.c.wz = bc.wrapping_add(by);
                    k = v as u16 + hl.wrapping_add(by) as u8 as u16;
                }
                let b = self.c.r[0];
                f = szxy(b) | v >> 6 & NF | if k > 255 { HF | CF } else { 0 } | parity(k as u8 & 7 ^ b);
                if repeat && b != 0 {
                    let mut t = b & 7;
                    if f & CF != 0 {
                        f &= !HF;
                        if f & NF != 0 {
                            t = b.wrapping_sub(1) & 7;
                            if b & 0xf == 0 { f |= HF }
                        } else {
                            t = b.wrapping_add(1) & 7;
                            if b & 0xf == 0xf { f |= HF }
                        }
                    }
                    f ^= parity(t) ^ PF;
                }
                b != 0
            }
        };
        self.c.set_pair(2, hl.wrapping_add(by));
        if repeat && again {
            self.idle(5);
            self.c.pc = self.c.pc.wrapping_sub(2);
            self.c.wz = self.c.pc.wrapping_add(1);
            f = f & !XY | (self.c.pc >> 8) as u8 & XY;
        }
        self.set_f(f);
    }
}
