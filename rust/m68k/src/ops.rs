//! Decoding and execution. Cycle counts: an instruction's own cost plus `ea`'s.
use crate::{Bus, Cpu, C, N, V, X, Z};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sz {
    B,
    W,
    L,
}
use Sz::*;

impl Sz {
    fn bytes(self) -> u32 {
        match self { B => 1, W => 2, L => 4 }
    }
    fn mask(self) -> u32 {
        match self { B => 0xff, W => 0xffff, L => 0xffff_ffff }
    }
    fn msb(self) -> u32 {
        match self { B => 0x80, W => 0x8000, L => 0x8000_0000 }
    }
    fn of(v: u16) -> Option<Sz> {
        [Some(B), Some(W), Some(L), None][(v & 3) as usize]
    }
}

/// A resolved operand.
#[derive(Clone, Copy)]
enum Ea {
    D(usize),
    A(usize),
    M(u32),
    /// -(An): MOVE.l writes these low word first.
    Pre(u32),
    /// PC-relative: reads go to the program space.
    P(u32),
    I(u32),
}
impl Ea {
    fn is_mem(self) -> bool {
        !matches!(self, Ea::D(_) | Ea::A(_))
    }
    fn addr(self) -> u32 {
        match self { Ea::M(a) | Ea::Pre(a) | Ea::P(a) => a, _ => 0 }
    }
}

fn sx16(v: u32) -> u32 {
    v as u16 as i16 as i32 as u32
}
fn sx8(v: u32) -> u32 {
    v as u8 as i8 as i32 as u32
}

/// Is an addressing mode in a set: 1 Dn, 2 An, 4 memory alterable, 8 PC-relative, 16 immediate.
fn mode_ok(op: u16, set: u8) -> bool {
    let (m, r) = (op >> 3 & 7, op & 7);
    let k = match m {
        0 => 1,
        1 => 2,
        2..=6 => 4,
        _ => match r { 0 | 1 => 4, 2 | 3 => 8, 4 => 16, _ => 0 },
    };
    k & set != 0
}
/// Control addressing (no Dn, An, (An)+, -(An), #).
fn control(op: u16) -> bool {
    mode_ok(op, 4 | 8) && !matches!(op >> 3 & 7, 3 | 4)
}

#[derive(Clone, Copy, PartialEq)]
enum Alu {
    Or,
    And,
    Sub,
    Add,
    Eor,
    Cmp,
}

impl Cpu {
    fn flag(&self, f: u16) -> bool {
        self.sr & f != 0
    }
    fn set_flag(&mut self, f: u16, on: bool) {
        if on { self.sr |= f } else { self.sr &= !f }
    }
    /// N and Z from a result, V and C cleared.
    fn logic(&mut self, v: u32, s: Sz) {
        self.sr &= !(N | Z | V | C);
        if v & s.mask() == 0 { self.sr |= Z }
        if v & s.msb() != 0 { self.sr |= N }
    }
    fn cond(&self, c: u16) -> bool {
        let f = |b| self.flag(b);
        let r = match c >> 1 & 7 {
            0 => true,
            1 => !f(C) && !f(Z),
            2 => !f(C),
            3 => !f(Z),
            4 => !f(V),
            5 => !f(N),
            6 => f(N) == f(V),
            _ => f(N) == f(V) && !f(Z),
        };
        r != (c & 1 != 0)
    }

    fn index(&mut self, bus: &mut impl Bus, base: u32) -> u32 {
        let e = self.next(bus) as u32;
        let r = (e >> 12 & 7) as usize;
        let mut x = if e & 0x8000 != 0 { self.a[r] } else { self.d[r] };
        if e & 0x800 == 0 { x = sx16(x) }
        base.wrapping_add(x).wrapping_add(sx8(e))
    }

    /// Resolves an operand: extension words, (An)+ and -(An) updates, and its cycles.
    fn ea(&mut self, bus: &mut impl Bus, op: u16, s: Sz) -> Ea {
        let r = (op & 7) as usize;
        let step = if s == B && r == 7 { 2 } else { s.bytes() };
        let (e, cyc) = match op >> 3 & 7 {
            0 => return Ea::D(r),
            1 => return Ea::A(r),
            2 => (Ea::M(self.a[r]), 4),
            3 => {
                let a = self.a[r];
                self.a[r] = a.wrapping_add(step);
                (Ea::M(a), 4)
            }
            4 => {
                self.a[r] = self.a[r].wrapping_sub(step);
                (Ea::Pre(self.a[r]), 6)
            }
            5 => {
                let b = self.a[r];
                (Ea::M(b.wrapping_add(sx16(self.next(bus) as u32))), 8)
            }
            6 => {
                let b = self.a[r];
                (Ea::M(self.index(bus, b)), 10)
            }
            _ => match r {
                0 => (Ea::M(sx16(self.next(bus) as u32)), 8),
                1 => (Ea::M(self.next32(bus)), 12),
                2 => {
                    let b = self.pc;
                    (Ea::P(b.wrapping_add(sx16(self.next(bus) as u32))), 8)
                }
                3 => {
                    let b = self.pc;
                    (Ea::P(self.index(bus, b)), 10)
                }
                _ => (Ea::I(self.imm(bus, s)), 4),
            },
        };
        self.cycles += cyc + if s == L { 4 } else { 0 };
        e
    }
    fn imm(&mut self, bus: &mut impl Bus, s: Sz) -> u32 {
        match s {
            L => self.next32(bus),
            _ => self.next(bus) as u32 & s.mask(),
        }
    }
    fn pread16(&mut self, bus: &mut impl Bus, a: u32) -> u32 {
        if a & 1 != 0 {
            self.odd.get_or_insert(a);
            return 0;
        }
        bus.fetch(a & 0xff_ffff) as u32
    }

