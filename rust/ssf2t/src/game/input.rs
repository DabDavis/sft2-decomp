//! Inputs, random numbers, and the game's talk with the board.
use super::{vars::*, *};

entries! {
    0x0018ec => debug_meter(D1 | D2 | A0) |c| { let i = c.dw(0); let v = debug_meter(c, i); c.set_dw(0, v); };
    0x001950 => debug_meter_end(D0 | D1 | D2 | A0) debug_meter_end;
    0x001f84 => scroll_out(0) scroll_out;
    0x00228c => coin_history(D0 | D1 | D2 | D3) |c| { let a = c.a(6); coin_history(c, a) };
    0x002ae8 => hud_changed(0) hud_changed;
    0x002aee => obj_bank_swap(0) obj_bank_swap;
    0x002e0e => swap_left_right(D1) |c| { let v = swap_left_right(c.dw(0)); c.set_d(0, (v as u32) << 16 | c.d(0) >> 16) };
    0x002e96 => random(D1) |c| { let v = random(c); c.set_d(0, v as u32) };
    0x005470 => layer3_cell(D0 | D1 | D2) |c| { let a = layer3_cell(c.dw(0), c.dw(1)); c.set_a(0, a) };
    0x0060d0 => fill_cells(0) |c| fill_cells_at(c, 1);
    0x007558 => fill_cells_b(0) |c| fill_cells_at(c, 1);
    0x007708 => fill_cells_x4(0) |c| fill_cells_at(c, 4);
    0x0079d2 => sound_out(D0 | A4) sound_out;
    0x008908 => eeprom_pins(0) |c| { let v = c.dw(2); let r = eeprom_pins(c, v); c.set_dw(2, r) };
    0x08114e => hold_count(D2) |c| { let (f, a, m, n) = (c.a(6), c.a(0), c.dw(0), c.d(1) as u8); hold_count(c, f, a, m, n) };
    0x0e9936 => input_frame(D0 | D2 | D3 | A0 | A6 | ZF) |c| { let skipped = input_frame(c); c.set_z(!skipped) };
}

/// Debug mode with switch 5 on: colours the screen to show where the frame's time goes. The colour for part `i`.
fn debug_meter(c: &mut Ctx, i: u16) -> u16 {
    let colour = c.code_w(0x1940 + i as u32 * 2);
    if c.rb(DEBUG) != 0 && c.rb(DEBUG + 1) == 0 && c.rb(G + 0x94) & 0x20 != 0 {
        c.ww(0x80_410c, 0xffc0);
        c.ww(0x80_410e, 0);
        let layers = c.rw(G + 0x4e) & 0xf | 0x12c0;
        c.ww(0x80_4166, layers);
        debug_row(c, colour);
    }
    colour
}

fn debug_meter_end(c: &mut Ctx) {
    if c.rb(DEBUG) == 0 || c.rb(G + 0x94) & 0x20 == 0 { return }
    for (to, from) in [(0x80_410c, 0x5c), (0x80_410e, 0x5e), (0x80_4166, 0x4e)] {
        let v = c.rw(G + from);
        c.ww(to, v);
    }
    debug_row(c, 0x20);
}

fn debug_row(c: &mut Ctx, tile: u16) {
    for i in 0..0x20 { c.wl(0x90_d780 + 4 * i, (tile as u32) << 16) }
}

/// The three layers' scroll registers, from their copies.
fn scroll_out(c: &mut Ctx) {
    for i in [0, 4, 8, 2, 6, 10] {
        let v = c.rw(G + 0x5c + i);
        c.ww(0x80_410c + i, v);
    }
}

/// The last four samples of both coin switches and the service switch, as one number each.
fn coin_history(c: &mut Ctx, coins: u32) {
    let mut h = [0u8; 3];
    for a in [0x81, 0x80, 0x7f, 0x7e] {
        let v = c.rb(G + a);
        for (i, x) in h.iter_mut().enumerate() { *x = *x << 1 | v >> i & 1 }
    }
    c.wb(coins + 7, h[0]);
    c.wb(coins + 0xf, h[1]);
    c.wb(G + 0x2ba, h[2]);
}

/// The HUD's objects are to be copied to object RAM again.
pub fn hud_changed(c: &mut Ctx) {
    c.wb(HUD_DIRTY, 1);
    obj_bank_swap(c);
}

/// Asks for the other object bank at the next vertical blank, once a frame.
fn obj_bank_swap(c: &mut Ctx) {
    if c.rb(OBJ_BANK_READY) == 0 {
        let v = c.rw(OBJ_BANK) ^ 1;
        c.ww(OBJ_BANK, v);
        c.wb(OBJ_BANK_READY, 1);
    }
}

/// The stick and buttons of someone facing the other way. Bit 0 right, 1 left.
fn swap_left_right(v: u16) -> u16 {
    v & 0x77c | (v & 1) << 1 | v >> 1 & 1
}

