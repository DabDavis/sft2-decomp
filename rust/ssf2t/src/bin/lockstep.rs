//! Checks core and board together against a MAME run of the game (tools/replay.lua).
//! Usage: lockstep ROM_PREFIX TRACE READS   (both may be FIFOs)
//! The board decides when interrupts come and what hardware reads return. MAME's reads are
//! compared, except the players' inputs, which are taken from it. The first difference in a
//! read, a register, a flag or a cycle count ends the run.
use m68k::Cpu;
use ssf2t::board::Board;
use ssf2t::trace::{hex, rows, stream, NAMES};
use std::sync::{Arc, Mutex};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let trace = stream(a[1].clone(), |l| if l[0] == b'@' { hex::<20>(&l[1..]) } else { None });
    let reads = stream(a[2].clone(), |l| hex::<3>(l).map(|r| (r[0] as u32, r[1] as u16, r[2] as u16)));
    let mut b = Board::load(&a[0]).unwrap();
    // (reads, inputs taken, error)
    let st = Arc::new(Mutex::new((0u64, 0u64, None::<String>)));
    let hs = st.clone();
    let mut batch = vec![].into_iter();
    b.hook = Some(Box::new(move |addr, mask, ours| {
        let mut s = hs.lock().unwrap();
        let (ra, v, m) = loop {
            if let Some(x) = batch.next() {
                break x;
            }
            match reads.recv() {
                Ok(b) => batch = b.into_iter(),
                Err(_) => {
                    s.2.get_or_insert(format!("read {addr:06X}: MAME made no more"));
                    return ours;
                }
            }
        };
        s.0 += 1;
        if (ra & !1, m) != (addr, mask) {
            s.2.get_or_insert(format!("read {addr:06X}/{mask:04X}, MAME read {ra:06X}/{m:04X}"));
        }
        // Players' inputs: all bits but the EEPROM's.
        let given = match addr { 0x80_4000 | 0x80_4010 => 0xffff, 0x80_4020 => 0xfffe, _ => 0 };
        if given != 0 { s.1 += 1 }
        if (ours ^ v) & mask & !given != 0 {
            s.2.get_or_insert(format!("read {addr:06X}/{mask:04X} gave {ours:04X}, MAME {v:04X}"));
        }
        ours & !given | v & given
    }));
    let mut c = Cpu::new();
    c.reset(&mut b);
    let (mut n, mut irqs) = (0u64, [0u64; 8]);
    let mut hist: Vec<String> = vec![];
    let mut fail = None;
    'run: for part in trace {
        for want in part {
            b.tick(&mut c);
            let level = c.irq as usize;
            let before = c.cycles;
            if c.irq != 0 && c.take_irq(&mut b) {
                irqs[level] += 1;
                hist.push(format!("    interrupt {level} taken at cycle {before}, line {}", b.line));
            }
            let got = rows(&c);
            let err = st.lock().unwrap().2.take();
            if got != want || err.is_some() {
                let d: Vec<String> = (0..20).filter(|&i| got[i] != want[i]).map(|i| format!("{} {:X} want {:X}", NAMES[i], got[i], want[i])).collect();
                let k = hist.len().saturating_sub(6);
                fail = Some(format!("before instruction {n} at {:06X}, frame {}: {} {}\n  last:\n{}", want[0] - 2, b.frame(), d.join(", "), err.unwrap_or_default(), hist[k..].join("\n")));
                break 'run;
            }
            if hist.len() > 64 { hist.drain(..58); }
            hist.push(format!("    {:06X}: sr {:04X} cycle {}", c.pc, c.sr, c.cycles));
            c.irq = 0;
            if let Err(e) = c.step(&mut b) {
                fail = Some(format!("{e:?} at instruction {n}"));
                break 'run;
            }
            n += 1;
        }
    }
    let s = st.lock().unwrap();
    println!("{n} instructions, {} frames, {} hardware reads ({} player inputs), interrupts level 2: {}, 4: {}, 6: {}", b.frame(), s.0, s.1, irqs[2], irqs[4], irqs[6]);
    if !b.unknown.is_empty() { println!("unknown accesses (write, address): {:X?}", b.unknown) }
    match fail {
        None => println!("board and core matched MAME throughout"),
        Some(f) => {
            println!("MISMATCH {f}");
            std::process::exit(1);
        }
    }
}