    fn load(&mut self, bus: &mut impl Bus, e: Ea, s: Sz) -> u32 {
        match e {
            Ea::D(r) => self.d[r] & s.mask(),
            Ea::A(r) => self.a[r] & s.mask(),
            Ea::I(v) => v,
            Ea::P(a) => match s {
                B => bus.fetch(a & 0xff_fffe) as u32 >> (if a & 1 == 0 { 8 } else { 0 }) & 0xff,
                W => self.pread16(bus, a),
                L => self.pread16(bus, a) << 16 | self.pread16(bus, a.wrapping_add(2)),
            },
            Ea::M(a) | Ea::Pre(a) => match s {
                B => self.r8(bus, a),
                W => self.r16(bus, a),
                L => self.r32(bus, a),
            },
        }
    }
    /// ADDX/SUBX -(Ay),-(Ax): the only long reads that go low word first.
    fn load_x(&mut self, bus: &mut impl Bus, e: Ea, s: Sz) -> u32 {
        if s != L {
            return self.load(bus, e, s);
        }
        let l = self.r16(bus, e.addr().wrapping_add(2));
        self.r16(bus, e.addr()) << 16 | l
    }
    /// Writes a result back (long memory operands low word first).
    fn store(&mut self, bus: &mut impl Bus, e: Ea, s: Sz, v: u32) {
        match e {
            Ea::D(r) => self.d[r] = self.d[r] & !s.mask() | v & s.mask(),
            Ea::A(r) => self.a[r] = v,
            Ea::M(a) | Ea::Pre(a) => match s {
                B => self.w8(bus, a, v),
                W => self.w16(bus, a, v as u16),
                L => self.w32_low_first(bus, a, v),
            },
            Ea::P(_) | Ea::I(_) => unreachable!("store to a read-only operand"),
        }
    }

    fn add(&mut self, d: u32, s: u32, x: u32, z: Sz) -> u32 {
        let r = d.wrapping_add(s).wrapping_add(x) & z.mask();
        let carry = s & d | !r & (s | d);
        self.set_flag(C | X, carry & z.msb() != 0);
        self.set_flag(V, (s ^ r) & (d ^ r) & z.msb() != 0);
        self.set_flag(N, r & z.msb() != 0);
        self.set_flag(Z, r == 0);
        r
    }
    /// d - s - x. Leaves X alone; callers other than CMP copy C to it.
    fn sub(&mut self, d: u32, s: u32, x: u32, z: Sz) -> u32 {
        let r = d.wrapping_sub(s).wrapping_sub(x) & z.mask();
        let borrow = s & !d | r & (s | !d);
        self.set_flag(C, borrow & z.msb() != 0);
        self.set_flag(V, (s ^ d) & (r ^ d) & z.msb() != 0);
        self.set_flag(N, r & z.msb() != 0);
        self.set_flag(Z, r == 0);
        r
    }
    fn alu(&mut self, k: Alu, d: u32, s: u32, z: Sz) -> u32 {
        match k {
            Alu::Add => self.add(d, s, 0, z),
            Alu::Sub => {
                let r = self.sub(d, s, 0, z);
                self.set_flag(X, self.flag(C));
                r
            }
            Alu::Cmp => self.sub(d, s, 0, z),
            _ => {
                let r = match k { Alu::Or => d | s, Alu::And => d & s, _ => d ^ s };
                self.logic(r, z);
                r
            }
        }
    }
    /// ADDX/SUBX/NEGX keep Z when the result is zero.
    fn extended(&mut self, add: bool, d: u32, s: u32, z: Sz) -> u32 {
        let (old_z, x) = (self.flag(Z), self.flag(X) as u32);
        let r = if add {
            self.add(d, s, x, z)
        } else {
            let r = self.sub(d, s, x, z);
            self.set_flag(X, self.flag(C));
            r
        };
        self.set_flag(Z, old_z && r == 0);
        r
    }
    fn abcd(&mut self, d: u32, s: u32) -> u32 {
        let ss = d + s + self.flag(X) as u32;
        let bc = (s & d | !ss & (s | d)) & 0x88;
        let dc = ((ss + 0x66) ^ ss) >> 1 & 0x88;
        let r = ss + ((bc | dc) - ((bc | dc) >> 2));
        self.bcd_flags(r, (bc | ss & !r) & 0x80 != 0, !ss & r & 0x80 != 0)
    }
    fn sbcd(&mut self, d: u32, s: u32) -> u32 {
        let dd = d.wrapping_sub(s).wrapping_sub(self.flag(X) as u32);
        let bc = (!d & s | dd & (!d | s)) & 0x88;
        let r = dd.wrapping_sub(bc - (bc >> 2));
        self.bcd_flags(r, (bc | !dd & r) & 0x80 != 0, dd & !r & 0x80 != 0)
    }
    fn bcd_flags(&mut self, r: u32, carry: bool, v: bool) -> u32 {
        let r = r & 0xff;
        self.set_flag(C | X, carry);
        self.set_flag(V, v);
        self.set_flag(N, r & 0x80 != 0);
        if r != 0 { self.set_flag(Z, false) }
        r
    }

