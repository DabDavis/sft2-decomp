//! Checks the 68000 core against a MAME run of the game (tools/replay.lua).
//! Usage: replay ROM_PREFIX TRACE READS   (both may be FIFOs)
//! TRACE has the registers and the cycle count before every instruction, READS the values
//! read from 400000-8FFFFF (hardware, shared RAM) in order. Everything else, including work
//! RAM and graphics RAM, is the core's own from reset on: it is never resynchronised, so the
//! first difference ends the run. Interrupts are taken where MAME took them.
use m68k::{Bus, Cpu};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::sync::mpsc::{channel, Receiver};

struct Machine {
    op: Vec<u8>,
    data: Vec<u8>,
    ram: Vec<u8>,
    reads: Receiver<Vec<(u32, u16, u16)>>,
    batch: std::vec::IntoIter<(u32, u16, u16)>,
    nreads: u64,
    error: Option<String>,
}
impl Machine {
    fn hw(&mut self, a: u32, mask: u16) -> u16 {
        loop {
            if let Some((ra, v, m)) = self.batch.next() {
                self.nreads += 1;
                if (ra & !1, m) != (a, mask) {
                    self.error.get_or_insert(format!("hardware read {a:06X}/{mask:04X}, MAME read {ra:06X}/{m:04X}"));
                }
                return v;
            }
            match self.reads.recv() {
                Ok(b) => self.batch = b.into_iter(),
                Err(_) => {
                    self.error.get_or_insert(format!("hardware read {a:06X}: MAME made no more"));
                    return 0;
                }
            }
        }
    }
    fn word(&mut self, a: u32, mask: u16) -> u16 {
        let i = a as usize;
        match a {
            0..0x40_0000 => if i + 1 < self.data.len() { u16::from_be_bytes([self.data[i], self.data[i + 1]]) } else { 0xffff },
            0x40_0000..0x90_0000 => self.hw(a, mask),
            _ => u16::from_be_bytes([self.ram[i - 0x90_0000], self.ram[i - 0x90_0000 + 1]]),
        }
    }
}
impl Bus for Machine {
    fn fetch(&mut self, a: u32) -> u16 {
        let i = a as usize;
        if i + 1 < self.op.len() { u16::from_be_bytes([self.op[i], self.op[i + 1]]) } else { self.word(a, 0xffff) }
    }
    fn read16(&mut self, a: u32) -> u16 {
        self.word(a, 0xffff)
    }
    fn read8(&mut self, a: u32) -> u8 {
        let up = a & 1 == 0;
        let v = self.word(a & !1, if up { 0xff00 } else { 0xff });
        if up { (v >> 8) as u8 } else { v as u8 }
    }
    fn write16(&mut self, a: u32, v: u16) {
        if a >= 0x90_0000 {
            let i = (a - 0x90_0000) as usize;
            self.ram[i..i + 2].copy_from_slice(&v.to_be_bytes());
        }
    }
    fn write8(&mut self, a: u32, v: u8) {
        if a >= 0x90_0000 {
            self.ram[(a - 0x90_0000) as usize] = v;
        }
    }
}

/// pc+2, d0-d7, a0-a6, ssp (MAME calls it SP), usp, sr, cycles
type Row = [u64; 20];
fn hex<const K: usize>(l: &[u8]) -> Option<[u64; K]> {
    let mut r = [0u64; K];
    let mut it = l.split(|&b| b == b' ');
    for x in &mut r {
        for &b in it.next()?.iter().filter(|b| b.is_ascii_hexdigit()) {
            *x = *x << 4 | (b as char).to_digit(16)? as u64;
        }
    }
    Some(r)
}
/// Reads a stream on its own thread, so neither FIFO can block the other.
fn stream<T: Send + 'static>(path: String, f: impl Fn(&[u8]) -> Option<T> + Send + 'static) -> Receiver<Vec<T>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut r = BufReader::with_capacity(1 << 20, std::fs::File::open(&path).expect(&path));
        let (mut line, mut v) = (Vec::new(), Vec::new());
        while { line.clear(); r.read_until(b'\n', &mut line).unwrap_or(0) > 0 } {
            if line.last() != Some(&b'\n') {
                break; // cut off
            }
            if let Some(t) = f(&line) {
                v.push(t);
                if v.len() == 512 && tx.send(std::mem::take(&mut v)).is_err() {
                    return;
                }
            }
        }
        let _ = tx.send(v);
    });
    rx
}

