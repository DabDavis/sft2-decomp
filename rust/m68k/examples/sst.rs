//! Runs the SingleStepTests m68000 suite (github.com/SingleStepTests/m68000, v1/*.json.bin).
//! Usage: sst DIR [-v N] [NAME...]. Compares registers, SR, PC, RAM, cycles and the order of
//! data accesses. Cases where the chip takes an address error only have to report one.
use m68k::{Bus, Cpu, Fault};
use std::collections::HashMap;

struct Rd<'a>(&'a [u8], usize);
impl Rd<'_> {
    fn u32(&mut self) -> u32 {
        let v = u32::from_le_bytes(self.0[self.1..self.1 + 4].try_into().unwrap());
        self.1 += 4;
        v
    }
    fn u16(&mut self) -> u16 {
        let v = u16::from_le_bytes(self.0[self.1..self.1 + 2].try_into().unwrap());
        self.1 += 2;
        v
    }
    fn u8(&mut self) -> u8 {
        self.1 += 1;
        self.0[self.1 - 1]
    }
}
#[derive(Debug, Clone)]
struct State {
    r: [u32; 19],
    pf: [u32; 2],
    ram: Vec<(u32, u16)>,
}
fn state(f: &mut Rd) -> State {
    f.u32();
    assert_eq!(f.u32(), 0x0123_4567);
    let r = std::array::from_fn(|_| f.u32());
    let pf = [f.u32(), f.u32()];
    let n = f.u32();
    State { r, pf, ram: (0..n).map(|_| (f.u32(), f.u16())).collect() }
}
/// (write, address, data, upper strobe, lower strobe)
type Acc = (bool, u32, u16, bool, bool);