    /// kind: 0 AS, 1 LS, 2 ROX, 3 RO.
    fn shift(&mut self, kind: u16, left: bool, v: u32, n: u32, s: Sz) -> u32 {
        let (msb, mask) = (s.msb(), s.mask());
        let mut r = v & mask;
        let (mut c, mut over) = (false, false);
        let mut x = self.flag(X);
        if kind == 2 { c = x }
        for _ in 0..n {
            let out = r & (if left { msb } else { 1 }) != 0;
            let fill = match kind {
                0 => !left && r & msb != 0,
                1 => false,
                2 => x,
                _ => out,
            };
            let old = r;
            r = if left { r << 1 & mask | fill as u32 } else { r >> 1 | if fill { msb } else { 0 } };
            over |= (old ^ r) & msb != 0;
            c = out;
            if kind != 3 { x = out }
        }
        self.logic(r, s);
        self.set_flag(C, c);
        self.set_flag(X, x);
        self.set_flag(V, kind == 0 && left && over);
        r
    }

    fn illegal(&mut self, bus: &mut impl Bus, vector: u8) {
        self.pc = self.ppc;
        self.exception(bus, vector, 34);
    }
    /// True (and the exception taken) in user mode.
    fn privileged(&mut self, bus: &mut impl Bus) -> bool {
        if self.supervisor() {
            return false;
        }
        self.illegal(bus, 8);
        true
    }

    pub(crate) fn exec(&mut self, bus: &mut impl Bus, op: u16) {
        match op >> 12 {
            0 => self.line0(bus, op),
            1 => self.mov(bus, op, B),
            2 => self.mov(bus, op, L),
            3 => self.mov(bus, op, W),
            4 => self.line4(bus, op),
            5 => self.line5(bus, op),
            6 => self.branch(bus, op),
            7 if op & 0x100 == 0 => {
                let v = sx8(op as u32);
                self.d[(op >> 9 & 7) as usize] = v;
                self.logic(v, L);
                self.cycles += 4;
            }
            8 => self.line8c(bus, op, Alu::Or),
            9 => self.arith(bus, op, Alu::Sub),
            0xa => self.illegal(bus, 10),
            0xb => self.lineb(bus, op),
            0xc => self.line8c(bus, op, Alu::And),
            0xd => self.arith(bus, op, Alu::Add),
            0xe => self.shifts(bus, op),
            0xf => self.illegal(bus, 11),
            _ => self.illegal(bus, 4),
        }
    }

    fn mov(&mut self, bus: &mut impl Bus, op: u16, s: Sz) {
        let (dm, dr) = (op >> 6 & 7, (op >> 9 & 7) as usize);
        if !mode_ok(op, 31) || (s == B && (op >> 3 & 7 == 1 || dm == 1)) || (dm == 7 && dr > 1) {
            return self.illegal(bus, 4);
        }
        self.cycles += 4;
        let e = self.ea(bus, op, s);
        let v = self.load(bus, e, s);
        if dm == 1 {
            self.a[dr] = if s == W { sx16(v) } else { v };
            return;
        }
        let d = self.ea(bus, dm << 3 | dr as u16, s);
        if dm == 4 { self.cycles -= 2 }
        if self.odd.is_none() { self.logic(v, s) }
        match d {
            Ea::M(a) if s == L => self.w32(bus, a, v),
            _ => self.store(bus, d, s, v),
        }
    }

