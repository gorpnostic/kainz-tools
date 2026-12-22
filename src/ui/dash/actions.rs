//! The Actions widget: colourful buttons like phone shortcuts. Each one runs a list of steps in order: open apps,
//! files, folders or websites, run a command, open a KainzTools tool, start a timer, copy text, press a media key,
//! play a sound, wait, lock the PC. Steps run on a worker thread; the ones that touch the app (tools, timers,
//! copying) are handed back to the UI through a queue.

use super::{board_mut, Cx, Widget};
use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, semi, Palette};
use crate::ui::cards;
use crate::ui::widgets::{self as w, MenuItem};
use egui::{pos2, vec2, Align2, Color32, Id, Mesh, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Action {
    pub name: String,
    pub glyph: String,
    /// index into COLORS
    pub color: u8,
    pub steps: Vec<Step>,
    /// ask before running (for the ones you don't want to hit by accident)
    pub ask: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Step {
    /// an app, file or folder (environment variables like %USERPROFILE% work), or an app link (steam://)
    Open { path: String },
    Web { url: String },
    Run { cmd: String, show: bool },
    /// "page:<slug>" or "act:picker|ruler|protractor"
    Tool { target: String },
    Timer { mins: f32, name: String },
    Copy { text: String },
    /// 0 play/pause, 1 next, 2 previous, 3 mute, 4 volume up, 5 volume down
    Media { key: u8 },
    Sound { id: String },
    Wait { secs: f32 },
    Lock,
}

const KINDS: [(&str, &str, &str); 10] = [
    ("open", "Open an app, file or folder", "\u{E8E5}"),
    ("web", "Open a website", glyph::WEB),
    ("tool", "Open a KainzTools tool", glyph::WRENCH),
    ("timer", "Start a timer", glyph::CLOCK),
    ("media", "Media key", "\u{EC4F}"),
    ("sound", "Play a sound", "\u{E767}"),
    ("copy", "Copy text", "\u{E8C8}"),
    ("run", "Run a command", "\u{E756}"),
    ("wait", "Wait", "\u{E916}"),
    ("lock", "Lock the PC", "\u{E72E}"),
];

const MEDIA: [&str; 6] = ["Play/pause", "Next", "Previous", "Mute", "Vol +", "Vol \u{2212}"];

impl Step {
    fn kind(&self) -> usize {
        match self {
            Step::Open { .. } => 0,
            Step::Web { .. } => 1,
            Step::Tool { .. } => 2,
            Step::Timer { .. } => 3,
            Step::Media { .. } => 4,
            Step::Sound { .. } => 5,
            Step::Copy { .. } => 6,
            Step::Run { .. } => 7,
            Step::Wait { .. } => 8,
            Step::Lock => 9,
        }
    }
    fn new(kind: usize) -> Step {
        match kind {
            0 => Step::Open { path: String::new() },
            1 => Step::Web { url: String::new() },
            2 => Step::Tool { target: "act:picker".into() },
            3 => Step::Timer { mins: 25.0, name: String::new() },
            4 => Step::Media { key: 0 },
            5 => Step::Sound { id: "chime".into() },
            6 => Step::Copy { text: String::new() },
            7 => Step::Run { cmd: String::new(), show: false },
            8 => Step::Wait { secs: 2.0 },
            _ => Step::Lock,
        }
    }
    /// One line about it (the tile's tooltip, the inspector).
    pub fn summary(&self) -> String {
        match self {
            Step::Open { path } => format!("Open {}", short_path(path)),
            Step::Web { url } => format!("Open {}", url.split("://").nth(1).unwrap_or(url).trim_end_matches('/')),
            Step::Run { cmd, .. } => format!("Run {cmd}"),
            Step::Tool { target } => format!("Open {}", tool_name(target)),
            Step::Timer { mins, name } => format!("Start a {} timer{}", mins_label(*mins), if name.is_empty() { String::new() } else { format!(" ({name})") }),
            Step::Copy { text } => format!("Copy \u{201C}{}\u{201D}", text.chars().take(24).collect::<String>()),
            Step::Media { key } => format!("Press {}", MEDIA[(*key as usize).min(5)]),
            Step::Sound { id } => format!("Play {}", crate::sys::sounds::name(id)),
            Step::Wait { secs } => format!("Wait {} s", secs),
            Step::Lock => "Lock the PC".into(),
        }
    }
}

fn mins_label(m: f32) -> String {
    if m >= 60.0 && m % 60.0 == 0.0 {
        format!("{} h", m / 60.0)
    } else {
        format!("{} min", m)
    }
}

fn short_path(p: &str) -> String {
    let p = p.trim_end_matches(['\\', '/']);
    if p.contains("://") {
        return p.split("://").next().unwrap_or(p).to_string();
    }
    std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string())
}

fn tool_name(t: &str) -> String {
    match t {
        "act:picker" => "the color picker".into(),
        "act:ruler" => "the screen ruler".into(),
        "act:protractor" => "the protractor".into(),
        _ => t.strip_prefix("page:").and_then(Page::from_name).map_or(t.to_string(), |p| p.title().to_string()),
    }
}

/// Gradient pairs (top, bottom), the way phone shortcut tiles look.
pub const COLORS: [(Color32, Color32); 12] = [
    (Color32::from_rgb(0xFF, 0x6B, 0x5E), Color32::from_rgb(0xE0, 0x35, 0x3B)),
    (Color32::from_rgb(0xFF, 0xA5, 0x4A), Color32::from_rgb(0xF2, 0x6B, 0x1D)),
    (Color32::from_rgb(0xFF, 0xD0, 0x4A), Color32::from_rgb(0xEE, 0xA0, 0x0A)),
    (Color32::from_rgb(0x62, 0xDB, 0x7E), Color32::from_rgb(0x2C, 0xA6, 0x50)),
    (Color32::from_rgb(0x4F, 0xD8, 0xC6), Color32::from_rgb(0x1A, 0x9A, 0x96)),
    (Color32::from_rgb(0x5E, 0xC8, 0xFA), Color32::from_rgb(0x1C, 0x8A, 0xD6)),
    (Color32::from_rgb(0x66, 0x92, 0xFF), Color32::from_rgb(0x2F, 0x58, 0xE0)),
    (Color32::from_rgb(0x92, 0x84, 0xFF), Color32::from_rgb(0x5A, 0x45, 0xDD)),
    (Color32::from_rgb(0xCB, 0x84, 0xFF), Color32::from_rgb(0x8C, 0x3C, 0xD4)),
    (Color32::from_rgb(0xFF, 0x7E, 0xB8), Color32::from_rgb(0xDC, 0x3E, 0x80)),
    (Color32::from_rgb(0xC7, 0x9C, 0x6E), Color32::from_rgb(0x8A, 0x64, 0x40)),
    (Color32::from_rgb(0x9C, 0xA6, 0xB2), Color32::from_rgb(0x5C, 0x66, 0x72)),
];

pub const GLYPHS: [&str; 32] = [
    "\u{E945}", "\u{E768}", "\u{EC4F}", "\u{E7FC}", "\u{E8B7}", "\u{E774}", "\u{E756}", "\u{E71D}", "\u{E8C8}", "\u{E916}", "\u{E917}", "\u{EA8F}", "\u{E72E}", "\u{E708}", "\u{E706}", "\u{E767}",
    "\u{E722}", "\u{E715}", "\u{E735}", "\u{E7F4}", "\u{E80F}", "\u{EB51}", "\u{E7C1}", "\u{E713}", "\u{E8F1}", "\u{E714}", "\u{E720}", "\u{E8BD}", "\u{E719}", "\u{E91B}", "\u{E8A5}", "\u{E790}",
];

fn act(name: &str, g: &str, color: u8, ask: bool, steps: Vec<Step>) -> Action {
    Action { name: name.into(), glyph: g.into(), color, steps, ask }
}

/// Ready-made actions: the "From a template" menu, and what a new widget starts with.
pub fn templates() -> Vec<Action> {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    vec![
        act("Focus 25", "\u{E916}", 1, false, vec![Step::Timer { mins: 25.0, name: "Focus".into() }, Step::Sound { id: "pulse".into() }]),
        act("Play / pause", "\u{EC4F}", 9, false, vec![Step::Media { key: 0 }]),
        act("Screenshots", "\u{E722}", 5, false, vec![Step::Open { path: format!("{home}\\Pictures\\Screenshots") }]),
        act("Game night", "\u{E7FC}", 7, false, vec![Step::Open { path: "steam://open/main".into() }, Step::Wait { secs: 2.0 }, Step::Open { path: "discord://".into() }]),
        act("Pick a color", "\u{E790}", 8, false, vec![Step::Tool { target: "act:picker".into() }]),
        act("Morning", "\u{E706}", 2, false, vec![Step::Tool { target: "page:weather".into() }, Step::Web { url: "https://news.google.com".into() }]),
        act("Downloads", "\u{E8B7}", 3, false, vec![Step::Open { path: format!("{home}\\Downloads") }]),
        act("Lock PC", "\u{E72E}", 11, true, vec![Step::Media { key: 0 }, Step::Lock]),
    ]
}

pub fn default_actions() -> Vec<Action> {
    let t = templates();
    vec![t[0].clone(), t[1].clone(), t[2].clone(), t[3].clone()]
}

// ---------------------------------------------------------------- running

#[derive(Clone)]
struct Status {
    wid: u64,
    idx: usize,
    /// 0 running, 1 done, 2 failed
    state: u8,
    at: f64,
    msg: String,
}

static STATUS: Mutex<Vec<Status>> = Mutex::new(Vec::new());
/// steps that need the app (tools, timers, copying), run by `pump` on the UI thread
static UIQ: Mutex<Vec<Step>> = Mutex::new(Vec::new());

fn now_s() -> f64 {
    crate::sys::now_ms() as f64 / 1000.0
}

fn set_status(wid: u64, idx: usize, state: u8, msg: String) {
    let mut g = STATUS.lock().unwrap();
    g.retain(|s| !(s.wid == wid && s.idx == idx));
    g.push(Status { wid, idx, state, at: now_s(), msg });
}

fn status(wid: u64, idx: usize) -> Option<Status> {
    STATUS.lock().unwrap().iter().find(|s| s.wid == wid && s.idx == idx).cloned()
}

pub fn running() -> bool {
    STATUS.lock().unwrap().iter().any(|s| s.state == 0 || now_s() - s.at < 2.0)
}

/// Run an action (from a tile, or "Try it" in the editor: wid 0).
pub fn run(app: &App, ctx: &egui::Context, wid: u64, idx: usize, a: &Action) {
    if status(wid, idx).is_some_and(|s| s.state == 0) {
        return;
    }
    set_status(wid, idx, 0, String::new());
    let steps = a.steps.clone();
    let vol = app.s.volume;
    let ctx = ctx.clone();
    let automated = app.cli.shot.is_some();
    std::thread::spawn(move || {
        let mut fail = None;
        for s in steps {
            if automated {
                // screenshot runs never launch anything
                continue;
            }
            if let Err(e) = run_step(&s, vol, &ctx) {
                fail = Some(e);
                break;
            }
        }
        match fail {
            Some(e) => set_status(wid, idx, 2, e),
            None => set_status(wid, idx, 1, String::new()),
        }
        ctx.request_repaint();
        ctx.request_repaint_after(std::time::Duration::from_millis(2100));
    });
}

fn expand(s: &str) -> String {
    // %NAME% from the environment
    let mut out = String::new();
    let mut rest = s.trim();
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(b) => {
                let name = &after[..b];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[b + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.trim_matches('"').to_string()
}

fn run_step(s: &Step, vol: f32, ctx: &egui::Context) -> Result<(), String> {
    match s {
        Step::Open { path } => {
            let p = expand(path);
            if p.is_empty() {
                return Err("An Open step has nothing to open".into());
            }
            if !crate::sys::shell::open(&p) {
                return Err(format!("Couldn't open {}", short_path(&p)));
            }
        }
        Step::Web { url } => {
            let mut u = url.trim().to_string();
            if u.is_empty() {
                return Err("A website step has no address".into());
            }
            if !u.contains("://") {
                u = format!("https://{u}");
            }
            if !crate::sys::shell::open(&u) {
                return Err("Couldn't open the website".into());
            }
        }
        Step::Run { cmd, show } => {
            use std::os::windows::process::CommandExt;
            if cmd.trim().is_empty() {
                return Err("A command step is empty".into());
            }
            let mut c = std::process::Command::new("cmd.exe");
            if let Ok(h) = std::env::var("USERPROFILE") {
                c.current_dir(h);
            }
            if *show {
                c.raw_arg(format!("/K {cmd}")).creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
            } else {
                c.raw_arg(format!("/C {cmd}")).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            c.spawn().map_err(|e| format!("Couldn't run it: {e}"))?;
        }
        Step::Media { key } => media(*key),
        Step::Sound { id } => crate::sys::sounds::play(&crate::sys::sounds::resolve(id, ""), vol.max(0.15), crate::sys::sounds::Mode::Preview),
        Step::Wait { secs } => std::thread::sleep(std::time::Duration::from_secs_f32(secs.clamp(0.0, 600.0))),
        Step::Lock => {
            std::process::Command::new("rundll32.exe").arg("user32.dll,LockWorkStation").spawn().map_err(|e| e.to_string())?;
        }
        Step::Tool { .. } | Step::Timer { .. } | Step::Copy { .. } => {
            UIQ.lock().unwrap().push(s.clone());
            ctx.request_repaint();
        }
    }
    Ok(())
}

fn media(key: u8) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let vk = [VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK, VK_VOLUME_MUTE, VK_VOLUME_UP, VK_VOLUME_DOWN][(key as usize).min(5)];
    let mk = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP } else { KEYEVENTF_EXTENDEDKEY }, time: 0, dwExtraInfo: 0 } },
    };
    unsafe {
        SendInput(&[mk(false), mk(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Every frame: do the steps that belong on the UI thread.
pub fn pump(app: &mut App) {
    let q: Vec<Step> = std::mem::take(&mut *UIQ.lock().unwrap());
    for s in q {
        match s {
            Step::Tool { target } => super::kinds::run_target(app, &target),
            Step::Timer { mins, name } => {
                crate::ui::timer::add(app, name.trim(), (mins.max(0.1) * 60_000.0) as i64, true);
                app.toast(format!("Started a {} timer", mins_label(mins)));
            }
            Step::Copy { text } => app.copy(&text),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- the widget

/// A rounded tile with a vertical gradient: a fan of triangles whose vertex colours follow y, which is exact for a
/// linear gradient.
fn gradient_tile(painter: &egui::Painter, r: Rect, rad: f32, top: Color32, bottom: Color32) {
    let lerp = |y: f32| {
        let t = ((y - r.top()) / r.height()).clamp(0.0, 1.0);
        let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color32::from_rgb(l(top.r(), bottom.r()), l(top.g(), bottom.g()), l(top.b(), bottom.b()))
    };
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0);
    let mut pts = Vec::with_capacity(40);
    let corners = [(r.right() - rad, r.top() + rad, -90.0f32), (r.right() - rad, r.bottom() - rad, 0.0), (r.left() + rad, r.bottom() - rad, 90.0), (r.left() + rad, r.top() + rad, 180.0)];
    for (cx, cy, a0) in corners {
        for k in 0..=8 {
            let a = (a0 + k as f32 * 90.0 / 8.0).to_radians();
            pts.push(pos2(cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    let mut m = Mesh::default();
    let c = r.center();
    m.colored_vertex(c, lerp(c.y));
    for p in &pts {
        m.colored_vertex(*p, lerp(p.y));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(m));
    // a hairline in the mid colour smooths the edge
    painter.rect_stroke(r, w::r(rad as u8), Stroke::new(1.0, lerp(r.center().y).gamma_multiply(0.6)), StrokeKind::Inside);
}

pub fn tile(ui: &Ui, r: Rect, a: &Action, hover: bool, small: bool) {
    let (top, bottom) = COLORS[a.color as usize % COLORS.len()];
    let painter = ui.painter();
    gradient_tile(painter, r, if small { 8.0 } else { 12.0 }, top, bottom);
    if hover {
        painter.rect_filled(r, w::r(12), Color32::from_white_alpha(26));
    }
    let g = if a.glyph.is_empty() { GLYPHS[0] } else { a.glyph.as_str() };
    if small {
        painter.text(r.center(), Align2::CENTER_CENTER, g, icon(r.height() * 0.42), Color32::WHITE);
        return;
    }
    let pad = 12.0;
    painter.text(pos2(r.left() + pad, r.top() + pad), Align2::LEFT_TOP, g, icon(18.0), Color32::WHITE);
    let name = if a.name.is_empty() { "Action" } else { a.name.as_str() };
    let clip = painter.with_clip_rect(r.shrink(4.0));
    clip.text(pos2(r.left() + pad, r.bottom() - pad), Align2::LEFT_BOTTOM, name, semi(13.0), Color32::WHITE);
}

pub fn draw(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let n = wd.actions.len();
    if n == 0 {
        let p = cx.p;
        ui.painter().rect_stroke(r.shrink(2.0), w::r(12), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        ui.painter().text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, GLYPHS[0], icon(18.0), p.text3);
        ui.painter().text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Add actions in Customize", font(12.0), p.text2);
        return;
    }
    let gap = 8.0;
    let inner = r.shrink(2.0);
    let rows = ((inner.height() + gap) / (64.0 + gap)).floor().max(1.0) as usize;
    let max_cols = ((inner.width() + gap) / (110.0 + gap)).floor().max(1.0) as usize;
    let cols = n.div_ceil(rows).clamp(1, max_cols);
    let rows = n.div_ceil(cols).min(rows);
    let tw = (inner.width() + gap) / cols as f32 - gap;
    let th = (inner.height() + gap) / rows as f32 - gap;
    let mut go = None;
    let mut menu = None;
    for i in 0..(cols * rows).min(n) {
        let a = &wd.actions[i];
        let tr = Rect::from_min_size(pos2(inner.left() + (i % cols) as f32 * (tw + gap), inner.top() + (i / cols) as f32 * (th + gap)), vec2(tw, th));
        let resp = ui.interact(tr, cx.id.with(("act", i)), if cx.live { Sense::click() } else { Sense::hover() });
        // a tiny press: the tile sinks a pixel while held
        let pressed = cx.live && resp.is_pointer_button_down_on();
        let tr2 = if pressed { tr.shrink(1.5) } else { tr };
        tile(ui, tr2, a, resp.hovered() && cx.live, false);
        // running / done / failed
        if let Some(st) = status(wd.id, i) {
            let age = now_s() - st.at;
            let c = pos2(tr.right() - 18.0, tr.top() + 18.0);
            match st.state {
                0 => {
                    let t = app.now as f32 * 5.0;
                    cards::arc(ui.painter(), c, 7.0, t, t + 4.2, Stroke::new(2.0, Color32::WHITE));
                    ui.ctx().request_repaint();
                }
                1 if age < 1.6 => {
                    ui.painter().circle_filled(c, 9.0, Color32::from_white_alpha(235));
                    ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon(10.0), COLORS[a.color as usize % COLORS.len()].1);
                }
                2 if age < 6.0 => {
                    ui.painter().circle_filled(c, 9.0, Color32::WHITE);
                    ui.painter().text(c, Align2::CENTER_CENTER, "!", semi(13.0), Color32::from_rgb(0xD0, 0x30, 0x30));
                }
                _ => {}
            }
        }
        if cx.live {
            if resp.clicked() {
                go = Some(i);
            } else if resp.secondary_clicked() {
                menu = Some((i, resp.interact_pointer_pos().unwrap_or(tr.center())));
            }
            let tip = match status(wd.id, i) {
                Some(s) if s.state == 2 && now_s() - s.at < 6.0 => s.msg,
                _ => a.steps.iter().map(|s| s.summary()).collect::<Vec<_>>().join("\n"),
            };
            if !tip.is_empty() {
                resp.on_hover_text(tip);
            }
        }
    }
    if let Some(i) = go {
        let a = wd.actions[i].clone();
        if a.ask {
            app.dash.action_ask = Some((wd.id, i));
        } else {
            run(app, ui.ctx(), wd.id, i, &a);
        }
    }
    if let Some((i, pos)) = menu {
        let items = vec![MenuItem::act(w::sid(format!("dact:run:{}:{i}", wd.id)), "Run", glyph::PLAY), MenuItem::act(w::sid(format!("dact:edit:{}:{i}", wd.id)), "Edit action", glyph::EDIT)];
        app.open_menu(ui.ctx(), pos, items);
    }
    if let Some(pick) = app.take_pick("dact:") {
        let parts: Vec<&str> = pick.split(':').collect();
        if let (Some(what), Some(id), Some(i)) = (parts.get(1), parts.get(2).and_then(|s| s.parse::<u64>().ok()), parts.get(3).and_then(|s| s.parse::<usize>().ok())) {
            if id == wd.id && i < wd.actions.len() {
                let a = wd.actions[i].clone();
                match *what {
                    "run" => run(app, ui.ctx(), wd.id, i, &a),
                    _ => app.dash.action_edit = Some(Edit { wid: wd.id, idx: Some(i), a }),
                }
            } else {
                app.menu_pick = Some(pick);
            }
        }
    }
}

// ---------------------------------------------------------------- inspector + editor

pub struct Edit {
    pub wid: u64,
    /// None = a new one
    pub idx: Option<usize>,
    pub a: Action,
}

/// The widget's inspector section: the list of actions, add / template buttons.
pub fn extra(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget) -> f32 {
    let p = app.pal.clone();
    let mut y = r.top();
    ui.painter().text(pos2(r.left(), y + 8.0), Align2::LEFT_CENTER, "Actions", semi(13.0), p.text);
    y += 24.0;
    let mut remove = None;
    let mut swap = None;
    let mut edit = None;
    for (i, a) in wd.actions.iter().enumerate() {
        let row = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 40.0));
        let resp = ui.interact(row, Id::new(("actrow", i)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(row, w::r(6), p.hover);
        }
        tile(ui, Rect::from_min_size(row.min + vec2(4.0, 5.0), vec2(30.0, 30.0)), a, false, true);
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - 70.0, row.bottom())));
        clip.text(pos2(row.left() + 44.0, row.top() + 13.0), Align2::LEFT_CENTER, if a.name.is_empty() { "Action" } else { &a.name }, font(13.0), p.text);
        let n = a.steps.len();
        clip.text(pos2(row.left() + 44.0, row.top() + 29.0), Align2::LEFT_CENTER, if n == 1 { a.steps[0].summary() } else { format!("{n} steps") }, font(11.0), p.text3);
        if i > 0 && cards::tool_button(ui, &p, Rect::from_center_size(pos2(row.right() - 46.0, row.center().y), vec2(26.0, 26.0)), Id::new(("actup", i)), glyph::CHEVRON_UP, "Move up") {
            swap = Some(i);
        } else if cards::tool_button(ui, &p, Rect::from_center_size(pos2(row.right() - 14.0, row.center().y), vec2(26.0, 26.0)), Id::new(("actdel", i)), glyph::DISMISS, "Remove") {
            remove = Some(i);
        } else if resp.clicked() {
            edit = Some(i);
        }
        y += 42.0;
    }
    if let Some(i) = swap {
        wd.actions.swap(i, i - 1);
    }
    if let Some(i) = remove {
        wd.actions.remove(i);
    }
    if let Some(i) = edit {
        app.dash.action_edit = Some(Edit { wid: wd.id, idx: Some(i), a: wd.actions[i].clone() });
    }
    y += 6.0;
    let bw = (r.width() - 8.0) / 2.0;
    let b1 = Rect::from_min_size(pos2(r.left(), y), vec2(bw, 32.0));
    let b2 = Rect::from_min_size(pos2(r.left() + bw + 8.0, y), vec2(bw, 32.0));
    if cards::icon_text_button(ui, &p, b1, Id::new("act-new"), glyph::ADD, "New action", false) {
        let color = (wd.actions.len() * 5 % COLORS.len()) as u8;
        app.dash.action_edit = Some(Edit { wid: wd.id, idx: None, a: Action { glyph: GLYPHS[0].into(), color, ..Default::default() } });
    }
    if cards::icon_text_button(ui, &p, b2, Id::new("act-tpl"), "\u{E8A9}", "Templates", false) {
        let items = templates().iter().enumerate().map(|(i, t)| MenuItem::act(w::sid(format!("dacttpl:{i}")), t.name.clone(), "")).collect();
        app.open_menu(ui.ctx(), b2.left_bottom() + vec2(0.0, 4.0), items);
    }
    if let Some(pick) = app.take_pick("dacttpl:") {
        if let Some(t) = pick["dacttpl:".len()..].parse::<usize>().ok().and_then(|i| templates().get(i).cloned()) {
            wd.actions.push(t);
        }
    }
    y += 40.0;
    ui.painter().text(pos2(r.left(), y + 6.0), Align2::LEFT_CENTER, "Click a tile to run it, right-click to edit", font(11.0), p.text3);
    y + 18.0 - r.top()
}

/// The editor and the "run this?" question (drawn from the Home page).
pub fn dialogs(app: &mut App, ui: &mut Ui) {
    let p = app.pal.clone();
    ask_dialog(app, ui, &p);
    edit_dialog(app, ui, &p);
}

fn ask_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some((wid, idx)) = app.dash.action_ask else { return };
    let Some(a) = app.s.dash.boards.iter().flat_map(|b| b.widgets.iter()).find(|v| v.id == wid).and_then(|v| v.actions.get(idx)).cloned() else {
        app.dash.action_ask = None;
        return;
    };
    let pick = w::dialog(ui.ctx(), p, &format!("Run \u{201C}{}\u{201D}?", if a.name.is_empty() { "Action" } else { &a.name }), 420.0, |ui| {
        for s in &a.steps {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            ui.painter().text(pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, KINDS[s.kind()].2, icon(12.0), p.text2);
            ui.painter().text(pos2(r.left() + 46.0, r.center().y), Align2::LEFT_CENTER, s.summary(), font(13.0), p.text);
        }
        ui.add_space(10.0);
        w::dialog_buttons(ui, p, &[("Run", true), ("Cancel", false)], true)
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    match pick {
        Some(0) => {
            app.dash.action_ask = None;
            run(app, ui.ctx(), wid, idx, &a);
        }
        None if enter => {
            app.dash.action_ask = None;
            run(app, ui.ctx(), wid, idx, &a);
        }
        Some(_) => app.dash.action_ask = None,
        None if esc => app.dash.action_ask = None,
        None => {}
    }
}

enum Req {
    AddStep(egui::Pos2),
    Tool(usize, egui::Pos2),
    Sound(usize, egui::Pos2),
}

fn edit_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut e) = app.dash.action_edit.take() else { return };
    let mut req = None;
    let mut try_it = false;
    let ok = !e.a.steps.is_empty();
    let pick = w::dialog(ui.ctx(), p, if e.idx.is_some() { "Edit action" } else { "New action" }, 580.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 532.0;
        let row = |ui: &mut Ui, h: f32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            Rect::from_min_size(pos2(x0, r.top()), vec2(fw, h))
        };
        // preview tile + name + ask
        let r = row(ui, 76.0);
        let pr = Rect::from_min_size(r.min, vec2(120.0, 76.0));
        tile(ui, pr, &e.a, false, false);
        let nx = pr.right() + 16.0;
        ui.painter().text(pos2(nx, r.top() + 8.0), Align2::LEFT_CENTER, "Name", font(13.0), p.text2);
        w::text_box_at(ui, p, Rect::from_min_size(pos2(nx, r.top() + 20.0), vec2(r.right() - nx, 32.0)), Id::new("act-name"), &mut e.a.name, "Game night, Focus, Lights out\u{2026}");
        let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(nx - 2.0, r.top() + 54.0), vec2(300.0, 26.0))));
        w::checkbox(&mut cu, p, &mut e.a.ask, "Ask before running");
        ui.add_space(12.0);
        // colours
        let r = row(ui, 30.0);
        for (i, (top, bottom)) in COLORS.iter().enumerate() {
            let c = pos2(r.left() + 15.0 + i as f32 * 36.0, r.center().y);
            let cr = Rect::from_center_size(c, vec2(30.0, 30.0));
            let resp = ui.interact(cr, Id::new("act-col").with(i), Sense::click());
            gradient_tile(ui.painter(), Rect::from_center_size(c, vec2(24.0, 24.0)), 12.0, *top, *bottom);
            if e.a.color as usize == i {
                ui.painter().circle_stroke(c, 15.0, Stroke::new(2.0, p.text));
            } else if resp.hovered() {
                ui.painter().circle_stroke(c, 15.0, Stroke::new(1.0, p.text3));
            }
            if resp.clicked() {
                e.a.color = i as u8;
            }
        }
        ui.add_space(8.0);
        // icons, two rows
        let per = 16;
        for line in 0..GLYPHS.len().div_ceil(per) {
            let r = row(ui, 32.0);
            for (k, g) in GLYPHS.iter().enumerate().skip(line * per).take(per) {
                let j = k - line * per;
                let gr = Rect::from_min_size(pos2(r.left() + j as f32 * 33.25, r.top()), vec2(31.0, 31.0));
                let resp = ui.interact(gr, Id::new("act-g").with(k), Sense::click());
                let on = e.a.glyph == *g;
                if on {
                    ui.painter().rect_filled(gr, w::r(6), COLORS[e.a.color as usize % COLORS.len()].1);
                } else if resp.hovered() {
                    ui.painter().rect_filled(gr, w::r(6), p.hover);
                }
                ui.painter().text(gr.center(), Align2::CENTER_CENTER, *g, icon(15.0), if on { Color32::WHITE } else { p.text });
                if resp.clicked() {
                    e.a.glyph = g.to_string();
                }
            }
        }
        ui.add_space(12.0);
        // steps
        let r = row(ui, 24.0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Steps", semi(14.0), p.text);
        ui.painter().text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, "They run in order, top to bottom", font(12.0), p.text3);
        ui.add_space(6.0);
        let list_h = (e.a.steps.len() as f32 * 86.0).clamp(60.0, 260.0);
        let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), list_h), Sense::hover());
        let lr = Rect::from_min_size(pos2(x0, lr.top()), vec2(fw + 8.0, list_h));
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(lr));
        lui.set_clip_rect(lr);
        let mut remove = None;
        let mut swap = None;
        egui::ScrollArea::vertical().id_salt("act-steps").auto_shrink([false, false]).show(&mut lui, |ui| {
            if e.a.steps.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(fw, 56.0), Sense::hover());
                ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "No steps yet: add one below", font(13.0), p.text3);
            }
            for i in 0..e.a.steps.len() {
                let (r, _) = ui.allocate_exact_size(vec2(fw, 80.0), Sense::hover());
                ui.painter().rect_filled(r, w::r(6), p.control);
                ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
                let k = e.a.steps[i].kind();
                let (top, bottom) = COLORS[e.a.color as usize % COLORS.len()];
                gradient_tile(ui.painter(), Rect::from_min_size(r.min + vec2(10.0, 8.0), vec2(22.0, 22.0)), 6.0, top, bottom);
                ui.painter().text(r.min + vec2(21.0, 19.0), Align2::CENTER_CENTER, KINDS[k].2, icon(11.0), Color32::WHITE);
                ui.painter().text(r.min + vec2(42.0, 19.0), Align2::LEFT_CENTER, format!("{}. {}", i + 1, KINDS[k].1), semi(13.0), p.text);
                if i > 0 && cards::tool_button(ui, p, Rect::from_center_size(pos2(r.right() - 76.0, r.top() + 19.0), vec2(26.0, 24.0)), Id::new("act-s-up").with(i), glyph::CHEVRON_UP, "Move up") {
                    swap = Some((i, i - 1));
                }
                if i + 1 < e.a.steps.len() && cards::tool_button(ui, p, Rect::from_center_size(pos2(r.right() - 46.0, r.top() + 19.0), vec2(26.0, 24.0)), Id::new("act-s-dn").with(i), glyph::CHEVRON_DOWN, "Move down") {
                    swap = Some((i, i + 1));
                }
                if cards::tool_button(ui, p, Rect::from_center_size(pos2(r.right() - 16.0, r.top() + 19.0), vec2(26.0, 24.0)), Id::new("act-s-del").with(i), glyph::DISMISS, "Remove") {
                    remove = Some(i);
                }
                let fr = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 38.0), vec2(r.width() - 20.0, 32.0));
                if let Some(rq) = step_fields(ui, p, fr, i, &mut e.a.steps[i]) {
                    req = Some(rq);
                }
                ui.add_space(6.0);
            }
        });
        if let Some(i) = remove {
            e.a.steps.remove(i);
        }
        if let Some((a, b)) = swap {
            e.a.steps.swap(a, b);
        }
        ui.add_space(8.0);
        let r = row(ui, 32.0);
        let ab = Rect::from_min_size(r.min, vec2(150.0, 32.0));
        if cards::icon_text_button(ui, p, ab, Id::new("act-add-step"), glyph::ADD, "Add a step", false) {
            req = Some(Req::AddStep(ab.left_bottom() + vec2(0.0, 4.0)));
        }
        let tb = Rect::from_min_size(pos2(ab.right() + 8.0, r.top()), vec2(110.0, 32.0));
        if !e.a.steps.is_empty() && cards::icon_text_button(ui, p, tb, Id::new("act-try"), glyph::PLAY, "Try it", false) {
            try_it = true;
        }
        if let Some(st) = status(0, 0) {
            let age = now_s() - st.at;
            let (msg, col) = match st.state {
                0 => ("Running\u{2026}".to_string(), p.text2),
                1 if age < 3.0 => ("Done".to_string(), Color32::from_rgb(0x4F, 0xC9, 0x7E)),
                2 if age < 8.0 => (st.msg.clone(), Color32::from_rgb(0xF0, 0x6A, 0x6A)),
                _ => (String::new(), p.text3),
            };
            ui.painter().text(pos2(tb.right() + 12.0, r.center().y), Align2::LEFT_CENTER, msg, font(12.0), col);
        }
        ui.add_space(14.0);
        w::dialog_buttons(ui, p, &[("Save", true), ("Cancel", false)], ok)
    });
    if try_it {
        run(app, ui.ctx(), 0, 0, &e.a);
    }
    match req {
        Some(Req::AddStep(pos)) => {
            let items = KINDS.iter().enumerate().map(|(k, (_, label, g))| MenuItem::act(w::sid(format!("dactstep:{k}")), *label, g)).collect();
            app.open_menu(ui.ctx(), pos, items);
        }
        Some(Req::Tool(i, pos)) => {
            let mut items = vec![MenuItem::act(w::sid(format!("dacttool:{i}:act:picker")), "Pick a color", glyph::EYEDROPPER), MenuItem::act(w::sid(format!("dacttool:{i}:act:ruler")), "Screen ruler", "\u{ED5E}"), MenuItem::act(w::sid(format!("dacttool:{i}:act:protractor")), "Protractor", "\u{E7AD}"), MenuItem::Sep];
            items.extend(Page::NAV.iter().filter(|pg| app.shown(**pg)).map(|pg| MenuItem::act(w::sid(format!("dacttool:{i}:page:{}", pg.slug())), pg.title(), pg.glyph())));
            app.open_menu(ui.ctx(), pos, items);
        }
        Some(Req::Sound(i, pos)) => {
            let mut items: Vec<MenuItem> = crate::sys::sounds::BUILTIN.iter().map(|b| MenuItem::act(w::sid(format!("dactsnd:{i}:{}", b.id)), b.name, "")).collect();
            let customs = crate::sys::sounds::customs();
            if !customs.is_empty() {
                items.push(MenuItem::Sep);
                items.extend(customs.iter().map(|(id, name)| MenuItem::act(w::sid(format!("dactsnd:{i}:{id}")), name.clone(), "")));
            }
            app.open_menu(ui.ctx(), pos, items);
        }
        None => {}
    }
    if let Some(pick) = app.take_pick("dactstep:") {
        if let Ok(k) = pick["dactstep:".len()..].parse::<usize>() {
            e.a.steps.push(Step::new(k));
            if e.a.name.is_empty() && e.a.steps.len() == 1 {
                e.a.glyph = match k {
                    0 => "\u{E8B7}",
                    1 => "\u{E774}",
                    3 => "\u{E916}",
                    4 => "\u{EC4F}",
                    7 => "\u{E756}",
                    9 => "\u{E72E}",
                    _ => GLYPHS[0],
                }
                .into();
            }
        }
    }
    if let Some(pick) = app.take_pick("dacttool:") {
        let rest = &pick["dacttool:".len()..];
        if let Some((i, t)) = rest.split_once(':') {
            if let (Ok(i), Some(Step::Tool { target })) = (i.parse::<usize>(), i.parse::<usize>().ok().and_then(|i| e.a.steps.get_mut(i))) {
                let _ = i;
                *target = t.to_string();
            }
        }
    }
    if let Some(pick) = app.take_pick("dactsnd:") {
        let rest = &pick["dactsnd:".len()..];
        if let Some((i, id)) = rest.split_once(':') {
            if let Some(Step::Sound { id: cur }) = i.parse::<usize>().ok().and_then(|i| e.a.steps.get_mut(i)) {
                *cur = id.to_string();
                crate::sys::sounds::play_bg(id, app.s.volume.max(0.15), crate::sys::sounds::Mode::Preview);
            }
        }
    }
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape)) && app.menu.is_none();
    let _ = typing;
    match pick {
        Some(0) => {
            if e.a.name.trim().is_empty() {
                e.a.name = e.a.steps.first().map(|s| s.summary()).unwrap_or_else(|| "Action".into()).chars().take(22).collect();
            }
            let wid = e.wid;
            if let Some(v) = board_mut(app).widgets.iter_mut().find(|v| v.id == wid) {
                match e.idx {
                    Some(i) if i < v.actions.len() => v.actions[i] = e.a.clone(),
                    _ => v.actions.push(e.a.clone()),
                }
            }
            app.dash.action_edit = None;
        }
        Some(_) => app.dash.action_edit = None,
        None if esc => app.dash.action_edit = None,
        None => app.dash.action_edit = Some(e),
    }
}

