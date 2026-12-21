//! Input test: a key tester (full 104-key board that lights up, scan codes, rollover, chatter) and a mouse tester
//! (buttons on a drawn mouse, double-click fault check, clicks per second, wheel, polling rate from raw reports,
//! a pad that draws every report as a dot). Events come from sys::input, captured only while this page is open.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::sys::input::{self, Ev};
use crate::theme::{font, glyph, icon, light, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub tab: usize,
    /// keyboard size: 0 full (104), 1 tenkeyless (87), 2 75% (83 + Fn, which sends nothing), 3 60% (61)
    pub kb_style: usize,
}

pub const SIZES: [&str; 4] = ["Full size", "TKL", "75%", "60%"];

struct LogRow {
    wall: String,
    down: bool,
    code: String,
    scan: u32,
    gap: Option<f64>,
    note: Option<&'static str>,
}

#[derive(Default)]
pub struct State {
    // keyboard
    tested: HashSet<String>,
    down: HashMap<String, f64>,
    last_up: HashMap<String, f64>,
    flash: HashMap<String, f64>,
    last: Option<(String, u32)>,
    last_down_t: f64,
    held: Option<f64>,
    rollover: usize,
    chatter: u32,
    log: VecDeque<LogRow>,
    // mouse
    btn_down: [bool; 5],
    btn_tested: [bool; 5],
    clicks: [u32; 5],
    last_press: [f64; 5],
    doubles: [u32; 5],
    btn_flash: [f64; 5],
    cps: VecDeque<f64>,
    cps_best: usize,
    wheel: [u32; 2],
    wheel_flash: [f64; 2],
    raws: VecDeque<(f64, f64, f64)>,
    hz: f32,
    hz_peak: f32,
    hz_hist: VecDeque<f32>,
    hist_t: f64,
    last_motion: f64,
}

impl State {
    pub fn animating(&self) -> bool {
        let t = input::now();
        t - self.last_motion < 600.0 || self.flash.values().any(|f| t - f < 400.0) || self.btn_flash.iter().chain(self.wheel_flash.iter()).any(|f| t - f < 400.0) || !self.cps.is_empty()
    }
    /// Screenshot data: half the board tested, W + Shift held, a 1000 Hz mouse.
    pub fn demo(&mut self) {
        let t = input::now();
        for (i, k) in board(0).iter().enumerate() {
            if i % 5 != 3 && !k.0.starts_with("Numpad") && !k.0.starts_with('F') {
                self.tested.insert(k.0.to_string());
            }
        }
        for k in ["ShiftLeft", "KeyW"] {
            self.down.insert(k.into(), t);
        }
        self.last = Some(("KeyW".into(), 0x11));
        self.held = Some(84.0);
        self.rollover = 6;
        let keys = [("KeyW", 0x11, true, Some(412.0)), ("ShiftLeft", 0x2A, true, Some(1290.0)), ("KeyD", 0x20, false, None), ("KeyD", 0x20, true, Some(18.0)), ("KeyD", 0x20, false, None), ("KeyA", 0x1E, false, None), ("Space", 0x39, false, None), ("Space", 0x39, true, Some(640.0))];
        for (i, (k, s, d, g)) in keys.iter().enumerate() {
            let note = if g.is_some_and(|g| g < 30.0) { Some("chatter? re-pressed right after release") } else { None };
            self.log.push_back(LogRow { wall: format!("21:14:0{}.{:03}", 9 - i, 120 + i * 77), down: *d, code: k.to_string(), scan: *s, gap: *g, note });
        }
        self.chatter = 1;
        self.btn_tested = [true, true, true, false, true];
        self.clicks = [214, 31, 6, 0, 3];
        self.doubles = [0, 0, 0, 0, 0];
        self.btn_down = [true, false, false, false, false];
        self.cps_best = 9;
        self.wheel = [42, 37];
        self.hz = 996.0;
        self.hz_peak = 1003.0;
        self.hz_hist = (0..60).map(|i| if i < 14 { 0.0 } else { 960.0 + ((i * 37) % 40) as f32 }).collect();
    }

    fn reset(&mut self) {
        *self = State::default();
    }
}

// ---------------------------------------------------------------- the board

