//! Compares every picture of a MAME run (tools/frames.lua) with the board's, pixel by pixel.
//! Usage: frames ROM_PREFIX GFX STREAM [SAVE_DIR]   (STREAM may be a FIFO)
//! The players' inputs come from MAME. A script at the end of a frame gets the pixels of the
//! picture before, in the colours of now (MAME has swapped its two buffers by then), so that
//! is what is compared; SNAP=FRAME:PREFIX saves our finished pictures around one, to compare with a snapshot.
//! The first few differing pictures are saved as PPM files.
use m68k::Cpu;
use ssf2t::board::Board;
use ssf2t::video::{Video, HEIGHT, WIDTH};
use std::io::{BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;

pub fn save(path: &str, px: &[u32]) {
    let mut v = format!("P6 {WIDTH} {HEIGHT} 255\n").into_bytes();
    for p in px { v.extend_from_slice(&p.to_be_bytes()[1..]) }
    std::fs::write(path, v).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut b = Board::load(&a[0]).unwrap();
    b.video = Some(Video::load(&a[1]).unwrap());
    let (reads, inputs) = channel::<(u32, u16, u16)>();
    let (pics, pictures) = channel::<Vec<u32>>();
    let mut f = BufReader::with_capacity(1 << 20, std::fs::File::open(&a[2]).unwrap());
    std::thread::spawn(move || {
        let mut k = [0];
        while f.read_exact(&mut k).is_ok() {
            if k[0] == b'R' {
                let mut r = [0; 8];
                if f.read_exact(&mut r).is_err() { return }
                let w = |i| u16::from_le_bytes([r[i], r[i + 1]]);
                let _ = reads.send((u32::from_le_bytes([r[0], r[1], r[2], r[3]]) & !1, w(4), w(6)));
            } else {
                assert_eq!(k[0], b'P', "broken stream");
                let mut p = vec![0; WIDTH * HEIGHT * 4];
                if f.read_exact(&mut p).is_err() { return }
                let _ = pics.send(p.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], 0])).collect());
            }
        }
    });
    let over = Arc::new(AtomicBool::new(false));
    let ended = over.clone();
    b.hook = Some(Box::new(move |addr, mask, ours| {
        let given = match addr { 0x80_4000 | 0x80_4010 => 0xffff, 0x80_4020 => 0xfffe, _ => return ours };
        match inputs.recv() {
            Ok((ra, m, v)) => {
                assert!((ra, m) == (addr, mask), "read {addr:06X}/{mask:04X}, MAME read {ra:06X}/{m:04X}");
                assert!((ours ^ v) & mask & !given == 0, "EEPROM bit differs");
                ours & !given | v & given
            }
            Err(_) => {
                ended.store(true, Ordering::Relaxed);
                ours
            }
        }
    }));
    let mut c = Cpu::new();
    c.reset(&mut b);
    let (mut seen, mut bad, mut lit) = (0, 0, 0);
    let snap = std::env::var("SNAP").ok().and_then(|s| s.split_once(':').map(|(n, f)| (n.parse::<u64>().unwrap(), f.to_string())));
    let mut before: Option<Vec<u16>> = None;
    loop {
        b.step(&mut c).unwrap();
        let v = b.video.as_ref().unwrap();
        if v.frames == seen { continue }
        seen = v.frames;
        if let Some((n, f)) = &snap { if seen.abs_diff(*n) < 3 { save(&format!("{f}{seen}.ppm"), &v.frame) } }
        let Some(pens) = before.replace(v.pens.clone()) else { continue };
        let Ok(want) = pictures.recv() else { break };
        if over.load(Ordering::Relaxed) { break }
        let ours: Vec<u32> = pens.iter().map(|&p| v.palette[p as usize]).collect();
        if ours.iter().any(|&p| p != 0) { lit += 1 }
        if ours != want {
            let diff: Vec<usize> = (0..want.len()).filter(|&i| ours[i] != want[i]).collect();
            let at = diff[0];
            bad += 1;
            if bad <= 10 {
                println!("picture {seen}: {} pixels differ, first at {},{}: {:06X}, MAME {:06X}", diff.len(), at % WIDTH, at / WIDTH, ours[at], want[at]);
                if let Some(d) = a.get(3) {
                    save(&format!("{d}/{seen:05}_ours.ppm"), &ours);
                    save(&format!("{d}/{seen:05}_mame.ppm"), &want);
                }
            }
        }
    }
    println!("{seen} pictures compared ({lit} not all black), {bad} differ");
    std::process::exit((bad > 0 || seen == 0) as i32);
}
