//! Objects: animation, movement, where they are on the screen, and boxes.
use super::{vars::{obj::*, *}, *};

entries! {
    0x002ed0 => anim_set(0) |c| { let (o, a) = (c.a(6), c.a(0)); anim_set(c, o, a) };
    0x002ee2 => anim_step(D1) |c| { let o = c.a(6); if let Some(a) = anim_step(c, o) { c.set_a(0, a) } };
    0x002f68 => move_by_speed(D0) |c| { let o = c.a(6); move_by_speed(c, o) };
    0x003036 => list_if_visible(D0 | D1 | A0 | A1) |c| { let o = c.a(6); list_if_visible(c, o) };
    0x00311e => world_pos(A1) |c| {
        let o = c.a(6);
        let (x, y, camera) = world_pos(c, o);
        c.set_d(0, x as u32);
        c.set_dw(1, y);
        c.set_a(0, camera);
    };
    0x0031ec => list_add_8(D0 | D1 | A0) |c| { let o = c.a(6); list_add(c, o, 0x1582, 0x154d) };
    0x0041d2 => in_reach(D1 | D4 | D5 | A1 | ZF) |c| {
        let (me, it, i) = (c.a(6), c.a(0), c.d(6) as u8);
        let v = in_reach(c, me, it, i);
        c.set_d(0, v as u32);
        c.set_z(!v);
    };
    0x0042b6 => defence_level(D0 | D1 | D2 | A0) |c| { let f = c.a(6); defence_level(c, f) };
    0x0043f4 => stay_on_screen(D0 | D1 | D2 | D3 | A4) |c| { let f = c.a(6); stay_on_screen(c, f) };
    0x0054e2 => far_from_layer3(ZF) |c| { let o = c.a(6); let v = far_from_layer3(c, o); c.set_d(1, v as u32); c.set_z(!v) };
    0x077e72 => fighter_timers(D0) |c| { let f = c.a(6); fighter_timers(c, f) };
    0x0780a2 => front_fighter(D0 | D1 | A0) front_fighter;
    0x0780fc => face_each_other(D0 | D2) face_each_other;
    0x07813e => moved_since(0) |c| { let o = c.a(6); let v = moved_since(c, o); c.set_d(0, v) };
    0x078180 => gap_to(D0 | D1) |c| { let (a, b) = (c.a(0), c.a(1)); gap_to(c, a, b) };
    0x07d94a => move_timers(D0 | A0 | A1) |c| { let f = c.a(6); move_timers(c, f) };
    0x0b97c2 => shadow_follow(D0 | A0 | A3) |c| { let (o, f) = (c.a(6), c.a(4)); shadow_follow(c, o, f) };
    0x0bf534 => attack_box(D1 | ZF) |c| { let o = c.a(6); box_entry(c, o, 0xc, 6, 4, 3) };
    0x0bf558 => head_box(D1 | ZF) |c| { let o = c.a(2); box_entry(c, o, 8, 0, 2, 4) };
    0x0bf568 => body_box(D1 | ZF) |c| { let o = c.a(2); box_entry(c, o, 9, 2, 2, 4) };
    0x0bf578 => leg_box(D1 | ZF) |c| { let o = c.a(2); box_entry(c, o, 0xa, 4, 2, 4) };
    0x0bf588 => push_box(D1 | ZF) |c| { let o = c.a(2); box_entry(c, o, 0xd, 8, 2, 4) };
    0x0bf5ae => attack_overlap(D0 | D1 | D5 | D6 | ZF) |c| {
        // An attack box may have another x for this, marked by its sign.
        let v = c.rb(c.a(3) + 5);
        let x = if v & 0x80 != 0 { (v as u16).wrapping_neg() } else { sx(c.rb(c.a(3))) };
        overlap_entry(c, x)
    };
    0x0bf5ba => overlap(D0 | D1 | D5 | D6 | ZF) |c| { let x = sx(c.rb(c.a(3))); overlap_entry(c, x) };
    0x0c6a18 => obj_list_end(D0 | D6 | D7 | A0 | A1) |c| { let (a, n) = (c.a(0), c.dw(7)); obj_list_end(c, a, n) };
    0x0c7400 => screen_xy(A3) |c| {
        let o = c.a(1);
        let (x, y) = screen_xy(c, o);
        c.set_d(0, x as u32);
        c.set_dw(1, y);
    };
    0x0c74cc => tile_layout(D4 | D5) |c| { let n = c.dw(4); let a = tile_layout(c, n); c.set_a(3, a) };
}