    fn line0(&mut self, bus: &mut impl Bus, op: u16) {
        let dn = (op >> 9 & 7) as usize;
        if op & 0x138 == 0x108 {
            return self.movep(bus, op, dn);
        }
        if op & 0x100 != 0 {
            let bit = self.d[dn];
            return self.bitop(bus, op, bit, true);
        }
        if op >> 9 & 7 == 4 {
            if !mode_ok(op, if op >> 6 & 3 == 0 { 13 } else { 5 }) {
                return self.illegal(bus, 4);
            }
            let bit = self.next(bus) as u32;
            self.cycles += 4;
            return self.bitop(bus, op, bit, false);
        }
        let k = match op >> 9 & 7 { 0 => Alu::Or, 1 => Alu::And, 2 => Alu::Sub, 3 => Alu::Add, 5 => Alu::Eor, 6 => Alu::Cmp, _ => return self.illegal(bus, 4) };
        let logical = matches!(k, Alu::Or | Alu::And | Alu::Eor);
        // to CCR / SR
        if op & 0x3f == 0x3c && logical && op >> 6 & 3 < 2 {
            let word = op & 0x40 != 0;
            if word && self.privileged(bus) {
                return;
            }
            let v = self.next(bus);
            let v = if word { v } else { v & 0xff };
            let sr = self.sr;
            self.set_sr(match k {
                Alu::Or => sr | v,
                Alu::And => sr & if word { v } else { v | 0xff00 },
                _ => sr ^ v,
            });
            self.cycles += 20;
            return;
        }
        let Some(s) = Sz::of(op >> 6).filter(|_| mode_ok(op, 5)) else { return self.illegal(bus, 4) };
        let v = self.imm(bus, s);
        let e = self.ea(bus, op, s);
        let d = self.load(bus, e, s);
        let r = self.alu(k, d, v, s);
        self.cycles += match (k == Alu::Cmp, e.is_mem(), s == L) {
            (true, false, true) => 14,
            (true, true, true) => 12,
            (true, _, false) => 8,
            (false, false, false) => 8,
            (false, false, true) => 16,
            (false, true, false) => 12,
            (false, true, true) => 20,
        };
        if k == Alu::Cmp && !e.is_mem() && s == L { self.irq_lead = 2 }
        if k != Alu::Cmp { self.store(bus, e, s, r) }
    }

    fn movep(&mut self, bus: &mut impl Bus, op: u16, dn: usize) {
        let a = self.a[(op & 7) as usize].wrapping_add(sx16(self.next(bus) as u32));
        let n = if op & 0x40 != 0 { 4 } else { 2 };
        self.cycles += 8 + 4 * n as u64;
        if op & 0x80 != 0 {
            for i in 0..n {
                let v = self.d[dn] >> (8 * (n - 1 - i));
                self.w8(bus, a.wrapping_add(2 * i), v & 0xff);
            }
        } else {
            let mut v = 0;
            for i in 0..n {
                v = v << 8 | self.r8(bus, a.wrapping_add(2 * i));
            }
            let m = if n == 4 { !0 } else { 0xffff };
            self.d[dn] = self.d[dn] & !m | v;
        }
    }

    fn bitop(&mut self, bus: &mut impl Bus, op: u16, bit: u32, dynamic: bool) {
        let k = op >> 6 & 3;
        if !mode_ok(op, if k == 0 { if dynamic { 29 } else { 13 } } else { 5 }) {
            return self.illegal(bus, 4);
        }
        let reg = op >> 3 & 7 == 0;
        let (s, bit) = if reg { (L, bit & 31) } else { (B, bit & 7) };
        let e = self.ea(bus, op, s);
        let v = self.load(bus, e, s);
        let m = 1 << bit;
        self.set_flag(Z, v & m == 0);
        if reg {
            self.irq_lead = match k { 0 => 2, 2 => if bit < 16 { 4 } else { 6 }, _ => if bit < 16 { 2 } else { 4 } };
        } else if matches!(e, Ea::I(_)) {
            self.irq_lead = 2;
        }
        self.cycles += match (k, reg) {
            (0, true) => 6,
            (0, false) => if matches!(e, Ea::I(_)) { 6 } else { 4 },
            (2, true) => if bit < 16 { 8 } else { 10 },
            (_, true) => if bit < 16 { 6 } else { 8 },
            (_, false) => 8,
        };
        match k {
            0 => {}
            1 => self.store(bus, e, s, v ^ m),
            2 => self.store(bus, e, s, v & !m),
            _ => self.store(bus, e, s, v | m),
        }
    }