/// A 16-bit shift register fed with the difference of bits 1 and 9; the low byte is the number.
pub fn random(c: &mut Ctx) -> u8 {
    let v = c.rw(RND);
    let v = v >> 1 | ((v >> 1 ^ v >> 9) & 1) << 15;
    c.ww(RND, v);
    v as u8
}

/// The map cell of scroll 3 that shows world position `x`, `y` (y upwards).
fn layer3_cell(x: u16, y: u16) -> u32 {
    let down = !y;
    let at = (x & 0x7e0) + ((down & 0x700) << 3) + ((down & 0xe0) >> 3);
    0x90_8000 + at as u32
}

/// `d0` + 1 times `n` map cells (tile d1, attribute d2) from `a0`.
fn fill_cells_at(c: &mut Ctx, n: u32) {
    let (a, count, cell) = (c.a(0), (c.dw(0) as u32 + 1) * n, (c.dw(1) as u32) << 16 | c.dw(2) as u32);
    for i in 0..count { c.wl(a + 4 * i, cell) }
    c.set_a(0, a + 4 * count);
    c.set_dw(0, 0xffff);
}

/// Hands the oldest waiting command to the sound CPU if it has taken the last one.
fn sound_out(c: &mut Ctx) {
    c.wb(0x61_9ffd, 0);
    if c.rb(G + 0x341) != 0 { c.wb(0x61_9ffd, 0xff) }
    let at = c.rw(SOUND_TAIL);
    if at == c.rw(SOUND_HEAD) || c.rb(0x61_801f) != 0xff { return }
    // Byte 4 of a command is not used.
    let to = [(0, 7), (1, 9), (2, 1), (3, 3), (5, 0xd), (6, 0xf), (7, 0x11), (8, 0x17), (9, 0x19), (0xa, 0x13), (0xb, 0x15)];
    for (i, port) in to {
        let v = c.rb(SOUND_QUEUE + at as u32 + i);
        c.wb(0x61_8000 + port, v);
    }
    c.wb(0x61_801f, 0);
    c.ww(SOUND_TAIL, (at + 0x10) & 0xff0);
}

/// Sets the EEPROM's pins, with the coin counters and locks that share the port.
fn eeprom_pins(c: &mut Ctx, pins: u16) -> u16 {
    let mut v = pins | c.rw(EEPROM_PINS + 2) | c.rw(EEPROM_PINS);
    let coins = c.rb(COIN_OUT) as u16;
    v |= (coins >> 2 & 3) << 4 | coins & 3;
    c.ww(0x80_4040, v);
    v & 0x7000
}

/// Counts presses of a button (byte 1), each of which must follow within `limit` frames (byte 0).
fn hold_count(c: &mut Ctx, fighter: u32, at: u32, button: u16, limit: u8) {
    if c.rw(fighter + 0xc0) & button != 0 {
        let n = c.rb(at + 1).wrapping_add(1);
        c.wb(at + 1, n);
        c.wb(at, limit);
    } else {
        let t = c.rb(at).wrapping_sub(1);
        c.wb(at, t);
        if t == 0 {
            c.wb(at + 1, 0);
            c.wb(at, limit);
        }
    }
}

/// Reads the inputs and advances the sleeping tasks. The turbo speeds leave out every n-th
/// call: true if this was one of the others (or turbo is off), where nothing is done here.
fn input_frame(c: &mut Ctx) -> bool {
    if c.rb(SPEED_SKIP) == 0 { return true }
    let n = c.rb(SPEED_SKIP + 2);
    if n <= c.rb(SPEED) {
        c.wb(SPEED_SKIP + 2, n.wrapping_add(1));
        return true;
    }
    c.wb(SPEED_SKIP + 2, 0);
    for (last, now) in [(P1_INPUT_LAST, P1_INPUT), (P2_INPUT_LAST, P2_INPUT)] {
        let v = c.rw(now);
        c.ww(last, v);
    }
    let hk2 = !c.rw(0x80_4020) >> 12 & 4;
    let sticks = !c.rw(0x80_4000);
    c.wb(P2_INPUT + 1, (sticks >> 8) as u8);
    c.wb(P1_INPUT + 1, sticks as u8);
    let kicks = !c.rw(0x80_4010);
    c.wb(P1_INPUT, (kicks & 7) as u8);
    c.wb(P2_INPUT, (kicks >> 4 & 3 | hk2) as u8);
    for t in (0..16).map(|i| TASKS + 0x20 * i) {
        if c.rb(t) == 1 {
            let left = c.rb(t + 1).wrapping_sub(1);
            c.wb(t + 1, left);
            if left == 0 { c.wb(t, 4) }
        }
    }
    c.wb(G + 0x364, 0);
    false
}
