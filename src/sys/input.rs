//! Raw input for the Input test page. The window loop (backend.rs) pushes every keyboard / mouse event here while
//! the page is open (CAPTURE), with the physical key code and scan code egui doesn't keep, and raw mouse reports
//! (one per HID report, for the polling rate). The page drains the queue each frame.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Debug)]
pub enum Ev {
    /// physical key code name ("KeyA", "ShiftLeft", "Numpad7", "PrintScreen"), scan code, down, auto-repeat
    Key { code: String, scan: u32, down: bool, repeat: bool, t: f64 },
    /// 0 left, 1 right, 2 middle, 3 back, 4 forward
    Button { b: u8, down: bool, t: f64 },
    /// wheel notches (+ = up / right)
    Wheel { dy: f32, dx: f32, t: f64 },
    /// one raw mouse report
    Raw { dx: f64, dy: f64, t: f64 },
    /// the window lost focus: whatever was held is released as far as we can tell
    Blur,
}

static CAPTURE: AtomicBool = AtomicBool::new(false);
static Q: Mutex<Vec<Ev>> = Mutex::new(Vec::new());

/// ms since the first call (all event times use this clock)
pub fn now() -> f64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

pub fn set_capture(on: bool) {
    if CAPTURE.swap(on, Ordering::Relaxed) && !on {
        Q.lock().unwrap().clear();
    }
}

pub fn capturing() -> bool {
    CAPTURE.load(Ordering::Relaxed)
}

fn push(e: Ev) {
    let mut q = Q.lock().unwrap();
    if q.len() < 50_000 {
        q.push(e);
    }
}

pub fn drain() -> Vec<Ev> {
    std::mem::take(&mut *Q.lock().unwrap())
}

pub fn key(k: &winit::keyboard::PhysicalKey, down: bool, repeat: bool) {
    if !capturing() {
        return;
    }
    use winit::platform::scancode::PhysicalKeyExtScancode;
    let code = match k {
        winit::keyboard::PhysicalKey::Code(c) => format!("{c:?}"),
        winit::keyboard::PhysicalKey::Unidentified(n) => format!("{n:?}"),
    };
    push(Ev::Key { code, scan: k.to_scancode().unwrap_or(0), down, repeat, t: now() });
}

pub fn button(b: winit::event::MouseButton, down: bool) {
    if !capturing() {
        return;
    }
    use winit::event::MouseButton as M;
    let b = match b {
        M::Left => 0,
        M::Right => 1,
        M::Middle => 2,
        M::Back => 3,
        M::Forward => 4,
        M::Other(_) => return,
    };
    push(Ev::Button { b, down, t: now() });
}

pub fn wheel(d: winit::event::MouseScrollDelta) {
    if !capturing() {
        return;
    }
    let (dx, dy) = match d {
        winit::event::MouseScrollDelta::LineDelta(x, y) => (x, y),
        winit::event::MouseScrollDelta::PixelDelta(p) => (p.x as f32 / 120.0, p.y as f32 / 120.0),
    };
    push(Ev::Wheel { dy, dx, t: now() });
}

pub fn raw(dx: f64, dy: f64) {
    if capturing() {
        push(Ev::Raw { dx, dy, t: now() });
    }
}

pub fn blur() {
    if capturing() {
        push(Ev::Blur);
    }
}
