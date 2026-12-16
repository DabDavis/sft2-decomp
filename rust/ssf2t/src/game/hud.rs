//! Health bars, super meters and the rest of what stands still on the screen. The HUD has
//! places of its own at the end of the object list; each is written to the list and to the
//! copy that is put back every frame.
use super::{input::hud_changed, vars::*, *};

entries! {
    0x001d66 => hud_upload(D0 | D7 | A0 | A1) hud_upload;
    0x006660 => screen_pos(0) |c| { let p = screen_pos(c.dw(5), c.dw(6)); c.set_d(5, p); c.set_dw(6, p as u16) };
    0x00666e => screen_pos_front(0) |c| { let p = screen_pos(c.dw(5) | 0xe000, c.dw(6)); c.set_d(5, p); c.set_dw(6, p as u16) };
    0x00ff4a => hiscore_name(D0 | D5 | D6 | A0 | A1) hiscore_name;
    0x00ffce => win_marks(D0 | D5 | D6 | A0 | A1) win_marks;
    0x010026 => win_mark(D5 | D6 | A0) |c| { let (x, y, at) = (c.dw(5), c.dw(6), c.a(0) - HUD_LIST); win_mark(c, x, y, at) };
    0x010054 => health_shown_step(D0 | D1) |c| { let f = c.a(2); health_shown_step(c, f) };
    0x0100e4 => health_bars(D0 | D1 | D3 | D5 | D6 | A0 | A1 | A2) health_bars;
    0x01068e => super_meters(D0 | D1 | D2 | D3 | D4 | D5 | D6 | A0 | A1 | A2 | A3) super_meters;
    0x010918 => super_text(D1 | D2 | D3 | D4 | D5 | D6 | A0 | A1 | A3) |c| {
        let (f, colour, pos, at) = (c.a(2), c.dw(0), c.d(5), c.a(0) - HUD_LIST);
        super_text(c, f, colour, pos, at)
    };
    0x010a60 => super_digit(D4) |c| {
        let (f, i, pos, at) = (c.a(2), c.dw(3), c.d(6), c.a(0) - HUD_LIST);
        super_digit(c, f, i, pos, at);
        c.set_a(0, c.a(0) + 8);
        c.set_a(1, c.a(1) + 8);
    };
    0x010b02 => pos_left(D3) |c| { let p = pos_left(c.d(5), c.dw(6)); c.set_d(6, p) };
    0x010b20 => super_letters(D3 | D6 | A3) |c| {
        let (step, pos, colour, at) = (c.dw(2), c.d(5), c.dw(0), c.a(0) - HUD_LIST);
        super_letters(c, step, pos, colour, at);
        c.set_a(0, c.a(0) + 0x28);
        c.set_a(1, c.a(1) + 0x28);
    };
    0x010ba4 => super_colour(0) |c| { let v = super_colour(c); c.set_d(0, v as u32) };
    0x010cc4 => meter_shown_step(D0) |c| { let f = c.a(2); meter_shown_step(c, f) };
}

/// Puts the HUD's objects back into the list if they changed; first clears the list if asked to.
fn hud_upload(c: &mut Ctx) {
    if c.rb(OBJ_CLEAR) != 0 {
        c.wb(OBJ_CLEAR, 0);
        for i in 0..0x1f6 * 2 { c.wl(OBJ_LIST + 4 * i, 0) }
        c.ww(OBJ_LIST + 0x15f2, 0x1f40);
    } else if c.rb(HUD_DIRTY) == 0 {
        return;
    }
    c.wb(HUD_DIRTY, 0);
    for i in 0..0xc9 * 2 {
        let v = c.rl(HUD_COPY + 4 * i);
        c.wl(HUD_LIST + 4 * i, v);
    }
}

/// An object's position word pair for screen `x` (its top bits: priority) and `y`, upwards from the bottom.
fn screen_pos(x: u16, y: u16) -> u32 {
    (x.wrapping_add(0x40) as u32) << 16 | (y ^ 0xff).wrapping_add(1) as u32
}
/// The same `by` pixels to the left; x stays within its 9 bits.
fn pos_left(pos: u32, by: u16) -> u32 {
    pos & 0xfe00_ffff | ((pos >> 16 & 0x1ff).wrapping_sub(by as u32) & 0x1ff) << 16
}