fn sx(v: u8) -> u16 {
    v as i8 as u16
}
/// An address plus a signed word offset.
fn off(a: u32, by: u16) -> u32 {
    a.wrapping_add(by as i16 as u32)
}

/// Starts the animation at `a`: its first frame's time and flags.
fn anim_set(c: &mut Ctx, o: u32, a: u32) {
    c.wl(o + ANIM, a);
    let v = c.rw(a);
    c.ww(o + FRAME_TIME, v);
    let v = c.rw(a + 2);
    c.ww(o + FRAME_FLAGS, v);
}

/// Counts the frame down. At its end the next one, 18 hex bytes on, or where the last one's
/// pointer leads (bit 15 of the flags): its address.
fn anim_step(c: &mut Ctx, o: u32) -> Option<u32> {
    let t = c.rw(o + FRAME_TIME).wrapping_sub(1);
    c.ww(o + FRAME_TIME, t);
    if t != 0 { return None }
    let a = c.rl(o + ANIM);
    let last = c.rw(a + 2) & 0x8000 != 0;
    let next = if last { c.rl(a + 0x18) } else { a + 0x18 };
    anim_set(c, o, next);
    Some(next)
}

/// Speeds are in 1/256 pixels.
fn move_by_speed(c: &mut Ctx, o: u32) {
    for (pos, speed) in [(X, SPEED_X), (Y, SPEED_Y)] {
        let v = c.rw(o + speed) as i16 as i32 as u32;
        let p = c.rl(o + pos).wrapping_add(v << 8);
        c.wl(o + pos, p);
    }
}

/// How far line scroll moves the floor line an object stands on.
fn floor_shift(c: &mut Ctx, depth: u16) -> u16 {
    let table = c.rl(LINE_SCROLL);
    let i = 0x800u16.wrapping_sub(depth.wrapping_add(1).wrapping_mul(2));
    c.rw(off(table, i)).wrapping_sub(0xc0)
}

/// An object's place in the world as its layer sees it, and that layer's camera.
fn world_pos(c: &mut Ctx, o: u32) -> (u16, u16, u32) {
    let layer = c.rb(o + LAYER) as u32;
    let mut x = c.rw(o + X);
    let camera = if layer != 0 {
        c.rl(0x316e + 2 * layer)
    } else {
        let depth = c.rw(o + DEPTH);
        if depth != 0 { x = x.wrapping_sub(floor_shift(c, depth)) }
        c.a(5).wrapping_add(CAMERA2 - G)
    };
    c.ww(o + WORLD_X, x);
    (x, c.rw(o + Y), camera)
}

/// Marks an object near the screen as shown and puts it on the list of its kind.
fn list_if_visible(c: &mut Ctx, o: u32) {
    if c.rb(o) == 0 { return }
    c.wb(o + SHOWN, 0);
    let (x, y, camera) = world_pos(c, o);
    let x = x.wrapping_sub(c.rw(camera + X)).wrapping_add(0x40);
    if x > 0x200 { return }
    let y = y.wrapping_sub(c.rw(camera + Y)).wrapping_add(0x40);
    if y > 0x180 { return }
    c.wb(o + SHOWN, 1);
    match c.rb(o + KIND) {
        4 => list_add(c, o, 0x156a, 0x1546),
        6 => list_add(c, o, 0x1574, 0x1549),
        8 => list_add(c, o, 0x1582, 0x154d),
        _ => {}
    }
}

/// Lists grow downwards: the pointers to their ends are at `ends`, their lengths at `counts`.
fn list_add(c: &mut Ctx, o: u32, ends: u32, counts: u32) {
    let list = c.rb(o + LIST) as u32;
    let end = c.rw(G + ends + list).wrapping_sub(2);
    c.ww(0xff_0000 | end as u32, o as u16);
    c.ww(G + ends + list, end);
    let n = c.rb(G + counts + list / 2).wrapping_add(1);
    c.wb(G + counts + list / 2, n);
}