#[derive(Default)]
struct Mem {
    m: HashMap<u32, u16>,
    log: Vec<Acc>,
}
impl Bus for Mem {
    fn fetch(&mut self, a: u32) -> u16 {
        *self.m.get(&a).unwrap_or(&0)
    }
    fn read16(&mut self, a: u32) -> u16 {
        let v = self.fetch(a);
        self.log.push((false, a, v, true, true));
        v
    }
    fn read8(&mut self, a: u32) -> u8 {
        let v = self.fetch(a & !1);
        let up = a & 1 == 0;
        let b = if up { v >> 8 } else { v & 0xff };
        self.log.push((false, a & !1, b, up, !up));
        b as u8
    }
    fn write16(&mut self, a: u32, v: u16) {
        self.m.insert(a, v);
        self.log.push((true, a, v, true, true));
    }
    fn write8(&mut self, a: u32, v: u8) {
        let up = a & 1 == 0;
        let old = self.fetch(a & !1);
        self.m.insert(a & !1, if up { old & 0xff | (v as u16) << 8 } else { old & 0xff00 | v as u16 });
        self.log.push((true, a & !1, v as u16, up, !up));
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut verbose = 0;
    if let Some(i) = args.iter().position(|a| a == "-v") {
        verbose = args[i + 1].parse().unwrap();
        args.drain(i..i + 2);
    }
    let dir = args.remove(0);
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "bin")).collect();
    files.sort();
    let mut tot = [0usize; 6];
    let mut stop = 0;
    for p in files {
        let name = p.file_name().unwrap().to_str().unwrap().trim_end_matches(".json.bin").to_string();
        if !args.is_empty() && !args.contains(&name) {
            continue;
        }
        let data = std::fs::read(&p).unwrap();
        let mut f = Rd(&data, 0);
        assert_eq!(f.u32(), 0x1A3F_5D71);
        let n = f.u32();
        // tests, address errors, wrong: state, memory, cycles, order
        let mut t = [0usize; 6];
        let mut shown = 0;
        for _ in 0..n {
            f.u32();
            assert_eq!(f.u32(), 0xABC1_2367);
            f.u32();
            assert_eq!(f.u32(), 0x89AB_CDEF);
            let l = f.u32() as usize;
            let tname = String::from_utf8_lossy(&data[f.1..f.1 + l]).to_string();
            f.1 += l;
            let (i, e) = (state(&mut f), state(&mut f));
            f.u32();
            assert_eq!(f.u32(), 0x4567_89AB);
            let (cyc, nt) = (f.u32(), f.u32());
            let (mut want, mut aerr): (Vec<Acc>, bool) = (vec![], false);
            for _ in 0..nt {
                let k = f.u8();
                f.u32();
                if k == 0 {
                    continue;
                }
                let (fc, a, d, u, lo) = (f.u32(), f.u32(), f.u32() as u16, f.u32() != 0, f.u32() != 0);
                aerr |= k >= 4;
                if fc & 3 == 1 {
                    let d = if u && lo { d } else if u { d >> 8 } else { d & 0xff };
                    if k == 3 {
                        // TAS: a read and a write
                        want.push((false, a & !1, d, u, lo));
                    }
                    want.push((k == 1 || k == 3, a & !1, d, u, lo));
                }
            }
            let mut m = Mem::default();
            m.m.extend(i.ram.iter().copied());
            let pc = i.r[18].wrapping_sub(4);
            m.m.insert(pc & 0xff_ffff, i.pf[0] as u16);
            m.m.insert(pc.wrapping_add(2) & 0xff_ffff, i.pf[1] as u16);
            let mut c = Cpu::new();
            c.d.copy_from_slice(&i.r[..8]);
            c.a[..7].copy_from_slice(&i.r[8..15]);
            c.sr = i.r[17] as u16;
            let sup = c.supervisor();
            (c.a[7], c.other_sp) = if sup { (i.r[16], i.r[15]) } else { (i.r[15], i.r[16]) };
            c.pc = pc;
            let res = c.step(&mut m);
            t[0] += 1;
            let mut bad = vec![];
            if aerr || res.is_err() {
                t[1] += 1;
                if aerr != matches!(res, Err(Fault::AddressError { .. })) {
                    t[2] += 1;
                    bad.push(format!("address error: chip {aerr}, core {res:?}"));
                }
            } else {
                let mut g = [0u32; 19];
                g[..8].copy_from_slice(&c.d);
                g[8..15].copy_from_slice(&c.a[..7]);
                (g[15], g[16], g[17], g[18]) = (c.usp(), c.ssp(), c.sr as u32, c.pc.wrapping_add(4));
                // STOP: the suite ends inside the instruction, before PC moves past the operand
                // (an interrupt then pushes the address after it, as the core has it).
                if c.stopped && g[18] == e.r[18].wrapping_add(4) {
                    g[18] = e.r[18];
                    stop += 1;
                }
                if g != e.r {
                    t[2] += 1;
                    const R: [&str; 19] = ["d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7", "a0", "a1", "a2", "a3", "a4", "a5", "a6", "usp", "ssp", "sr", "pc"];
                    for k in 0..19 {
                        if g[k] != e.r[k] {
                            bad.push(format!("{} {:X} want {:X} (was {:X})", R[k], g[k], e.r[k], i.r[k]));
                        }
                    }
                }
                let mm: Vec<_> = e.ram.iter().filter(|(a, v)| m.fetch(*a) != *v).collect();
                if !mm.is_empty() {
                    t[3] += 1;
                    bad.push(format!("ram want {mm:X?}"));
                }
                if c.cycles != cyc as u64 {
                    t[4] += 1;
                    bad.push(format!("cycles {} want {cyc}", c.cycles));
                }
                if m.log != want {
                    t[5] += 1;
                    bad.push(format!("bus {:X?}\n      want {want:X?}", m.log));
                }
            }
            if !bad.is_empty() && shown < verbose {
                shown += 1;
                println!("  {tname} op {:04X}: {}", i.pf[0], bad.join("; "));
            }
        }
        if t[2..].iter().any(|&v| v > 0) {
            println!("{name:14} tests {:6} aerr {:5} | state {:5} ram {:5} cycles {:5} order {:5}", t[0], t[1], t[2], t[3], t[4], t[5]);
        }
        for k in 0..6 {
            tot[k] += t[k];
        }
    }
    println!("STOP cases with the PC exception applied: {stop}");
    println!("TOTAL tests {} address errors {} | wrong: state {} ram {} cycles {} order {}", tot[0], tot[1], tot[2], tot[3], tot[4], tot[5]);
    std::process::exit((tot[2..].iter().sum::<usize>() > 0) as i32);
}