/// Writes the HUD object at offset `at`.
fn put(c: &mut Ctx, at: u32, pos: u32, tile: u16, attr: u16) {
    for list in [HUD_LIST, HUD_COPY] {
        let a = list.wrapping_add(at);
        c.wl(a, pos);
        c.ww(a + 4, tile);
        c.ww(a + 6, attr);
    }
}

/// Three letters for who holds the high score: a player who has passed it, else its owner.
fn hiscore_name(c: &mut Ctx) {
    if c.rb(G + 0x349) != 0 { return }
    let best = c.rl(HISCORE);
    let beaten = best <= c.rl(P1 + 0x39a) || best <= c.rl(P2 + 0x39a);
    let (name, x) = if beaten { (0xff7a, 0xe078) } else { (HISCORE_NAME, 0xe07c) };
    let mut pos = screen_pos(x, 0xf0);
    for i in 0..3 {
        let tile = 0x8080 + c.rb(name + i) as u16;
        put(c, 0x80 + 8 * i, pos, tile, 0xd);
        pos = pos.wrapping_add(0xc_0000);
    }
    hud_changed(c);
}

fn win_marks(c: &mut Ctx) {
    for (f, places) in [(P1, [(0xe000, 0x280), (0xe010, 0x288)]), (P2, [(0xe170, 0x290), (0xe160, 0x298)])] {
        let wins = c.rb(f + obj::WINS);
        for (x, at) in places.into_iter().take(wins as usize) { win_mark(c, x, 0xe0, at) }
    }
}
fn win_mark(c: &mut Ctx, x: u16, y: u16, at: u32) {
    put(c, at, screen_pos(x | 0xe000, y), 0x815f, 0xd);
    hud_changed(c);
}

/// The bar runs down to the real health a point each frame.
fn health_shown_step(c: &mut Ctx, f: u32) {
    let field = if c.rb(G + 0xdd5) != 0 { 0x164 } else { obj::HEALTH };
    let shown = c.rw(f + obj::HEALTH_SHOWN);
    if c.rw(f + field) != shown { c.ww(f + obj::HEALTH_SHOWN, shown.wrapping_sub(1)) }
}

struct Bar {
    at: u32,
    pos: u32,
    /// To the next piece, in pixels.
    step: i32,
    pieces: i32,
    attr: u16,
    /// The partly filled piece's, and the 16 tiles for it.
    part_attr: u16,
    parts: u32,
    /// Player 1's bars have a slip: the pieces after the partly filled one are written 8000 hex
    /// too low, into the other object bank and (for the copy) the map of scroll 3.
    slips: bool,
}

/// A bar of 16-pixel pieces: full ones, one in between, empty ones. Negative: all empty.
fn bar(c: &mut Ctx, b: Bar, value: i16, empty_attr: u16) {
    let mut pos = b.pos;
    let mut at = b.at;
    let mut full = (value.min(b.pieces as i16 * 16) >> 4) as i32;
    for _ in 0..b.pieces {
        let part = full == 0 && value >= 0;
        let (tile, attr) = if full > 0 {
            (0xc7a4, b.attr)
        } else if part {
            (c.rw(b.parts + (value as u32 & 15) * 2), b.part_attr)
        } else {
            (0xc7c4, empty_attr)
        };
        full -= 1;
        put(c, at, pos, tile, attr);
        at = at.wrapping_add(if part && b.slips { 8u32.wrapping_sub(0x8000) } else { 8 });
        pos = pos.wrapping_add((b.step << 16) as u32);
    }
}

fn health_bars(c: &mut Ctx) {
    if c.rb(G + 0xcaa) == 0 {
        hiscore_name(c);
        for (f, at, x, step, flip) in [(P1, 0x168, 0xe0a0, -16, 0x20), (P2, 0x1b8, 0xe0d0, 16, 0)] {
            health_shown_step(c, f);
            let value = c.rw(f + obj::HEALTH_SHOWN) as i16;
            let pos = screen_pos(x, 0xdc) | 0x2000;
            bar(c, Bar { at, pos, step, pieces: 9, attr: 0xc, part_attr: 0xc | flip, parts: 0x1_02d2, slips: f == P1 }, value, 0xc | flip);
        }
    }
    hud_changed(c);
}

/// The shown meter follows the real one a point a frame, both ways.
fn meter_shown_step(c: &mut Ctx, f: u32) {
    let (shown, real) = (c.rb(f + obj::METER_SHOWN), c.rb(f + obj::METER));
    if shown != real {
        c.wb(f + obj::METER_SHOWN, if (shown.wrapping_sub(real) as i8) < 0 { shown.wrapping_add(1) } else { shown.wrapping_sub(1) });
    }
}