/// Is `it` near enough for move `i` of fighter `me`, and facing them?
fn in_reach(c: &mut Ctx, me: u32, it: u32, i: u8) -> bool {
    let x = c.rw(me + X);
    let other = c.rw(it + X);
    let near = c.rw(me + WIDTH).wrapping_add(0x10);
    if (x.wrapping_sub(other) as i16).unsigned_abs() < near { return true }
    let who = if c.rb(me + 0x3bd) != 0 { 0x10 } else { c.rb(me + CHARACTER) as u32 };
    let table = c.rl(0x24_eb2c + 4 * who);
    let reach = c.rw(table + 2 * i as u32);
    let facing = c.rb(it + FLIP);
    let mut edge = if c.rb(it + KIND) == 0 { c.rw(it + WIDTH) } else { 0 };
    if facing == 0 { edge = edge.wrapping_neg() }
    let d = x.wrapping_sub(edge.wrapping_add(other)) as i16;
    reach >= d.unsigned_abs() && facing == (d >= 0) as u8
}

/// How much is taken off damage, 0-7: by health left, and no more than the fight's level allows.
fn defence_level(c: &mut Ctx, f: u32) {
    if c.rb(G + 0xd68) != 0 || c.rb(G + 0x317) != 0 { return c.ww(f + 0x1d6, 7) }
    let health = c.rw(f + HEALTH) as i16;
    let by_health = if health < 0 { 0 } else { sx(c.rb(0x24_0000 + health.min(0x90) as u32)) };
    let level = c.rb(G + 0xdce);
    let most = [0x10, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80].iter().filter(|&&l| level >= l).count() as u16;
    c.ww(f + 0x1d6, by_health.min(most));
}

/// Keeps a fighter between the screen edges, and whoever they hold with them.
fn stay_on_screen(c: &mut Ctx, f: u32) {
    if c.rb(f + 0x19d) != 0 { return }
    c.wb(f + AT_WALL, 0);
    if c.rb(f + 0x1f5) != 0 { return }
    let width = c.rw(f + WIDTH);
    let camera = c.rw(CAMERA2 + X);
    // Some moves count from another point than the fighter's own.
    let mut lead = 0;
    if c.rb(f + 0x2a7) != 0 {
        lead = c.rw(f + 0x2aa);
        if c.rb(f + FLIP) == 0 { lead = lead.wrapping_neg() }
    }
    let x = c.rw(f + X).wrapping_add(lead);
    let (left, right) = (camera.wrapping_add(width), camera.wrapping_add(0x180u16.wrapping_sub(width)));
    for (beyond, edge, wall) in [(left as i16 >= x as i16, left, 1), (right as i16 <= x as i16, right, 2)] {
        if !beyond { continue }
        c.wb(f + AT_WALL, wall);
        let by = edge.wrapping_sub(c.rw(f + X));
        c.ww(f + X, edge.wrapping_sub(lead));
        if c.rb(f + THROWING) != 0 {
            let held = off(0, c.rw(f + OTHER)) + X;
            let v = c.rw(held).wrapping_add(by);
            c.ww(held, v);
        }
    }
}

/// Further than 80 hex pixels outside the screen, seen from scroll 3.
fn far_from_layer3(c: &mut Ctx, o: u32) -> bool {
    let x = c.rw(o + X).wrapping_sub(c.rw(CAMERA3 + X)).wrapping_add(0x80);
    let y = c.rw(o + Y).wrapping_sub(c.rw(CAMERA3 + Y)).wrapping_add(0x80);
    x > 0x280 || y > 0x200
}

fn count_down(c: &mut Ctx, a: u32) {
    let v = c.rb(a);
    if v != 0 { c.wb(a, v - 1) }
}

fn fighter_timers(c: &mut Ctx, f: u32) {
    let stuck = if c.rb(f + 0x38e) == 0 {
        let on = c.rb(G + 0x317) != 0 || c.rb(G + 0xd68) != 0;
        if on && c.rw(f + HEALTH_LAST) != c.rw(f + HEALTH) { c.wb(G + 0xdf2, 0) }
        on
    } else {
        count_down(c, f + 0x1a1);
        c.rb(G + 0xd68) != 0
    };
    // In these modes damage is taken back, but for one point that comes and goes.
    let last = c.rw(f + HEALTH_LAST);
    if stuck && last != c.rw(f + HEALTH) { c.ww(f + HEALTH, last ^ 1) }
    for t in [0x280, 0x14b, 0x143] { count_down(c, f + t) }
    let t = c.rw(f + 0x5c).saturating_sub(1);
    c.ww(f + 0x5c, t);
    if t == 0 { c.ww(f + 0x5e, 0) }
    let t = c.rw(f + 0x1f2).saturating_sub(1);
    c.ww(f + 0x1f2, t);
    count_down(c, f + 0x1ef);
}

