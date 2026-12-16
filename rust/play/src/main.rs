//! Super Turbo in a window. No sound yet.
//! Usage: play [ROM_PREFIX] [GFX]   (default build/ssf2xjr1 and build/gfx.bin)
//! Player 1: arrows, A S D punches, Z X C kicks, 1 start, 5 coin. Player 2: IJKL, T Y U, B N M, 2, 6. Or controllers.
//! F2 test switch, 9 service coin, P pause, Tab fast, F11 full screen, Esc quit.
//! Settings and scores are kept in ROM_PREFIX.eeprom. STATS=SECONDS prints the frame rate and quits.
mod gpu;
mod input;

use gpu::Gpu;
use input::Inputs;
use m68k::Cpu;
use ssf2t::board::{Board, LINES};
use ssf2t::video::Video;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

const FRAME: f64 = LINES as f64 * 64e-6;

fn rate(w: &Window) -> u32 {
    w.current_monitor().and_then(|m| m.refresh_rate_millihertz()).unwrap_or(0)
}

struct App {
    board: Board,
    cpu: Cpu,
    inputs: Inputs,
    window: Option<(Arc<Window>, Gpu)>,
    /// When the next frame is due, if the display does not set the pace.
    due: Instant,
    paused: bool,
    /// The display's rate in mHz, asked when the window opens or resizes.
    hz: u32,
    save: String,
    stats: Option<f64>,
    began: Instant,
    /// Pictures shown, game frames run, and the time those took.
    count: (u32, u32, Duration),
    error: Option<String>,
}

impl App {
    /// Runs to the next vertical blank.
    fn frame(&mut self) -> Result<(), String> {
        let t = Instant::now();
        self.board.inputs = self.inputs.words();
        let done = self.board.video.as_ref().unwrap().frames + 1;
        while self.board.video.as_ref().unwrap().frames < done {
            self.board.step(&mut self.cpu).map_err(|e| format!("the game stopped at {:06X}: {e:?}", self.cpu.pc))?;
        }
        self.count.1 += 1;
        self.count.2 += t.elapsed();
        Ok(())
    }

    fn redraw(&mut self) -> Result<(), String> {
        let step = Duration::from_secs_f64(FRAME);
        let now = Instant::now();
        let runs = if self.paused {
            self.due = now;
            std::thread::sleep(Duration::from_millis(10));
            0
        } else if self.inputs.keys.contains(&KeyCode::Tab) {
            self.due = now;
            8
        } else {
            // The game runs at 59.64 Hz. A 60 Hz display is close enough to run one frame
            // for each picture, which keeps motion even; others go by the clock.
            let ahead = self.due.saturating_duration_since(now);
            if now > self.due + 4 * step { self.due = now }
            if (59_000..=61_000).contains(&self.hz) && ahead < 2 * step {
                // The limit only matters when showing does not wait for the display.
                self.due = self.due.max(now - step) + step.mul_f64(0.975);
                1
            } else if ahead > Duration::ZERO {
                std::thread::sleep(ahead.min(Duration::from_millis(2)));
                0
            } else {
                self.due += step;
                1
            }
        };
        for _ in 0..runs { self.frame()? }
        if runs > 0 || self.paused {
            if let Some((_, g)) = &mut self.window {
                if g.show(&self.board.video.as_ref().unwrap().frame) { self.count.0 += 1 } else { std::thread::sleep(step) }
            }
        }
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() { return }
        let attrs = Window::default_attributes().with_title("Super Street Fighter II Turbo").with_inner_size(LogicalSize::new(896, 672));
        let made = el.create_window(attrs).map_err(|e| e.to_string()).map(Arc::new).and_then(|w| Ok((w.clone(), Gpu::new(w)?)));
        match made {
            Ok(w) => {
                println!("drawing on {}", w.1.name);
                w.0.request_redraw();
                self.hz = rate(&w.0);
                self.window = Some(w);
                (self.due, self.began) = (Instant::now(), Instant::now());
            }
            Err(e) => {
                self.error = Some(format!("no window: {e}"));
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((window, gpu)) = &mut self.window else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                gpu.resize(s.width, s.height);
                self.hz = rate(window);
            }
            WindowEvent::Focused(false) => self.inputs.keys.clear(),
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(k) = event.physical_key else { return };
                if event.state == ElementState::Released {
                    self.inputs.keys.remove(&k);
                } else if self.inputs.keys.insert(k) && !event.repeat {
                    match k {
                        KeyCode::Escape => el.exit(),
                        KeyCode::KeyP => self.paused = !self.paused,
                        KeyCode::F11 => window.set_fullscreen(window.fullscreen().is_none().then_some(Fullscreen::Borderless(None))),
                        _ => {}
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                window.request_redraw();
                if let Err(e) = self.redraw() {
                    self.error = Some(e);
                    el.exit();
                }
                if self.stats.is_some_and(|s| self.began.elapsed().as_secs_f64() > s) { el.exit() }
            }
            _ => {}
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let prefix = a.first().map_or("build/ssf2xjr1", |s| s);
    let gfx = a.get(1).map_or("build/gfx.bin", |s| s);
    let die = |e: String| -> ! {
        eprintln!("{e}");
        std::process::exit(1)
    };
    let mut board = Board::load(prefix).unwrap_or_else(|e| die(e.to_string()));
    board.video = Some(Video::load(gfx).unwrap_or_else(|e| die(e.to_string())));
    let save = format!("{prefix}.eeprom");
    if let Ok(v) = std::fs::read(&save) {
        for (w, b) in board.eeprom.words.iter_mut().zip(v.chunks_exact(2)) { *w = u16::from_be_bytes([b[0], b[1]]) }
    }
    let mut cpu = Cpu::new();
    cpu.reset(&mut board);
    let now = Instant::now();
    let stats = std::env::var("STATS").ok().and_then(|s| s.parse().ok());
    let mut app = App { board, cpu, inputs: Inputs::new(), window: None, due: now, paused: false, hz: 0, save, stats, began: now, count: Default::default(), error: None };
    let el = EventLoop::new().unwrap_or_else(|e| die(e.to_string()));
    el.set_control_flow(ControlFlow::Wait);
    let ran = el.run_app(&mut app);
    let bytes: Vec<u8> = app.board.eeprom.words.iter().flat_map(|w| w.to_be_bytes()).collect();
    if let Err(e) = std::fs::write(&app.save, bytes) { eprintln!("{}: {e}", app.save) }
    if app.stats.is_some() {
        let (shown, frames, busy) = app.count;
        let s = app.began.elapsed().as_secs_f64();
        println!("{shown} pictures and {frames} frames in {s:.1} s: {:.2} frames a second, {:.2} ms of work each", frames as f64 / s, busy.as_secs_f64() * 1e3 / frames.max(1) as f64);
    }
    if let Some(e) = app.error { die(e) }
    if let Err(e) = ran { die(e.to_string()) }
}
