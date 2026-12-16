//! Palettes in graphics RAM.
use super::*;

entries! {
    0x001344 => fade_row(D0 | D5 | D6) |c| {
        let (row, done, by, bit) = (c.a(0), c.a(1), c.dw(2), c.d(7) & 31);
        fade_row(c, row, done, by, bit);
        c.set_a(0, row + 0x20);
    };
    0x0cd664 => map_blocks(D0 | D1 | A2) |c| {
        let (to, list, n) = (c.a(0), c.a(1), c.dw(0) as u32 + 1);
        map_blocks(c, to, list, n);
        c.set_a(0, to + 0x10 * n);
        c.set_a(1, list + 2 * n);
    };
}

/// One step of a fade: adds `by` (a brightness step, up or down) to a row of 16 colours. A row
/// at the end of its way is left alone and its bit in `done` set (dark) or cleared (bright).
fn fade_row(c: &mut Ctx, row: u32, done: u32, by: u16, bit: u32) {
    let up = by & 0x8000 == 0;
    let first = c.rw(row);
    if if up { first.wrapping_add(by) } else { first } & 0xf000 != 0 {
        for i in 0..16 {
            let v = c.rw(row + 2 * i).wrapping_add(by);
            c.ww(row + 2 * i, v);
        }
    } else {
        let v = c.rl(done);
        c.wl(done, if up { v & !(1 << bit) } else { v | 1 << bit });
    }
}

/// Writes `n` blocks of 4 x 4 map cells side by side; the list has their numbers in the table at 300000.
fn map_blocks(c: &mut Ctx, to: u32, list: u32, n: u32) {
    for i in 0..n {
        let from = 0x30_0000 + ((c.rw(list + 2 * i) as u32) << 6);
        for row in 0..4 {
            for col in 0..4 {
                let v = c.rl(from + 16 * row + 4 * col);
                c.wl(to + 0x10 * i + 0x80 * row + 4 * col, v);
            }
        }
    }
}
