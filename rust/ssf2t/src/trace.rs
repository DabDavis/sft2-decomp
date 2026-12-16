//! The streams tools/replay.lua writes.
use m68k::Cpu;
use std::io::{BufRead, BufReader};
use std::sync::mpsc::{channel, Receiver};

/// pc+2, d0-d7, a0-a6, ssp (MAME calls it SP), usp, sr, cycles
pub type Row = [u64; 20];
pub fn hex<const K: usize>(l: &[u8]) -> Option<[u64; K]> {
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
pub fn stream<T: Send + 'static>(path: String, f: impl Fn(&[u8]) -> Option<T> + Send + 'static) -> Receiver<Vec<T>> {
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

pub fn rows(c: &Cpu) -> Row {
    let mut r = [0u64; 20];
    r[0] = c.pc as u64 + 2;
    for i in 0..8 {
        r[1 + i] = c.d[i] as u64;
        r[9 + i] = if i < 7 { c.a[i] } else { c.ssp() } as u64;
    }
    (r[17], r[18], r[19]) = (c.usp() as u64, c.sr as u64, c.cycles);
    r
}
pub const NAMES: [&str; 20] = ["pc", "d0", "d1", "d2", "d3", "d4", "d5", "d6", "d7", "a0", "a1", "a2", "a3", "a4", "a5", "a6", "ssp", "usp", "sr", "cycles"];

