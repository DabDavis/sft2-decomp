//! The picture: three tile layers and the objects, as MAME's CPS2 driver draws them.
//!
//! The screen is drawn in bands. A raster interrupt first draws what is above it with the
//! registers as they were, the rest follows at vertical blank.
use crate::board::be;

pub const WIDTH: usize = 384;
pub const HEIGHT: usize = 224;
/// The first visible column and scanline.
const LEFT: usize = 64;
const TOP: usize = 16;
/// Pen of the background: always black.
const BLACK: u16 = 0xc00;

/// CPS-A registers (800100), as word numbers.
pub mod a {
    /// Scroll 1's base; scroll 2 and 3 follow.
    pub const SCROLL_BASE: usize = 1;
    pub const OTHER_BASE: usize = 4;
    pub const PALETTE_BASE: usize = 5;
    /// Scroll 1's X, then its Y, then the same for scroll 2 and 3.
    pub const SCROLL: usize = 6;
    pub const LINE_OFFSET: usize = 0x10;
    /// Bit 0: line scroll on scroll 2. 2, 3: scroll 2, 3 on. 15: flip the screen (not done here).
    pub const CONTROL: usize = 0x11;
}
/// CPS-B registers (800140).
pub mod b {
    /// Bits 1-3: layers on. From bit 6, two bits each: the layers from back to front.
    pub const LAYERS: usize = 0x13;
    /// Palette pages to copy, one bit each.
    pub const PALETTE: usize = 0x18;
}

/// What the picture is made from, lent by the board.
pub struct Source<'a> {
    pub ram: &'a [u8],
    pub objects: &'a [u8],
    pub output: &'a [u16; 8],
    pub cps_a: &'a [u16; 32],
    pub cps_b: &'a [u16; 32],
}

pub struct Video {
    /// One byte per pixel. Tiles of 8 and 16 are 16 pixels wide here, tiles of 32 are 32.
    gfx: Vec<u8>,
    /// 00RRGGBB for each pen, 32 palettes of 16 each for objects and scroll 1-3 (and 2 pages more).
    pub palette: Vec<u32>,
    /// Pens being drawn, 384 x 224.
    pub pens: Vec<u16>,
    /// Which layers covered a pixel (bits 0-2, back to front); 31 once an object did.
    cover: Vec<u8>,
    next_line: usize,
    /// The last finished picture, 00RRGGBB.
    pub frame: Vec<u32>,
    /// Finished pictures so far.
    pub frames: u64,
}

/// Where a layer's memory starts: registers hold address bits 8-23.
fn base(reg: u16, align: usize) -> usize {
    (reg as usize) << 8 & 0x3_ffff & !(align - 1)
}
fn word(m: &[u8], i: usize) -> u16 {
    if i + 1 < m.len() { be(m, i) } else { 0 }
}

impl Video {
    /// `path` is the file tools/gfx.py makes.
    pub fn load(path: &str) -> std::io::Result<Video> {
        let raw = std::fs::read(path).map_err(|e| std::io::Error::new(e.kind(), format!("{path}: {e}")))?;
        if raw.len() != 0x100_0000 {
            return Err(std::io::Error::other(format!("{path}: {} bytes, expected 16 MB", raw.len())));
        }
        let mut gfx = Vec::with_capacity(raw.len() * 2);
        for p in raw.chunks_exact(4) {
            for x in (0..8).rev() {
                gfx.push(p[0] >> x & 1 | (p[1] >> x & 1) << 1 | (p[2] >> x & 1) << 2 | (p[3] >> x & 1) << 3);
            }
        }
        Ok(Video {
            gfx,
            palette: vec![0; BLACK as usize + 1],
            pens: vec![BLACK; WIDTH * HEIGHT],
            cover: vec![0; WIDTH * HEIGHT],
            next_line: 0,
            frame: vec![0; WIDTH * HEIGHT],
            frames: 0,
        })
    }