/// (code, x, y, w, h) in key units; the 104-key ANSI layout
fn layout() -> &'static [(&'static str, f32, f32, f32, f32)] {
    use std::sync::OnceLock;
    static L: OnceLock<Vec<(&'static str, f32, f32, f32, f32)>> = OnceLock::new();
    L.get_or_init(|| {
        let mut v: Vec<(&'static str, f32, f32, f32, f32)> = Vec::new();
        let mut row = |y: f32, x0: f32, keys: &[(&'static str, f32)], v: &mut Vec<_>| {
            let mut x = x0;
            for (k, wd) in keys {
                if !k.is_empty() {
                    v.push((*k, x, y, *wd, 1.0));
                }
                x += wd;
            }
        };
        row(0.0, 0.0, &[("Escape", 1.0), ("", 1.0), ("F1", 1.0), ("F2", 1.0), ("F3", 1.0), ("F4", 1.0), ("", 0.5), ("F5", 1.0), ("F6", 1.0), ("F7", 1.0), ("F8", 1.0), ("", 0.5), ("F9", 1.0), ("F10", 1.0), ("F11", 1.0), ("F12", 1.0)], &mut v);
        row(0.0, 15.25, &[("PrintScreen", 1.0), ("ScrollLock", 1.0), ("Pause", 1.0)], &mut v);
        let digits: Vec<(&'static str, f32)> = ["Backquote", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0", "Minus", "Equal"].iter().map(|k| (*k, 1.0)).chain([("Backspace", 2.0)]).collect();
        row(1.5, 0.0, &digits, &mut v);
        row(1.5, 15.25, &[("Insert", 1.0), ("Home", 1.0), ("PageUp", 1.0)], &mut v);
        row(1.5, 18.5, &[("NumLock", 1.0), ("NumpadDivide", 1.0), ("NumpadMultiply", 1.0), ("NumpadSubtract", 1.0)], &mut v);
        let q: Vec<(&'static str, f32)> = [("Tab", 1.5)].into_iter().chain(["KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP", "BracketLeft", "BracketRight"].iter().map(|k| (*k, 1.0))).chain([("Backslash", 1.5)]).collect();
        row(2.5, 0.0, &q, &mut v);
        row(2.5, 15.25, &[("Delete", 1.0), ("End", 1.0), ("PageDown", 1.0)], &mut v);
        row(2.5, 18.5, &[("Numpad7", 1.0), ("Numpad8", 1.0), ("Numpad9", 1.0)], &mut v);
        let a: Vec<(&'static str, f32)> = [("CapsLock", 1.75)].into_iter().chain(["KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote"].iter().map(|k| (*k, 1.0))).chain([("Enter", 2.25)]).collect();
        row(3.5, 0.0, &a, &mut v);
        row(3.5, 18.5, &[("Numpad4", 1.0), ("Numpad5", 1.0), ("Numpad6", 1.0)], &mut v);
        let z: Vec<(&'static str, f32)> = [("ShiftLeft", 2.25)].into_iter().chain(["KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM", "Comma", "Period", "Slash"].iter().map(|k| (*k, 1.0))).chain([("ShiftRight", 2.75)]).collect();
        row(4.5, 0.0, &z, &mut v);
        row(4.5, 16.25, &[("ArrowUp", 1.0)], &mut v);
        row(4.5, 18.5, &[("Numpad1", 1.0), ("Numpad2", 1.0), ("Numpad3", 1.0)], &mut v);
        row(5.5, 0.0, &[("ControlLeft", 1.25), ("SuperLeft", 1.25), ("AltLeft", 1.25), ("Space", 6.25), ("AltRight", 1.25), ("SuperRight", 1.25), ("ContextMenu", 1.25), ("ControlRight", 1.25)], &mut v);
        row(5.5, 15.25, &[("ArrowLeft", 1.0), ("ArrowDown", 1.0), ("ArrowRight", 1.0)], &mut v);
        row(5.5, 18.5, &[("Numpad0", 2.0), ("NumpadDecimal", 1.0)], &mut v);
        v.push(("NumpadAdd", 21.5, 2.5, 1.0, 2.0));
        v.push(("NumpadEnter", 21.5, 4.5, 1.0, 2.0));
        v
    })
}

type Key = (&'static str, f32, f32, f32, f32);

/// The keys of one board size, in key units from the top-left.
pub fn board(style: usize) -> &'static [Key] {
    use std::sync::OnceLock;
    static B: OnceLock<[Vec<Key>; 4]> = OnceLock::new();
    let all = B.get_or_init(|| {
        let full = layout().to_vec();
        // tenkeyless: everything but the numpad
        let tkl: Vec<Key> = full.iter().copied().filter(|k| k.1 < 18.5).collect();
        // 60%: the alpha block only, Esc where the backtick is (backtick on the Fn layer)
        let sixty: Vec<Key> = full.iter().copied().filter(|k| k.1 < 15.0 && k.2 >= 1.5).map(|k| (if k.0 == "Backquote" { "Escape" } else { k.0 }, k.1, k.2 - 1.5, k.3, k.4)).collect();
        // 75%: F row on top, a column of nav keys down the right, arrows tucked under Enter
        let mut s: Vec<Key> = vec![("Escape", 0.0, 0.0, 1.0, 1.0)];
        for (i, f) in ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"].iter().enumerate() {
            s.push((f, 1.25 + i as f32 + 0.25 * (i / 4) as f32, 0.0, 1.0, 1.0));
        }
        s.push(("PrintScreen", 14.0, 0.0, 1.0, 1.0));
        s.push(("Delete", 15.0, 0.0, 1.0, 1.0));
        for k in full.iter().filter(|k| k.1 < 15.0 && (1.5..5.0).contains(&k.2)) {
            let (code, w) = if k.0 == "ShiftRight" { (k.0, 1.75) } else { (k.0, k.3) };
            s.push((code, k.1, k.2 - 0.25, w, 1.0));
        }
        for (code, y) in [("Home", 1.25), ("PageUp", 2.25), ("PageDown", 3.25), ("End", 4.25)] {
            s.push((code, 15.0, y, 1.0, 1.0));
        }
        s.push(("ArrowUp", 14.0, 4.25, 1.0, 1.0));
        let mut x = 0.0;
        for (code, w) in [("ControlLeft", 1.25), ("SuperLeft", 1.25), ("AltLeft", 1.25), ("Space", 6.25), ("AltRight", 1.0), ("ContextMenu", 1.0), ("ControlRight", 1.0)] {
            s.push((code, x, 5.25, w, 1.0));
            x += w;
        }
        for (i, code) in ["ArrowLeft", "ArrowDown", "ArrowRight"].iter().enumerate() {
            s.push((code, 13.0 + i as f32, 5.25, 1.0, 1.0));
        }
        [full, tkl, s, sixty]
    });
    &all[style.min(3)]
}

/// Width and height of a board in key units.
fn extent(keys: &[Key]) -> (f32, f32) {
    keys.iter().fold((0.0f32, 0.0f32), |(w, h), k| (w.max(k.1 + k.3), h.max(k.2 + k.4)))
}

/// What's printed on the key cap.
fn cap(code: &str) -> String {
    let s = match code {
        "Escape" => "Esc",
        "PrintScreen" => "PrtSc",
        "ScrollLock" => "ScrLk",
        "Backquote" => "`",
        "Minus" => "-",
        "Equal" => "=",
        "Backspace" => "Backspace",
        "Insert" => "Ins",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "Delete" => "Del",
        "NumLock" => "Num",
        "NumpadDivide" => "/",
        "NumpadMultiply" => "*",
        "NumpadSubtract" => "-",
        "NumpadAdd" => "+",
        "NumpadEnter" => "Ent",
        "NumpadDecimal" => ".",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "CapsLock" => "Caps",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "ShiftLeft" | "ShiftRight" => "Shift",
        "ControlLeft" | "ControlRight" => "Ctrl",
        "AltLeft" | "AltRight" => "Alt",
        "SuperLeft" | "SuperRight" => "Win",
        "ContextMenu" => "Menu",
        "Space" => "",
        "ArrowUp" => "\u{2191}",
        "ArrowDown" => "\u{2193}",
        "ArrowLeft" => "\u{2190}",
        "ArrowRight" => "\u{2192}",
        c if c.starts_with("Key") => &c[3..],
        c if c.starts_with("Digit") => &c[5..],
        c if c.starts_with("Numpad") => &c[6..],
        c => c,
    };
    s.to_string()
}

/// A readable name for the "last key" card.
fn nice(code: &str) -> String {
    let side = |c: &str, base: &str| if c.ends_with("Left") { format!("Left {base}") } else { format!("Right {base}") };
    match code {
        "ShiftLeft" | "ShiftRight" => side(code, "Shift"),
        "ControlLeft" | "ControlRight" => side(code, "Ctrl"),
        "AltLeft" | "AltRight" => side(code, "Alt"),
        "SuperLeft" | "SuperRight" => side(code, "Win"),
        "Space" => "Space".into(),
        "PrintScreen" => "Print Screen".into(),
        "ScrollLock" => "Scroll Lock".into(),
        "CapsLock" => "Caps Lock".into(),
        "NumLock" => "Num Lock".into(),
        "ContextMenu" => "Menu".into(),
        "NumpadEnter" => "Numpad Enter".into(),
        "Enter" => "Enter".into(),
        c if c.starts_with("Numpad") => format!("Numpad {}", cap(c)),
        c if c.starts_with("Arrow") => format!("{} arrow", &c[5..]),
        c if c.starts_with("Media") || c.starts_with("Audio") || c.starts_with("Browser") || c.starts_with("Launch") => c.to_string(),
        c => {
            let k = cap(c);
            if k.chars().count() <= 2 {
                k
            } else {
                c.to_string()
            }
        }
    }
}

// ---------------------------------------------------------------- events

fn pump(app: &mut App) {
    let st = &mut app.input;
    let evs = input::drain();
    let wall = || chrono::Local::now().format("%H:%M:%S%.3f").to_string();
    for e in evs {
        match e {
            Ev::Key { code, scan, down, repeat, t } => {
                if down {
                    if repeat || st.down.contains_key(&code) {
                        continue;
                    }
                    let gap = st.last_up.get(&code).map(|u| t - u);
                    let chat = gap.is_some_and(|g| g < 30.0);
                    if chat {
                        st.chatter += 1;
                    }
                    st.down.insert(code.clone(), t);
                    st.rollover = st.rollover.max(st.down.len());
                    st.tested.insert(code.clone());
                    st.flash.insert(code.clone(), t);
                    st.last = Some((code.clone(), scan));
                    st.last_down_t = t;
                    st.log.push_front(LogRow { wall: wall(), down: true, code, scan, gap, note: if chat { Some("chatter? re-pressed right after release") } else { None } });
                } else {
                    let note = match st.down.remove(&code) {
                        Some(t0) => {
                            st.held = Some(t - t0);
                            None
                        }
                        None => {
                            // Print Screen only sends its release; the press goes to Windows' screenshot tool
                            st.tested.insert(code.clone());
                            st.flash.insert(code.clone(), t);
                            st.last = Some((code.clone(), scan));
                            st.held = None;
                            Some("release only (Windows takes the press)")
                        }
                    };
                    st.last_up.insert(code.clone(), t);
                    st.log.push_front(LogRow { wall: wall(), down: false, code, scan, gap: None, note });
                }
                st.log.truncate(300);
            }
            Ev::Button { b, down, t } => {
                let i = b as usize;
                st.btn_down[i] = down;
                if down {
                    if t - st.last_press[i] < 80.0 {
                        st.doubles[i] += 1;
                    }
                    st.last_press[i] = t;
                    st.clicks[i] += 1;
                    st.btn_tested[i] = true;
                    st.btn_flash[i] = t;
                    if i == 0 {
                        st.cps.push_back(t);
                    }
                }
            }
            Ev::Wheel { dy, t, .. } => {
                if dy > 0.0 {
                    st.wheel[0] += 1;
                    st.wheel_flash[0] = t;
                } else if dy < 0.0 {
                    st.wheel[1] += 1;
                    st.wheel_flash[1] = t;
                }
            }
            Ev::Raw { dx, dy, t } => {
                st.raws.push_back((t, dx, dy));
                st.last_motion = t;
            }
            Ev::Blur => {
                st.down.clear();
                st.btn_down = [false; 5];
            }
        }
    }
    let now = input::now();
    while st.raws.front().is_some_and(|r| now - r.0 > 1000.0) {
        st.raws.pop_front();
    }
    while st.cps.front().is_some_and(|t| now - t > 1000.0) {
        st.cps.pop_front();
    }
    st.cps_best = st.cps_best.max(st.cps.len());
    // polling rate: reports in the last 500 ms, only while the mouse moved the whole time (no gap over 40 ms)
    let win: Vec<f64> = st.raws.iter().filter(|r| now - r.0 <= 500.0).map(|r| r.0).collect();
    let moving = now - st.last_motion < 60.0;
    if moving && win.len() >= 20 && now - win[0] >= 420.0 && win.windows(2).all(|p| p[1] - p[0] < 40.0) {
        let span = (win[win.len() - 1] - win[0]).max(1.0);
        st.hz = ((win.len() - 1) as f64 / (span / 1000.0)) as f32;
        st.hz_peak = st.hz_peak.max(st.hz);
    } else if !moving {
        st.hz = 0.0;
    }
    if now - st.hist_t >= 100.0 {
        st.hist_t = now;
        st.hz_hist.push_back(st.hz);
        while st.hz_hist.len() > 60 {
            st.hz_hist.pop_front();
        }
    }
}

/// 1000 Hz for 987 Hz: the nearest standard rate if it's close.
fn snap(hz: f32) -> Option<u32> {
    [125u32, 250, 500, 1000, 2000, 4000, 8000].into_iter().find(|r| (hz - *r as f32).abs() / (*r as f32) < 0.12)
}

// ---------------------------------------------------------------- page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    pump(app);
    let p = app.pal.clone();
    let hint = if app.s.input.tab == 0 { "Press every key. Shortcuts are off on this page" } else { "Click, scroll and move the mouse over this window" };
    let body = crate::app::page_title(ui, &p, content, "Input test", hint);
    if let Some(t) = w::pivot(ui, &p, pos2(body.left() - 12.0, body.top() - 6.0), &["Keyboard", "Mouse"], app.s.input.tab, Id::new("in-tab")) {
        app.s.input.tab = t;
    }
    let rr = Rect::from_min_size(pos2(body.right() - 96.0, body.top() - 4.0), vec2(96.0, 32.0));
    if cards::icon_text_button(ui, &p, rr, Id::new("in-reset"), glyph::RESET, "Reset", false) {
        app.input.reset();
    }
    // the keyboard's size
    if app.s.input.tab == 0 {
        let sw = 300.0;
        let segr = Rect::from_min_size(pos2(rr.left() - 12.0 - sw, rr.top()), vec2(sw, 32.0));
        if let Some(i) = cards::segmented(ui, &p, segr, Id::new("in-size"), &SIZES, app.s.input.kb_style.min(3)) {
            app.s.input.kb_style = i;
        }
    }
    let area = Rect::from_min_max(pos2(body.left(), body.top() + 44.0), body.max);
    if app.s.input.tab == 0 {
        keyboard(app, ui, area);
    } else {
        mouse(app, ui, area);
    }
    if app.input.animating() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    }
}

fn keyboard(app: &mut App, ui: &mut Ui, area: Rect) {
    let p = app.pal.clone();
    let hue = Page::Input.hue();
    let now = input::now();
    let st = &app.input;
    let (kb, tested, total) = {
        // a full board drops its numpad when the window gets narrow
        let mut keys = board(app.s.input.kb_style);
        if app.s.input.kb_style == 0 && (area.width() - 40.0) / 22.5 < 30.0 {
            keys = board(1);
        }
        let (units_w, units_h) = extent(keys);
        let u = ((area.width() - 40.0) / units_w).min(54.0).min((area.height() * 0.52 - 40.0) / units_h).max(18.0);
        let board_w = units_w * u + 40.0;
        let kb = Rect::from_min_size(area.min, vec2(area.width(), units_h * u + 40.0));
        panel(ui, &p, kb);
        let o = pos2(kb.center().x - board_w / 2.0 + 20.0, kb.top() + 20.0);
        let gap = (u * 0.09).clamp(2.0, 5.0);
        for (code, x, y, kw, kh) in keys {
            let r = Rect::from_min_size(pos2(o.x + x * u, o.y + y * u), vec2(kw * u - gap, kh * u - gap));
            let down = st.down.contains_key(*code);
            let tested = st.tested.contains(*code);
            let fl = st.flash.get(*code).map_or(0.0, |t| (1.0 - (now - t) / 400.0).clamp(0.0, 1.0) as f32);
            let rad = w::r((u * 0.14) as u8);
            let r = if down { r.translate(vec2(0.0, 1.0)) } else { r };
            // key: a darker skirt under a lighter top, like a real cap
            let (top, skirt, fg) = if down {
                (hue, hue.gamma_multiply(0.7), Color32::from_rgb(0x0B, 0x1E, 0x1C))
            } else if tested {
                (mix(p.control, hue, if p.dark { 0.30 } else { 0.24 } + 0.4 * fl), mix(p.control, hue, if p.dark { 0.18 } else { 0.32 }), p.text)
            } else {
                (p.control, if p.dark { p.g(0x1E) } else { p.g(0xD4) }, p.text2)
            };
            if !down {
                // only the strip that peeks out below the cap, not a whole second key (half the fill work)
                let k = rad.sw as f32 + 2.0;
                ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - k), pos2(r.right(), r.bottom() + 2.0)), CornerRadius { nw: 0, ne: 0, sw: rad.sw, se: rad.se }, skirt);
            }
            ui.painter().rect_filled(r, rad, top);
            if down || !p.dark {
                ui.painter().rect_stroke(r, rad, Stroke::new(1.0, if down { hue } else { p.control_border }), StrokeKind::Inside);
            } else {
                // dark mode: a 1 px top highlight reads as the edge and costs a fraction of a full outline
                ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + rad.nw as f32 * 0.6, r.top()), pos2(r.right() - rad.ne as f32 * 0.6, r.top() + 1.0)), 0.0, Color32::from_white_alpha(18));
            }
            let c = cap(code);
            let fkey = c.len() <= 3 && c.starts_with('F') && c.len() > 1;
            let small = c.chars().count() > 2 && !fkey;
            let f = if small { font((u * 0.26).max(9.0)) } else if fkey { semi((u * 0.28).max(10.0)) } else { semi((u * 0.34).max(10.0)) };
            if small {
                ui.painter().with_clip_rect(r).text(pos2(r.left() + u * 0.16, r.bottom() - u * 0.14), Align2::LEFT_BOTTOM, c, f, fg);
            } else {
                ui.painter().text(r.center() - vec2(0.0, 1.0), Align2::CENTER_CENTER, c, f, fg);
            }
        }
        let tested = keys.iter().filter(|k| st.tested.contains(k.0)).count();
        (kb, tested, keys.len())
    };

    // ---- stats row
    let sy = kb.bottom() + 16.0;
    let n = 4.0;
    let cw = (area.width() - 3.0 * 12.0) / n;
    let tile = |i: usize| Rect::from_min_size(pos2(area.left() + i as f32 * (cw + 12.0), sy), vec2(cw, 92.0));
    // last key
    let r0 = tile(0);
    stat(ui, &p, r0, "Last key", &st.last.as_ref().map_or("None yet".into(), |l| nice(&l.0)), &st.last.as_ref().map_or("Press anything".into(), |l| format!("{}  \u{00B7}  scan 0x{:02X}", l.0, l.1)));
    let held_now: Vec<String> = {
        let mut v: Vec<(&String, &f64)> = st.down.iter().collect();
        v.sort_by(|a, b| a.1.total_cmp(b.1));
        v.into_iter().map(|(c, _)| nice(c)).collect()
    };
    stat(ui, &p, tile(1), "Held for", &st.held.map_or("\u{2013}".into(), |h| format!("{h:.0} ms")), &if held_now.is_empty() { "Last press, down to up".to_string() } else { format!("Down: {}", held_now.join(" + ")) });
    stat(ui, &p, tile(2), "Most at once", &format!("{} key{}", st.rollover, if st.rollover == 1 { "" } else { "s" }), "Hold keys together");
    let r3 = tile(3);
    stat(ui, &p, r3, "Tested", &format!("{tested} / {total}"), &if st.chatter > 0 { format!("{} possible chatter", st.chatter) } else { "No chatter seen".to_string() });
    cards::progress(ui.painter(), &p, Rect::from_min_size(pos2(r3.left() + 16.0, r3.bottom() - 9.0), vec2(r3.width() - 32.0, 3.0)), tested as f32 / total as f32, hue);

    // ---- event log
    let lr = Rect::from_min_max(pos2(area.left(), sy + 92.0 + 16.0), area.max);
    if lr.height() < 70.0 {
        return;
    }
    panel(ui, &p, lr);
    cards::caption(ui, &p, pos2(lr.left() + 16.0, lr.top() + 12.0), "Events");
    let cols = [lr.left() + 16.0, lr.left() + 130.0, lr.left() + 160.0, lr.left() + 330.0, lr.left() + 430.0, lr.left() + 530.0];
    for (x, h) in cols.iter().zip(["Time", "", "Key", "Scan code", "Since release", ""]) {
        ui.painter().text(pos2(*x, lr.top() + 44.0), Align2::LEFT_CENTER, h, font(12.0), p.text3);
    }
    let list = Rect::from_min_max(pos2(lr.left() + 1.0, lr.top() + 56.0), lr.max - vec2(1.0, 6.0));
    if st.log.is_empty() {
        ui.painter().text(pos2(list.center().x, list.top() + (list.height() / 2.0).min(40.0)), Align2::CENTER_CENTER, "Every press and release shows up here", font(13.0), p.text3);
        return;
    }
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(list));
    cui.set_clip_rect(list);
    egui::ScrollArea::vertical().id_salt("in-log").auto_shrink([false, false]).show_rows(&mut cui, 26.0, st.log.len(), |ui, range| {
        for i in range {
            let row = &st.log[i];
            let (r, _) = ui.allocate_exact_size(vec2(list.width(), 26.0), Sense::hover());
            if row.note.is_some() && row.down {
                ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.0)), w::r(4), Color32::from_rgb(0xF2, 0xA3, 0x3A).gamma_multiply(0.14));
            }
            let y = r.center().y;
            let c = |x: f32| pos2(x - lr.left() + r.left() - 1.0, y);
            ui.painter().text(c(cols[0]), Align2::LEFT_CENTER, &row.wall, egui::FontId::monospace(12.0), p.text2);
            ui.painter().text(c(cols[1] + 6.0), Align2::CENTER_CENTER, if row.down { glyph::CHEVRON_DOWN_SMALL } else { glyph::CHEVRON_UP_SMALL }, icon(10.0), if row.down { hue } else { p.text3 });
            ui.painter().text(c(cols[2]), Align2::LEFT_CENTER, nice(&row.code), if row.down { semi(13.0) } else { font(13.0) }, if row.down { p.text } else { p.text2 });
            ui.painter().text(c(cols[3]), Align2::LEFT_CENTER, format!("0x{:02X}", row.scan), egui::FontId::monospace(12.0), p.text2);
            if let Some(g) = row.gap {
                ui.painter().text(c(cols[4]), Align2::LEFT_CENTER, if g < 10_000.0 { format!("{g:.0} ms") } else { "\u{2013}".into() }, font(13.0), if g < 30.0 { Color32::from_rgb(0xF2, 0xA3, 0x3A) } else { p.text2 });
            }
            if let Some(n) = row.note {
                ui.painter().text(c(cols[5]), Align2::LEFT_CENTER, n, font(12.0), if row.down { Color32::from_rgb(0xF2, 0xA3, 0x3A) } else { p.text3 });
            }
        }
    });
}

