//! Keyboard and game controllers as the cabinet's sticks and buttons.
use gilrs::{Axis, Button, Gilrs};
use ssf2t::board::input::*;
use std::collections::HashSet;
use winit::keyboard::KeyCode::{self, *};

/// Up, down, left, right, LP, MP, HP, LK, MK, HK: bit 0 up.
const KEYS: [[KeyCode; 10]; 2] = [
    [ArrowUp, ArrowDown, ArrowLeft, ArrowRight, KeyA, KeyS, KeyD, KeyZ, KeyX, KeyC],
    [KeyI, KeyK, KeyJ, KeyL, KeyT, KeyY, KeyU, KeyB, KeyN, KeyM],
];
const PAD: [Button; 10] = [
    Button::DPadUp, Button::DPadDown, Button::DPadLeft, Button::DPadRight,
    Button::West, Button::North, Button::RightTrigger, Button::South, Button::East, Button::RightTrigger2,
];
const STICK: [u16; 7] = [UP, DOWN, LEFT, RIGHT, LP, MP, HP];
/// Start, coin.
const PANEL: [[KeyCode; 2]; 2] = [[Digit1, Digit5], [Digit2, Digit6]];

pub struct Inputs {
    pub keys: HashSet<KeyCode>,
    pads: Option<Gilrs>,
}

impl Inputs {
    pub fn new() -> Inputs {
        let pads = Gilrs::new().map_err(|e| eprintln!("no game controllers: {e}")).ok();
        Inputs { keys: HashSet::new(), pads }
    }

    /// The three input words, active low.
    pub fn words(&mut self) -> [u16; 3] {
        let mut on = [0u16; 2];
        let mut sys = 0;
        for p in 0..2 {
            for (i, k) in KEYS[p].iter().enumerate() { on[p] |= (self.keys.contains(k) as u16) << i }
            if self.keys.contains(&PANEL[p][0]) { sys |= START1 << p }
            if self.keys.contains(&PANEL[p][1]) { sys |= COIN1 << p }
        }
        if self.keys.contains(&F2) { sys |= TEST }
        if self.keys.contains(&Digit9) { sys |= SERVICE }
        if let Some(g) = &mut self.pads {
            while g.next_event().is_some() {}
            for (p, (_, pad)) in g.gamepads().take(2).enumerate() {
                for (i, &b) in PAD.iter().enumerate() { on[p] |= (pad.is_pressed(b) as u16) << i }
                let (x, y) = (pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY));
                on[p] |= (y > 0.5) as u16 | ((y < -0.5) as u16) << 1 | ((x < -0.5) as u16) << 2 | ((x > 0.5) as u16) << 3;
                if pad.is_pressed(Button::Start) { sys |= START1 << p }
                if pad.is_pressed(Button::Select) { sys |= COIN1 << p }
            }
        }
        let mut w = [0, 0, sys];
        for p in 0..2 {
            // A stick cannot point both ways.
            if on[p] & 3 == 3 { on[p] &= !3 }
            if on[p] & 12 == 12 { on[p] &= !12 }
            for (i, b) in STICK.iter().enumerate() { if on[p] >> i & 1 != 0 { w[0] |= b << (8 * p) } }
            let kicks = on[p] >> 7;
            if p == 0 { w[1] |= kicks } else {
                w[1] |= (kicks & 3) << 4;
                w[2] |= (kicks >> 2) << 14;
            }
        }
        w.map(|v| !v)
    }
}