    /// The board copies the palette when the game writes the palette base register.
    /// Pages switched off are skipped in memory too, except before the first copied one.
    pub fn copy_palette(&mut self, s: &Source) {
        let mut at = base(s.cps_a[a::PALETTE_BASE], 0x400);
        let mut copied = false;
        for page in 0..6 {
            if s.cps_b[b::PALETTE] >> page & 1 != 0 {
                for i in 0..0x200 {
                    let v = word(s.ram, at + 2 * i) as u32;
                    // The top four bits are brightness, from a third to full.
                    let bright = 0xf + (v >> 12) * 2;
                    let c = |shift: u32| (v >> shift & 0xf) * 0x11 * bright / 0x2d;
                    self.palette[0x200 * page + i] = c(8) << 16 | c(4) << 8 | c(0);
                }
                copied = true;
            }
            if copied { at += 0x400 }
        }
    }

    /// Draws the scanlines not drawn yet, up to and including `last`.
    pub fn draw_to(&mut self, s: &Source, last: usize) {
        let (from, to) = (self.next_line.max(TOP), (last + 1).min(TOP + HEIGHT));
        self.next_line = self.next_line.max(last + 1);
        if from >= to { return }
        let rows = (from - TOP) * WIDTH..(to - TOP) * WIDTH;
        self.pens[rows.clone()].fill(BLACK);
        self.cover[rows].fill(0);
        let control = s.cps_b[b::LAYERS];
        let pri = |l: usize| s.output[2] >> (4 * l) & 0xf;
        // Layer 0 stands for the CPS1's objects, which this board does not have.
        let mut order = [0, 1, 2, 3].map(|i| (control >> (6 + 2 * i) & 3) as usize);
        let mut pris = order.map(pri);
        for i in 0..3 {
            if order[i] == 0 {
                order[i] = order[i + 1];
                order[i + 1] = 0;
                pris[i] = pris[i + 1];
            }
        }
        for (i, &layer) in order[..3].iter().enumerate() {
            let video = s.cps_a[a::CONTROL];
            let on = control >> layer & 1 != 0 && (layer == 1 || video >> layer & 1 != 0);
            if layer != 0 && on { self.layer(s, layer, 1 << i, from, to) }
        }
        self.objects(s, &masks(pris[0], pris[1], pris[2]), from, to);
    }

    /// Vertical blank: finishes the picture. Colours are those of the moment, as in MAME.
    pub fn finish(&mut self, s: &Source) {
        self.draw_to(s, TOP + HEIGHT - 1);
        for (f, &p) in self.frame.iter_mut().zip(&self.pens) { *f = self.palette[p as usize] }
        self.next_line = 0;
        self.frames += 1;
    }

    /// Layers 1-3 have 64 x 64 tiles of 8, 16 and 32 pixels.
    fn layer(&mut self, s: &Source, layer: usize, bit: u8, from: usize, to: usize) {
        let shift = 2 + layer;
        let (size, span) = (1 << shift, 64 << shift);
        // Tiles lie in columns of 32, 16 or 8; the four (or two) blocks of rows follow each other.
        let col_bits = 6 - layer;
        let map = base(s.cps_a[a::SCROLL_BASE + layer - 1], 0x4000);
        let sx = s.cps_a[a::SCROLL + 2 * layer - 2] as usize;
        let sy = s.cps_a[a::SCROLL + 2 * layer - 1] as usize;
        let lines = layer == 2 && s.cps_a[a::CONTROL] & 1 != 0;
        let other = base(s.cps_a[a::OTHER_BASE], 0x800);
        for line in from..to {
            let mut x0 = sx + LEFT;
            if lines { x0 += word(s.ram, other + 2 * (line + s.cps_a[a::LINE_OFFSET] as usize & 0x3ff)) as usize }
            let y = line + sy & (span - 1);
            let row = y >> shift;
            let out = (line - TOP) * WIDTH;
            let mut x = 0;
            while x < WIDTH {
                let tx = x0 + x & (span - 1);
                let (col, px) = (tx >> shift, tx & (size - 1));
                let i = (row & (1 << col_bits) - 1) + (col << col_bits) + (row >> col_bits << (col_bits + 6));
                let code = word(s.ram, map + 4 * i) as usize;
                let attr = word(s.ram, map + 4 * i + 2) as usize;
                let py = if attr & 0x40 != 0 { size - 1 - (y & (size - 1)) } else { y & (size - 1) };
                let g = match layer {
                    // Odd columns use the right half of a tile 16 wide.
                    1 => (code + 0x2_0000) * 128 + py * 16 + (col & 1) * 8,
                    2 => (code + 0x1_0000) * 256 + py * 16,
                    _ => ((code & 0x3fff) + 0x4000) * 1024 + py * 32,
                };
                let pen = ((attr & 0x1f) + 0x20 * layer) as u16 * 16;
                let flip = if attr & 0x20 != 0 { size - 1 } else { 0 };
                let n = (size - px).min(WIDTH - x);
                let src = &self.gfx[g..g + size];
                for k in 0..n {
                    let c = src[(px + k) ^ flip];
                    if c != 15 {
                        self.pens[out + x + k] = pen + c as u16;
                        self.cover[out + x + k] |= bit;
                    }
                }
                x += n;
            }
        }
    }

