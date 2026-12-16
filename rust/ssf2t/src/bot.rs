//! Scripted play: coins, start, then random buttons for player 1 (and 2, if asked), or random moves with the stick's
//! motions for special moves, throws and supers.
use crate::board::input::*;

/// A player who makes moves: what is left of the one being made, as stick and buttons (4-6 punches, 8-10 kicks).
#[derive(Default)]
struct Moves {
    steps: Vec<(u8, u16)>,
    right: bool,
}

pub struct Bot {
    rnd: u64,
    two: bool,
    moves: Option<[Moves; 2]>,
    words: [u16; 3],
}

const R: u16 = 1;
const L: u16 = 2;
const D: u16 = 4;
const U: u16 = 8;
const PUNCHES: u16 = 0x70;
const KICKS: u16 = 0x700;

impl Bot {
    pub fn new(seed: u64, two: bool) -> Bot {
        Bot { rnd: seed << 16 | 0x5eed, two, moves: None, words: [0xffff; 3] }
    }
    /// From a number, with "v" for two players and "m" for moves after it.
    pub fn named(s: &str) -> Bot {
        let mut b = Bot::new(s.trim_end_matches(['v', 'm']).parse().expect("a seed"), s.contains('v'));
        if s.contains('m') { b.moves = Some(Default::default()) }
        b
    }
    fn next(&mut self) -> u64 {
        let r = &mut self.rnd;
        *r ^= *r << 13;
        *r ^= *r >> 7;
        *r ^= *r << 17;
        *r >> 8
    }
    /// The inputs for a frame, counted from power-on.
    pub fn inputs(&mut self, frame: u64) -> [u16; 3] {
        let s = frame.saturating_sub(900);
        let mut sys = 0xffff;
        if s > 0 && s % 2000 < 200 && s % 40 < 6 { sys &= !(COIN1 | if self.two { COIN2 } else { 0 }) }
        if s > 220 && s % 200 < 6 { sys &= !START1 }
        if self.two && s > 320 && s % 200 < 6 { sys &= !START2 }
        if self.moves.is_some() {
            self.words = [0xffff; 3];
            if s > 300 { for p in 0..1 + self.two as usize { self.play(p) } }
            self.words[2] &= sys;
            return self.words;
        }
        if s > 300 && frame % 5 == 0 {
            let r = &mut self.rnd;
            *r ^= *r << 13;
            *r ^= *r >> 7;
            *r ^= *r << 17;
            let both = if self.two { 0x7f7f } else { 0x7f };
            self.words[0] = !((*r & *r >> 16) as u16 & both);
            self.words[1] = !((*r >> 32 & *r >> 48) as u16 & if self.two { 0x37 } else { 7 });
        }
        self.words[2] = sys;
        self.words
    }
    /// One frame of player `p`.
    fn play(&mut self, p: usize) {
        if self.moves.as_ref().unwrap()[p].steps.is_empty() {
            let v = self.choose(p);
            self.moves.as_mut().unwrap()[p].steps = v;
        }
        let m = &mut self.moves.as_mut().unwrap()[p];
        let (left, now) = &mut m.steps[0];
        let mut v = *now;
        *left -= 1;
        if *left == 0 { m.steps.remove(0); }
        if !m.right && v & 3 != 0 { v ^= 3 }
        let w = &mut self.words;
        w[0] &= !((v & 0x7f) << (8 * p));
        if p == 0 {
            w[1] &= !(v >> 8 & 7);
        } else {
            w[1] &= !((v >> 8 & 3) << 4);
            if v & 0x400 != 0 { w[2] &= !0x4000 }
        }
    }
    /// The next move. Forwards is right here; the side is guessed, and kept for a while.
    fn choose(&mut self, p: usize) -> Vec<(u8, u16)> {
        let r = self.next();
        if r & 3 == 0 { self.moves.as_mut().unwrap()[p].right ^= true }
        let kick = r >> 2 & 1 != 0;
        let all = if kick { KICKS } else { PUNCHES };
        let one = if kick { 0x100 } else { 0x10 } << (r >> 3) % 3;
        // Now and then two or three buttons at once.
        let b = match r >> 5 & 15 {
            0 => all,
            1 => all & !one,
            _ => one,
        };
        let n = 1 + (r >> 9 & 3) as u8;
        let long = 70 + (r >> 11 & 15) as u8;
        let motion: &[(u8, u16)] = match (r >> 16) % 20 {
            0 | 1 => &[(0, D), (0, D | R), (0, R)],
            2 | 3 => &[(0, D), (0, D | L), (0, L)],
            4 | 5 => &[(0, R), (0, D), (0, D | R)],
            6 => &[(0, L), (0, D), (0, D | L)],
            7 => &[(0, L), (0, D | L), (0, D), (0, D | R), (0, R)],
            8 => &[(0, R), (0, D | R), (0, D), (0, D | L), (0, L)],
            // Charged moves.
            9 | 10 => &[(99, L), (0, R)],
            11 => &[(99, D | L), (0, U)],
            // Supers: twice, or with a charge before.
            12 => &[(0, D), (0, D | R), (0, R), (0, D), (0, D | R), (0, R)],
            13 => &[(99, D | L), (0, R), (0, L), (0, R)],
            14 => &[(99, D | L), (0, D | R), (0, D | L), (0, U | R)],
            // A full turn, for the big throws.
            15 => &[(0, R), (0, D | R), (0, D), (0, D | L), (0, L), (0, U | L), (0, U)],
            // Hammering a button.
            16 => {
                let stick = [0, R, D, L][(r >> 24 & 3) as usize];
                return (0..8 + (r >> 26 & 7)).flat_map(|_| [(2, b | stick), (2, stick)]).collect();
            }
            // Jumping attacks.
            17 | 18 => {
                let way = [0, R, R, L][(r >> 24 & 3) as usize];
                return vec![(4, U | way), (10 + (r >> 26 & 31) as u8, 0), (4, b), (12, 0)];
            }
            // Close by, for throws; or what there is for blocking and walking.
            _ => {
                let stick = [R, R, L, D | L][(r >> 24 & 3) as usize];
                return vec![(10 + (r >> 26 & 31) as u8, stick), (3, b | stick), (4, stick)];
            }
        };
        // Some hold the buttons for a long time first: a few moves come on letting go.
        let held = if r >> 40 & 31 == 0 { all } else { 0 };
        let mut v: Vec<_> = motion.iter().map(|&(t, s)| (if t == 99 { long } else { n }, s | held)).collect();
        let last = v.last().unwrap().1 & 15;
        if held != 0 { v.insert(0, (120, all)) }
        v.push((3, last | if held != 0 { 0 } else { b }));
        v.push((8 + (r >> 45 & 31) as u8, 0));
        v
    }
}
