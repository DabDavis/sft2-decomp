//! Runs the SingleStepTests Z80 suite (github.com/SingleStepTests/z80, v1/*.json).
//! Usage: sst DIR [NAME...]. Compares registers, memory, ports and the number of cycles.
use serde_json::Value;
use std::collections::HashMap;
use z80::{Bus, Cpu};

#[derive(Default)]
struct Mem {
    m: HashMap<u16, u8>,
    ports: Vec<(u16, u8, bool)>,
    feed: Vec<(u16, u8)>,
}
impl Bus for Mem {
    fn read(&mut self, a: u16) -> u8 {
        *self.m.get(&a).unwrap_or(&0)
    }
    fn write(&mut self, a: u16, v: u8) {
        self.m.insert(a, v);
    }
    fn input(&mut self, a: u16) -> u8 {
        let v = self.feed.iter().find(|f| f.0 == a).map_or(0, |f| f.1);
        self.ports.push((a, v, false));
        v
    }
    fn output(&mut self, a: u16, v: u8) {
        self.ports.push((a, v, true));
    }
}

const NAMES: [&str; 25] = ["b", "c", "d", "e", "h", "l", "f", "a", "af_", "bc_", "de_", "hl_", "ix", "iy", "sp", "pc", "wz", "i", "r", "iff1", "iff2", "im", "q", "ei", "-"];
fn regs(c: &Cpu) -> [u16; 24] {
    let r = c.r.map(|v| v as u16);
    [r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], c.alt[0], c.alt[1], c.alt[2], c.alt[3], c.ix[1], c.ix[2], c.sp, c.pc, c.wz, c.i as u16, c.rr as u16, c.iff[0] as u16, c.iff[1] as u16, c.im as u16, c.q as u16, c.ei as u16]
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut files: Vec<_> = std::fs::read_dir(&a[0]).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    let (mut ran, mut bad) = (0, 0);
    for p in files {
        let name = p.file_stem().unwrap().to_string_lossy().to_string();
        if a.len() > 1 && !a[1..].contains(&name) { continue }
        let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        let mut failed = 0;
        for t in v.as_array().unwrap() {
            let get = |s: &Value, k: &str| s[k].as_u64().unwrap_or(0) as u16;
            let ram = |s: &Value| s["ram"].as_array().unwrap().iter().map(|x| (x[0].as_u64().unwrap() as u16, x[1].as_u64().unwrap() as u8)).collect::<HashMap<_, _>>();
            let i = &t["initial"];
            let mut c = Cpu::default();
            for (n, r) in NAMES[..8].iter().zip(&mut c.r) { *r = get(i, n) as u8 }
            for (n, r) in NAMES[8..12].iter().zip(&mut c.alt) { *r = get(i, n) }
            (c.ix[1], c.ix[2], c.sp, c.pc, c.wz) = (get(i, "ix"), get(i, "iy"), get(i, "sp"), get(i, "pc"), get(i, "wz"));
            (c.i, c.rr, c.im, c.q) = (get(i, "i") as u8, get(i, "r") as u8, get(i, "im") as u8, get(i, "q") as u8);
            c.iff = [get(i, "iff1") != 0, get(i, "iff2") != 0];
            let ports: Vec<(u16, u8, bool)> = t["ports"].as_array().map_or(vec![], |p| p.iter().map(|x| (x[0].as_u64().unwrap() as u16, x[1].as_u64().unwrap() as u8, x[2] == "w")).collect());
            let mut m = Mem { m: ram(i), ports: vec![], feed: ports.iter().filter(|p| !p.2).map(|p| (p.0, p.1)).collect() };
            c.step(&mut m);
            let f = &t["final"];
            let want: Vec<u16> = NAMES[..24].iter().map(|n| get(f, n)).collect();
            let got = regs(&c);
            let mut wrong: Vec<String> = (0..24).filter(|&k| want[k] != got[k]).map(|k| format!("{} {:X} not {:X}", NAMES[k], got[k], want[k])).collect();
            if ram(f).iter().any(|(a, v)| m.m.get(a).copied().unwrap_or(0) != *v) { wrong.push("memory".into()) }
            if ports != m.ports { wrong.push(format!("ports {:X?} not {:X?}", m.ports, ports)) }
            let cycles = t["cycles"].as_array().unwrap().len() as u64;
            if cycles != c.cycles { wrong.push(format!("{} cycles not {cycles}", c.cycles)) }
            if !wrong.is_empty() {
                if failed == 0 { println!("{}: {}", t["name"], wrong.join(", ")) }
                failed += 1;
            }
            ran += 1;
        }
        if failed > 0 { println!("  {name}: {failed} of {} wrong", v.as_array().unwrap().len()) }
        bad += failed;
    }
    println!("{ran} tests, {bad} wrong");
    std::process::exit((bad > 0) as i32);
}