    /// The last object is in front. An object hidden by a layer still hides the objects behind it.
    fn objects(&mut self, s: &Source, masks: &[u32; 8], from: usize, to: usize) {
        let list = s.objects;
        let end = list.chunks_exact(8).position(|o| be(o, 2) >= 0x8000 || be(o, 6) >= 0xff00).unwrap_or(list.len() / 8);
        let (ox, oy) = (s.output[4] as usize, s.output[5] as usize);
        for o in list[..end * 8].chunks_exact(8).rev() {
            let (mut x, mut y, attr) = (be(o, 0) as usize, be(o, 2) as usize, be(o, 6) as usize);
            let mask = masks[x >> 13];
            let code = be(o, 4) as usize + ((y & 0x6000) << 3);
            if attr & 0x80 == 0 {
                x = x.wrapping_sub(ox);
                y = y.wrapping_sub(oy);
            }
            x = x.wrapping_add(64);
            y = y.wrapping_add(16);
            let (nx, ny) = ((attr >> 8 & 0xf) + 1, (attr >> 12) + 1);
            let (fx, fy) = (attr & 0x20 != 0, attr & 0x40 != 0);
            let pen = (attr & 0x1f) as u16 * 16;
            for j in 0..ny {
                let ty = y.wrapping_add(16 * j) & 0x3ff;
                if ty >= to || ty + 16 <= from { continue }
                let row = 16 * if fy { ny - 1 - j } else { j };
                for i in 0..nx {
                    let tx = x.wrapping_add(16 * i) & 0x3ff;
                    if tx >= LEFT + WIDTH || tx + 16 <= LEFT { continue }
                    let t = match (fx, fy) {
                        // Only here the column wraps inside its row of 16 tiles.
                        (false, false) => (code & !0xf) + (code + i & 0xf) + row,
                        (false, true) => code + i + row,
                        _ => code + nx - 1 - i + row,
                    } & 0x1_ffff;
                    for l in ty.max(from)..(ty + 16).min(to) {
                        let py = if fy { 15 - (l - ty) } else { l - ty };
                        let src = &self.gfx[t * 256 + py * 16..][..16];
                        for sx in tx.max(LEFT)..(tx + 16).min(LEFT + WIDTH) {
                            let c = src[if fx { 15 - (sx - tx) } else { sx - tx }];
                            if c == 15 { continue }
                            let at = (l - TOP) * WIDTH + sx - LEFT;
                            if mask >> self.cover[at] & 1 == 0 { self.pens[at] = pen + c as u16 }
                            self.cover[at] = 31;
                        }
                    }
                }
            }
        }
    }
}

/// For each object priority, the covers (as bit numbers) that hide it, given the priorities
/// of the three layers from back to front.
fn masks(p0: u16, p1: u16, p2: u16) -> [u32; 8] {
    let (mut m0, mut m1) = (0xaa, 0xcc);
    if p0 > p1 { m0 &= !0x88 }
    if p0 > p2 { m0 &= !0xa0 }
    if p1 > p2 { m1 &= !0xc0 }
    let mut m = [0xff; 8];
    for i in 1..8 {
        let k = i as u16;
        let (a, b, c) = (k <= p0, k <= p1, k <= p2);
        m[i] = if a && b && c { 0xfe } else { m0 * a as u32 | m1 * b as u32 | 0xf0 * c as u32 };
    }
    // Nothing is drawn over an object.
    m.map(|v| v | 1 << 31)
}