/// Who is drawn in front (0 player 1): the higher frame priority, else as it was.
fn front_fighter(c: &mut Ctx) {
    let (front, last) = (G + 0x2f5, G + 0xddf);
    if c.rb(G + 0xd60) != 0 {
        let v = (c.rb(P1 + CHARACTER) != 3) as u8;
        return c.wb(front, v);
    }
    let mut v = 0;
    if c.rb(P1) != 0 && c.rb(P2) != 0 {
        let [a, b] = [P1, P2].map(|f| {
            let anim = c.rl(f + ANIM);
            c.rb(anim + 0xf)
        });
        if a == b {
            let v = c.rb(last);
            return c.wb(front, v);
        }
        v = (a < b) as u8;
    }
    c.wb(front, v);
    c.wb(last, v);
}

/// Which way each fighter should look, unless they are within 18 hex pixels.
fn face_each_other(c: &mut Ctx) {
    let d = c.rw(P2 + X).wrapping_sub(c.rw(P1 + X));
    if d.wrapping_add(0x18) <= 0x30 { return }
    let right = d & 0x8000 == 0;
    c.wb(P1 + FACE_RIGHT, right as u8);
    c.wb(P2 + FACE_RIGHT, !right as u8);
}

/// How far an object has come since its position was last noted.
fn moved_since(c: &mut Ctx, o: u32) -> u32 {
    let mut d = 0;
    for (pos, noted, to) in [(X, 0x1cc, 0x1c4), (Y, 0x1d0, 0x1c8)] {
        d = c.rl(o + pos).wrapping_sub(c.rl(o + noted));
        c.wl(o + to, d);
    }
    d
}

/// The room between fighter `a` and the edge of `b`, not below 0.
fn gap_to(c: &mut Ctx, a: u32, b: u32) {
    let d = c.rw(b + X).wrapping_sub(c.rw(a + X)) as i16;
    let gap = (d.unsigned_abs()).wrapping_sub(c.rw(b + WIDTH)) as i16;
    c.ww(a + GAP, gap.max(0) as u16);
}

fn move_timers(c: &mut Ctx, f: u32) {
    for i in 0..16 { count_down(c, f + 0x241 + i) }
}

/// The shadow `o` under fighter `f`, with the picture their frame asks for.
fn shadow_follow(c: &mut Ctx, o: u32, f: u32) {
    if c.rb(o + STATE) == 0 {
        c.wb(o + STATE, 2);
        c.wb(o, 1);
        let v = c.rb(f + PLAYER2);
        c.wb(o + 0x1e, v);
    }
    if c.rb(f) == 0 { return c.wb(o + SHOWN, 0) }
    c.wb(o + SHOWN, 1);
    let x = c.rw(f + X);
    c.ww(o + X, x);
    c.ww(o + Y, 0x28);
    let flip = c.rb(f + FLIP);
    c.wb(o + FLIP, flip);
    let frame = c.rl(f + ANIM);
    let size = c.rb(frame + 0xe) as u32;
    if size == 0 { return c.wb(o + SHOWN, 0) }
    let table = 0xb_982a;
    let at = c.rw(table + 2 * size);
    anim_set(c, o, off(table, at));
}

/// Finds a box of the frame an object is in: the frame's byte `field` is its number, 0 for
/// none; list `list` has them, of 1 << `shift` bytes. Address in register a`reg`, d0 and Z tell
/// if there is one.
fn box_entry(c: &mut Ctx, o: u32, field: u32, list: u32, shift: u32, reg: usize) {
    let frame = c.rl(o + ANIM);
    let n = c.rb(frame + field);
    if n == 0 {
        c.set_a(reg, frame);
        c.set_d(0, c.d(0) & !0xff);
    } else {
        let boxes = c.rl(o + BOXES);
        let at = c.rw(boxes + list);
        c.set_a(reg, off(off(boxes, at), sx(n) << shift));
        c.set_d(0, 1);
    }
    c.set_z(n == 0);
}