    fn line4(&mut self, bus: &mut impl Bus, op: u16) {
        let r = (op & 7) as usize;
        match op {
            0x4e70 => {
                if !self.privileged(bus) {
                    bus.reset_devices();
                    self.cycles += 132;
                }
            }
            0x4e71 => self.cycles += 4,
            0x4e72 => {
                if !self.privileged(bus) {
                    let v = self.next(bus);
                    self.set_sr(v);
                    self.stopped = true;
                    self.cycles += 4;
                }
            }
            0x4e73 => {
                if !self.privileged(bus) {
                    let sr = self.pop16(bus);
                    let pc = self.pop32(bus);
                    self.pc = pc;
                    if self.odd.is_none() { self.set_sr(sr as u16) }
                    self.cycles += 20;
                }
            }
            0x4e75 => {
                self.pc = self.pop32(bus);
                self.cycles += 16;
            }
            0x4e76 => {
                if self.flag(V) { self.exception(bus, 7, 34) } else { self.cycles += 4 }
            }
            0x4e77 => {
                let ccr = self.pop16(bus) as u16;
                self.pc = self.pop32(bus);
                self.sr = self.sr & 0xff00 | ccr & 0x1f;
                self.cycles += 20;
            }
            0x4e40..=0x4e4f => self.exception(bus, 32 + (op & 15) as u8, 34),
            0x4e50..=0x4e57 => {
                let d = sx16(self.next(bus) as u32);
                // LINK A7 pushes A7 as it was.
                let old = self.a[r];
                self.push32(bus, old);
                let sp = self.a[7];
                self.a[r] = sp;
                self.a[7] = sp.wrapping_add(d);
                self.cycles += 16;
            }
            0x4e58..=0x4e5f => {
                let a = self.a[r];
                let v = self.r32(bus, a);
                self.a[7] = a.wrapping_add(4);
                self.a[r] = v;
                self.cycles += 12;
            }
            0x4e60..=0x4e67 => {
                if !self.privileged(bus) {
                    self.other_sp = self.a[r];
                    self.cycles += 4;
                }
            }
            0x4e68..=0x4e6f => {
                if !self.privileged(bus) {
                    self.a[r] = self.other_sp;
                    self.cycles += 4;
                }
            }
            0x4840..=0x4847 => {
                self.d[r] = self.d[r].rotate_left(16);
                self.logic(self.d[r], L);
                self.cycles += 4;
            }
            0x4880..=0x4887 => {
                let v = sx8(self.d[r]);
                self.store(bus, Ea::D(r), W, v);
                self.logic(v, W);
                self.cycles += 4;
            }
            0x48c0..=0x48c7 => {
                self.d[r] = sx16(self.d[r]);
                self.logic(self.d[r], L);
                self.cycles += 4;
            }
            _ if op & 0xff80 == 0x4e80 && control(op) => {
                let e = self.jump_ea(bus, op);
                if op & 0x40 != 0 {
                    self.cycles += 4;
                } else {
                    self.cycles += 12;
                    let ret = self.pc;
                    if e & 1 == 0 { self.push32(bus, ret) }
                }
                self.pc = e;
            }
            _ if op & 0x1c0 == 0x1c0 && control(op) => {
                self.a[(op >> 9 & 7) as usize] = self.lea(bus, op);
                if op >> 3 & 7 == 6 || op & 0x3f == 0x3b { self.irq_lead = 6 }
            }
            _ if op & 0x1c0 == 0x180 && mode_ok(op, 29) => {
                let e = self.ea(bus, op, W);
                let bound = self.load(bus, e, W) as u16 as i16;
                let v = self.d[(op >> 9 & 7) as usize] as u16 as i16;
                if self.odd.is_some() {
                    return;
                }
                self.logic(v as u32, W);
                if v < 0 || v > bound {
                    self.set_flag(N, v < 0);
                    let c = if v > bound || bound.wrapping_sub(v) < 0 { 38 } else { 40 };
                    self.exception(bus, 6, c);
                } else {
                    self.irq_lead = 10;
                    self.cycles += 10;
                }
            }
            _ if op & 0xffc0 == 0x4840 && control(op) => {
                let e = self.lea(bus, op);
                self.push32(bus, e);
                self.cycles += 8;
            }
            _ if op & 0xfb80 == 0x4880 => self.movem(bus, op),
            _ if op & 0xff00 == 0x4a00 => {
                if op & 0xc0 == 0xc0 {
                    if !mode_ok(op, 5) {
                        return self.illegal(bus, 4);
                    }
                    let e = self.ea(bus, op, B);
                    let v = self.load(bus, e, B);
                    self.logic(v, B);
                    self.store(bus, e, B, v | 0x80);
                    self.cycles += if e.is_mem() { 10 } else { 4 };
                    return;
                }
                let Some(s) = Sz::of(op >> 6).filter(|_| mode_ok(op, 5)) else { return self.illegal(bus, 4) };
                let e = self.ea(bus, op, s);
                let v = self.load(bus, e, s);
                self.logic(v, s);
                self.cycles += 4;
            }
            _ if op & 0xffc0 == 0x40c0 && mode_ok(op, 5) => {
                let e = self.ea(bus, op, W);
                self.load(bus, e, W);
                self.store(bus, e, W, self.sr as u32);
                self.cycles += if e.is_mem() { 8 } else { self.irq_lead = 2; 6 };
            }
            _ if op & 0xfdc0 == 0x44c0 && mode_ok(op, 29) => {
                let to_sr = op & 0x200 != 0;
                if to_sr && self.privileged(bus) {
                    return;
                }
                let e = self.ea(bus, op, W);
                let v = self.load(bus, e, W) as u16;
                self.cycles += 12;
                if self.odd.is_some() {
                    return;
                }
                if to_sr { self.set_sr(v) } else { self.sr = self.sr & 0xff00 | v & 0x1f }
            }
            _ if op & 0xffc0 == 0x4800 && mode_ok(op, 5) => {
                let e = self.ea(bus, op, B);
                let v = self.load(bus, e, B);
                let r = self.sbcd(0, v);
                self.store(bus, e, B, r);
                self.cycles += if e.is_mem() { 8 } else { self.irq_lead = 2; 6 };
            }
            _ if op & 0xf900 == 0x4000 && op & 0xc0 != 0xc0 && mode_ok(op, 5) => {
                let s = Sz::of(op >> 6).unwrap();
                let e = self.ea(bus, op, s);
                let v = self.load(bus, e, s);
                let r = match op >> 9 & 3 {
                    0 => self.extended(false, 0, v, s),
                    1 => {
                        self.logic(0, s);
                        0
                    }
                    2 => self.alu(Alu::Sub, 0, v, s),
                    _ => {
                        self.logic(!v, s);
                        !v
                    }
                };
                self.store(bus, e, s, r);
                self.cycles += match (e.is_mem(), s == L) { (false, false) => 4, (false, true) => { self.irq_lead = 2; 6 } (true, false) => 8, (true, true) => 12 };
            }
            _ => self.illegal(bus, 4),
        }
    }

