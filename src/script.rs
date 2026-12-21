//! `--input "<steps>"` for screenshot runs: synthetic mouse and key events fed into egui, one step per frame, so
//! dragging and clicking can be tested in the hidden off-screen window. Nothing goes to Windows' real input.
//!
//! Steps, separated by `;`:  `m x,y [n]` move there (in n frames)  ·  `d` / `u` left button down / up  ·
//! `c x,y` click  ·  `r x,y` right click  ·  `k [ctrl+][shift+]Key` press a key  ·  `t text` type  ·
//! `s dy` scroll  ·  `w n` wait n frames

use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput};
use std::collections::VecDeque;
use std::sync::Mutex;

enum Step {
    Move(Pos2),
    Button(PointerButton, bool),
    Key(Key, Modifiers, bool),
    Text(String),
    Scroll(f32),
    Wait,
}

static Q: Mutex<VecDeque<Step>> = Mutex::new(VecDeque::new());
static POS: Mutex<Pos2> = Mutex::new(Pos2::ZERO);

pub fn load(s: &str) {
    let mut q = Q.lock().unwrap();
    let mut at = Pos2::ZERO;
    let xy = |a: &str| -> Option<Pos2> {
        let (x, y) = a.split_once(',')?;
        Some(Pos2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
    };
    for step in s.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (cmd, rest) = step.split_once(' ').unwrap_or((step, ""));
        let mut args = rest.split_whitespace();
        match cmd {
            "m" => {
                let Some(to) = args.next().and_then(xy) else { continue };
                let n: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(1).max(1);
                for i in 1..=n {
                    q.push_back(Step::Move(at + (to - at) * (i as f32 / n as f32)));
                }
                at = to;
            }
            "d" | "u" => q.push_back(Step::Button(PointerButton::Primary, cmd == "d")),
            "c" | "r" => {
                if let Some(to) = args.next().and_then(xy) {
                    q.push_back(Step::Move(to));
                    at = to;
                }
                let b = if cmd == "c" { PointerButton::Primary } else { PointerButton::Secondary };
                q.push_back(Step::Button(b, true));
                q.push_back(Step::Button(b, false));
            }
            "k" => {
                let mut m = Modifiers::NONE;
                let mut key = None;
                for part in rest.split('+') {
                    match part.trim().to_ascii_lowercase().as_str() {
                        "ctrl" => m.ctrl = true,
                        "shift" => m.shift = true,
                        "alt" => m.alt = true,
                        other => key = Key::from_name(other).or_else(|| Key::from_name(&other.to_ascii_uppercase())).or_else(|| Key::from_name(part.trim())),
                    }
                }
                m.command = m.ctrl;
                if let Some(k) = key {
                    q.push_back(Step::Key(k, m, true));
                    q.push_back(Step::Key(k, m, false));
                }
            }
            "t" => q.push_back(Step::Text(rest.to_string())),
            "s" => q.push_back(Step::Scroll(rest.trim().parse().unwrap_or(0.0))),
            "w" => {
                for _ in 0..args.next().and_then(|n| n.parse().ok()).unwrap_or(1usize) {
                    q.push_back(Step::Wait);
                }
            }
            _ => {}
        }
    }
}

/// Steps still waiting (the screenshot waits for the script to finish).
pub fn pending() -> bool {
    !Q.lock().unwrap().is_empty()
}

/// Add this frame's step to egui's input.
pub fn feed(raw: &mut RawInput) {
    let Some(step) = Q.lock().unwrap().pop_front() else { return };
    let mut pos = POS.lock().unwrap();
    raw.focused = true;
    match step {
        Step::Move(p) => {
            *pos = p;
            raw.events.push(Event::PointerMoved(p));
        }
        Step::Button(button, pressed) => raw.events.push(Event::PointerButton { pos: *pos, button, pressed, modifiers: Modifiers::NONE }),
        Step::Key(key, modifiers, pressed) => {
            raw.events.push(Event::ModifiersChanged(if pressed { modifiers } else { Modifiers::NONE }));
            if pressed {
                raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            } else {
                raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
            }
        }
        Step::Text(t) => raw.events.push(Event::Text(t)),
        Step::Scroll(dy) => raw.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, dy), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown }),
        Step::Wait => {}
    }
}