fn rows(c: &Cpu) -> Row {
    let mut r = [0u64; 20];
    r[0] = c.pc as u64 + 2;
    for i in 0..8 {
        r[1 + i] = c.d[i] as u64;
        r[9 + i] = if i < 7 { c.a[i] } else { c.ssp() } as u64;
    }
    (r[17], r[18], r[19]) = (c.usp() as u64, c.sr as u64, c.cycles);
    r
}
const NAMES: [&str; 20] = ["pc", "d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7", "a0", "a1", "a2", "a3", "a4", "a5", "a6", "ssp", "usp", "sr", "cycles"];

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let rom = |k: &str| std::fs::read(format!("{}.{k}.bin", a[0])).expect(k);
    let trace = stream(a[1].clone(), |l| if l[0] == b'@' { hex::<20>(&l[1..]) } else { None });
    let reads = stream(a[2].clone(), |l| hex::<3>(l).map(|r| (r[0] as u32, r[1] as u16, r[2] as u16)));
    let mut m = Machine { op: rom("op"), data: rom("data"), ram: vec![0; 0x70_0000], reads, batch: vec![].into_iter(), nreads: 0, error: None };
    let mut c = Cpu::new();
    c.reset(&mut m);
    let (mut n, mut irqs) = (0u64, HashMap::<u8, u64>::new());
    let mut ops = HashMap::<u16, u64>::new();
    let mut hist: Vec<String> = vec![];
    let mut fail = None;
    'run: for batch in trace {
        for want in batch {
            let mut got = rows(&c);
            if got[0] != want[0] {
                // An interrupt before this instruction?
                for level in 1..=7u8 {
                    let v = (24 + level as usize) * 4;
                    let to = u32::from_be_bytes(m.data[v..v + 4].try_into().unwrap()) as u64 + 2;
                    if to == want[0] && (want[18] >> 8 & 7) as u8 == level {
                        c.irq = level;
                        if c.take_irq(&mut m) { *irqs.entry(level).or_default() += 1 }
                        c.irq = 0;
                        break;
                    }
                }
                got = rows(&c);
            }
            if got != want || m.error.is_some() {
                let d: Vec<String> = (0..20).filter(|&i| got[i] != want[i]).map(|i| format!("{} {:X} want {:X}", NAMES[i], got[i], want[i])).collect();
                fail = Some(format!("before instruction {n} at {:06X}: {} {}\n  regs d {:X?} a {:X?}\n  last:\n{}", want[0] - 2, d.join(", "), m.error.take().unwrap_or_default(), c.d, c.a, hist.join("\n")));
                break 'run;
            }
            let opw = m.fetch(c.pc);
            *ops.entry(opw).or_default() += 1;
            if hist.len() == 6 { hist.remove(0); }
            hist.push(format!("    {:06X}: {:04X} {:04X} {:04X} sr {:04X} cycles {:X}", c.pc, opw, m.fetch(c.pc + 2), m.fetch(c.pc + 4), c.sr, c.cycles));
            if let Err(e) = c.step(&mut m) {
                fail = Some(format!("{e:?} at instruction {n}"));
                break 'run;
            }
            n += 1;
        }
    }
    let mut iv: Vec<_> = irqs.into_iter().collect();
    iv.sort();
    println!("{n} instructions ({} opcodes), {} hardware reads, interrupts (level, count) {iv:?}, {:.2} s of CPU time", ops.len(), m.nreads, c.cycles as f64 / 16e6);
    match fail {
        None => println!("every register, flag and cycle count matched"),
        Some(f) => {
            println!("MISMATCH {f}");
            std::process::exit(1);
        }
    }
}
