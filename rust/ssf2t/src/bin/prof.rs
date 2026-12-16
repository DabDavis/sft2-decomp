//! Counts what the game executes while the bot plays.
//! Usage: prof ROM_PREFIX SECONDS OUT [SEED...]   SEED ending in "v" is a two-player run.
//! OUT rows: "I pc count cycles" and "C target caller count" (calls by jsr, bsr, trap).
use m68k::Cpu;
use ssf2t::board::{Board, LINES};
use ssf2t::bot::Bot;
use std::collections::BTreeMap;
use std::fmt::Write;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let frames = (a[1].parse::<f64>().unwrap() * 15625.0 / LINES as f64) as u64;
    let seeds: Vec<String> = if a.len() > 3 { a[3..].to_vec() } else { vec!["1".into()] };
    let runs: Vec<_> = seeds.into_iter().map(|s| {
        let p = a[0].clone();
        std::thread::spawn(move || {
            let mut bot = Bot::new(s.trim_end_matches('v').parse().unwrap(), s.ends_with('v'));
            let mut b = Board::load(&p).unwrap();
            let mut c = Cpu::new();
            c.reset(&mut b);
            let mut n = vec![(0u64, 0u64); 0x20_0000];
            let mut calls: BTreeMap<(u32, u32), u64> = BTreeMap::new();
            let mut frame = 0;
            while frame < frames {
                if b.frame() != frame {
                    frame = b.frame();
                    b.inputs = bot.inputs(frame);
                }
                let (pc, t) = (c.pc, c.cycles);
                b.step(&mut c).unwrap();
                if c.ppc != pc { continue } // an interrupt was taken
                if let Some(x) = n.get_mut(pc as usize / 2) {
                    x.0 += 1;
                    x.1 += c.cycles - t;
                }
                let op = b.op_word(pc);
                if op & 0xffc0 == 0x4e80 || op & 0xff00 == 0x6100 || op & 0xfff0 == 0x4e40 {
                    *calls.entry((c.pc, pc)).or_default() += 1;
                }
            }
            (n, calls)
        })
    }).collect();
    let mut n = vec![(0u64, 0u64); 0x20_0000];
    let mut calls: BTreeMap<(u32, u32), u64> = BTreeMap::new();
    for r in runs {
        let (m, k) = r.join().unwrap();
        for (x, y) in n.iter_mut().zip(m) { *x = (x.0 + y.0, x.1 + y.1) }
        for (x, y) in k { *calls.entry(x).or_default() += y }
    }
    let mut o = String::new();
    for (i, x) in n.iter().enumerate() { if x.0 != 0 { writeln!(o, "I {:06X} {} {}", i * 2, x.0, x.1).unwrap() } }
    for ((t, f), k) in calls { writeln!(o, "C {t:06X} {f:06X} {k}").unwrap() }
    std::fs::write(&a[2], o).unwrap();
}