    /// LEA/PEA operand address; the index modes take 2 cycles more here.
    fn lea(&mut self, bus: &mut impl Bus, op: u16) -> u32 {
        let c = self.cycles;
        let a = self.ea(bus, op, W).addr();
        if self.cycles - c == 10 { self.cycles += 2 }
        a
    }
    /// JMP/JSR operand: the target and the cycles JMP takes beyond 4.
    fn jump_ea(&mut self, bus: &mut impl Bus, op: u16) -> u32 {
        let c = self.cycles;
        let a = self.ea(bus, op, W).addr();
        self.cycles = c + match op & 0x3f {
            0x10..=0x17 => 4,
            0x28..=0x2f | 0x38 | 0x3a => 6,
            0x39 => 8,
            _ => 10,
        };
        a
    }

    fn movem(&mut self, bus: &mut impl Bus, op: u16) {
        let s = if op & 0x40 != 0 { L } else { W };
        let (m, r) = (op >> 3 & 7, (op & 7) as usize);
        let to_reg = op & 0x400 != 0;
        let ok = if to_reg { control(op) || m == 3 } else { control(op) && mode_ok(op, 4) || m == 4 };
        if !ok {
            return self.illegal(bus, 4);
        }
        let list = self.next(bus);
        let step = s.bytes();
        let count = list.count_ones() as u64;
        self.cycles += count * step as u64 * 2 + if to_reg { 8 } else { 4 };
        if m == 4 {
            let mut a = self.a[r];
            for i in (0..16).filter(|i| list >> i & 1 != 0) {
                a = a.wrapping_sub(step);
                let v = if i < 8 { self.a[7 - i] } else { self.d[15 - i] };
                if s == L { self.w32_low_first(bus, a, v) } else { self.w16(bus, a, v as u16) }
            }
            self.a[r] = a;
            self.cycles += 4;
            return;
        }
        let (mut a, pcrel) = if m == 3 {
            self.cycles += 4;
            (self.a[r], false)
        } else {
            let e = self.ea(bus, op, W);
            (e.addr(), matches!(e, Ea::P(_)))
        };
        for i in (0..16).filter(|i| list >> i & 1 != 0) {
            if to_reg {
                let e = if pcrel { Ea::P(a) } else { Ea::M(a) };
                let v = self.load(bus, e, s);
                let v = if s == W { sx16(v) } else { v };
                if self.odd.is_some() {
                    return;
                }
                if i < 8 { self.d[i] = v } else { self.a[i - 8] = v }
            } else {
                let v = if i < 8 { self.d[i] } else { self.a[i - 8] };
                if s == L { self.w32(bus, a, v) } else { self.w16(bus, a, v as u16) }
            }
            a = a.wrapping_add(step);
        }
        if to_reg {
            // The chip reads one word past the end.
            self.load(bus, if pcrel { Ea::P(a) } else { Ea::M(a) }, W);
            if m == 3 { self.a[r] = a }
        }
    }

    fn line5(&mut self, bus: &mut impl Bus, op: u16) {
        let r = (op & 7) as usize;
        let Some(s) = Sz::of(op >> 6) else {
            let t = self.cond(op >> 8);
            if op >> 3 & 7 == 1 {
                let base = self.pc;
                let d = sx16(self.next(bus) as u32);
                if t {
                    self.cycles += 12;
                    return;
                }
                let n = (self.d[r] as u16).wrapping_sub(1);
                self.d[r] = self.d[r] & 0xffff_0000 | n as u32;
                if n != 0xffff {
                    self.pc = base.wrapping_add(d);
                    self.cycles += 10;
                } else {
                    self.cycles += 14;
                }
                return;
            }
            if !mode_ok(op, 5) {
                return self.illegal(bus, 4);
            }
            let e = self.ea(bus, op, B);
            self.load(bus, e, B);
            self.store(bus, e, B, if t { 0xff } else { 0 });
            self.cycles += if e.is_mem() { 8 } else if t { self.irq_lead = 2; 6 } else { 4 };
            return;
        };
        if !mode_ok(op, if s == B { 5 } else { 7 }) {
            return self.illegal(bus, 4);
        }
        let q = match op >> 9 & 7 { 0 => 8, q => q as u32 };
        let k = if op & 0x100 != 0 { Alu::Sub } else { Alu::Add };
        let e = self.ea(bus, op, s);
        if let Ea::A(r) = e {
            self.a[r] = if k == Alu::Add { self.a[r].wrapping_add(q) } else { self.a[r].wrapping_sub(q) };
            self.cycles += 8;
            return;
        }
        let d = self.load(bus, e, s);
        let v = self.alu(k, d, q, s);
        self.store(bus, e, s, v);
        self.cycles += match (e.is_mem(), s == L) { (false, false) => 4, (false, true) | (true, false) => 8, _ => 12 };
    }