/// Registers of `overlap`: box a3 of object a6 against box a4 of a2. d4 and Z: they touch; d2, d3: how deep.
fn overlap_entry(c: &mut Ctx, x: u16) {
    let (o1, b1, o2, b2) = (c.a(6), c.a(3), c.a(2), c.a(4));
    let (hit, dx, dy) = overlap(c, (o1, b1, x), (o2, b2));
    c.set_dw(2, dx);
    if let Some(dy) = dy { c.set_dw(3, dy) }
    c.set_d(4, hit as u32);
    c.set_z(!hit);
}

/// Boxes are x, y (from the object, x forwards) and half width, half height. Where they were
/// is noted at BOX_AT. The depths are what would move the first box just out of the second;
/// without a touch they are only the second one's position.
fn overlap(c: &mut Ctx, (o1, b1, x1): (u32, u32, u16), (o2, b2): (u32, u32)) -> (bool, u16, Option<u16>) {
    fn depth(d: u16, reach: u16) -> Option<u16> {
        if d.wrapping_add(reach) > reach.wrapping_mul(2) { return None }
        Some(if d & 0x8000 != 0 { d.wrapping_add(reach) } else { d.wrapping_sub(reach) })
    }
    let mut x_of = |o: u32, x: u16| if c.rb(o + FLIP) != 0 { x.wrapping_neg() } else { x }.wrapping_add(c.rw(o + X));
    let x1 = x_of(o1, x1);
    let x2 = sx(c.rb(b2));
    let x2 = if c.rb(o2 + FLIP) != 0 { x2.wrapping_neg() } else { x2 }.wrapping_add(c.rw(o2 + X));
    c.ww(BOX_AT, x1);
    c.ww(BOX_AT + 4, x2);
    let reach = sx(c.rb(b1 + 2)).wrapping_add(sx(c.rb(b2 + 2)));
    let Some(dx) = depth(x1.wrapping_sub(x2), reach) else { return (false, x2, None) };
    let y1 = sx(c.rb(b1 + 1)).wrapping_add(c.rw(o1 + Y));
    let y2 = sx(c.rb(b2 + 1)).wrapping_add(c.rw(o2 + Y));
    c.ww(BOX_AT + 2, y1);
    c.ww(BOX_AT + 6, y2);
    let reach = sx(c.rb(b1 + 3)).wrapping_add(sx(c.rb(b2 + 3)));
    match depth(y1.wrapping_sub(y2), reach) {
        Some(dy) => (true, dx, Some(dy)),
        None => (false, dx, Some(y2)),
    }
}

/// Clears what is left in the object list from the last time this bank was used. Objects are
/// written from the end down: `at` is the next free place, `free` how many there are.
fn obj_list_end(c: &mut Ctx, at: u32, free: u16) {
    let bank = c.rw(OBJ_BANK) ^ (c.rb(OBJ_BANK_READY) != 0) as u16;
    let last = OBJ_COUNTS + if bank != 0 { 2 } else { 0 };
    let before = c.rw(last);
    for i in 0..free.saturating_sub(before) as u32 {
        c.wl(at.wrapping_sub(8 * i), 0);
        c.wl(at.wrapping_sub(8 * i) + 4, 0);
    }
    c.ww(last, free);
    c.wb(G + 0x38c, 0);
}

/// An object's place on the screen as object RAM counts: x from 40 hex left of it, y downwards.
fn screen_xy(c: &mut Ctx, o: u32) -> (u16, u16) {
    let layer = c.rb(o + LAYER);
    let (mut x, mut y) = (c.rw(o + X), c.rw(o + Y));
    if layer & 0x80 == 0 {
        let camera = match layer { 0 => CAMERA2, 2 => CAMERA1, _ => CAMERA3 };
        if layer == 0 {
            let depth = c.rw(o + DEPTH);
            if depth != 0 { x = x.wrapping_sub(floor_shift(c, depth)) }
        }
        x = x.wrapping_sub(c.rw(camera + X));
        y = y.wrapping_sub(c.rw(camera + Y));
        if c.rb(o + SHAKES) != 0 { y = y.wrapping_add(c.rw(SCREEN_SHAKE)) }
    }
    (x.wrapping_add(0x40), 0x100u16.wrapping_sub(y))
}

/// The list of tile offsets number `n`: 128 to a table, the tables' addresses at 0C74E4.
fn tile_layout(c: &mut Ctx, n: u16) -> u32 {
    let table = c.code_l(0xc_74e4 + ((n & 0x7f80) >> 5) as u32);
    let at = c.rw(table + 2 * (n & 0x7f) as u32);
    off(table, at)
}
