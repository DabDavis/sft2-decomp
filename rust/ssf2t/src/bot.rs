//! Scripted play: coins, start, then random buttons for player 1 (and 2, if asked).
use crate::board::input::*;

pub struct Bot {
    rnd: u64,
    two: bool,
    words: [u16; 3],
}

impl Bot {
    pub fn new(seed: u64, two: bool) -> Bot {
        Bot { rnd: seed << 16 | 0x5eed, two, words: [0xffff; 3] }
    }
    /// The inputs for a frame, counted from power-on.
    pub fn inputs(&mut self, frame: u64) -> [u16; 3] {
        let s = frame.saturating_sub(900);
        let mut sys = 0xffff;
        if s > 0 && s % 2000 < 200 && s % 40 < 6 { sys &= !(COIN1 | if self.two { COIN2 } else { 0 }) }
        if s > 220 && s % 200 < 6 { sys &= !START1 }
        if self.two && s > 320 && s % 200 < 6 { sys &= !START2 }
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
}