    fn branch(&mut self, bus: &mut impl Bus, op: u16) {
        let base = self.pc;
        let short = op & 0xff != 0;
        let d = if short { sx8(op as u32) } else { sx16(self.next(bus) as u32) };
        let to = base.wrapping_add(d);
        match op >> 8 & 15 {
            1 => {
                let ret = self.pc;
                self.push32(bus, ret);
                self.pc = to;
                self.cycles += 18;
            }
            c if self.cond(c) => {
                self.pc = to;
                self.cycles += 10;
            }
            _ => self.cycles += if short { self.irq_lead = 8; 8 } else { 12 },
        }
    }

    /// OR/DIV/SBCD and AND/MUL/ABCD/EXG.
    fn line8c(&mut self, bus: &mut impl Bus, op: u16, k: Alu) {
        let (x, y) = ((op >> 9 & 7) as usize, (op & 7) as usize);
        let c = k == Alu::And;
        if op & 0xc0 == 0xc0 {
            if !mode_ok(op, 29) {
                return self.illegal(bus, 4);
            }
            let e = self.ea(bus, op, W);
            let v = self.load(bus, e, W);
            if self.odd.is_some() {
                return;
            }
            return match (c, op & 0x100 != 0) {
                (true, signed) => {
                    let (r, n) = if signed {
                        (sx16(self.d[x]).wrapping_mul(sx16(v)), ((v << 1) ^ v) & 0xffff)
                    } else {
                        ((self.d[x] & 0xffff) * v, v)
                    };
                    self.d[x] = r;
                    self.logic(r, L);
                    let n = 2 * n.count_ones() as u8;
                    self.irq_lead = 34 + n;
                    self.cycles += 38 + n as u64;
                }
                (false, signed) => self.div(bus, x, v, signed),
            };
        }
        if op & 0x1f0 == 0x100 {
            let mem = op & 8 != 0;
            let (d, s, a) = if mem {
                let s = self.ea(bus, 0x20 | y as u16, B);
                let s = self.load(bus, s, B);
                let a = self.ea(bus, 0x20 | x as u16, B);
                (self.load(bus, a, B), s, a)
            } else {
                (self.d[x] & 0xff, self.d[y] & 0xff, Ea::D(x))
            };
            let r = if c { self.abcd(d, s) } else { self.sbcd(d, s) };
            self.store(bus, a, B, r);
            if !mem { self.irq_lead = 2 }
            self.cycles += 6;
            return;
        }
        if c && op & 0x130 == 0x100 {
            match op >> 3 & 0x1f {
                0x08 => self.d.swap(x, y),
                0x09 => self.a.swap(x, y),
                0x11 => std::mem::swap(&mut self.d[x], &mut self.a[y]),
                _ => return self.illegal(bus, 4),
            }
            self.irq_lead = 2;
            self.cycles += 6;
            return;
        }
        self.dyadic(bus, op, k);
    }

    fn div(&mut self, bus: &mut impl Bus, x: usize, v: u32, signed: bool) {
        let d = self.d[x];
        if v == 0 {
            self.sr &= !(N | Z | V | C);
            return self.exception(bus, 5, 38);
        }
        let t = if signed { divs_cycles(d as i32, v as i16) } else { divu_cycles(d, v) };
        self.irq_lead = t as u8;
        self.cycles += t;
        let (q, r, over) = if signed {
            let v = v as i16 as i64;
            let (q, r) = (d as i32 as i64 / v, d as i32 as i64 % v);
            (q as u32, r as u32, q != q as i16 as i64)
        } else {
            (d / v, d % v, d / v > 0xffff)
        };
        if over {
            self.sr = self.sr & !(Z | C) | V | N;
        } else {
            self.d[x] = r << 16 | q & 0xffff;
            self.logic(q, W);
        }
    }

    /// <ea>,Dn and Dn,<ea>.
    fn dyadic(&mut self, bus: &mut impl Bus, op: u16, k: Alu) {
        let x = (op >> 9 & 7) as usize;
        let s = Sz::of(op >> 6).unwrap();
        let to_mem = op & 0x100 != 0 && k != Alu::Cmp;
        let arith = matches!(k, Alu::Add | Alu::Sub | Alu::Cmp);
        let set = if to_mem { if k == Alu::Eor { 5 } else { 4 } } else if arith && s != B { 31 } else { 29 };
        if !mode_ok(op, set) {
            return self.illegal(bus, 4);
        }
        let e = self.ea(bus, op, s);
        let v = self.load(bus, e, s);
        let d = self.d[x] & s.mask();
        if to_mem {
            let r = self.alu(k, v, d, s);
            self.store(bus, e, s, r);
            self.cycles += match (e.is_mem(), s == L) { (false, false) => 4, (_, false) | (false, true) => 8, _ => 12 };
        } else {
            let r = self.alu(k, d, v, s);
            if k != Alu::Cmp { self.store(bus, Ea::D(x), s, r) }
            self.cycles += if s != L { 4 } else if k != Alu::Cmp && (!e.is_mem() || matches!(e, Ea::I(_))) { 8 } else { self.irq_lead = 2; 6 };
        }
    }

