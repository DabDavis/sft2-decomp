//! Runs the rewrites of rust/ssf2t/src/game against the originals while the bot plays.
//! Usage: natcheck ROM_PREFIX SECONDS [SEED...] [only=NAME,NAME] [swap]   (a seed ending in "v": two players)
//! Each time the game enters a rewritten function, the original is run to its return, its
//! effects are noted and taken back, and the rewrite is run from the same state. Registers,
//! memory and hardware accesses must agree; the game then goes on as if nothing had happened.
//! swap: the rewrite's effects are kept instead (for the time the original takes, if no interrupt
//! comes in it), with noise in the registers the original leaves rubbish in, and every picture is compared
//! with an untouched run's.
use m68k::Cpu;
use ssf2t::board::{Board, Journal, LINES};
use ssf2t::bot::Bot;
use ssf2t::game::{all, run_to, vars::G, Ctx, Entry, ZF};
use ssf2t::video::Video;

#[derive(Clone, Default)]
struct Tally {
    called: u64,
    lost: u64,
    bad: u64,
    /// Calls where the rewrite took the original's place.
    kept: u64,
    first: String,
}

struct Machine {
    c: Cpu,
    b: Board,
}

const REGS: [&str; 16] = ["d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7", "a0", "a1", "a2", "a3", "a4", "a5", "a6", "sp"];

/// Both ways through one call. `keep`: leave the rewrite's effects in place.
fn check(m: &mut Machine, e: &Entry, t: &mut Tally, keep: bool, noise: &mut u32) {
    t.called += 1;
    let start = m.c.clone();
    let sp = start.a[7];
    let ret = (m.b.peek(sp) as u32) << 16 | m.b.peek(sp + 2) as u32;
    m.b.journal = Some(Journal::default());
    let back = run_to(&mut m.c, &mut m.b, ret, sp.wrapping_add(4));
    let end = std::mem::replace(&mut m.c, start);
    // Below the stack pointer everything is dead.
    let dead = |a: u32| a < sp && a >= sp.wrapping_sub(0x400);
    let mut left: Vec<(u32, u16)> = vec![];
    if back {
        let mut at: Vec<u32> = m.b.journal.as_ref().unwrap().undo.iter().map(|w| w.0).filter(|&a| !dead(a)).collect();
        at.sort_unstable();
        at.dedup();
        left = at.into_iter().map(|a| (a, m.b.peek(a))).collect();
    }
    let orig = m.b.roll_back();
    if !back {
        t.lost += 1;
        return;
    }
    let before = m.c.clone();
    m.b.journal = Some(Journal { replay: Some(orig.seen.clone().into_iter()), ..Default::default() });
    let mut x = Ctx { c: &mut m.c, b: &mut m.b, lost: false };
    (e.run)(&mut x);
    let lost = x.lost;
    let mut errs = vec![];
    let regs = |c: &Cpu| -> [u32; 16] { std::array::from_fn(|i| if i < 8 { c.d[i] } else { c.a[i - 8] }) };
    let (was, want, mut got) = (regs(&before), regs(&end), regs(&m.c));
    got[15] = got[15].wrapping_add(4);
    for i in 0..16 {
        if e.junk >> i & 1 == 0 && got[i] != want[i] { errs.push(format!("{} {:X}, original {:X} (was {:X})", REGS[i], got[i], want[i], was[i])) }
    }
    if e.junk & ZF != 0 && (m.c.sr ^ end.sr) & m68k::Z != 0 { errs.push(format!("Z flag, original {}", end.sr >> 2 & 1)) }
    for &(a, v) in &left {
        let g = m.b.peek(a);
        if g != v { errs.push(format!("[{a:06X}] {g:04X}, original {v:04X}")) }
    }
    let mut firsts = std::collections::HashMap::new();
    for &(a, old) in &m.b.journal.as_ref().unwrap().undo { firsts.entry(a).or_insert(old); }
    for (a, old) in firsts {
        if !dead(a) && left.binary_search_by_key(&a, |w| w.0).is_err() {
            let g = m.b.peek(a);
            if g != old { errs.push(format!("[{a:06X}] {g:04X}, original leaves {old:04X}")) }
        }
    }
    let mine = m.b.roll_back();
    if mine.out != orig.out { errs.push(format!("hardware writes {:X?}, original {:X?}", mine.out, orig.out)) }
    if let Some(a) = mine.strayed { errs.push(format!("hardware read {a:06X} out of turn")) }
    if mine.replay.is_some_and(|r| r.len() > 0) { errs.push("fewer hardware reads".into()) }
    if lost { errs.push("a called original did not return".into()) }
    if !errs.is_empty() {
        t.bad += 1;
        if t.first.is_empty() {
            errs.truncate(8);
            t.first = format!("from {ret:06X}, frame {}: {}", m.b.frame(), errs.join("; "));
        }
    }
    m.c = before;
    // Hardware accesses cannot be made twice, and an interrupt would find the work finished that
    // the original is still at: such calls stay the original's.
    if !keep || !m.b.quiet_until(end.cycles) || !orig.seen.is_empty() || !orig.out.is_empty() { return }
    t.kept += 1;
    (e.run)(&mut Ctx { c: &mut m.c, b: &mut m.b, lost: false });
    for i in 0..15 {
        if e.junk >> i & 1 != 0 && want[i] != was[i] {
            *noise = noise.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);
            let v = *noise ^ *noise >> 13;
            if i < 8 { m.c.d[i] = v } else { m.c.a[i - 8] = v }
        }
    }
    let z = if e.junk & ZF != 0 { m68k::Z } else { 0 };
    m.c.sr = m.c.sr & (z | 0xffe0) | *noise as u16 >> 5 & 0x1f & !z;
    m.c.a[7] = m.c.a[7].wrapping_add(4);
    m.c.pc = ret;
    m.c.cycles = end.cycles;
}

