//! Plays the game without MAME, pressing random buttons, and records its sound.
//! Usage: wav ROM_PREFIX SOUND SECONDS OUT.wav [SEED]   (SOUND: from tools/snd.py)
use m68k::Cpu;
use ssf2t::{board::{Board, LINES}, bot::Bot, qsound::RATE, sound::Sound};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let frames = (a[2].parse::<f64>().unwrap() * 15625.0 / LINES as f64) as u64;
    let mut bot = Bot::new(a.get(4).map_or(1, |s| s.parse().unwrap()), false);
    let mut b = Board::load(&a[0]).unwrap();
    b.add_sound(Sound::load(&a[1]).unwrap());
    let mut c = Cpu::new();
    c.reset(&mut b);
    let mut pcm = vec![];
    let t = std::time::Instant::now();
    for f in 1..=frames {
        while b.frame() < f { b.step(&mut c).unwrap() }
        b.inputs = bot.inputs(f);
        pcm.extend(b.sound.as_mut().unwrap().take());
    }
    let (n, rate) = (pcm.len() as u32 * 4, RATE.round() as u32);
    let mut w = [&b"RIFF"[..], &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 2, 0], &rate.to_le_bytes(), &(rate * 4).to_le_bytes(), &[4, 0, 16, 0], b"data", &n.to_le_bytes()].concat();
    w.extend(pcm.iter().flatten().flat_map(|v| v.to_le_bytes()));
    std::fs::write(&a[3], w).unwrap();
    println!("{} samples, the loudest {}, {:.0} times real speed", pcm.len(), pcm.iter().flatten().map(|v| v.unsigned_abs()).max().unwrap_or(0), a[2].parse::<f64>().unwrap() / t.elapsed().as_secs_f64());
}