fn stat(ui: &Ui, p: &Palette, r: Rect, label: &str, value: &str, sub: &str) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 16.0, r.top() + 18.0), Align2::LEFT_CENTER, label, font(12.0), p.text2);
    let clip = ui.painter().with_clip_rect(r.shrink(4.0));
    clip.text(pos2(r.left() + 16.0, r.top() + 46.0), Align2::LEFT_CENTER, value, semi(22.0), p.text);
    clip.text(pos2(r.left() + 16.0, r.top() + 68.0), Align2::LEFT_CENTER, sub, font(12.0), p.text3);
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

// ---------------------------------------------------------------- mouse

const BTN: [&str; 5] = ["Left", "Right", "Middle", "Back", "Forward"];

fn mouse(app: &mut App, ui: &mut Ui, area: Rect) {
    let p = app.pal.clone();
    let hue = Page::Input.hue();
    let now = input::now();
    let left_w = 300.0f32.min(area.width() * 0.36);
    let mr = Rect::from_min_size(area.min, vec2(left_w, area.height()));
    panel(ui, &p, mr);
    draw_mouse(ui, &p, &app.input, mr, now, hue);

    // ---- right: stat tiles, then the pad
    let rx = mr.right() + 16.0;
    let rw = area.right() - rx;
    let tw = (rw - 12.0) / 2.0;
    let th = 118.0;
    let tile = |c: usize, r: usize| Rect::from_min_size(pos2(rx + c as f32 * (tw + 12.0), area.top() + r as f32 * (th + 12.0)), vec2(tw, th));
    let st = &app.input;

    // polling rate + a sparkline of the last 6 s
    let t0 = tile(0, 0);
    panel(ui, &p, t0);
    ui.painter().text(pos2(t0.left() + 16.0, t0.top() + 18.0), Align2::LEFT_CENTER, "Polling rate", font(12.0), p.text2);
    let (big, sub) = if st.hz > 0.0 {
        (snap(st.hz).map_or(format!("{:.0} Hz", st.hz), |s| format!("{s} Hz")), format!("measured {:.0}  \u{00B7}  peak {:.0} Hz", st.hz, st.hz_peak))
    } else if st.hz_peak > 0.0 {
        (snap(st.hz_peak).map_or(format!("{:.0} Hz", st.hz_peak), |s| format!("{s} Hz")), "peak  \u{00B7}  keep moving to measure live".to_string())
    } else {
        ("\u{2013}".into(), "Move the mouse in quick circles".to_string())
    };
    ui.painter().text(pos2(t0.left() + 16.0, t0.top() + 52.0), Align2::LEFT_CENTER, big, light(30.0), p.text);
    ui.painter().text(pos2(t0.left() + 16.0, t0.bottom() - 18.0), Align2::LEFT_CENTER, sub, font(12.0), p.text3);
    let sp = Rect::from_min_max(pos2(t0.right() - (t0.width() * 0.42).min(170.0), t0.top() + 30.0), pos2(t0.right() - 16.0, t0.top() + 74.0));
    let maxv = st.hz_hist.iter().copied().fold(st.hz_peak.max(125.0), f32::max) * 1.1;
    let n = st.hz_hist.len();
    if n > 1 {
        let pts: Vec<egui::Pos2> = st.hz_hist.iter().enumerate().map(|(i, v)| pos2(sp.right() - (n - 1 - i) as f32 * sp.width() / 59.0, sp.bottom() - v / maxv * sp.height())).collect();
        let mut fill = pts.clone();
        fill.push(pos2(pts[n - 1].x, sp.bottom()));
        fill.push(pos2(pts[0].x, sp.bottom()));
        // the fill as vertical strips (non-convex polygons don't fill right)
        for w2 in pts.windows(2) {
            let quad = vec![w2[0], w2[1], pos2(w2[1].x, sp.bottom()), pos2(w2[0].x, sp.bottom())];
            ui.painter().add(egui::Shape::convex_polygon(quad, hue.gamma_multiply(0.16), Stroke::NONE));
        }
        ui.painter().add(egui::Shape::line(pts, Stroke::new(1.5, hue)));
    }
    ui.painter().line_segment([pos2(sp.left(), sp.bottom()), pos2(sp.right(), sp.bottom())], Stroke::new(1.0, p.divider));

    // clicks per second
    let t1 = tile(1, 0);
    panel(ui, &p, t1);
    ui.painter().text(pos2(t1.left() + 16.0, t1.top() + 18.0), Align2::LEFT_CENTER, "Clicks per second", font(12.0), p.text2);
    ui.painter().text(pos2(t1.left() + 16.0, t1.top() + 52.0), Align2::LEFT_CENTER, format!("{}", st.cps.len()), light(30.0), p.text);
    ui.painter().text(pos2(t1.left() + 16.0, t1.bottom() - 18.0), Align2::LEFT_CENTER, format!("best {}  \u{00B7}  left button, last second", st.cps_best), font(12.0), p.text3);

    // double-click check
    let t2 = tile(0, 1);
    panel(ui, &p, t2);
    ui.painter().text(pos2(t2.left() + 16.0, t2.top() + 18.0), Align2::LEFT_CENTER, "Double-click check", font(12.0), p.text2);
    let bad: u32 = st.doubles.iter().sum();
    let tested_any = st.clicks.iter().any(|c| *c > 0);
    let (txt, col) = if bad > 0 {
        (format!("{bad} fault{}", if bad == 1 { "" } else { "s" }), Color32::from_rgb(0xF2, 0xA3, 0x3A))
    } else if tested_any {
        ("Healthy".into(), Color32::from_rgb(0x6C, 0xCB, 0x5F))
    } else {
        ("\u{2013}".into(), p.text)
    };
    ui.painter().text(pos2(t2.left() + 16.0, t2.top() + 52.0), Align2::LEFT_CENTER, txt, light(30.0), col);
    let detail = if bad > 0 {
        BTN.iter().zip(st.doubles.iter()).filter(|(_, d)| **d > 0).map(|(b, d)| format!("{b} {d}")).collect::<Vec<_>>().join("  \u{00B7}  ") + "  (two presses under 80 ms)"
    } else {
        "Presses under 80 ms apart count as faults".into()
    };
    ui.painter().with_clip_rect(t2.shrink(4.0)).text(pos2(t2.left() + 16.0, t2.bottom() - 18.0), Align2::LEFT_CENTER, detail, font(12.0), p.text3);

    // wheel
    let t3 = tile(1, 1);
    panel(ui, &p, t3);
    ui.painter().text(pos2(t3.left() + 16.0, t3.top() + 18.0), Align2::LEFT_CENTER, "Scroll wheel", font(12.0), p.text2);
    for (i, (g, label)) in [(glyph::CHEVRON_UP, "up"), (glyph::CHEVRON_DOWN, "down")].iter().enumerate() {
        let x = t3.left() + 16.0 + i as f32 * (t3.width() / 2.0 - 8.0);
        let fl = (1.0 - (now - st.wheel_flash[i]) / 400.0).clamp(0.0, 1.0) as f32;
        let c = pos2(x + 14.0, t3.top() + 54.0);
        ui.painter().circle_filled(c, 14.0, mix(p.control, hue, 0.2 + 0.8 * fl));
        ui.painter().text(c, Align2::CENTER_CENTER, *g, icon(11.0), if fl > 0.5 { Color32::from_rgb(0x0B, 0x1E, 0x1C) } else { p.text });
        ui.painter().text(pos2(x + 38.0, c.y), Align2::LEFT_CENTER, format!("{}", st.wheel[i]), light(26.0), p.text);
        ui.painter().text(pos2(x, t3.bottom() - 18.0), Align2::LEFT_CENTER, format!("notches {label}"), font(12.0), p.text3);
    }

    // ---- the pad: every raw report from the last 150 ms as a dot, walked back from the cursor
    let pad = Rect::from_min_max(pos2(rx, area.top() + 2.0 * (th + 12.0)), area.max);
    if pad.height() < 80.0 {
        return;
    }
    let resp = ui.interact(pad, Id::new("in-pad"), Sense::click_and_drag());
    ui.painter().rect_filled(pad, w::r(8), if p.dark { p.g(0x1C) } else { p.g(0xF6) });
    ui.painter().rect_stroke(pad, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    // a quiet dot grid
    let step = 24.0;
    let mut gy = pad.top() + step;
    while gy < pad.bottom() - 4.0 {
        let mut gx = pad.left() + step;
        while gx < pad.right() - 4.0 {
            ui.painter().circle_filled(pos2(gx, gy), 1.0, p.divider);
            gx += step;
        }
        gy += step;
    }
    let ppp = ui.ctx().pixels_per_point();
    let ptr = ui.ctx().input(|i| i.pointer.hover_pos());
    let st = &app.input;
    let painter = ui.painter().with_clip_rect(pad.shrink(1.0));
    match ptr.filter(|q| pad.contains(*q)) {
        Some(q) if now - st.last_motion < 400.0 => {
            let mut pos = q;
            let recent: Vec<&(f64, f64, f64)> = st.raws.iter().rev().take_while(|r| now - r.0 < 150.0).collect();
            let n = recent.len().max(1) as f32;
            let mut prev = pos;
            for (k, r) in recent.iter().enumerate() {
                let a = 1.0 - k as f32 / n;
                painter.line_segment([prev, pos], Stroke::new(1.0, hue.gamma_multiply(0.35 * a)));
                painter.circle_filled(pos, 2.2, hue.gamma_multiply(0.25 + 0.75 * a));
                prev = pos;
                pos -= vec2(r.1 as f32, r.2 as f32) / ppp;
            }
            painter.text(pos2(pad.right() - 14.0, pad.bottom() - 14.0), Align2::RIGHT_BOTTOM, format!("{} reports in the last 150 ms", recent.len()), font(12.0), p.text3);
        }
        _ => {
            painter.text(pad.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "Move here", semi(15.0), p.text2);
            painter.text(pad.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, "Each dot is one report from the mouse. Tighter dots, higher polling rate", font(12.0), p.text3);
        }
    }
    let _ = resp;
}

/// A designed mouse, top view: two main buttons, the wheel, two side buttons on the left flank.
fn draw_mouse(ui: &Ui, p: &Palette, st: &State, area: Rect, now: f64, hue: Color32) {
    let painter = ui.painter();
    let bw = (area.width() * 0.56).min(168.0);
    let bh = bw * 1.72;
    let c = pos2(area.center().x + 8.0, area.top() + 28.0 + bh / 2.0);
    let body = Rect::from_center_size(c, vec2(bw, bh));
    let top_r = (bw / 2.0) as u8;
    let bot_r = (bw * 0.42) as u8;
    let rad = CornerRadius { nw: top_r, ne: top_r, sw: bot_r, se: bot_r };
    let shell = if p.dark { p.g(0x2E) } else { p.g(0xF4) };
    let edge = if p.dark { p.g(0x48) } else { p.g(0xC8) };
    // soft shadow
    for i in 1..=6 {
        painter.rect_filled(body.expand(i as f32 * 1.5).translate(vec2(0.0, 3.0 + i as f32)), rad, Color32::from_black_alpha(if p.dark { 12 } else { 5 }));
    }
    painter.rect_filled(body, rad, shell);
    let state_col = |i: usize| -> (Color32, f32) {
        let fl = (1.0 - (now - st.btn_flash[i]) / 400.0).clamp(0.0, 1.0) as f32;
        if st.btn_down[i] {
            (hue, 1.0)
        } else if st.btn_tested[i] {
            (mix(shell, hue, 0.26 + 0.5 * fl), fl)
        } else {
            (if p.dark { p.g(0x38) } else { Color32::WHITE }, 0.0)
        }
    };
    // main buttons: the body shape, clipped to each half of the top
    let split = body.top() + bh * 0.42;
    for i in 0..2 {
        let half = if i == 0 { Rect::from_min_max(body.min, pos2(c.x - 1.5, split)) } else { Rect::from_min_max(pos2(c.x + 1.5, body.top()), pos2(body.right(), split)) };
        let (col, _) = state_col(i);
        painter.with_clip_rect(half).rect_filled(body, rad, col);
    }
    painter.line_segment([pos2(body.left() + 4.0, split), pos2(body.right() - 4.0, split)], Stroke::new(1.0, edge));
    painter.rect_stroke(body, rad, Stroke::new(1.0, edge), StrokeKind::Inside);
    // a little sheen on the palm
    cards::glow(painter, Rect::from_min_max(pos2(body.left() + 10.0, split + 6.0), pos2(body.right() - 10.0, body.bottom() - 16.0)), pos2(c.x - bw * 0.15, split + bh * 0.16), bw * 0.6, Color32::WHITE, if p.dark { 0.05 } else { 0.5 });
    // wheel
    let wr = Rect::from_center_size(pos2(c.x, body.top() + bh * 0.2), vec2(bw * 0.15, bh * 0.15));
    painter.rect_filled(Rect::from_center_size(wr.center(), wr.size() + vec2(10.0, 10.0)), w::r(12), if p.dark { p.g(0x22) } else { p.g(0xDC) });
    let (wc, _) = state_col(2);
    let wc = if st.btn_down[2] || st.btn_tested[2] { wc } else if p.dark { p.g(0x55) } else { p.g(0xB8) };
    painter.rect_filled(wr, w::r(8), wc);
    let roll = (st.wheel[0] as f32 - st.wheel[1] as f32) * 3.0;
    for k in 0..6 {
        let y = wr.top() + ((k as f32 * wr.height() / 6.0 + roll).rem_euclid(wr.height()));
        painter.line_segment([pos2(wr.left() + 3.0, y), pos2(wr.right() - 3.0, y)], Stroke::new(1.0, Color32::from_black_alpha(40)));
    }
    for (i, dy) in [(0usize, -1.0f32), (1, 1.0)] {
        let fl = (1.0 - (now - st.wheel_flash[i]) / 400.0).clamp(0.0, 1.0) as f32;
        if fl > 0.0 {
            let y = if dy < 0.0 { wr.top() - 16.0 } else { wr.bottom() + 16.0 };
            painter.text(pos2(c.x, y), Align2::CENTER_CENTER, if dy < 0.0 { glyph::CHEVRON_UP } else { glyph::CHEVRON_DOWN }, icon(12.0), hue.gamma_multiply(fl));
        }
    }
    // side buttons: Forward nearer the front
    for (k, i) in [(0, 4usize), (1, 3usize)] {
        let r = Rect::from_min_size(pos2(body.left() - 7.0, body.top() + bh * (0.47 + k as f32 * 0.13)), vec2(14.0, bh * 0.11));
        let (col, _) = state_col(i);
        let col = if st.btn_down[i] || st.btn_tested[i] { col } else if p.dark { p.g(0x44) } else { p.g(0xE4) };
        painter.rect_filled(r, w::r(5), col);
        painter.rect_stroke(r, w::r(5), Stroke::new(1.0, edge), StrokeKind::Inside);
    }
    counts(painter, p, st, area, body.bottom() + 26.0, hue);
}

/// Per-button click counts (and double-click faults) under the mouse.
fn counts(painter: &egui::Painter, p: &Palette, st: &State, area: Rect, y0: f32, hue: Color32) {
    let mut y = y0;
    for i in [0usize, 1, 2, 4, 3] {
        if y > area.bottom() - 14.0 {
            break;
        }
        let dot = pos2(area.left() + 28.0, y);
        painter.circle_filled(dot, 4.0, if st.btn_down[i] { hue } else if st.btn_tested[i] { hue.gamma_multiply(0.6) } else { p.control_border });
        painter.text(pos2(dot.x + 14.0, y), Align2::LEFT_CENTER, BTN[i], font(13.0), p.text);
        let extra = if st.doubles[i] > 0 { format!("  \u{00B7}  {} fault", st.doubles[i]) } else { String::new() };
        painter.text(pos2(area.right() - 24.0, y), Align2::RIGHT_CENTER, format!("{}{extra}", st.clicks[i]), font(13.0), if st.doubles[i] > 0 { Color32::from_rgb(0xF2, 0xA3, 0x3A) } else { p.text2 });
        y += 26.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_104_and_unique() {
        let l = layout();
        assert_eq!(l.len(), 104);
        let set: HashSet<&str> = l.iter().map(|k| k.0).collect();
        assert_eq!(set.len(), 104);
        // nothing overlaps
        for (i, a) in l.iter().enumerate() {
            for b in &l[i + 1..] {
                let ov = a.1 < b.1 + b.3 - 0.01 && b.1 < a.1 + a.3 - 0.01 && a.2 < b.2 + b.4 - 0.01 && b.2 < a.2 + a.4 - 0.01;
                assert!(!ov, "{} overlaps {}", a.0, b.0);
            }
        }
        // every size: the usual key count, nothing overlaps, no key twice
        for (style, n) in [(0, 104), (1, 87), (2, 83), (3, 61)] {
            let b = board(style);
            assert_eq!(b.len(), n, "{}", SIZES[style]);
            let set: HashSet<&str> = b.iter().map(|k| k.0).collect();
            assert_eq!(set.len(), n, "{} has a key twice", SIZES[style]);
            for (i, a) in b.iter().enumerate() {
                for c in &b[i + 1..] {
                    assert!(!(a.1 < c.1 + c.3 - 0.01 && c.1 < a.1 + a.3 - 0.01 && a.2 < c.2 + c.4 - 0.01 && c.2 < a.2 + a.4 - 0.01), "{}: {} overlaps {}", SIZES[style], a.0, c.0);
                }
            }
        }
        assert_eq!(cap("KeyQ"), "Q");
        assert_eq!(nice("ShiftLeft"), "Left Shift");
        assert_eq!(snap(987.0), Some(1000));
        assert_eq!(snap(700.0), None);
    }
}