struct Report {
    tally: Vec<Tally>,
    frames: u64,
    differ: Option<u64>,
}

fn run(prefix: &str, seconds: f64, seed: &str, entries: &[&'static Entry], swap: bool) -> Report {
    let machine = || {
        let mut b = Board::load(prefix).unwrap();
        if swap { b.video = Some(Video::load(&format!("{}/gfx.bin", prefix.rsplit_once('/').map_or(".", |p| p.0))).unwrap()) }
        let mut c = Cpu::new();
        c.reset(&mut b);
        Machine { c, b }
    };
    let bot = || Bot::new(seed.trim_end_matches('v').parse().unwrap(), seed.ends_with('v'));
    let (mut m, mut bot1) = (machine(), bot());
    let mut plain = swap.then(|| (machine(), bot()));
    let mut at = vec![0u16; 0x20_0000];
    for (i, e) in entries.iter().enumerate() { at[e.at as usize / 2] = i as u16 + 1 }
    let mut tally = vec![Tally::default(); entries.len()];
    let frames = (seconds * 15625.0 / LINES as f64) as u64;
    let (mut frame, mut noise, mut differ) = (0, 1, None);
    while frame < frames {
        if m.b.frame() != frame {
            frame = m.b.frame();
            if let Some((p, pb)) = &mut plain {
                while p.b.frame() != frame { p.b.step(&mut p.c).unwrap() }
                if p.b.video.as_ref().unwrap().frame != m.b.video.as_ref().unwrap().frame {
                    differ = Some(frame);
                    break;
                }
                p.b.inputs = pb.inputs(frame);
            }
            m.b.inputs = bot1.inputs(frame);
        }
        m.b.step(&mut m.c).unwrap();
        if let Some(&i) = at.get(m.c.pc as usize / 2) {
            // Outside of tasks and interrupts (power-on) a5 is not the game's.
            if i != 0 && m.c.a[5] & 0xff_ffff == G {
                check(&mut m, entries[i as usize - 1], &mut tally[i as usize - 1], swap, &mut noise);
            }
        }
    }
    Report { tally, frames: frame, differ }
}

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let mut only = None;
    let mut swap = false;
    a.retain(|s| match s.strip_prefix("only=") {
        Some(n) => {
            only = Some(n.split(',').map(String::from).collect::<Vec<_>>());
            false
        }
        None if s == "swap" => {
            swap = true;
            false
        }
        None => true,
    });
    let entries: Vec<&'static Entry> = all().filter(|e| only.as_ref().is_none_or(|o| o.iter().any(|n| n == e.name))).collect();
    let seeds: Vec<String> = if a.len() > 2 { a[2..].to_vec() } else { vec!["1".into()] };
    let runs: Vec<_> = seeds.into_iter().map(|s| {
        let (p, t, e) = (a[0].clone(), a[1].parse().unwrap(), entries.clone());
        (s.clone(), std::thread::spawn(move || run(&p, t, &s, &e, swap)))
    }).collect();
    let mut sum = vec![Tally::default(); entries.len()];
    let mut failed = false;
    for (s, r) in runs {
        let r = r.join().unwrap();
        for (x, y) in sum.iter_mut().zip(r.tally) {
            x.called += y.called;
            x.lost += y.lost;
            x.bad += y.bad;
            x.kept += y.kept;
            if x.first.is_empty() && !y.first.is_empty() { x.first = format!("seed {s}, {}", y.first) }
        }
        if swap {
            match r.differ {
                Some(f) => println!("seed {s}: picture {f} differs from the plain run"),
                None => println!("seed {s}: {} pictures the same as in the plain run", r.frames),
            }
            failed |= r.differ.is_some();
        }
    }
    for (e, t) in entries.iter().zip(&sum) {
        println!("{:06X} {:28} {:9} calls {:6} lost {:6} bad{} {}", e.at, e.name, t.called, t.lost, t.bad, if swap { format!(" {:9} kept", t.kept) } else { String::new() }, t.first);
        failed |= t.bad > 0;
    }
    let (called, bad) = (sum.iter().filter(|t| t.called > t.lost).count(), sum.iter().filter(|t| t.bad > 0).count());
    println!("{} rewrites: {called} checked, {} not reached, {bad} with differences", entries.len(), entries.len() - called);
    std::process::exit(failed as i32);
}