/// The SUPER letters' palette, changing every frame.
fn super_colour(c: &mut Ctx) -> u16 {
    let i = c.rb(FRAME) as u32 & 0xf;
    c.code_w(0x1_0bb6 + 2 * i)
}

fn super_meters(c: &mut Ctx) {
    for (f, at, x, step, flip, text_x, text_at) in [(P1, 0x2d0, 0xe010, 16, 0, 0xe022, 0x328), (P2, 0x2f8, 0xe160, -16, 0x20, 0xe152, 0x370)] {
        if c.rb(f + 0x3b6) != 0 || c.rb(f + 0x3bd) != 0 { continue }
        meter_shown_step(c, f);
        let value = c.rb(f + obj::METER_SHOWN) as i16;
        let attr = 0x19 | flip;
        // Unlike the health bar's, an empty meter's first piece is the plain empty one.
        let pos = screen_pos(x, 0x24) | 0x2000;
        bar(c, Bar { at, pos, step, pieces: 3, attr: 0x19, part_attr: attr, parts: 0x1_0cdc, slips: f == P1 }, if value == 0 { -1 } else { value }, attr);
        let full = c.rb(f + obj::METER) == 0x30;
        if !full {
            c.wb(f + obj::SUPER_TEXT, 0);
            c.ww(f + obj::SUPER_TEXT + 1, 0);
        }
        let colour = super_colour(c);
        super_text(c, f, colour, screen_pos(text_x, if full { 0x23 } else { 0 }), text_at);
    }
    hud_changed(c);
}

/// The word SUPER over a full meter: its letters fly in one by one (state 0), it bounces
/// (2), then stays (4). With it, four objects that flicker below.
fn super_text(c: &mut Ctx, f: u32, colour: u16, pos: u32, at: u32) {
    let state = f + obj::SUPER_TEXT;
    let count = state + 1;
    let mut below = 0;
    let mut which = c.rb(state);
    if which == 0 {
        let n = c.rb(count).wrapping_add(1);
        c.wb(count, n);
        if (n as i8) < 0xf {
            super_letters(c, n as u16 * 2, pos, colour, at);
        } else {
            c.wb(state, 2);
            c.wb(count, 0);
            c.wb(count + 1, 0x10);
            which = 2;
        }
    }
    if which == 2 {
        let n = c.rb(count + 1).wrapping_sub(1);
        c.wb(count + 1, n);
        if n == 0 {
            let s = c.rb(state).wrapping_add(2);
            c.wb(state, s);
            c.ww(count, 0);
        }
        let by = c.code_w(0x1_099e + 2 * n as u32);
        super_letters(c, 0x20, pos_left(pos, by), colour, at);
    } else if which == 4 {
        let n = c.rw(count).wrapping_add(1) & 0x7f;
        c.ww(count, n);
        super_letters(c, 0x20, pos, colour, at);
        if c.rb(f + obj::METER) == 0x30 && c.rb(FRAME) & 1 == 0 { below = 0x29 }
    }
    let (x, at) = if f & 0xffff == P1 & 0xffff { (0xe026, 0x350) } else { (0xe156, 0x398) };
    let wobble = (c.rb(FRAME) >> 1 & 1) as u16;
    let pos = screen_pos(x + wobble, below);
    for (i, by) in [0x20, 0x10, 0, 0xfff0].into_iter().enumerate() {
        super_digit(c, f, 2 * i as u16, pos_left(pos, by), at + 8 * i as u32);
    }
}

fn super_digit(c: &mut Ctx, f: u32, i: u16, pos: u32, at: u32) {
    let step = (c.rw(f + obj::SUPER_TEXT + 1) & !7).wrapping_add(i);
    let tile = c.code_w((0x1_0a82 + step as i16 as i32) as u32);
    put(c, at, pos, tile, 0x15);
}

/// S U P E R, each letter with its own way in; `step` is how far they are.
fn super_letters(c: &mut Ctx, step: u16, pos: u32, colour: u16, at: u32) {
    for (i, tile) in [0x80d3, 0x80d5, 0x80d0, 0x80c5, 0x80d2].into_iter().enumerate() {
        let by = c.rw((0x1_0bfc + 0x28 * i as i32 + step as i16 as i32) as u32);
        put(c, at + 8 * i as u32, pos_left(pos, by), tile, colour);
    }
}