    /// Lines 9 and D.
    fn arith(&mut self, bus: &mut impl Bus, op: u16, k: Alu) {
        let (x, y) = ((op >> 9 & 7) as usize, op & 7);
        if op & 0xc0 == 0xc0 {
            if !mode_ok(op, 31) {
                return self.illegal(bus, 4);
            }
            let s = if op & 0x100 != 0 { L } else { W };
            let e = self.ea(bus, op, s);
            let v = self.load(bus, e, s);
            let v = if s == W { sx16(v) } else { v };
            self.a[x] = if k == Alu::Add { self.a[x].wrapping_add(v) } else { self.a[x].wrapping_sub(v) };
            self.cycles += if s == L && e.is_mem() && !matches!(e, Ea::I(_)) { self.irq_lead = 2; 6 } else { 8 };
            return;
        }
        if op & 0x130 == 0x100 {
            let s = Sz::of(op >> 6).unwrap();
            let add = k == Alu::Add;
            if op & 8 != 0 {
                let e = self.ea(bus, 0x20 | y, s);
                let v = self.load_x(bus, e, s);
                let e = self.ea(bus, 0x20 | x as u16, s);
                let d = self.load_x(bus, e, s);
                let r = self.extended(add, d, v, s);
                self.store(bus, e, s, r);
                self.cycles += if s == L { 10 } else { 6 };
            } else {
                let v = self.d[y as usize] & s.mask();
                let r = self.extended(add, self.d[x] & s.mask(), v, s);
                self.store(bus, Ea::D(x), s, r);
                self.cycles += if s == L { 8 } else { 4 };
            }
            return;
        }
        self.dyadic(bus, op, k);
    }

    fn lineb(&mut self, bus: &mut impl Bus, op: u16) {
        let (x, y) = ((op >> 9 & 7) as usize, op & 7);
        if op & 0xc0 == 0xc0 {
            if !mode_ok(op, 31) {
                return self.illegal(bus, 4);
            }
            let s = if op & 0x100 != 0 { L } else { W };
            let e = self.ea(bus, op, s);
            let v = self.load(bus, e, s);
            let v = if s == W { sx16(v) } else { v };
            self.sub(self.a[x], v, 0, L);
            self.irq_lead = 2;
            self.cycles += 6;
        } else if op & 0x138 == 0x108 {
            let s = Sz::of(op >> 6).unwrap();
            let e = self.ea(bus, 0x18 | y, s);
            let v = self.load(bus, e, s);
            let e = self.ea(bus, 0x18 | x as u16, s);
            let d = self.load(bus, e, s);
            self.sub(d, v, 0, s);
            self.cycles += 4;
        } else {
            self.dyadic(bus, op, if op & 0x100 != 0 { Alu::Eor } else { Alu::Cmp });
        }
    }

    fn shifts(&mut self, bus: &mut impl Bus, op: u16) {
        let left = op & 0x100 != 0;
        let Some(s) = Sz::of(op >> 6) else {
            if op & 0x800 != 0 || !mode_ok(op, 4) {
                return self.illegal(bus, 4);
            }
            let e = self.ea(bus, op, W);
            let v = self.load(bus, e, W);
            let r = self.shift(op >> 9 & 3, left, v, 1, W);
            self.store(bus, e, W, r);
            self.cycles += 8;
            return;
        };
        let (y, c) = ((op & 7) as usize, (op >> 9 & 7) as u32);
        let n = if op & 0x20 != 0 { self.d[c as usize] & 63 } else if c == 0 { 8 } else { c };
        let r = self.shift(op >> 3 & 3, left, self.d[y], n, s);
        self.store(bus, Ea::D(y), s, r);
        let t = 2 * n as u8 + if s == L { 4 } else { 2 };
        self.irq_lead = t;
        self.cycles += 4 + t as u64;
    }
}

/// DIVU/DIVS times (Jorge Cwik's analysis of the microcode).
fn divu_cycles(mut d: u32, v: u32) -> u64 {
    if d >> 16 >= v {
        return 10;
    }
    let h = v << 16;
    let mut n = 38;
    for _ in 0..15 {
        let top = d & 0x8000_0000 != 0;
        d <<= 1;
        if top {
            d = d.wrapping_sub(h);
        } else {
            n += 2;
            if d >= h {
                d -= h;
                n -= 1;
            }
        }
    }
    n * 2
}
fn divs_cycles(d: i32, v: i16) -> u64 {
    let mut n = if d < 0 { 7 } else { 6 };
    let (ad, av) = (d.unsigned_abs(), v.unsigned_abs() as u32);
    if ad >> 16 >= av {
        return (n + 2) * 2;
    }
    let q = ad / av;
    n += 55;
    if v >= 0 {
        if d >= 0 { n -= 1 } else { n += 1 }
    }
    (n + (1..16).filter(|i| q >> i & 1 == 0).count() as u64) * 2
}
