//! Shows the registers at given places while the bot plays: each set of values once, with how often it came.
//! Usage: probe ROM_PREFIX SECONDS ADDR[,ADDR...] REG[,REG...] [SEED...]   REG: d0-d7, a0-a7, an address (its word), or d3@: the instruction that
//! changed d3 last
use m68k::Cpu;
use ssf2t::board::{Board, LINES};
use ssf2t::bot::Bot;
use std::collections::BTreeMap;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let frames = (a[1].parse::<f64>().unwrap() * 15625.0 / LINES as f64) as u64;
    let at: Vec<u32> = a[2].split(',').map(|x| u32::from_str_radix(x, 16).expect("hex")).collect();
    let regs: Vec<String> = a[3].split(',').map(String::from).collect();
    let seeds: Vec<String> = if a.len() > 4 { a[4..].to_vec() } else { vec!["1".into()] };
    let runs: Vec<_> = seeds.into_iter().map(|s| {
        let (p, at, regs) = (a[0].clone(), at.clone(), regs.clone());
        std::thread::spawn(move || {
            let mut bot = Bot::named(&s);
            let mut b = Board::load(&p).unwrap();
            let mut c = Cpu::new();
            c.reset(&mut b);
            let mut seen: BTreeMap<(u32, Vec<u32>), u64> = BTreeMap::new();
            let mut frame = 0;
            let mut by = [0; 8];
            while frame < frames {
                if b.frame() != frame {
                    frame = b.frame();
                    b.inputs = bot.inputs(frame);
                }
                let (pc, d) = (c.pc, c.d);
                b.step(&mut c).unwrap();
                for i in 0..8 { if c.d[i] != d[i] { by[i] = pc } }
                if at.contains(&c.pc) {
                    let v = regs.iter().map(|r| match r.split_at(1) {
                        ("d", n) if n.ends_with('@') => by[n[..1].parse::<usize>().unwrap()],
                        ("d", n) if n.len() == 1 => c.d[n.parse::<usize>().unwrap()],
                        ("a", n) if n.len() == 1 => c.a[n.parse::<usize>().unwrap()],
                        _ => b.peek(u32::from_str_radix(r, 16).expect("a register or a hex address")) as u32,
                    }).collect();
                    *seen.entry((c.pc, v)).or_default() += 1;
                }
            }
            seen
        })
    }).collect();
    let mut all: BTreeMap<(u32, Vec<u32>), u64> = BTreeMap::new();
    for r in runs { for (k, n) in r.join().unwrap() { *all.entry(k).or_default() += n } }
    for ((pc, v), n) in all {
        println!("{pc:06X} {n:8}  {}", v.iter().map(|x| format!("{x:08X}")).collect::<Vec<_>>().join(" "));
    }
}
