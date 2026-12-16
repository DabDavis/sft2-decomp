//! 93C46 serial EEPROM, 64 words of 16 bits: the game's settings. Behaviour and busy times
//! follow MAME's eeprom_serial_93cxx_device. Times are in CPU cycles.

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Reset,
    Start,
    Command,
    Read,
    Data,
    Done,
}

pub struct Eeprom {
    pub words: [u16; 64],
    state: State,
    cs: bool,
    clk: bool,
    di: bool,
    locked: bool,
    acc: u32,
    bits: u32,
    command: u32,
    address: usize,
    shift: u32,
    busy_until: u64,
    cs_rise: u64,
}

const USEC: f64 = crate::board::CPU_HZ / 1e6;

impl Default for Eeprom {
    fn default() -> Self {
        Eeprom { words: [0xffff; 64], state: State::Reset, cs: false, clk: false, di: false, locked: true, acc: 0, bits: 0, command: 0, address: 0, shift: 0, busy_until: 0, cs_rise: 0 }
    }
}

impl Eeprom {
    /// Sets the three input pins, DI first (the order of MAME's EEPROMOUT port bits).
    pub fn write(&mut self, di: bool, clk: bool, cs: bool, now: u64) {
        self.di = di;
        if clk != self.clk {
            self.clk = clk;
            if clk { self.clock(now) }
        }
        if cs != self.cs {
            self.cs = cs;
            if !cs {
                self.state = State::Reset;
            } else if self.state == State::Reset {
                self.state = State::Start;
                self.cs_rise = now;
            }
        }
    }
    pub fn read(&self, now: u64) -> bool {
        match self.state {
            State::Read => self.shift >> 31 != 0,
            State::Start => now >= self.busy_until,
            _ => true,
        }
    }
    fn busy(&mut self, now: u64, usec: f64) {
        self.busy_until = now + (usec * USEC) as u64;
    }
    fn clock(&mut self, now: u64) {
        match self.state {
            State::Start if self.di && now >= self.busy_until && now > self.cs_rise => {
                (self.acc, self.bits) = (0, 0);
                self.state = State::Command;
            }
            State::Command => {
                self.acc = self.acc << 1 | self.di as u32;
                self.bits += 1;
                if self.bits == 8 { self.execute(now) }
            }
            State::Read => {
                self.shift = if self.bits == 0 { (self.words[self.address] as u32) << 16 } else { self.shift << 1 | 1 };
                self.bits += 1;
            }
            State::Data => {
                self.shift = self.shift << 1 | self.di as u32;
                self.bits += 1;
                if self.bits == 16 { self.store(now) }
            }
            _ => {}
        }
    }
    fn execute(&mut self, now: u64) {
        self.bits = 0;
        self.shift = 0;
        self.address = (self.acc & 63) as usize;
        // 1 write, 2 read, 3 erase; 0 is extended by the address: 4 lock, 5 write all, 6 erase all, 7 unlock
        self.command = match self.acc >> 6 { 0 => 4 + (self.acc >> 4 & 3), c => c };
        self.state = match self.command {
            2 => State::Read,
            1 | 5 => State::Data,
            3 | 6 if !self.locked => {
                if self.command == 3 { self.words[self.address] = 0xffff } else { self.words = [0xffff; 64] }
                self.busy(now, if self.command == 3 { 1000.0 } else { 8000.0 });
                State::Done
            }
            c => {
                if c == 4 { self.locked = true }
                if c == 7 { self.locked = false }
                State::Reset
            }
        };
    }
    fn store(&mut self, now: u64) {
        if self.locked {
            self.state = State::Reset;
            return;
        }
        let v = self.shift as u16;
        if self.command == 1 {
            self.words[self.address] = v;
            self.busy(now, 1750.0);
        } else {
            self.words.iter_mut().for_each(|w| *w &= v);
            self.busy(now, 8000.0);
        }
        self.state = State::Done;
    }
}
