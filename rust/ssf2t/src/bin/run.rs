//! Runs the game on our own board, without MAME: no picture or sound.
//! Usage: run ROM_PREFIX SECONDS [SEED]
//! Coins up, starts, and presses random buttons; prints where it got to and how fast.
use m68k::Cpu;
use ssf2t::board::{Board, LINES};
use ssf2t::bot::Bot;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let frames = (a[1].parse::<f64>().unwrap() * 15625.0 / LINES as f64) as u64;
    let mut bot = Bot::new(a.get(2).map_or(1, |s| s.parse().unwrap()), false);
    let mut b = Board::load(&a[0]).unwrap();
    let mut c = Cpu::new();
    c.reset(&mut b);
    let (mut n, mut frame) = (0u64, 0);
    let t = std::time::Instant::now();
    while frame < frames {
        if b.frame() != frame {
            frame = b.frame();
            b.inputs = bot.inputs(frame);
        }
        if let Err(e) = b.step(&mut c) {
            println!("stopped at instruction {n}, frame {frame}: {e:?}");
            std::process::exit(1);
        }
        n += 1;
    }
    let s = t.elapsed().as_secs_f64();
    let objects = b.obj_latched.chunks(8).filter(|o| o.iter().any(|&v| v != 0)).count();
    println!("{n} instructions, {frame} frames in {s:.2} s: {:.0} times real speed", frame as f64 * LINES as f64 / 15625.0 / s);
    println!("pc {:06X}, {objects} objects in the list, {} bytes of graphics RAM in use", c.pc, b.gfxram.iter().filter(|&&v| v != 0).count());
    if !b.unknown.is_empty() { println!("unknown accesses (write, address): {:X?}", b.unknown) }
}