/// The controls for one step, in `r` (32 px tall).
fn step_fields(ui: &mut Ui, p: &Palette, r: Rect, i: usize, s: &mut Step) -> Option<Req> {
    let id = Id::new("act-f").with(i);
    match s {
        Step::Open { path } => {
            let tw = r.width() - 2.0 * 92.0 - 16.0;
            w::text_box_at(ui, p, Rect::from_min_size(r.min, vec2(tw, 32.0)), id.with("p"), path, "C:\\Games\\game.exe, a folder, or steam://");
            let b1 = Rect::from_min_size(pos2(r.left() + tw + 8.0, r.top()), vec2(92.0, 32.0));
            let b2 = Rect::from_min_size(pos2(b1.right() + 8.0, r.top()), vec2(92.0, 32.0));
            if cards::button_at(ui, p, b1, id.with("file"), "File\u{2026}", false, true) {
                if let Some(f) = rfd::FileDialog::new().set_title("Pick an app or file").pick_file() {
                    *path = f.to_string_lossy().to_string();
                }
            }
            if cards::button_at(ui, p, b2, id.with("dir"), "Folder\u{2026}", false, true) {
                if let Some(f) = rfd::FileDialog::new().set_title("Pick a folder").pick_folder() {
                    *path = f.to_string_lossy().to_string();
                }
            }
        }
        Step::Web { url } => {
            w::text_box_at(ui, p, r, id.with("u"), url, "youtube.com, https://\u{2026}");
        }
        Step::Run { cmd, show } => {
            let tw = r.width() - 170.0;
            w::text_box_at(ui, p, Rect::from_min_size(r.min, vec2(tw, 32.0)), id.with("c"), cmd, "A command, like: ipconfig /flushdns");
            let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.left() + tw + 12.0, r.top()), vec2(160.0, 32.0))));
            w::checkbox(&mut cu, p, show, "Show a window");
        }
        Step::Tool { target } => {
            let br = Rect::from_min_size(r.min, vec2(260.0, 32.0));
            let label = tool_name(target);
            let label = label.strip_prefix("the ").map(|s| s.to_string()).unwrap_or(label);
            let mut chars = label.chars();
            let label = chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default();
            if w::combo_box(ui, p, br, id.with("t"), &label, true).clicked() {
                return Some(Req::Tool(i, br.left_bottom() + vec2(0.0, 4.0)));
            }
        }
        Step::Timer { mins, name } => {
            w::stepper(ui, p, Rect::from_min_size(r.min, vec2(150.0, 32.0)), id.with("m"), mins, 1.0, 1.0, 600.0, " min");
            w::text_box_at(ui, p, Rect::from_min_size(pos2(r.left() + 162.0, r.top()), vec2(r.width() - 162.0, 32.0)), id.with("n"), name, "Name (optional)");
        }
        Step::Copy { text } => {
            w::text_box_at(ui, p, r, id.with("x"), text, "The text to copy");
        }
        Step::Media { key } => {
            if let Some(k) = cards::segmented(ui, p, r, id.with("k"), &MEDIA, *key as usize) {
                *key = k as u8;
            }
        }
        Step::Sound { id: sid } => {
            let br = Rect::from_min_size(r.min, vec2(220.0, 32.0));
            if w::combo_box(ui, p, br, id.with("s"), &crate::sys::sounds::name(sid), true).clicked() {
                return Some(Req::Sound(i, br.left_bottom() + vec2(0.0, 4.0)));
            }
        }
        Step::Wait { secs } => {
            w::stepper(ui, p, Rect::from_min_size(r.min, vec2(150.0, 32.0)), id.with("w"), secs, 1.0, 1.0, 600.0, " s");
            ui.painter().text(pos2(r.left() + 166.0, r.center().y), Align2::LEFT_CENTER, "Gives an app time to open before the next step", font(12.0), p.text3);
        }
        Step::Lock => {
            ui.painter().text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, "Locks Windows, like Win+L. Your apps keep running", font(12.0), p.text3);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_round_trip() {
        let a = templates();
        let s = serde_json::to_string(&a).unwrap();
        assert!(s.contains("\"do\":\"timer\"") && s.contains("\"do\":\"lock\""), "{s}");
        let back: Vec<Action> = serde_json::from_str(&s).unwrap();
        assert_eq!(a, back);
        for k in 0..KINDS.len() {
            assert_eq!(Step::new(k).kind(), k);
        }
    }

    #[test]
    fn expands_env() {
        std::env::set_var("KT_TEST_DIR", "C:\\x");
        assert_eq!(expand("%KT_TEST_DIR%\\y"), "C:\\x\\y");
        assert_eq!(expand("100% sure"), "100% sure");
        assert_eq!(expand("\"C:\\a b\\c.exe\""), "C:\\a b\\c.exe");
    }
}
