//! Every dashboard widget. To add one: write a `draw` function (and an `extra` one if it needs settings that
//! aren't a plain toggle / choice / slider / text), then add a `Spec` to `SPECS`. The editor, the widget library,
//! saving, undo and the inspector pick it up from there.

use super::{Cx, Link, Widget};
use crate::app::{App, Page};
use crate::sys::human_size;
use crate::theme::{font, glyph, icon, light, semi};
use crate::ui::cards;
use crate::ui::chart;
use crate::ui::widgets::{self as w, MenuItem};
use crate::ui::setup::elided;
use crate::ui::{calendar, calories, clipboard, clock, color, fitness, network, stopwatch, timer, weather};
use chrono::{Datelike, Timelike};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};

pub type Draw = fn(&mut App, &mut Ui, Rect, &mut Widget, &Cx);
/// Custom inspector section: draws at the top of `r` (its width), returns the height used.
pub type Extra = fn(&mut App, &mut Ui, Rect, &mut Widget) -> f32;

pub enum Opt {
    /// key, label, default
    Toggle(&'static str, &'static str, bool),
    /// key, label, choices, default
    Choice(&'static str, &'static str, &'static [&'static str], usize),
    /// key, label, min, max, default
    Slider(&'static str, &'static str, f32, f32, f32),
    /// key, label, default
    Text(&'static str, &'static str, &'static str),
}

pub const CATS: [&str; 7] = ["All", "Time", "System", "Productivity", "Tools", "Decor", "Health"];

pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub glyph: &'static str,
    /// index into CATS
    pub cat: usize,
    pub hue: Color32,
    /// default and smallest size, in grid cells
    pub size: (i32, i32),
    pub min: (i32, i32),
    /// look for a new one: 0 board default, 3 no card
    pub style: u8,
    pub opts: &'static [Opt],
    pub extra: Option<Extra>,
    pub draw: Draw,
}

const BLUE: Color32 = Color32::from_rgb(0x4F, 0xB3, 0xF6);
const VIOLET: Color32 = Color32::from_rgb(0x9C, 0x7B, 0xF2);
const GREEN: Color32 = Color32::from_rgb(0x4F, 0xC9, 0x7E);
const ORANGE: Color32 = Color32::from_rgb(0xF2, 0xA3, 0x3A);
const PINK: Color32 = Color32::from_rgb(0xE8, 0x6A, 0xC5);
const TEAL: Color32 = Color32::from_rgb(0x4C, 0xC2, 0xA0);
const RED: Color32 = Color32::from_rgb(0xF0, 0x52, 0x5F);
const YELLOW: Color32 = Color32::from_rgb(0xF2, 0xC1, 0x4E);
const SKY: Color32 = Color32::from_rgb(0x5A, 0xA9, 0xF0);
const LIME: Color32 = Color32::from_rgb(0xA8, 0xB4, 0x50);

pub static SPECS: &[Spec] = &[
    Spec { id: "greeting", name: "Greeting", desc: "Good morning, the date, the time and the weather", glyph: glyph::HOME, cat: 1, hue: BLUE, size: (24, 3), min: (8, 2), style: 3,
        opts: &[Opt::Text("name", "Name (empty: the one from Settings)", ""), Opt::Toggle("clock", "Show the time", true), Opt::Toggle("weather", "Show the weather", true), Opt::Toggle("sky", "Living sky behind it (at the top of the board)", true), Opt::Toggle("day", "Your day under the date", true)], extra: None, draw: greeting },
    Spec { id: "clock", name: "Clock", desc: "Digital or analog, here or any city", glyph: "\u{E917}", cat: 1, hue: Color32::from_rgb(0x7A, 0x9B, 0xFF), size: (6, 4), min: (3, 2), style: 0,
        opts: &[Opt::Choice("style", "Style", &["Digital", "Analog"], 0), Opt::Toggle("seconds", "Seconds", true), Opt::Toggle("date", "Date", true)], extra: Some(clock_extra), draw: clock_w },
    Spec { id: "worldclocks", name: "World clocks", desc: "Your Time page cities, with their offset", glyph: "\u{E909}", cat: 1, hue: Color32::from_rgb(0x7A, 0x9B, 0xFF), size: (6, 5), min: (4, 3), style: 0,
        opts: &[], extra: None, draw: worldclocks },
    Spec { id: "weather", name: "Weather", desc: "Now, today's high and low, the next hours", glyph: "\u{E753}", cat: 1, hue: BLUE, size: (8, 5), min: (4, 3), style: 0,
        opts: &[Opt::Toggle("sky", "Sky background", true), Opt::Toggle("hourly", "Next hours", true)], extra: Some(weather_extra), draw: weather_w },
    Spec { id: "calendar", name: "Calendar", desc: "This month, your events and holidays", glyph: glyph::CALENDAR, cat: 1, hue: RED, size: (8, 6), min: (3, 3), style: 0,
        opts: &[Opt::Toggle("upcoming", "Coming up (when wide)", true)], extra: None, draw: calendar_w },
    Spec { id: "system", name: "System", desc: "CPU, GPU and memory at a glance", glyph: "\u{E950}", cat: 2, hue: GREEN, size: (8, 5), min: (5, 3), style: 0,
        opts: &[Opt::Toggle("temp", "GPU temperature", true)], extra: None, draw: system },
    Spec { id: "cpu", name: "CPU", desc: "Load graph and clock speed", glyph: glyph::PROCESSES, cat: 2, hue: GREEN, size: (6, 4), min: (4, 3), style: 0, opts: &[], extra: None, draw: graph_w },
    Spec { id: "gpu", name: "GPU", desc: "Load, temperature, VRAM", glyph: glyph::GPU, cat: 2, hue: GREEN, size: (6, 4), min: (4, 3), style: 0, opts: &[], extra: None, draw: graph_w },
    Spec { id: "memory", name: "Memory", desc: "RAM in use, with a graph", glyph: glyph::MEMORY, cat: 2, hue: GREEN, size: (6, 4), min: (4, 3), style: 0, opts: &[], extra: None, draw: graph_w },
    Spec { id: "network", name: "Network", desc: "Download, upload and ping", glyph: "\u{E701}", cat: 2, hue: SKY, size: (8, 4), min: (4, 3), style: 0,
        opts: &[Opt::Toggle("ping", "Ping", true)], extra: None, draw: network_w },
    Spec { id: "speedtest", name: "Speed test", desc: "Test your internet, see the last result", glyph: crate::ui::speed::G_SPEED, cat: 2, hue: Color32::from_rgb(0x38, 0xC8, 0xD8), size: (8, 4), min: (4, 3), style: 0, opts: &[], extra: None, draw: speed_w },
    Spec { id: "disks", name: "Drives", desc: "Free space on every drive", glyph: "\u{EDA2}", cat: 2, hue: Color32::from_rgb(0xEE, 0x8A, 0x4C), size: (6, 4), min: (4, 2), style: 0, opts: &[], extra: None, draw: disks },
    Spec { id: "timers", name: "Timers", desc: "Your countdowns, start one in a click", glyph: glyph::CLOCK, cat: 3, hue: ORANGE, size: (6, 5), min: (4, 3), style: 0,
        opts: &[Opt::Toggle("presets", "Quick-start buttons", true)], extra: None, draw: timers },
    Spec { id: "alarms", name: "Alarms", desc: "Your next alarms and reminders, switch them on and off", glyph: crate::ui::alarms::GLYPH, cat: 1, hue: Color32::from_rgb(0xF0, 0x6E, 0x5A), size: (6, 5), min: (4, 3), style: 0,
        opts: &[], extra: None, draw: alarms_w },
    Spec { id: "stopwatch", name: "Stopwatch", desc: "Start, lap, reset", glyph: glyph::STOPWATCH, cat: 3, hue: TEAL, size: (5, 4), min: (4, 3), style: 0, opts: &[], extra: None, draw: stopwatch_w },
    Spec { id: "notes", name: "Notes", desc: "A sticky note you type straight into", glyph: glyph::EDIT, cat: 3, hue: YELLOW, size: (6, 5), min: (3, 2), style: 0,
        opts: &[Opt::Choice("paper", "Paper", &["Card", "Yellow", "Pink", "Blue", "Green", "Purple"], 0), Opt::Choice("size", "Text", &["Small", "Medium", "Large"], 1)], extra: None, draw: notes },
    Spec { id: "shortcuts", name: "Shortcuts", desc: "Tools, apps, folders and websites, one click away", glyph: "\u{E8A9}", cat: 3, hue: VIOLET, size: (8, 3), min: (2, 2), style: 0,
        opts: &[Opt::Toggle("labels", "Labels", true)], extra: Some(shortcuts_extra), draw: shortcuts },
    Spec { id: "clipboard", name: "Clipboard", desc: "What you copied lately, click to copy again", glyph: "\u{E77F}", cat: 3, hue: Color32::from_rgb(0xB0, 0x8C, 0xF5), size: (6, 5), min: (4, 3), style: 0, opts: &[], extra: None, draw: clipboard_w },
    Spec { id: "authenticator", name: "Authenticator", desc: "Your two-factor codes, click one to copy it", glyph: crate::ui::auth::GLYPH, cat: 3, hue: Color32::from_rgb(0x8B, 0x6C, 0xF0), size: (6, 5), min: (4, 3), style: 0,
        opts: &[Opt::Toggle("hide", "Hide codes until you point at them", false), Opt::Text("filter", "Only accounts matching (empty: all)", "")], extra: None, draw: auth_w },
    Spec { id: "appupdates", name: "App updates", desc: "Which apps have updates, update them in one click", glyph: "\u{E71D}", cat: 2, hue: Color32::from_rgb(0x6C, 0x8C, 0xF5), size: (6, 5), min: (4, 3), style: 0,
        opts: &[], extra: None, draw: apps_w },
    Spec { id: "fitness", name: "Fitness", desc: "This week's workouts, your streak, start one in a click", glyph: fitness::GLYPH, cat: 6, hue: Color32::from_rgb(0xF2, 0x5C, 0x8C), size: (6, 4), min: (4, 3), style: 0,
        opts: &[], extra: None, draw: fitness_w },
    Spec { id: "calories", name: "Calories", desc: "What's left today, protein, carbs and fat, log food", glyph: calories::GLYPH, cat: 6, hue: Color32::from_rgb(0x8C, 0xC8, 0x4B), size: (6, 4), min: (4, 3), style: 0,
        opts: &[], extra: None, draw: calories_w },
    Spec { id: "tools", name: "All tools", desc: "Every KainzTools tool with its live state", glyph: glyph::WRENCH, cat: 4, hue: LIME, size: (16, 10), min: (4, 3), style: 3,
        opts: &[Opt::Toggle("live", "Live info", true)], extra: None, draw: tools },
    Spec { id: "actions", name: "Actions", desc: "Colourful buttons that do several things at once, like phone shortcuts", glyph: "\u{E945}", cat: 4, hue: ORANGE, size: (8, 3), min: (2, 2), style: 3,
        opts: &[], extra: Some(super::actions::extra), draw: super::actions::draw },
    Spec { id: "color", name: "Color", desc: "Your color, pick from the screen, recent ones", glyph: glyph::EYEDROPPER, cat: 4, hue: PINK, size: (6, 4), min: (3, 3), style: 0, opts: &[], extra: None, draw: color_w },
    Spec { id: "calc", name: "Quick math", desc: "Type a sum, Enter copies the answer", glyph: glyph::CALC, cat: 4, hue: Color32::from_rgb(0x5B, 0x9B, 0xF5), size: (6, 3), min: (4, 2), style: 0, opts: &[], extra: None, draw: calc_w },
    Spec { id: "find", name: "Find files", desc: "Search every file, Enter opens Find", glyph: glyph::SEARCH, cat: 4, hue: YELLOW, size: (8, 2), min: (4, 2), style: 0, opts: &[], extra: None, draw: find_w },
    Spec { id: "ask", name: "Ask AI", desc: "Tell an AI what you ate, did or need; it does it here", glyph: "\u{F4A5}", cat: 4, hue: VIOLET, size: (10, 2), min: (5, 1), style: 0, opts: &[], extra: None, draw: ask_w },
    Spec { id: "image", name: "Picture", desc: "Any image, as decoration or a photo frame", glyph: "\u{EB9F}", cat: 5, hue: PINK, size: (6, 5), min: (1, 1), style: 3,
        opts: &[Opt::Choice("fit", "Fit", &["Fill", "Whole", "Stretch"], 0), Opt::Slider("radius", "Corners", 0.0, 48.0, 12.0), Opt::Slider("opacity", "Opacity", 10.0, 100.0, 100.0)], extra: Some(image_extra), draw: image_w },
    Spec { id: "text", name: "Text", desc: "A heading or a label anywhere", glyph: "\u{E8D2}", cat: 5, hue: VIOLET, size: (8, 2), min: (2, 1), style: 3,
        opts: &[Opt::Text("text", "Text", "Hello"), Opt::Choice("size", "Size", &["S", "M", "L", "XL"], 2), Opt::Choice("align", "Align", &["Left", "Center", "Right"], 0), Opt::Toggle("accent", "Accent color", false)],
        extra: None, draw: text_w },
];

pub fn spec(id: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.id == id)
}

/// A new widget of a kind, with every option at its default.
pub fn make(kind: &str, id: u64) -> Widget {
    let s = spec(kind).expect("known widget kind");
    let mut w = Widget { id, kind: kind.into(), w: s.size.0, h: s.size.1, style: s.style, ..Default::default() };
    for o in s.opts {
        match o {
            Opt::Toggle(k, _, d) => w.set(k, *d),
            Opt::Choice(k, _, _, d) => w.set(k, *d as u64),
            Opt::Slider(k, _, _, _, d) => w.set(k, *d as f64),
            Opt::Text(k, _, d) => w.set(k, *d),
        }
    }
    if kind == "shortcuts" {
        w.list = default_shortcuts();
    }
    if kind == "actions" {
        w.actions = super::actions::default_actions();
    }
    // pictures float: they can go anywhere, over or behind the cards
    w.free = kind == "image";
    w
}

fn default_shortcuts() -> Vec<Link> {
    let mut v = vec![
        Link { label: "Pick a color".into(), target: "act:picker".into() },
        Link { label: "Screen ruler".into(), target: "act:ruler".into() },
        Link { label: "Find".into(), target: "page:find".into() },
        Link { label: "Compressor".into(), target: "page:compress".into() },
    ];
    if let Ok(home) = std::env::var("USERPROFILE") {
        v.push(Link { label: "Downloads".into(), target: format!("{home}\\Downloads") });
    }
    v
}

// ---------------------------------------------------------------- shared bits

const PAD: f32 = 16.0;

/// Small header: glyph + title on the left, a value on the right. Returns the body under it.
fn head(ui: &Ui, cx: &Cx, r: Rect, g: &str, title: &str, right: &str) -> Rect {
    let p = cx.p;
    let y = r.top() + PAD + 8.0;
    ui.painter().text(pos2(r.left() + PAD + 7.0, y), Align2::CENTER_CENTER, g, icon(13.0), cx.acc);
    let tx = r.left() + PAD + 22.0;
    let room = r.right() - PAD - tx;
    let show_right = head_fits(ui, r, title, right);
    let mut rw = 0.0;
    if show_right {
        let rg = ui.painter().layout_no_wrap(right.to_string(), font(12.0), p.text3);
        rw = rg.size().x + 10.0;
        ui.painter().galley(pos2(r.right() - PAD - rg.size().x, y - rg.size().y / 2.0), rg, p.text3);
    }
    elided(ui, pos2(tx, y), title, semi(13.0), p.text, room - rw);
    Rect::from_min_max(pos2(r.left() + PAD, r.top() + PAD + 26.0), pos2(r.right() - PAD, r.bottom() - PAD))
}

/// Whether `right` fits in a widget header next to `title` (the title may still be cut to ~80 px for it).
fn head_fits(ui: &Ui, r: Rect, title: &str, right: &str) -> bool {
    if right.is_empty() {
        return false;
    }
    let room = r.width() - 2.0 * PAD - 22.0;
    let tw = ui.painter().layout_no_wrap(title.to_string(), semi(13.0), Color32::WHITE).size().x;
    let rw = ui.painter().layout_no_wrap(right.to_string(), font(12.0), Color32::WHITE).size().x;
    tw.min(80.0) + 10.0 + rw <= room
}

/// Joins `parts` with dots, as many as fit in `w`.
fn fit_parts(ui: &Ui, parts: &[String], f: egui::FontId, w: f32) -> String {
    let mut out = String::new();
    for s in parts.iter().filter(|s| !s.is_empty()) {
        let next = if out.is_empty() { s.clone() } else { format!("{out}  \u{00B7}  {s}") };
        if ui.painter().layout_no_wrap(next.clone(), f.clone(), Color32::WHITE).size().x > w {
            break;
        }
        out = next;
    }
    out
}

/// 6.43 GiB -> "6.4", 63.7 -> "64"
fn gbs(b: u64) -> String {
    let g = b as f64 / 1_073_741_824.0;
    if g >= 10.0 { format!("{g:.0}") } else { format!("{g:.1}") }
}

/// A flat button inside a widget. Clicks only count when the dashboard is live (not editing, not a preview).
fn btn(ui: &mut Ui, cx: &Cx, r: Rect, id: Id, g: &str, text: &str, accent: bool) -> bool {
    let p = cx.p;
    let resp = ui.interact(r, id, if cx.live { Sense::click() } else { Sense::hover() });
    let fill = if accent { cx.acc } else { p.control };
    let fill = if resp.hovered() && cx.live { if accent { cx.acc.gamma_multiply(0.85) } else { p.control_hover } } else { fill };
    ui.painter().rect_filled(r, w::r(5), fill);
    if !accent {
        ui.painter().rect_stroke(r, w::r(5), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
    }
    let ink = if accent { ink_on(cx.acc) } else { p.text };
    let room = r.width() - 10.0;
    let tw = ui.painter().layout_no_wrap(text.to_string(), font(13.0), ink).size().x;
    if text.is_empty() || (!g.is_empty() && tw > room) {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, g, icon(13.0), ink);
    } else if g.is_empty() || tw + 20.0 > room {
        if tw > room {
            elided(ui, pos2(r.left() + 6.0, r.center().y), text, font(13.0), ink, room);
        } else {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, font(13.0), ink);
        }
    } else {
        let tg = ui.painter().layout_no_wrap(text.to_string(), font(13.0), ink);
        let tot = 14.0 + 6.0 + tg.size().x;
        let x = r.center().x - tot / 2.0;
        ui.painter().text(pos2(x + 7.0, r.center().y), Align2::CENTER_CENTER, g, icon(12.0), ink);
        ui.painter().galley(pos2(x + 20.0, r.center().y - tg.size().y / 2.0), tg, ink);
    }
    cx.live && resp.clicked()
}

/// Black or white, whichever reads on `c`.
pub fn ink_on(c: Color32) -> Color32 {
    if crate::theme::lum(c) > 0.5 { Color32::from_rgb(0x14, 0x16, 0x1A) } else { Color32::WHITE }
}

/// A widget with nothing to show: its icon in a soft accent circle (when there's room) over a short note.
fn empty_note(ui: &Ui, cx: &Cx, r: Rect, g: &str, text: &str) {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font(12.5), cx.p.text2, (r.width() - 24.0).min(260.0));
    job.halign = egui::Align::Center;
    let tg = ui.painter().layout_job(job);
    let with_icon = !g.is_empty() && r.height() >= 110.0;
    let total = tg.size().y + if with_icon { 64.0 } else { 0.0 };
    let top = r.center().y - total / 2.0;
    if with_icon {
        let c = pos2(r.center().x, top + 24.0);
        ui.painter().circle_filled(c, 26.0, cx.acc.gamma_multiply(0.13));
        ui.painter().circle_stroke(c, 26.0, Stroke::new(1.0, cx.acc.gamma_multiply(0.25)));
        ui.painter().text(c, Align2::CENTER_CENTER, g, icon(19.0), cx.acc);
    }
    ui.painter().galley(pos2(r.center().x, top + total - tg.size().y), tg, cx.p.text2);
}

fn hw(app: &App, cx: &Cx) -> crate::sys::monitor::Hw {
    use crate::sys::monitor;
    if app.cli.demo {
        monitor::demo().0
    } else if !cx.live && cx.preview {
        monitor::peek_hw().unwrap_or_else(|| monitor::demo().0)
    } else {
        monitor::hw()
    }
}

fn net(app: &App, cx: &Cx) -> crate::sys::monitor::Net {
    use crate::sys::monitor;
    if app.cli.demo {
        monitor::demo().1
    } else if !cx.live && cx.preview {
        monitor::peek_net().unwrap_or_else(|| monitor::demo().1)
    } else {
        monitor::net()
    }
}

/// (hour, minute, second with fraction, weekday 0=Mon, day, month 1-12, year) here or in an IANA zone.
fn time_parts(zone: &str) -> (u32, u32, f32, u32, u32, u32, i32) {
    let parts = |t: &dyn Fn() -> (u32, u32, u32, u32, u32, u32, u32, i32)| {
        let (h, m, s, ns, wd, d, mo, y) = t();
        (h, m, s as f32 + ns as f32 / 1e9, wd, d, mo, y)
    };
    if let Ok(tz) = zone.parse::<chrono_tz::Tz>() {
        let t = chrono::Utc::now().with_timezone(&tz);
        parts(&|| (t.hour(), t.minute(), t.second(), t.nanosecond().min(999_999_999), t.weekday().num_days_from_monday(), t.day(), t.month(), t.year()))
    } else {
        let t = chrono::Local::now();
        parts(&|| (t.hour(), t.minute(), t.second(), t.nanosecond().min(999_999_999), t.weekday().num_days_from_monday(), t.day(), t.month(), t.year()))
    }
}

const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The largest size of `font` (between lo and hi) at which `text` fits `w` x `h`.
fn fit(ui: &Ui, text: &str, f: fn(f32) -> egui::FontId, w: f32, h: f32, lo: f32, hi: f32) -> f32 {
    let base = ui.painter().layout_no_wrap(text.to_string(), f(100.0), Color32::WHITE).size();
    let s = (w / base.x.max(1.0) * 100.0).min(h / base.y.max(1.0) * 100.0);
    s.clamp(lo, hi)
}

// ---------------------------------------------------------------- time

fn greeting(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let (h, m, _, wday, d, mo, _) = time_parts("");
    let greet = match (mo, d, h) {
        _ if crate::ui::profile::birthday_today(app) => "Happy birthday",
        (12, 24, _) => "Merry Christmas Eve",
        (12, 25, _) => "Merry Christmas",
        (12, 31, 18..) => "Happy New Year's Eve",
        (1, 1, _) => "Happy New Year",
        (10, 31, _) => "Happy Halloween",
        (_, _, 0..=4) => "Up late",
        (_, _, 5..=11) => "Good morning",
        (_, _, 12..=17) => "Good afternoon",
        _ => "Good evening",
    };
    let name = match wd.s("name").trim() {
        "" => app.s.user_name.trim().to_string(),
        n => n.to_string(),
    };
    let line = if name.is_empty() { greet.to_string() } else { format!("{greet}, {name}") };
    // the clock moves out when it's narrow, the greeting shrinks to fit
    let show_clock = wd.b("clock", true) && r.width() >= 460.0;
    let x = r.left() + if wd.style == 3 { 0.0 } else { 24.0 };
    let avail = r.width() - if wd.style == 3 { 0.0 } else { 48.0 } - if show_clock { 200.0 } else { 0.0 };
    let big = fit(ui, &line, semi, avail, r.height() * 0.34, 14.0, 34.0);
    let cy = r.center().y;
    let right = r.right() - if wd.style == 3 { 0.0 } else { 24.0 };
    ui.painter().with_clip_rect(r).text(pos2(x, cy - big * 0.45), Align2::LEFT_CENTER, line, semi(big), p.text);
    let mut sub = format!("{}, {} {}", WEEKDAYS[wday as usize], d, MONTHS[mo as usize - 1]);
    if wd.b("day", true) {
        for bit in your_day(app) {
            sub.push_str("   \u{00B7}   ");
            sub.push_str(&bit);
        }
    }
    let sf = font((big * 0.45).max(12.0));
    let sub = w::elide(ui.painter(), &sub, sf.clone(), avail);
    ui.painter().with_clip_rect(r).text(pos2(x, cy + big * 0.62), Align2::LEFT_CENTER, sub, sf, p.text2);
    if show_clock {
        let (hh, h12) = if clock::h12(app) { (if h % 12 == 0 { 12 } else { h % 12 }, true) } else { (h, false) };
        let txt = if h12 { format!("{hh}:{m:02}") } else { format!("{hh:02}:{m:02}") };
        let cs = (r.height() * 0.5).clamp(26.0, 56.0);
        let has_wx = wd.b("weather", true) && weather::selected(app).is_some_and(|pl| pl.fc.is_some());
        let ty = if has_wx { cy - cs * 0.3 } else { cy };
        ui.painter().text(pos2(right, ty), Align2::RIGHT_CENTER, txt, light(cs), p.text);
        if has_wx {
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r));
            if weather::home_chip(app, &mut cui, pos2(right, ty + cs * 0.68)) && cx.live {
                app.set_page(Page::Weather);
            }
        }
    }
}

/// The greeting's second line after the date: the next thing on your calendar in the next 3 days, and your
/// next alarm if it rings within 16 hours.
fn your_day(app: &App) -> Vec<String> {
    use chrono::{Local, TimeZone, Timelike};
    let mut out = Vec::new();
    out.extend(crate::ui::profile::bed_soon(app));
    let today = calendar::today();
    if let Some((date, title, _)) = calendar::upcoming(app, 1, 3).into_iter().next() {
        out.push(match (date - today).num_days() {
            0 => format!("Today: {title}"),
            1 => format!("{title} tomorrow"),
            n => format!("{title} in {n} days"),
        });
    }
    let now = crate::sys::now_ms();
    if let Some((t, _)) = crate::ui::alarms::next(app) {
        if t > now && t - now < 16 * 3_600_000 {
            if let Some(lt) = Local.timestamp_millis_opt(t).single() {
                let (hh, mm) = (lt.hour(), lt.minute());
                let s = if clock::h12(app) { format!("{}:{mm:02} {}", if hh % 12 == 0 { 12 } else { hh % 12 }, if hh < 12 { "AM" } else { "PM" }) } else { format!("{hh:02}:{mm:02}") };
                out.push(format!("Alarm {s}"));
            }
        }
    }
    out
}

fn clock_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let zone = wd.s("zone").to_string();
    let city = wd.s("city").to_string();
    let (h, m, s, wday, d, mo, _) = time_parts(&zone);
    let secs = wd.b("seconds", true);
    let date = wd.b("date", true);
    let label = if city.is_empty() { format!("{}, {} {}", &WEEKDAYS[wday as usize][..3], d, &MONTHS[mo as usize - 1][..3]) } else { city.clone() };
    if wd.i("style", 0) == 1 {
        let foot = if date || !city.is_empty() { 22.0 } else { 0.0 };
        let rad = ((r.width() - 32.0).min(r.height() - 32.0 - foot) / 2.0).max(10.0);
        let c = pos2(r.center().x, r.top() + 16.0 + rad + ((r.height() - 32.0 - foot) / 2.0 - rad).max(0.0));
        clock::analog(ui.painter(), p, c, rad, h, m, s, (6..18).contains(&h), secs);
        if foot > 0.0 {
            ui.painter().with_clip_rect(r).text(pos2(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, label, font(12.0), p.text2);
        }
        return;
    }
    let h12 = clock::h12(app);
    let hh = if h12 { if h % 12 == 0 { 12 } else { h % 12 } } else { h };
    let main = if h12 { format!("{hh}:{m:02}") } else { format!("{hh:02}:{m:02}") };
    let foot = if date || !city.is_empty() { 26.0 } else { 0.0 };
    let avail_w = r.width() - 32.0 - if secs { r.width() * 0.2 } else { 0.0 };
    let size = fit(ui, &main, light, avail_w, r.height() - 28.0 - foot, 18.0, 120.0);
    let g = ui.painter().layout_no_wrap(main, light(size), p.text);
    let sg = ui.painter().layout_no_wrap(format!("{:02}", s as u32), light(size * 0.42), cx.acc);
    let tot = g.size().x + if secs { sg.size().x + 6.0 } else { 0.0 };
    let x = r.center().x - tot / 2.0;
    let y = r.center().y - foot / 2.0 - g.size().y / 2.0;
    let gh = g.size().y;
    ui.painter().galley(pos2(x, y), g, p.text);
    if secs {
        ui.painter().galley(pos2(x + tot - sg.size().x, y + gh * 0.78 - sg.size().y), sg, cx.acc);
    }
    if foot > 0.0 {
        let foot = if h12 { format!("{} \u{00B7} {label}", if h < 12 { "AM" } else { "PM" }) } else { label };
        ui.painter().with_clip_rect(r).text(pos2(r.center().x, y + gh + 10.0), Align2::CENTER_CENTER, foot, font(13.0), p.text2);
    }
}

fn clock_extra(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget) -> f32 {
    let city = wd.s("city").to_string();
    let mut items = vec![MenuItem::act("dzone:", "This PC", "")];
    let mut seen = std::collections::HashSet::new();
    for pl in app.s.clock.cities.iter().chain(app.s.weather.places.iter()) {
        if !pl.tz.is_empty() && seen.insert(pl.name.clone()) {
            items.push(MenuItem::act(w::sid(format!("dzone:{}|{}", pl.tz, pl.name)), pl.name.clone(), ""));
        }
    }
    super::row_combo(app, ui, r, "Time zone", "dzone", if city.is_empty() { "This PC" } else { &city }, items);
    if let Some(pick) = app.take_pick("dzone:") {
        let v = &pick["dzone:".len()..];
        let (tz, name) = v.split_once('|').unwrap_or(("", ""));
        wd.set("zone", tz);
        wd.set("city", name);
    }
    if app.s.clock.cities.is_empty() && app.s.weather.places.is_empty() {
        ui.painter().text(pos2(r.left(), r.top() + 66.0), Align2::LEFT_CENTER, "Add cities on the Time page to pick them here", font(11.0), app.pal.text3);
        return 80.0;
    }
    60.0
}

fn worldclocks(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let body = head(ui, cx, r, "\u{E909}", "World clocks", "");
    let cities = app.s.clock.cities.clone();
    if cities.is_empty() {
        empty_note(ui, cx, body, "\u{E909}", "Add cities on the Time page and they show up here");
        return;
    }
    let h12 = clock::h12(app);
    let rh = 40.0f32.min(body.height() / cities.len().max(1) as f32).max(28.0);
    let now = crate::sys::now_ms();
    for (i, c) in cities.iter().enumerate() {
        let y = body.top() + i as f32 * rh;
        if y + rh > body.bottom() + 4.0 {
            break;
        }
        let row = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), rh));
        let day = clock::sun_elevation(now, c.lat, c.lon) > -0.833;
        ui.painter().circle_filled(pos2(row.left() + 5.0, row.center().y), 4.0, if day { YELLOW } else { Color32::from_rgb(0x6C, 0x7A, 0xA8) });
        let t = clock::time_in(&c.tz, h12).unwrap_or_default();
        let tg = ui.painter().layout_no_wrap(t, semi(15.0), p.text);
        let tw = tg.size().x;
        ui.painter().galley(pos2(row.right() - tw, row.center().y - tg.size().y / 2.0), tg, p.text);
        let off = clock::offset_from_here(&c.tz).map(clock::fmt_offset).unwrap_or_default();
        let room = row.right() - tw - 8.0 - (row.left() + 16.0);
        elided(ui, pos2(row.left() + 16.0, row.center().y - 7.0), &c.name, font(13.0), p.text, room);
        elided(ui, pos2(row.left() + 16.0, row.center().y + 9.0), &off, font(11.0), p.text3, room);
    }
}

fn weather_place(app: &App, wd: &Widget) -> Option<weather::Place> {
    let want = wd.s("place");
    if !want.is_empty() {
        if let Some(pl) = app.s.weather.places.iter().find(|p| p.name == want) {
            return Some(pl.clone());
        }
    }
    weather::selected(app).cloned()
}

fn ask_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let c = pos2(r.left() + PAD + 8.0, r.center().y);
    crate::ui::ask::sparkle(ui.painter(), c, 8.0, cx.acc);
    let tr = Rect::from_min_max(pos2(c.x + 18.0, r.center().y - 16.0), pos2(r.right() - PAD, r.center().y + 16.0));
    let hint = "Ask AI: what did you eat or do?";
    if !cx.live {
        ui.painter().with_clip_rect(tr).text(tr.left_center(), Align2::LEFT_CENTER, hint, font(14.0), cx.p.text2);
        return;
    }
    let id = cx.id.with("ask");
    let te = egui::TextEdit::singleline(&mut wd.text).id(id).frame(egui::Frame::NONE).font(font(14.0)).text_color(cx.p.text).vertical_align(egui::Align::Center).desired_width(tr.width());
    let resp = ui.put(tr, te.hint_text(egui::RichText::new(hint).color(cx.p.text2).font(font(14.0))));
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !wd.text.trim().is_empty() {
        let q = std::mem::take(&mut wd.text);
        crate::ui::ask::ask(app, ui.ctx(), &q);
    }
}

fn weather_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let Some(pl) = weather_place(app, wd) else {
        if wd.style != 3 {
            let body = head(ui, cx, r, "\u{E753}", "Weather", "");
            empty_note(ui, cx, body, "\u{E753}", "Add a place on the Weather page");
        }
        return;
    };
    let Some(fc) = pl.fc.clone() else {
        let body = head(ui, cx, r, "\u{E753}", &pl.name, "");
        empty_note(ui, cx, body, "", "Loading the forecast...");
        return;
    };
    let f = weather::fahrenheit(app);
    let c = &fc.current;
    let sky = wd.b("sky", true);
    let (ink, ink2) = if sky {
        let (top, bot) = weather::sky_colors(weather::wmo(c.code).1, c.is_day);
        weather::rounded_gradient(ui.painter(), r, 8.0, top, bot);
        (Color32::WHITE, Color32::from_white_alpha(200))
    } else {
        (p.text, p.text2)
    };
    let pt = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    pt.text(pos2(r.left() + PAD, r.top() + PAD + 8.0), Align2::LEFT_CENTER, &pl.name, semi(14.0), ink);
    let big = (r.height() * 0.26).clamp(26.0, 54.0);
    let tt = weather::temp(c.temp, f);
    pt.text(pos2(r.left() + PAD - 2.0, r.top() + PAD + 22.0 + big * 0.55), Align2::LEFT_CENTER, &tt, light(big), ink);
    let isz = (big * 1.1).min(60.0);
    weather::draw_icon(&pt, pos2(r.right() - PAD - isz / 2.0, r.top() + PAD + isz / 2.0 + 2.0), isz, c.code, c.is_day, if sky { Color32::WHITE } else { weather::cloud_color(p) });
    let ly = r.top() + PAD + 26.0 + big * 1.15;
    let hl = fc.daily.first().map(|dd| format!("H {}  L {}", weather::temp(dd.max, f), weather::temp(dd.min, f))).unwrap_or_default();
    pt.text(pos2(r.left() + PAD, ly), Align2::LEFT_CENTER, weather::label(c.code, c.is_day), font(13.0), ink);
    pt.text(pos2(r.left() + PAD, ly + 18.0), Align2::LEFT_CENTER, hl, font(12.0), ink2);
    // the next hours along the bottom, as many as fit
    let strip_h = 58.0;
    if wd.b("hourly", true) && r.bottom() - PAD - strip_h > ly + 30.0 {
        let n = ((r.width() - 2.0 * PAD) / 46.0).floor().clamp(0.0, 8.0) as usize;
        let cw = (r.width() - 2.0 * PAD) / n.max(1) as f32;
        let y0 = r.bottom() - PAD - strip_h;
        pt.line_segment([pos2(r.left() + PAD, y0 - 6.0), pos2(r.right() - PAD, y0 - 6.0)], Stroke::new(1.0, if sky { Color32::from_white_alpha(50) } else { p.divider }));
        for (k, hr) in fc.hourly.iter().skip(1).take(n).enumerate() {
            let x = r.left() + PAD + cw * (k as f32 + 0.5);
            pt.text(pos2(x, y0 + 6.0), Align2::CENTER_CENTER, weather::hour_label(&hr.time, f), font(11.0), ink2);
            weather::draw_icon(&pt, pos2(x, y0 + 28.0), 20.0, hr.code, hr.is_day, if sky { Color32::WHITE } else { weather::cloud_color(p) });
            pt.text(pos2(x, y0 + 50.0), Align2::CENTER_CENTER, weather::temp(hr.temp, f), semi(12.0), ink);
        }
    }
    let resp = ui.interact(r, cx.id.with("wx"), Sense::click());
    if cx.live && resp.clicked() {
        app.set_page(Page::Weather);
    }
}

fn weather_extra(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget) -> f32 {
    let cur = wd.s("place").to_string();
    let mut items = vec![MenuItem::act("dplace:", "The one picked on Weather", "")];
    for pl in &app.s.weather.places {
        items.push(MenuItem::act(w::sid(format!("dplace:{}", pl.name)), pl.name.clone(), ""));
    }
    super::row_combo(app, ui, r, "Place", "dplace", if cur.is_empty() { "Weather page's" } else { &cur }, items);
    if let Some(pick) = app.take_pick("dplace:") {
        wd.set("place", &pick["dplace:".len()..]);
    }
    60.0
}

fn calendar_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let today = calendar::today();
    let first = today.with_day(1).unwrap_or(today);
    let ws = calendar::week_start();
    if r.height() < 230.0 || r.width() < 230.0 {
        calendar_compact(app, ui, r, cx, today);
        return;
    }
    let wide = wd.b("upcoming", true) && r.width() > 470.0;
    let mr = if wide { Rect::from_min_max(r.min, pos2(r.left() + 290.0, r.bottom())) } else { r };
    ui.painter().text(pos2(mr.left() + PAD, mr.top() + PAD + 8.0), Align2::LEFT_CENTER, format!("{} {}", MONTHS[first.month0() as usize], first.year()), semi(14.0), p.text);
    let body = Rect::from_min_max(pos2(mr.left() + PAD - 4.0, mr.top() + PAD + 26.0), pos2(mr.right() - PAD + 4.0, mr.bottom() - PAD + 4.0));
    let cw = body.width() / 7.0;
    let start = calendar::grid_start(first, ws);
    let rows = ((today.with_day(1).unwrap() - start).num_days() as f32 + days_in_month(first) as f32).div_euclid(7.0) as i32 + if ((first - start).num_days() + days_in_month(first) as i64) % 7 == 0 { 0 } else { 1 };
    let rh = (body.height() / (rows as f32 + 0.8)).min(34.0);
    let names = ["M", "T", "W", "T", "F", "S", "S"];
    for k in 0..7 {
        let wdx = (ws as usize + k) % 7;
        ui.painter().text(pos2(body.left() + cw * (k as f32 + 0.5), body.top() + rh * 0.35), Align2::CENTER_CENTER, names[wdx], font(11.0), p.text3);
    }
    for i in 0..(rows * 7) {
        let d = start + chrono::Duration::days(i as i64);
        let c = pos2(body.left() + cw * ((i % 7) as f32 + 0.5), body.top() + rh * (0.8 + (i / 7) as f32 + 0.5));
        let this = d.month() == first.month();
        if d == today {
            ui.painter().circle_filled(c, (rh * 0.42).min(13.0), cx.acc);
        }
        let col = if d == today { ink_on(cx.acc) } else if this { p.text } else { p.text3.gamma_multiply(0.6) };
        ui.painter().text(c, Align2::CENTER_CENTER, d.day().to_string(), if d == today { semi(12.0) } else { font(12.0) }, col);
        if this {
            let ev = calendar::events_on(app, d);
            let hol = !calendar::holidays_on(app, d).is_empty();
            let dot = ev.first().map(|e| calendar::COLORS[e.color as usize % calendar::COLORS.len()]).or(hol.then_some(calendar::HOLIDAY));
            if let Some(dc) = dot {
                ui.painter().circle_filled(c + vec2(0.0, (rh * 0.36).min(11.0)), 2.0, dc);
            }
        }
    }
    if wide {
        let lr = Rect::from_min_max(pos2(mr.right() + 4.0, r.top() + PAD), pos2(r.right() - PAD, r.bottom() - PAD));
        ui.painter().line_segment([pos2(lr.left() - 10.0, lr.top()), pos2(lr.left() - 10.0, lr.bottom())], Stroke::new(1.0, p.divider));
        ui.painter().text(pos2(lr.left() + 8.0, lr.top() + 8.0), Align2::LEFT_CENTER, "Coming up", semi(13.0), p.text);
        let up = calendar::upcoming(app, 6, 90);
        if up.is_empty() {
            ui.painter().text(pos2(lr.left() + 8.0, lr.top() + 36.0), Align2::LEFT_CENTER, "Nothing planned", font(12.0), p.text2);
        }
        for (k, (d, what, col)) in up.iter().enumerate() {
            let y = lr.top() + 36.0 + k as f32 * 38.0;
            if y + 30.0 > lr.bottom() {
                break;
            }
            ui.painter().rect_filled(Rect::from_min_size(pos2(lr.left() + 8.0, y - 2.0), vec2(3.0, 32.0)), 2.0, *col);
            let clip = ui.painter().with_clip_rect(lr);
            clip.text(pos2(lr.left() + 18.0, y + 6.0), Align2::LEFT_CENTER, what, font(13.0), p.text);
            clip.text(pos2(lr.left() + 18.0, y + 23.0), Align2::LEFT_CENTER, calendar::relative(*d, today), font(11.0), p.text3);
        }
    }
    let resp = ui.interact(r, cx.id.with("cal"), Sense::click());
    if cx.live && resp.clicked() {
        app.set_page(Page::Calendar);
    }
}

/// A small calendar: the weekday, today's date big, the month, and what's next.
fn calendar_compact(app: &mut App, ui: &mut Ui, r: Rect, cx: &Cx, today: chrono::NaiveDate) {
    let p = cx.p;
    let pt = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    pt.text(pos2(r.left() + PAD, r.top() + PAD + 8.0), Align2::LEFT_CENTER, WEEKDAYS[today.weekday().num_days_from_monday() as usize], semi(13.0), cx.acc);
    let up = calendar::upcoming(app, 1, 60);
    let foot = if up.is_empty() || r.height() < 120.0 { 0.0 } else { 34.0 };
    let size = ((r.height() - 2.0 * PAD - 44.0 - foot) * 0.95).clamp(20.0, 64.0);
    let g = pt.layout_no_wrap(today.day().to_string(), light(size), p.text);
    let gh = g.size().y;
    pt.galley(pos2(r.left() + PAD - 2.0, r.top() + PAD + 16.0), g, p.text);
    pt.text(pos2(r.left() + PAD, r.top() + PAD + 22.0 + gh), Align2::LEFT_CENTER, format!("{} {}", MONTHS[today.month0() as usize], today.year()), font(12.0), p.text2);
    if foot > 0.0 {
        let (d, what, col) = &up[0];
        let y = r.bottom() - PAD - 26.0;
        pt.rect_filled(Rect::from_min_size(pos2(r.left() + PAD, y), vec2(3.0, 26.0)), 2.0, *col);
        pt.text(pos2(r.left() + PAD + 10.0, y + 6.0), Align2::LEFT_CENTER, what, font(12.0), p.text);
        pt.text(pos2(r.left() + PAD + 10.0, y + 20.0), Align2::LEFT_CENTER, calendar::relative(*d, today), font(11.0), p.text3);
    }
    let resp = ui.interact(r, cx.id.with("calc"), Sense::click());
    if cx.live && resp.clicked() {
        app.set_page(Page::Calendar);
    }
}

fn days_in_month(first: chrono::NaiveDate) -> u32 {
    let next = calendar::add_months(first, 1);
    (next - first).num_days() as u32
}

// ---------------------------------------------------------------- system

fn system(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let hw = hw(app, cx);
    let body = head(ui, cx, r, "\u{E950}", "System", if hw.ready { "" } else { "reading..." });
    if !hw.ready {
        return;
    }
    let gpu = hw.gpu.clone().unwrap_or_default();
    let mem = hw.mem_used as f32 / hw.mem_total.max(1) as f32;
    let n = 3.0;
    let cw = body.width() / n;
    let ram = if cw >= 76.0 { format!("{} / {} GB", gbs(hw.mem_used), gbs(hw.mem_total)) } else { format!("{} GB", gbs(hw.mem_used)) };
    let items = [("CPU", hw.cpu / 100.0, p.cpu, if hw.mhz > 0.0 { format!("{:.1} GHz", hw.mhz / 1000.0) } else { String::new() }), ("GPU", gpu.util / 100.0, p.gpu, if wd.b("temp", true) { gpu.temp.map_or(String::new(), |t| format!("{t:.0} \u{00B0}C")) } else { String::new() }), ("RAM", mem, p.mem, ram)];
    let rad = (cw * 0.36).min((body.height() - 34.0) * 0.5).max(14.0);
    for (k, (name, frac, col, sub)) in items.iter().enumerate() {
        let c = pos2(body.left() + cw * (k as f32 + 0.5), body.top() + (body.height() - 34.0) / 2.0 + 2.0);
        cards::ring(ui.painter(), c, rad, (rad * 0.16).clamp(4.0, 9.0), *frac, p.g(if p.dark { 0x3A } else { 0xE2 }), *col);
        ui.painter().text(c, Align2::CENTER_CENTER, format!("{:.0}%", frac * 100.0), light((rad * 0.5).clamp(12.0, 26.0)), p.text);
        ui.painter().text(pos2(c.x, c.y + rad + 14.0), Align2::CENTER_CENTER, *name, semi(12.0), p.text);
        if !sub.is_empty() && ui.painter().layout_no_wrap(sub.clone(), font(11.0), p.text3).size().x <= cw - 4.0 {
            ui.painter().text(pos2(c.x, c.y + rad + 30.0), Align2::CENTER_CENTER, sub, font(11.0), p.text3);
        }
    }
    let resp = ui.interact(r, cx.id.with("sys"), Sense::click());
    if cx.live && resp.clicked() {
        app.set_page(Page::Hardware);
    }
}

fn graph_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let hw = hw(app, cx);
    let (g, title, col, val, data, foot): (&str, &str, Color32, String, crate::sys::monitor::Series, String) = match wd.kind.as_str() {
        "gpu" => {
            let gg = hw.gpu.clone().unwrap_or_default();
            (glyph::GPU, "GPU", p.gpu, format!("{:.0}%", gg.util), gg.util_hist.clone(), fit_parts(ui, &[gg.temp.map_or(String::new(), |t| format!("{t:.0} \u{00B0}C")), if gg.vram_total > 0 { format!("VRAM {} / {} GB", gbs(gg.vram_used), gbs(gg.vram_total)) } else { String::new() }], font(11.0), r.width() - 2.0 * PAD))
        }
        "memory" => (glyph::MEMORY, "Memory", p.mem, format!("{:.0}%", hw.mem_used as f32 / hw.mem_total.max(1) as f32 * 100.0), hw.mem_hist.clone(), format!("{} of {} GB", gbs(hw.mem_used), gbs(hw.mem_total))),
        _ => (glyph::PROCESSES, "CPU", p.cpu, format!("{:.0}%", hw.cpu), hw.cpu_hist.clone(), if hw.mhz > 0.0 { fit_parts(ui, &[format!("{:.2} GHz", hw.mhz / 1000.0), format!("{} threads", hw.threads)], font(11.0), r.width() - 2.0 * PAD) } else { String::new() }),
    };
    let body = head(ui, cx, r, g, title, "");
    ui.painter().text(pos2(r.right() - PAD, r.top() + PAD + 8.0), Align2::RIGHT_CENTER, val, light(22.0), p.text);
    if !hw.ready {
        return;
    }
    let gr = Rect::from_min_max(pos2(body.left(), body.top() + 8.0), pos2(body.right(), body.bottom() - 20.0));
    if gr.height() > 16.0 {
        chart::grid(ui.painter(), p, gr);
        chart::area(ui.painter(), gr, &data, 100.0, col, col.gamma_multiply(0.22));
    }
    elided(ui, pos2(body.left(), body.bottom() - 4.0), &foot, font(11.0), p.text3, body.width());
    let resp = ui.interact(r, cx.id.with("g"), Sense::click());
    if cx.live && resp.clicked() {
        app.set_page(Page::Hardware);
    }
}

fn network_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let n = net(app, cx);
    let a = n.adapters.iter().filter(|a| !a.gateway.is_empty()).max_by(|a, b| (a.recv + a.send).total_cmp(&(b.recv + b.send))).or(n.adapters.first()).cloned();
    let title = a.as_ref().map_or("Network", |a| a.alias.as_str()).to_string();
    let top = a.as_ref().map(|a| format!("\u{2193} {}   \u{2191} {}", network::rate(a.recv), network::rate(a.send))).unwrap_or_default();
    let in_head = head_fits(ui, r, &title, &top);
    let body = head(ui, cx, r, "\u{E701}", &title, if in_head { &top } else { "" });
    let Some(a) = a else {
        if n.ready {
            empty_note(ui, cx, body, "\u{E839}", "Not connected");
        }
        return;
    };
    let up = Color32::from_rgb(0xF7, 0x8B, 0x4A);
    let mut gtop = body.top() + 6.0;
    if !in_head {
        elided(ui, pos2(body.left(), body.top() + 4.0), &top, font(12.0), p.text2, body.width());
        gtop += 16.0;
    }
    let ping = wd.b("ping", true);
    let gr = Rect::from_min_max(pos2(body.left(), gtop), pos2(body.right(), body.bottom() - if ping { 22.0 } else { 0.0 }));
    if gr.height() > 16.0 {
        chart::grid(ui.painter(), p, gr);
        let peak = a.recv_hist.iter().chain(a.send_hist.iter()).copied().filter(|v| v.is_finite()).fold(0.0f32, f32::max);
        let max = chart::nice_max((peak * 8.0).max(1e6)) / 8.0;
        chart::area(ui.painter(), gr, &a.recv_hist, max, p.net, p.net.gamma_multiply(0.22));
        chart::line(ui.painter(), gr, &a.send_hist, max, up);
    }
    if ping {
        let ms = |v: Option<f32>| v.map_or("-".to_string(), |v| format!("{v:.0} ms"));
        let loss = if n.pings > 0 { n.lost as f32 / n.pings as f32 * 100.0 } else { 0.0 };
        let line = fit_parts(ui, &[format!("Ping {}", ms(n.ping_web)), format!("router {}", ms(n.ping_gw)), format!("loss {loss:.1}%")], font(11.0), body.width());
        ui.painter().text(pos2(body.left(), body.bottom() - 4.0), Align2::LEFT_CENTER, line, font(11.0), p.text3);
    }
    let resp = ui.interact(r, cx.id.with("n"), Sense::click());
    if cx.live && resp.clicked() {
        app.set_page(Page::Network);
    }
}

fn speed_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    use crate::sys::speedtest::Phase;
    use crate::ui::speed;
    let p = cx.p;
    let v = speed::view(app);
    let running = v.as_ref().is_some_and(|l| l.running());
    let right = match &v {
        Some(l) if running => match l.phase {
            Phase::Down => "Download...".to_string(),
            Phase::Up => "Upload...".to_string(),
            _ => "Ping...".to_string(),
        },
        Some(l) if l.phase == Phase::Failed => "Failed".to_string(),
        Some(_) if !app.cli.demo => app.s.speed.history.last().map(|h| speed::ago(h.t)).unwrap_or_default(),
        _ => String::new(),
    };
    let body = head(ui, cx, r, speed::G_SPEED, "Speed test", &right);
    // the whole card opens the page; the button sits on top of it
    let open = ui.interact(r, cx.id.with("o"), Sense::click());
    if cx.live && open.clicked() {
        app.set_page(Page::Speed);
    }
    let up_phase = v.as_ref().is_some_and(|l| l.phase == Phase::Up);
    let cols = if up_phase { speed::UP } else { speed::DOWN };
    let gauge_on = body.width() >= 230.0 && body.height() >= 64.0;
    let mut x = body.left();
    if gauge_on {
        // a 270-degree dial is 1.7 radii tall
        let rad = (body.height() / 1.75).min(body.width() * 0.25).floor();
        let c = pos2(body.left() + rad + 2.0, body.top() + rad + 4.0);
        let bps = match &v {
            Some(l) if running => l.now_bps,
            Some(l) => l.down.unwrap_or(0.0),
            None => 0.0,
        };
        speed::gauge(ui.painter(), p, c, rad, speed::frac(bps / 1e6), cols, false, v.is_some());
        if running && (bps > 0.0) {
            ui.painter().text(pos2(c.x, c.y + rad * 0.62), Align2::CENTER_CENTER, speed::mbps(bps, false), font((rad * 0.3).clamp(10.0, 15.0)), p.text);
        }
        x = c.x + rad + 18.0;
    }
    let col_r = Rect::from_min_max(pos2(x, body.top()), body.max);
    let clip = ui.painter().with_clip_rect(col_r);
    let dash = "\u{2013}".to_string();
    let val = |b: Option<f64>| b.map(|b| speed::mbps(b, false)).unwrap_or(dash.clone());
    let (d, u) = match &v {
        Some(l) if running && l.phase == Phase::Down => (Some(l.now_bps), None),
        Some(l) if running && l.phase == Phase::Up => (l.down, Some(l.now_bps)),
        Some(l) => (l.down, l.up),
        None => (None, None),
    };
    // download over upload: arrow, number, unit
    let lh = ((col_r.height() - 34.0) * 0.34).clamp(16.0, 30.0);
    for (i, (g, colr, b)) in [("\u{E896}", speed::DOWN.0, d), ("\u{E898}", speed::UP.0, u)].iter().enumerate() {
        let y = col_r.top() + lh * (0.55 + 1.25 * i as f32);
        clip.text(pos2(col_r.left() + 6.0, y), Align2::CENTER_CENTER, *g, icon((lh * 0.5).clamp(11.0, 14.0)), *colr);
        let vg = clip.layout_no_wrap(val(*b), light(lh), if b.is_some() { p.text } else { p.text3 });
        let vw = vg.size().x;
        clip.galley(pos2(col_r.left() + 20.0, y - vg.size().y / 2.0), vg, p.text);
        if b.is_some() {
            clip.text(pos2(col_r.left() + 24.0 + vw, y + lh * 0.12), Align2::LEFT_CENTER, "Mbps", font(11.0), p.text3);
        }
    }
    let ping = v.as_ref().and_then(|l| l.ping).map(|ms| format!("Ping {ms:.0} ms")).unwrap_or_else(|| if v.is_none() { "Never tested".into() } else { String::new() });
    // run / cancel
    let bw = 76.0;
    let br = Rect::from_min_size(pos2(r.right() - PAD - bw, r.bottom() - PAD - 26.0), vec2(bw, 26.0));
    let py = col_r.top() + lh * 1.8 + lh * 0.5 + 9.0;
    if py + 6.0 <= body.bottom() + 2.0 && (gauge_on || py + 6.0 <= br.top() || col_r.width() - 80.0 >= 70.0) {
        clip.text(pos2(col_r.left() + 1.0, py), Align2::LEFT_CENTER, ping, font(12.0), p.text3);
    }
    if body.height() >= 56.0 {
        if running {
            if btn(ui, cx, br, cx.id.with("x"), "", "Cancel", false) {
                speed::cancel(app);
            }
        } else if btn(ui, cx, br, cx.id.with("g"), "", if v.is_some() { "Run again" } else { "Run test" }, true) {
            speed::start(app);
        }
    }
}

fn disks(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let body = head(ui, cx, r, "\u{EDA2}", "Drives", "");
    if app.dash.drives.is_empty() || app.now - app.dash.drives_at > 30.0 {
        app.dash.drives = crate::sys::diskscan::drives();
        app.dash.drives_at = app.now;
    }
    let dl = app.dash.drives.clone();
    let rh = 44.0f32.min(body.height() / dl.len().max(1) as f32).max(32.0);
    for (i, d) in dl.iter().enumerate() {
        let y = body.top() + i as f32 * rh;
        if y + 28.0 > body.bottom() + 6.0 {
            break;
        }
        let used = d.total.saturating_sub(d.free);
        let low = d.free < d.total / 10;
        let col = if low { RED } else { cx.acc };
        let name = format!("{}  {}", d.root.trim_end_matches('\\'), d.label);
        let fr = ui.painter().text(pos2(body.right(), y + 8.0), Align2::RIGHT_CENTER, format!("{} free", human_size(d.free)), font(12.0), if low { RED } else { p.text2 });
        elided(ui, pos2(body.left(), y + 8.0), &name, font(13.0), p.text, fr.left() - 10.0 - body.left());
        cards::progress(ui.painter(), p, Rect::from_min_size(pos2(body.left(), y + 20.0), vec2(body.width(), 6.0)), used as f32 / d.total.max(1) as f32, col);
    }
    let resp = ui.interact(r, cx.id.with("d"), Sense::click());
    if cx.live && resp.clicked() {
        app.set_page(Page::Disk);
    }
}

// ---------------------------------------------------------------- productivity

fn timers(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let now = crate::sys::now_ms();
    let running = app.s.timers.iter().filter(|t| t.running()).count();
    let body = head(ui, cx, r, glyph::CLOCK, "Timers", &if running > 0 { format!("{running} running") } else { String::new() });
    let presets = wd.b("presets", true) && body.height() > 70.0;
    let list = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - if presets { 40.0 } else { 0.0 }));
    if app.s.timers.is_empty() {
        empty_note(ui, cx, list, "\u{E916}", "No timers yet");
    }
    let rh = 44.0;
    let mut act: Option<(usize, u8)> = None;
    for (i, t) in app.s.timers.iter().enumerate() {
        let y = list.top() + i as f32 * rh;
        if y + rh > list.bottom() + 4.0 {
            break;
        }
        let row = Rect::from_min_size(pos2(list.left(), y), vec2(list.width(), rh - 6.0));
        let left = t.left_ms(now);
        let frac = if t.total_ms > 0 { left as f32 / t.total_ms as f32 } else { 0.0 };
        let b = Rect::from_center_size(pos2(row.right() - 14.0, row.center().y), vec2(28.0, 28.0));
        let name = if t.name.is_empty() { "Timer".to_string() } else { t.name.clone() };
        let ttxt = if t.ringing { "Time's up".to_string() } else { timer::fmt_short(left) };
        let tr = ui.painter().text(pos2(b.left() - 8.0, row.top() + 10.0), Align2::RIGHT_CENTER, ttxt, semi(15.0), if t.ringing { RED } else if t.running() { cx.acc } else { p.text2 });
        elided(ui, pos2(row.left(), row.top() + 10.0), &name, font(13.0), p.text, tr.left() - 8.0 - row.left());
        cards::progress(ui.painter(), p, Rect::from_min_size(pos2(row.left(), row.bottom() - 8.0), vec2(b.left() - 8.0 - row.left(), 4.0)), frac, if t.running() { cx.acc } else { p.text3 });
        let g = if t.ringing { glyph::STOP } else if t.running() { glyph::PAUSE } else { glyph::PLAY };
        if btn(ui, cx, b, cx.id.with(("t", t.id)), g, "", false) {
            act = Some((i, if t.ringing { 2 } else if t.running() { 1 } else { 0 }));
        }
    }
    if let Some((i, a)) = act {
        let t = &mut app.s.timers[i];
        match a {
            0 => t.start(now),
            1 => t.pause(now),
            _ => {
                t.reset();
                crate::sys::stop_sound();
            }
        }
    }
    if presets {
        let opts = [("5 min", "5m", 300), ("15 min", "15m", 900), ("Focus 25", "25m", 1500)];
        let bw = (body.width() - 16.0) / 3.0;
        for (k, (label, short, secs)) in opts.iter().enumerate() {
            let br = Rect::from_min_size(pos2(body.left() + k as f32 * (bw + 8.0), body.bottom() - 30.0), vec2(bw, 30.0));
            let short_on = bw < 84.0;
            if btn(ui, cx, br, cx.id.with(("tp", k)), if short_on && bw < 60.0 { "" } else { glyph::ADD }, if short_on { short } else { label }, false) {
                timer::add(app, label, *secs * 1000, true);
                app.toast(format!("Started {label}"));
            }
        }
    }
}

fn stopwatch_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let now = crate::sys::now_ms();
    let wch = app.s.watch.clone();
    let body = head(ui, cx, r, glyph::STOPWATCH, "Stopwatch", &if wch.laps.is_empty() { String::new() } else { format!("{} laps", wch.laps.len()) });
    let (main, frac) = stopwatch::fmt_parts(wch.elapsed(now));
    let bh = 32.0;
    let ta = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - bh - 8.0));
    let size = fit(ui, &format!("{main}{frac}"), light, ta.width(), ta.height(), 16.0, 64.0);
    let g = ui.painter().layout_no_wrap(main, light(size), if wch.running() { p.text } else { p.text2 });
    let fg = ui.painter().layout_no_wrap(frac, light(size * 0.6), cx.acc);
    let tot = g.size().x + fg.size().x;
    let x = ta.center().x - tot / 2.0;
    let y = ta.center().y - g.size().y / 2.0;
    let gh = g.size().y;
    let gw = g.size().x;
    ui.painter().galley(pos2(x, y), g, p.text);
    ui.painter().galley(pos2(x + gw, y + gh * 0.8 - fg.size().y), fg, cx.acc);
    let bw = (body.width() - 16.0) / 3.0;
    let row = body.bottom() - bh;
    if btn(ui, cx, Rect::from_min_size(pos2(body.left(), row), vec2(bw, bh)), cx.id.with("go"), if wch.running() { glyph::PAUSE } else { glyph::PLAY }, if wch.running() { "Stop" } else { "Start" }, true) {
        app.s.watch.toggle(now);
    }
    // too narrow for words: icons on all three
    let narrow = bw < 50.0;
    if btn(ui, cx, Rect::from_min_size(pos2(body.left() + bw + 8.0, row), vec2(bw, bh)), cx.id.with("lap"), if narrow { glyph::FLAG } else { "" }, if narrow { "" } else { "Lap" }, false) {
        app.s.watch.lap(now);
    }
    if btn(ui, cx, Rect::from_min_size(pos2(body.left() + 2.0 * (bw + 8.0), row), vec2(bw, bh)), cx.id.with("rs"), if narrow { glyph::RESTART } else { "" }, if narrow { "" } else { "Reset" }, false) {
        app.s.watch.reset();
    }
}

/// Sticky-note tints: (dark fill, light fill)
const PAPER: [(Color32, Color32); 6] = [
    (Color32::TRANSPARENT, Color32::TRANSPARENT),
    (Color32::from_rgb(0x4A, 0x42, 0x22), Color32::from_rgb(0xFF, 0xF1, 0xB8)),
    (Color32::from_rgb(0x4B, 0x2B, 0x3C), Color32::from_rgb(0xFF, 0xD9, 0xE8)),
    (Color32::from_rgb(0x22, 0x37, 0x4D), Color32::from_rgb(0xD6, 0xEA, 0xFF)),
    (Color32::from_rgb(0x24, 0x40, 0x31), Color32::from_rgb(0xD8, 0xF5, 0xE2)),
    (Color32::from_rgb(0x38, 0x2C, 0x52), Color32::from_rgb(0xE8, 0xDD, 0xFF)),
];

fn notes(_app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let paper = wd.i("paper", 0).min(PAPER.len() - 1);
    if paper > 0 {
        let fill = if p.dark { PAPER[paper].0 } else { PAPER[paper].1 };
        ui.painter().rect_filled(r, w::r(8), fill);
        // a folded corner
        let c = 18.0;
        let tri = vec![pos2(r.right() - c, r.bottom()), pos2(r.right(), r.bottom() - c), pos2(r.right() - c, r.bottom() - c)];
        ui.painter().add(egui::Shape::convex_polygon(tri, if p.dark { fill.gamma_multiply(1.25) } else { Color32::from_black_alpha(18) }, Stroke::NONE));
    }
    let size = [12.0, 14.0, 17.0][wd.i("size", 1).min(2)];
    let tr = r.shrink2(vec2(PAD, 14.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(tr));
    cui.set_clip_rect(tr.intersect(ui.clip_rect()));
    if !cx.live && wd.text.is_empty() {
        cui.painter().text(tr.min, Align2::LEFT_TOP, if cx.preview { "Groceries\n- oat milk\n- coffee beans\n\nCall the dentist" } else { "Write something..." }, font(size), p.text3);
        return;
    }
    egui::ScrollArea::vertical().id_salt(cx.id.with("ns")).auto_shrink([false, false]).show(&mut cui, |ui| {
        let te = egui::TextEdit::multiline(&mut wd.text)
            .id(cx.id.with("note"))
            .font(font(size))
            .text_color(p.text)
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new("Write something...").color(p.text3))
            .desired_width(tr.width())
            .desired_rows(((tr.height() - 4.0) / (size * 1.35)).floor().max(1.0) as usize)
            .interactive(cx.live);
        ui.add(te);
    });
}

fn target_glyph(t: &str) -> &'static str {
    if let Some(slug) = t.strip_prefix("page:") {
        return Page::from_name(slug).map_or(glyph::HOME, |pg| pg.glyph());
    }
    match t {
        "act:picker" => glyph::EYEDROPPER,
        "act:ruler" => "\u{ED5E}",
        "act:protractor" => "\u{E7AD}",
        _ if t.starts_with("http://") || t.starts_with("https://") => glyph::WEB,
        _ if std::path::Path::new(t).is_dir() => glyph::FOLDER,
        _ => "\u{E8A5}",
    }
}

fn target_hue(t: &str, cx: &Cx) -> Color32 {
    t.strip_prefix("page:").and_then(Page::from_name).map_or(cx.acc, |pg| pg.hue())
}

pub fn run_target(app: &mut App, t: &str) {
    if let Some(slug) = t.strip_prefix("page:") {
        if let Some(pg) = Page::from_name(slug) {
            app.set_page(pg);
        }
        return;
    }
    match t {
        "act:picker" => crate::sys::picker::start(),
        "act:ruler" => app.ruler(),
        "act:protractor" => app.protractor(),
        _ => {
            if !crate::sys::shell::open(t) {
                app.toast("Couldn't open that");
            }
        }
    }
}

fn shortcuts(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let labels = wd.b("labels", true);
    let n = wd.list.len();
    if n == 0 {
        empty_note(ui, cx, r.shrink(PAD), "\u{E71B}", "Add shortcuts in the editor (Customize)");
        return;
    }
    let inner = r.shrink(10.0);
    let tile = if labels { vec2(84.0, 76.0) } else { vec2(52.0, 52.0) };
    let cols = ((inner.width() + 6.0) / (tile.x + 6.0)).floor().max(1.0) as usize;
    let rows = ((inner.height() + 6.0) / (tile.y + 6.0)).floor().max(1.0) as usize;
    let cols = cols.min(n.max(1));
    let tw = ((inner.width() + 6.0) / cols as f32 - 6.0).min(tile.x * 1.6);
    let th = ((inner.height() + 6.0) / rows.min(n.div_ceil(cols)).max(1) as f32 - 6.0).min(tile.y * 1.3);
    let ox = inner.left() + (inner.width() - (cols as f32 * (tw + 6.0) - 6.0)) / 2.0;
    let mut go = None;
    for (i, l) in wd.list.iter().enumerate().take(cols * rows) {
        let tr = Rect::from_min_size(pos2(ox + (i % cols) as f32 * (tw + 6.0), inner.top() + (i / cols) as f32 * (th + 6.0)), vec2(tw, th));
        let resp = ui.interact(tr, cx.id.with(("sc", i)), if cx.live { Sense::click() } else { Sense::hover() });
        if resp.hovered() && cx.live {
            ui.painter().rect_filled(tr, w::r(6), p.hover);
        }
        let hue = target_hue(&l.target, cx);
        let gc = if labels { pos2(tr.center().x, tr.top() + th * 0.38) } else { tr.center() };
        ui.painter().circle_filled(gc, 17.0, hue.gamma_multiply(if p.dark { 0.2 } else { 0.14 }));
        ui.painter().text(gc, Align2::CENTER_CENTER, target_glyph(&l.target), icon(16.0), hue);
        if labels {
            ui.painter().with_clip_rect(tr.shrink(2.0)).text(pos2(tr.center().x, tr.bottom() - th * 0.2), Align2::CENTER_CENTER, &l.label, font(12.0), p.text);
        }
        if cx.live && resp.clicked() {
            go = Some(l.target.clone());
        }
        if cx.live {
            resp.on_hover_text(&l.target);
        }
    }
    if let Some(t) = go {
        run_target(app, &t);
    }
}

fn shortcuts_extra(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget) -> f32 {
    let p = app.pal.clone();
    let mut y = r.top();
    ui.painter().text(pos2(r.left(), y + 8.0), Align2::LEFT_CENTER, "Shortcuts", semi(13.0), p.text);
    y += 24.0;
    let mut remove = None;
    let mut swap = None;
    for (i, l) in wd.list.iter().enumerate() {
        let row = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 30.0));
        ui.painter().text(pos2(row.left() + 10.0, row.center().y), Align2::CENTER_CENTER, target_glyph(&l.target), icon(13.0), p.text2);
        ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - 66.0, row.bottom()))).text(pos2(row.left() + 26.0, row.center().y), Align2::LEFT_CENTER, &l.label, font(13.0), p.text);
        if i > 0 && cards::tool_button(ui, &p, Rect::from_center_size(pos2(row.right() - 46.0, row.center().y), vec2(26.0, 26.0)), Id::new(("scup", i)), glyph::CHEVRON_UP, "Move up") {
            swap = Some(i);
        }
        if cards::tool_button(ui, &p, Rect::from_center_size(pos2(row.right() - 14.0, row.center().y), vec2(26.0, 26.0)), Id::new(("scdel", i)), glyph::DISMISS, "Remove") {
            remove = Some(i);
        }
        y += 32.0;
    }
    if let Some(i) = swap {
        wd.list.swap(i, i - 1);
    }
    if let Some(i) = remove {
        wd.list.remove(i);
    }
    y += 6.0;
    let bw = (r.width() - 8.0) / 2.0;
    let b1 = Rect::from_min_size(pos2(r.left(), y), vec2(bw, 32.0));
    let b2 = Rect::from_min_size(pos2(r.left() + bw + 8.0, y), vec2(bw, 32.0));
    if cards::icon_text_button(ui, &p, b1, Id::new("sc-tool"), glyph::ADD, "Tool", false) {
        let mut items: Vec<MenuItem> = Page::NAV.iter().filter(|pg| **pg != Page::Home && app.shown(**pg)).map(|pg| MenuItem::act(w::sid(format!("dsc:page:{}", pg.slug())), pg.title(), pg.glyph())).collect();
        items.insert(0, MenuItem::Sep);
        items.insert(0, MenuItem::act("dsc:act:protractor", "Protractor", "\u{E7AD}"));
        items.insert(0, MenuItem::act("dsc:act:ruler", "Screen ruler", "\u{ED5E}"));
        items.insert(0, MenuItem::act("dsc:act:picker", "Pick a color", glyph::EYEDROPPER));
        app.open_menu(ui.ctx(), b1.left_bottom() + vec2(0.0, 4.0), items);
    }
    if cards::icon_text_button(ui, &p, b2, Id::new("sc-file"), glyph::ADD, "File or app", false) {
        if let Some(f) = rfd::FileDialog::new().set_title("Add a shortcut").pick_file() {
            let label = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            wd.list.push(Link { label, target: f.to_string_lossy().to_string() });
        }
    }
    y += 40.0;
    let b3 = Rect::from_min_size(pos2(r.left(), y), vec2(bw, 32.0));
    if cards::icon_text_button(ui, &p, b3, Id::new("sc-dir"), glyph::ADD, "Folder", false) {
        if let Some(f) = rfd::FileDialog::new().set_title("Add a folder").pick_folder() {
            let label = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| f.to_string_lossy().to_string());
            wd.list.push(Link { label, target: f.to_string_lossy().to_string() });
        }
    }
    // website: type and press Enter
    let ur = Rect::from_min_size(pos2(r.left() + bw + 8.0, y), vec2(bw, 32.0));
    let mut url = app.dash.url_draft.clone();
    let resp = w::text_box(ui, &p, ur, Id::new("sc-url"), &mut url, "Website + Enter", None);
    app.dash.url_draft = url;
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !app.dash.url_draft.trim().is_empty() {
        let mut u = app.dash.url_draft.trim().to_string();
        if !u.contains("://") {
            u = format!("https://{u}");
        }
        let label = u.split("://").nth(1).unwrap_or(&u).trim_start_matches("www.").split('/').next().unwrap_or("").to_string();
        wd.list.push(Link { label, target: u });
        app.dash.url_draft.clear();
    }
    if let Some(pick) = app.take_pick("dsc:") {
        let t = &pick["dsc:".len()..];
        let label = match t {
            "act:picker" => "Pick a color".to_string(),
            "act:ruler" => "Screen ruler".to_string(),
            "act:protractor" => "Protractor".to_string(),
            _ => t.strip_prefix("page:").and_then(Page::from_name).map_or(t.to_string(), |pg| pg.title().to_string()),
        };
        wd.list.push(Link { label, target: t.to_string() });
    }
    y + 40.0 - r.top()
}

fn clipboard_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let body = head(ui, cx, r, "\u{E77F}", "Clipboard", if app.s.clipboard.paused { "paused" } else { "" });
    if app.clip.items.is_empty() {
        empty_note(ui, cx, body, "\u{E77F}", "Copy something and it shows up here");
        return;
    }
    let now = crate::sys::now_ms();
    let rh = 40.0;
    let mut copy = None;
    for (i, it) in app.clip.items.iter().enumerate() {
        let y = body.top() + i as f32 * rh;
        if y + rh - 6.0 > body.bottom() + 4.0 {
            break;
        }
        let row = Rect::from_min_size(pos2(body.left() - 6.0, y), vec2(body.width() + 12.0, rh - 4.0));
        let resp = ui.interact(row, cx.id.with(("c", it.id)), if cx.live { Sense::click() } else { Sense::hover() });
        if resp.hovered() && cx.live {
            ui.painter().rect_filled(row, w::r(5), p.hover);
        }
        let (g, line) = match &it.body {
            clipboard::Body::Text(t) => ("\u{E8D2}", t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect::<String>()),
            clipboard::Body::Image { w: iw, h: ih, .. } => ("\u{EB9F}", format!("Image {iw} \u{00D7} {ih}")),
            clipboard::Body::Files(f) => ("\u{E8A5}", if f.len() == 1 { std::path::Path::new(&f[0]).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { format!("{} files", f.len()) }),
        };
        ui.painter().text(pos2(row.left() + 16.0, row.center().y), Align2::CENTER_CENTER, g, icon(13.0), if it.pinned { cx.acc } else { p.text2 });
        let room = row.right() - 8.0 - (row.left() + 32.0);
        elided(ui, pos2(row.left() + 32.0, row.center().y - 8.0), &line, font(13.0), p.text, room);
        let sub = fit_parts(ui, &[it.source.clone(), clipboard::ago(now, it.at_ms)], font(11.0), room);
        ui.painter().text(pos2(row.left() + 32.0, row.center().y + 9.0), Align2::LEFT_CENTER, sub, font(11.0), p.text3);
        if cx.live && resp.clicked() {
            copy = Some(i);
        }
    }
    if let Some(i) = copy {
        let ok = clipboard::copy_back(&app.clip.items[i]);
        app.toast(if ok { "Copied" } else { "Couldn't copy that" });
    }
}

// ---------------------------------------------------------------- alarms

fn alarms_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    use crate::ui::alarms;
    let p = cx.p;
    let now = crate::sys::now_ms();
    let right = match alarms::next(app) {
        Some((t, _)) => alarms::until(t, now),
        None => String::new(),
    };
    let body = head(ui, cx, r, alarms::GLYPH, "Alarms", &right);
    if app.s.alarms.list.is_empty() {
        empty_note(ui, cx, body, "\u{EA8F}", "Add alarms on the Alarms page");
        let resp = ui.interact(r, cx.id.with("ae"), if cx.live { Sense::click() } else { Sense::hover() });
        if cx.live && resp.clicked() {
            app.set_page(Page::Alarms);
        }
        return;
    }
    // on ones first, by when they ring; then the off ones
    let mut list: Vec<alarms::Alarm> = app.s.alarms.list.clone();
    list.sort_by_key(|a| (!a.on, if a.on { a.next } else { 0 }, a.hour, a.minute));
    let rh = 46.0;
    let mut flip = None;
    let mut open = false;
    for (i, a) in list.iter().enumerate() {
        let y = body.top() - 4.0 + i as f32 * rh;
        if y + rh - 6.0 > body.bottom() + 6.0 {
            break;
        }
        let row = Rect::from_min_size(pos2(body.left() - 6.0, y), vec2(body.width() + 12.0, rh - 4.0));
        let resp = ui.interact(row, cx.id.with(("al", a.id)), if cx.live { Sense::click() } else { Sense::hover() });
        if resp.hovered() && cx.live {
            ui.painter().rect_filled(row, w::r(5), p.hover);
        }
        let ink = if a.on { p.text } else { p.text3 };
        alarms::big_time(ui.painter(), pos2(row.left() + 6.0, row.center().y), a.hour, a.minute, 24.0, ink);
        let tx = row.left() + if alarms::h12() { 100.0 } else { 82.0 };
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - 54.0, row.bottom())));
        clip.text(pos2(tx, row.center().y - 8.0), Align2::LEFT_CENTER, if a.name.is_empty() { "Alarm" } else { &a.name }, semi(13.0), ink);
        let sub = if a.on && a.next > now { format!("{}  \u{00B7}  {}", alarms::describe(a), alarms::until(a.next, now)) } else { alarms::describe(a) };
        clip.text(pos2(tx, row.center().y + 9.0), Align2::LEFT_CENTER, sub, font(11.0), p.text3);
        let tr = Rect::from_min_size(pos2(row.right() - 50.0, row.center().y - 16.0), vec2(44.0, 32.0));
        let mut on = a.on;
        if cx.live {
            w::toggle(ui, p, tr, cx.id.with(("alt", a.id)), &mut on);
        } else {
            let mut o = on;
            w::toggle(ui, p, tr, cx.id.with(("alt", a.id)), &mut o);
        }
        if on != a.on {
            flip = Some((a.id, on));
        } else if cx.live && resp.clicked() {
            open = true;
        }
    }
    if let Some((id, on)) = flip {
        alarms::set_on(app, id, on);
    } else if open {
        app.set_page(Page::Alarms);
    }
}

// ---------------------------------------------------------------- health

fn fitness_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let now = crate::sys::now_ms();
    let today = calendar::today();
    let streak = fitness::week_streak(&app.s.fitness.history, today);
    let right = if streak > 1 { format!("{streak}-week streak") } else { String::new() };
    let body = head(ui, cx, r, fitness::GLYPH, "Fitness", &right);
    let bh = 30.0;
    let br = Rect::from_min_max(pos2(body.left(), body.bottom() - bh), body.max);
    if let Some(a) = app.s.fitness.active.clone() {
        // a workout is going: how long, how far, back to it
        let top = Rect::from_min_max(body.min, pos2(body.right(), br.top() - 6.0));
        let (done, total) = a.lifts.iter().flat_map(|l| &l.sets).fold((0, 0), |(d, t), s| (d + s.done as usize, t + 1));
        let t = fitness::mmss(now - a.start);
        let size = fit(ui, &t, light, top.width(), (top.height() - 18.0).max(14.0), 16.0, 40.0);
        let c = pos2(top.center().x, top.top() + (top.height() - 18.0) / 2.0);
        ui.painter().text(c, Align2::CENTER_CENTER, t, light(size), cx.acc);
        let sub = if total > 0 { format!("{} \u{00B7} {done} of {total} sets", a.name) } else { a.name.clone() };
        let sg = ui.painter().layout_no_wrap(sub.clone(), font(12.0), p.text2).size().x.min(top.width());
        elided(ui, pos2(top.center().x - sg / 2.0, top.bottom() - 8.0), &sub, font(12.0), p.text2, top.width());
        if btn(ui, cx, br, cx.id.with("open"), "", "Back to it", true) {
            app.set_page(Page::Fitness);
        }
        return;
    }
    // this week, Monday first: a dot per day you trained
    let days = fitness::week_days(app);
    let wd0 = today.weekday().num_days_from_monday() as usize;
    let pitch = body.width() / 7.0;
    let rad = (pitch * 0.36).min(10.0);
    let y = body.top() + 22.0;
    for (i, l) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
        let x = body.left() + pitch * (i as f32 + 0.5);
        ui.painter().text(pos2(x, body.top() + 3.0), Align2::CENTER_CENTER, *l, font(11.0), if i == wd0 { p.text } else { p.text3 });
        let c = pos2(x, y + rad);
        if days[i] {
            ui.painter().circle_filled(c, rad, cx.acc);
            ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon((rad * 0.9).max(7.0)), ink_on(cx.acc));
        } else {
            ui.painter().circle_filled(c, rad, p.g(if p.dark { 0x38 } else { 0xE4 }));
        }
        if i == wd0 {
            ui.painter().circle_stroke(c, rad + 2.5, Stroke::new(1.5, p.text2));
        }
    }
    let line_y = y + rad * 2.0 + 16.0;
    if line_y + 8.0 <= br.top() - 4.0 {
        elided(ui, pos2(body.left(), line_y), &fitness::tile_line(app), font(12.0), p.text2, body.width());
    }
    if btn(ui, cx, br, cx.id.with("go"), glyph::PLAY, "Start workout", true) {
        fitness::start_workout(app, None);
        app.set_page(Page::Fitness);
    }
}

fn calories_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let today = calendar::today();
    let goal = app.s.calories.goal;
    let left = calories::left(app, today);
    let body = head(ui, cx, r, calories::GLYPH, "Calories", &format!("goal {}", fitness::thousands(goal)));
    let bh = 30.0;
    let br = Rect::from_min_max(pos2(body.left(), body.bottom() - bh), body.max);
    let top = Rect::from_min_max(body.min, pos2(body.right(), br.top() - 8.0));
    let macros_on = top.width() >= 190.0 && top.height() >= 48.0;
    let rad = (top.height() / 2.0).min(if macros_on { top.width() * 0.22 } else { top.width() / 2.0 }).max(12.0);
    let c = pos2(if macros_on { top.left() + rad + 2.0 } else { top.center().x }, top.center().y);
    let eaten = calories::eaten(app, today);
    // goal plus what workouts earned back
    let budget = (left + eaten).max(1.0);
    let over = left < 0.0;
    cards::ring(ui.painter(), c, rad, (rad * 0.16).clamp(4.0, 8.0), (eaten / budget).min(1.0), p.g(if p.dark { 0x3A } else { 0xE2 }), if over { RED } else { cx.acc });
    let n = fitness::thousands(left.abs());
    ui.painter().text(c - vec2(0.0, rad * 0.14), Align2::CENTER_CENTER, n, light((rad * 0.42).clamp(12.0, 24.0)), p.text);
    if rad >= 26.0 {
        ui.painter().text(c + vec2(0.0, rad * 0.32), Align2::CENTER_CENTER, if over { "over" } else { "left" }, font(11.0), if over { RED } else { p.text3 });
    }
    if macros_on {
        let mx = c.x + rad + 18.0;
        let mw = top.right() - mx;
        let got = calories::macros(app, today);
        let want = calories::macro_goals(goal, app.s.calories.split);
        let rows = [("Protein", calories::PROTEIN), ("Carbs", calories::CARBS), ("Fat", calories::FAT)];
        let rh = (top.height() / 3.0).clamp(16.0, 30.0);
        let y0 = top.center().y - rh * 1.5;
        for (i, (name, col)) in rows.iter().enumerate() {
            let y = y0 + rh * i as f32;
            let ty = y + rh * 0.5 - 4.0;
            ui.painter().text(pos2(mx, ty), Align2::LEFT_CENTER, *name, font(11.0), p.text2);
            ui.painter().text(pos2(top.right(), ty), Align2::RIGHT_CENTER, format!("{:.0} / {:.0} g", got[i], want[i]), font(11.0), p.text3);
            cards::progress(ui.painter(), p, Rect::from_min_size(pos2(mx, ty + 8.0), vec2(mw, 3.0)), got[i] / want[i].max(1.0), *col);
        }
    }
    if btn(ui, cx, br, cx.id.with("add"), glyph::ADD, "Log food", true) {
        calories::open_add(app, None);
        app.set_page(Page::Calories);
    }
}

// ---------------------------------------------------------------- authenticator + app updates

fn auth_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    use crate::sys::otp::{self, Kind};
    use crate::ui::auth;
    let p = cx.p;
    crate::sys::apps::load_icons();
    let ms = crate::sys::now_ms();
    let (t, tf) = (ms / 1000, ms as f64 / 1000.0);
    let q = wd.s("filter").trim().to_lowercase();
    let list: Vec<otp::Entry> = otp::entries().into_iter().filter(|e| q.is_empty() || e.issuer.to_lowercase().contains(&q) || e.name.to_lowercase().contains(&q)).collect();
    let left = 30.0 - tf.rem_euclid(30.0);
    let right = if list.iter().any(|e| e.kind != Kind::Hotp && e.period == 30) { format!("{}s", left.ceil() as i64) } else { String::new() };
    let body = head(ui, cx, r, auth::GLYPH, "Authenticator", &right);
    if list.is_empty() {
        empty_note(ui, cx, body, auth::GLYPH, if q.is_empty() { "No codes yet. Click to add your first account on the Authenticator page" } else { "No accounts match this widget's filter" });
        let resp = ui.interact(r, cx.id.with("ae"), if cx.live { Sense::click() } else { Sense::hover() });
        if cx.live && resp.clicked() {
            app.set_page(Page::Auth);
        }
        return;
    }
    // library previews never show real codes
    let hide = wd.b("hide", false) || app.s.auth.hide_codes || (cx.preview && !cx.live && !app.cli.demo);
    let rh = 44.0;
    let mut copy = None;
    for (i, e) in list.iter().enumerate() {
        let y = body.top() - 4.0 + i as f32 * rh;
        if y + rh - 6.0 > body.bottom() + 6.0 {
            break;
        }
        let row = Rect::from_min_size(pos2(body.left() - 6.0, y), vec2(body.width() + 12.0, rh - 4.0));
        let resp = ui.interact(row, cx.id.with(("a", e.id)), if cx.live { Sense::click() } else { Sense::hover() });
        let hov = resp.hovered() && cx.live;
        if hov {
            ui.painter().rect_filled(row, w::r(5), p.hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let ic = Rect::from_center_size(pos2(row.left() + 19.0, row.center().y), vec2(26.0, 26.0));
        auth::account_icon(ui, p, ic, e, &mut app.auth.tex);
        // code + a small ring on the right
        let per = e.period() as f64;
        let lf = per - tf.rem_euclid(per);
        let urgent = e.kind != Kind::Hotp && lf <= 5.0;
        let mut x = row.right() - 8.0;
        if e.kind != Kind::Hotp {
            let rc = pos2(x - 7.0, row.center().y);
            let col = if urgent { RED } else { cx.acc };
            cards::ring(ui.painter(), rc, 7.0, 2.0, (lf / per) as f32, p.g(if p.dark { 0x3A } else { 0xE0 }), col);
            x -= 22.0;
        }
        let code = if hide && !hov { auth::dots(e) } else { auth::pretty(&auth::current_code(&mut app.auth, e, t)) };
        let cg = ui.painter().layout_no_wrap(code, semi(17.0), if urgent && (!hide || hov) { RED } else { p.text });
        let cw = cg.size().x;
        ui.painter().galley(pos2(x - cw, row.center().y - cg.size().y / 2.0), cg, p.text);
        // names, clipped before the code
        let nx = ic.right() + 10.0;
        let room = x - cw - 10.0 - nx;
        let two = !e.issuer.is_empty() && !e.name.is_empty();
        if room >= 36.0 {
            elided(ui, pos2(nx, row.center().y - if two { 7.0 } else { 0.0 }), e.title(), semi(13.0), p.text, room);
            if two {
                elided(ui, pos2(nx, row.center().y + 9.0), &e.name, font(11.0), p.text3, room);
            }
        }
        if cx.live && resp.clicked() {
            copy = Some(e.clone());
        }
    }
    if let Some(e) = copy {
        auth::copy_code(app, &e, 0);
    }
}

fn apps_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    use crate::sys::apps::{self as ap, JobState, Op};
    let p = cx.p;
    if cx.live {
        crate::ui::apps::ensure_scanned(app);
    }
    ap::load_icons();
    let (done, busy, installed) = ap::scan(|s| (s.done, s.busy, s.apps.clone()));
    let mut ups: Vec<(&'static ap::Def, ap::Installed)> = installed.iter().filter(|(_, i)| i.update.is_some()).filter_map(|(id, i)| ap::def(id).map(|d| (d, i.clone()))).collect();
    ups.sort_by_key(|(d, _)| d.name.to_lowercase());
    let jobs = ap::jobs();
    let running = jobs.iter().find(|j| matches!(j.state, JobState::Running(..)));
    let waiting = jobs.iter().filter(|j| j.state == JobState::Queued).count();
    let right = match ups.len() {
        0 => String::new(),
        1 => "1 update".into(),
        n => format!("{n} updates"),
    };
    let body = head(ui, cx, r, "\u{E71D}", "App updates", &right);
    let foot = running.is_some() || !ups.is_empty();
    let list = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - if foot { 42.0 } else { 0.0 }));
    let mut open = false;
    if !done {
        empty_note(ui, cx, list, "", if busy { "Checking what's installed\u{2026}" } else if cx.live { "Couldn't ask winget what's installed" } else { "Shows apps with updates" });
    } else if ups.is_empty() {
        let c = pos2(list.center().x, list.center().y - 14.0);
        ui.painter().circle_filled(c, 18.0, GREEN.gamma_multiply(0.18));
        ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon(16.0), GREEN);
        ui.painter().text(c + vec2(0.0, 32.0), Align2::CENTER_CENTER, "Everything's up to date", semi(13.0), p.text);
        ui.painter().text(c + vec2(0.0, 50.0), Align2::CENTER_CENTER, format!("{} apps from the list installed", installed.len()), font(11.0), p.text3);
    } else {
        let rh = 38.0;
        for (i, (d, inst)) in ups.iter().enumerate() {
            let y = list.top() - 4.0 + i as f32 * rh;
            if y + rh - 4.0 > list.bottom() + 4.0 {
                break;
            }
            let row = Rect::from_min_size(pos2(list.left() - 6.0, y), vec2(list.width() + 12.0, rh - 4.0));
            let resp = ui.interact(row, cx.id.with(("u", d.id)), if cx.live { Sense::click() } else { Sense::hover() });
            if resp.hovered() && cx.live {
                ui.painter().rect_filled(row, w::r(5), p.hover);
            }
            open |= cx.live && resp.clicked();
            let ic = Rect::from_center_size(pos2(row.left() + 18.0, row.center().y), vec2(24.0, 24.0));
            crate::ui::apps::tile(ui, p, ic, d, &mut app.apps.tex);
            let job = jobs.iter().rev().find(|j| j.id == d.id);
            let (state, scol) = match job.map(|j| &j.state) {
                Some(JobState::Queued) => ("Queued".to_string(), p.text2),
                Some(JobState::Running(..)) => ("Updating".to_string(), cx.acc),
                Some(JobState::Failed(_)) => ("Failed".to_string(), RED),
                _ => (format!("{} \u{2192} {}", inst.version, inst.update.clone().unwrap_or_default()), p.text3),
            };
            let name_room = |s: &str| row.right() - 8.0 - ui.painter().layout_no_wrap(s.to_string(), font(11.0), scol).size().x - 10.0 - ic.right() - 10.0;
            let mut state = state;
            if name_room(&state) < 64.0 && job.is_none() {
                state = inst.update.clone().unwrap_or_default();
            }
            if name_room(&state) < 40.0 {
                state.clear();
            }
            let sg = ui.painter().layout_no_wrap(state, font(11.0), scol);
            let sw = sg.size().x;
            ui.painter().galley(pos2(row.right() - 8.0 - sw, row.center().y - sg.size().y / 2.0), sg, scol);
            elided(ui, pos2(ic.right() + 10.0, row.center().y), d.name, font(13.0), p.text, row.right() - 8.0 - sw - 10.0 - ic.right() - 10.0);
        }
    }
    if foot {
        let fr = Rect::from_min_max(pos2(body.left(), body.bottom() - 32.0), body.max);
        if let Some(j) = running {
            let (phase, frac) = match &j.state {
                JobState::Running(ph, f) => (ph.clone(), *f),
                _ => (String::new(), None),
            };
            let name = ap::def(j.id).map(|d| d.name).unwrap_or(j.id);
            let pct = frac.map(|f| format!(" {:.0}%", f * 100.0)).unwrap_or_default();
            let more = if waiting > 0 { format!("  \u{00B7}  {waiting} waiting") } else { String::new() };
            let clip = ui.painter().with_clip_rect(fr);
            clip.text(pos2(fr.left(), fr.top() + 8.0), Align2::LEFT_CENTER, format!("{} {name}: {phase}{pct}{more}", j.op.doing()), font(12.0), p.text2);
            cards::progress(ui.painter(), p, Rect::from_min_size(pos2(fr.left(), fr.bottom() - 8.0), vec2(fr.width(), 4.0)), frac.unwrap_or(0.0), cx.acc);
        } else {
            let pending: Vec<(&'static str, Op)> = ups.iter().filter(|(d, _)| !jobs.iter().any(|j| j.id == d.id && matches!(j.state, JobState::Queued | JobState::Running(..)))).map(|(d, _)| (d.id, Op::Update)).collect();
            let label = if pending.len() == 1 { "Update".to_string() } else { format!("Update all ({})", pending.len()) };
            let br = Rect::from_min_size(fr.min, vec2(fr.width(), 32.0));
            if !pending.is_empty() && btn(ui, cx, br, cx.id.with("upd"), glyph::DOWN, &label, true) && !app.cli.demo {
                ap::enqueue(&pending);
                app.toast(if pending.len() == 1 { "Updating 1 app".to_string() } else { format!("Updating {} apps, one after another", pending.len()) });
            }
        }
    }
    if open {
        app.apps.filter = 2;
        app.apps.cat = 0;
        app.set_page(Page::Apps);
    }
}

// ---------------------------------------------------------------- tools

fn tools(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let now = crate::sys::now_ms();
    let live_info = wd.b("live", true);
    // without a card the tiles stand on their own, like the old Home page
    let inner = if wd.style == 3 { r } else { r.shrink(10.0) };
    let tools = app.tool_pages();
    let n = tools.len().max(1);
    let gap = if wd.style == 3 { 12.0 } else { 8.0 };
    // the classic big tiles when there's room for them, else compact ones
    let big_cols = ((inner.width() + gap) / (150.0 + gap)).floor().clamp(1.0, 5.0) as usize;
    let big_h = (inner.height() + gap) / n.div_ceil(big_cols) as f32 - gap;
    let classic = big_h >= 112.0;
    let cols = if classic { big_cols } else { ((inner.width() + gap) / (170.0 + gap)).floor().clamp(1.0, n as f32) as usize };
    let rows = n.div_ceil(cols);
    let th = if classic { big_h.min(150.0) } else { ((inner.height() + gap) / rows as f32 - gap).clamp(36.0, 78.0) };
    let tw = (inner.width() + gap) / cols as f32 - gap;
    let mut go = None;
    for (i, pg) in tools.iter().enumerate() {
        let tr = Rect::from_min_size(pos2(inner.left() + (i % cols) as f32 * (tw + gap), inner.top() + (i / cols) as f32 * (th + gap)), vec2(tw, th));
        if tr.top() > inner.bottom() {
            break;
        }
        let resp = ui.interact(tr, cx.id.with(("tl", i)), if cx.live { Sense::click() } else { Sense::hover() });
        let hov = ui.ctx().animate_bool_with_time(cx.id.with(("tlh", i)), resp.hovered() && cx.live, 0.15);
        if cx.live && resp.clicked() {
            go = Some(*pg);
        }
        if classic {
            crate::ui::home::tile_paint(app, ui, tr, *pg, now, hov);
            continue;
        }
        let fill = if wd.style == 3 { p.card } else { p.g(if p.dark { 0x32 } else { 0xF4 }) };
        ui.painter().rect_filled(tr, w::r(6), fill);
        if wd.style == 3 {
            ui.painter().rect_stroke(tr, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        }
        if hov > 0.0 {
            ui.painter().rect_filled(tr, w::r(6), p.hover.gamma_multiply(hov));
            ui.painter().rect_stroke(tr, w::r(6), Stroke::new(1.0, pg.hue().gamma_multiply(0.5 * hov)), StrokeKind::Inside);
        }
        let mid = th >= 60.0;
        let bc = pos2(tr.left() + 24.0, if mid { tr.top() + 24.0 } else { tr.center().y });
        cards::badge(ui.painter(), bc, 14.0, pg.glyph(), pg.hue());
        let clip = ui.painter().with_clip_rect(tr.shrink(4.0).intersect(ui.clip_rect()));
        let (txt, sw) = if live_info { crate::ui::home::tile_state(app, *pg, now) } else { (String::new(), None) };
        clip.text(pos2(tr.left() + 46.0, bc.y), Align2::LEFT_CENTER, pg.title(), semi(13.0), p.text);
        if mid {
            let line = if txt.is_empty() { pg.blurb().to_string() } else { txt.clone() };
            let mut x = tr.left() + 14.0;
            if let Some(c) = sw {
                ui.painter().rect_filled(Rect::from_center_size(pos2(x + 5.0, tr.bottom() - 16.0), vec2(10.0, 10.0)), w::r(2), c);
                x += 16.0;
            }
            clip.text(pos2(x, tr.bottom() - 16.0), Align2::LEFT_CENTER, line, font(11.0), if txt.is_empty() { p.text3 } else { pg.hue() });
        }
    }
    if let Some(pg) = go {
        app.set_page(pg);
    }
}

fn color_w(app: &mut App, ui: &mut Ui, r: Rect, _wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let c = color::current(app);
    let sw = Rect::from_min_max(pos2(r.left() + 12.0, r.top() + 12.0), pos2(r.left() + (r.width() * 0.42).min(r.height() - 24.0).max(40.0), r.bottom() - 12.0));
    ui.painter().rect_filled(sw, w::r(6), color::c32(c));
    ui.painter().rect_stroke(sw, w::r(6), Stroke::new(1.0, Color32::from_black_alpha(30)), StrokeKind::Inside);
    let resp = ui.interact(sw, cx.id.with("sw"), if cx.live { Sense::click() } else { Sense::hover() });
    if cx.live && resp.on_hover_text("Copy").clicked() {
        app.copy(&color::hex(c));
    }
    let x = sw.right() + 14.0;
    let cr = Rect::from_min_max(pos2(x, r.top() + 12.0), pos2(r.right() - 12.0, r.bottom() - 12.0));
    let clip = ui.painter().with_clip_rect(cr);
    clip.text(pos2(x, cr.top() + 12.0), Align2::LEFT_CENTER, color::hex(c), semi(16.0), p.text);
    clip.text(pos2(x, cr.top() + 32.0), Align2::LEFT_CENTER, color::name_for(c), font(12.0), p.text2);
    let pb = Rect::from_min_size(pos2(x, cr.top() + 48.0), vec2((cr.width()).min(120.0), 30.0));
    if cr.height() > 84.0 && btn(ui, cx, pb, cx.id.with("pick"), glyph::EYEDROPPER, "Pick", true) {
        crate::sys::picker::start();
    }
    // recent colours along the bottom
    let hist: Vec<[u8; 3]> = app.s.color.history.iter().take(8).copied().collect();
    let s = 18.0;
    let n = (((cr.width() + 4.0) / (s + 4.0)).floor() as usize).min(hist.len());
    let mut set = None;
    if cr.height() > 118.0 {
        for (i, h) in hist.iter().take(n).enumerate() {
            let rr = Rect::from_min_size(pos2(x + i as f32 * (s + 4.0), cr.bottom() - s), vec2(s, s));
            ui.painter().rect_filled(rr, w::r(4), color::c32(*h));
            let rs = ui.interact(rr, cx.id.with(("h", i)), if cx.live { Sense::click() } else { Sense::hover() });
            if cx.live && rs.clicked() {
                set = Some(*h);
            }
        }
    }
    if let Some(h) = set {
        color::set_rgb(app, h);
    }
}

fn calc_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let body = head(ui, cx, r, glyph::CALC, "Quick math", "Enter copies");
    let br = Rect::from_min_size(body.min, vec2(body.width(), 32.0));
    let mut s = wd.text.clone();
    if cx.live {
        let resp = w::text_box(ui, p, br, cx.id.with("in"), &mut s, "12 * (3 + 4)", None);
        wd.text = s.clone();
        let val = crate::calc::parse(&s).ok().map(|n| crate::calc::eval(&n, 0.0, 0.0, app.s.calc.deg));
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if let Some(v) = val.filter(|v| v.is_finite()) {
                app.copy(&crate::calc::plain(v));
            }
        }
    } else {
        ui.painter().rect_filled(br, w::r(4), p.control);
        ui.painter().text(pos2(br.left() + 10.0, br.center().y), Align2::LEFT_CENTER, if s.is_empty() { "12 * (3 + 4)" } else { &s }, font(14.0), if s.is_empty() { p.text3 } else { p.text });
    }
    let shown = if s.trim().is_empty() && !cx.live { "12 * (3 + 4)".to_string() } else { s.clone() };
    let val = crate::calc::parse(&shown).ok().map(|n| crate::calc::eval(&n, 0.0, 0.0, app.s.calc.deg)).filter(|v| v.is_finite());
    if let Some(v) = val {
        if body.height() > 50.0 {
            let t = format!("= {}", crate::calc::fmt(v));
            let size = fit(ui, &t, light, body.width(), body.height() - 40.0, 14.0, 34.0);
            ui.painter().with_clip_rect(r).text(pos2(body.right(), (br.bottom() + body.bottom()) / 2.0 + 2.0), Align2::RIGHT_CENTER, t, light(size), cx.acc);
        }
    }
}

fn find_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let br = Rect::from_center_size(r.center(), vec2(r.width() - 24.0, 34.0));
    if cx.live {
        let mut s = wd.text.clone();
        let resp = w::text_box(ui, p, br, cx.id.with("q"), &mut s, "Find files and folders, Enter", Some(glyph::SEARCH));
        wd.text = s;
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !wd.text.trim().is_empty() {
            app.find.query = wd.text.trim().to_string();
            wd.text.clear();
            app.set_page(Page::Find);
        }
    } else {
        ui.painter().rect_filled(br, w::r(4), p.control);
        ui.painter().rect_stroke(br, w::r(4), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        ui.painter().text(pos2(br.left() + 16.0, br.center().y), Align2::CENTER_CENTER, glyph::SEARCH, icon(12.0), p.text2);
        ui.painter().text(pos2(br.left() + 34.0, br.center().y), Align2::LEFT_CENTER, "Find files and folders, Enter", font(13.0), p.text3);
    }
}

// ---------------------------------------------------------------- decor

fn image_w(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let id = wd.s("image").to_string();
    let radius = wd.n("radius", 12.0).clamp(0.0, (r.width().min(r.height()) / 2.0).max(0.0));
    let opacity = (wd.n("opacity", 100.0) / 100.0).clamp(0.05, 1.0);
    let tex = if id.is_empty() { None } else { super::image_tex(app, ui.ctx(), &id, r.width().max(r.height())) };
    let Some((tid, size)) = tex else {
        ui.painter().rect_filled(r, w::r(8), p.g(if p.dark { 0x2E } else { 0xEC }).gamma_multiply(if wd.style == 3 { 1.0 } else { 0.0 }));
        let state = if id.is_empty() { "Choose a picture in Customize" } else if super::image_failed(app, &id) { "This picture is missing" } else { "Loading..." };
        ui.painter().text(r.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, "\u{EB9F}", icon(22.0), p.text3);
        ui.painter().with_clip_rect(r).text(r.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, state, font(12.0), p.text3);
        return;
    };
    let (dst, uv) = fit_rect(r, size, wd.i("fit", 0));
    egui::Image::new(egui::load::SizedTexture::new(tid, size))
        .uv(uv)
        .corner_radius(radius.min(dst.width().min(dst.height()) / 2.0) as u8)
        .tint(Color32::WHITE.gamma_multiply(opacity))
        .paint_at(ui, dst);
}

/// Where a picture of `size` goes in `r`, and which part of it: 0 fill (crop), 1 whole (letterbox), 2 stretch.
pub fn fit_rect(r: Rect, size: egui::Vec2, mode: usize) -> (Rect, Rect) {
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let (ia, ra) = (size.x / size.y.max(1.0), r.width() / r.height().max(1.0));
    match mode {
        1 => {
            let s = if ia > ra { vec2(r.width(), r.width() / ia) } else { vec2(r.height() * ia, r.height()) };
            (Rect::from_center_size(r.center(), s), full)
        }
        2 => (r, full),
        _ => {
            let uv = if ia > ra {
                let wv = ra / ia;
                Rect::from_min_max(pos2(0.5 - wv / 2.0, 0.0), pos2(0.5 + wv / 2.0, 1.0))
            } else {
                let hv = ia / ra;
                Rect::from_min_max(pos2(0.0, 0.5 - hv / 2.0), pos2(1.0, 0.5 + hv / 2.0))
            };
            (r, uv)
        }
    }
}

fn image_extra(app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget) -> f32 {
    let p = app.pal.clone();
    let mut y = r.top();
    let b = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 32.0));
    if cards::icon_text_button(ui, &p, b, Id::new("img-pick"), glyph::IMPORT, if wd.s("image").is_empty() { "Choose a picture..." } else { "Another picture..." }, wd.s("image").is_empty()) {
        if let Some(id) = super::import_dialog(app) {
            wd.set("image", id.as_str());
        }
    }
    y += 42.0;
    // every picture imported before, to reuse
    let all = super::gallery(app);
    if !all.is_empty() {
        ui.painter().text(pos2(r.left(), y + 8.0), Align2::LEFT_CENTER, "Your pictures", semi(12.0), p.text2);
        y += 22.0;
        let s = (r.width() - 3.0 * 6.0) / 4.0;
        for (i, id) in all.iter().take(12).enumerate() {
            let tr = Rect::from_min_size(pos2(r.left() + (i % 4) as f32 * (s + 6.0), y + (i / 4) as f32 * (s + 6.0)), vec2(s, s));
            let resp = ui.interact(tr, Id::new(("gal", i)), Sense::click());
            ui.painter().rect_filled(tr, w::r(4), p.control);
            if let Some((tid, size)) = super::image_tex(app, ui.ctx(), id, s * 2.0) {
                let (_, uv) = fit_rect(tr, size, 0);
                egui::Image::new(egui::load::SizedTexture::new(tid, size)).uv(uv).corner_radius(4).paint_at(ui, tr);
            }
            let on = wd.s("image") == id;
            if on || resp.hovered() {
                ui.painter().rect_stroke(tr, w::r(4), Stroke::new(if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.text3 }), StrokeKind::Inside);
            }
            if resp.clicked() {
                wd.set("image", id.as_str());
            }
        }
        y += (all.len().min(12).div_ceil(4)) as f32 * (s + 6.0);
    }
    ui.painter().text(pos2(r.left(), y + 10.0), Align2::LEFT_CENTER, "Pictures are copied into KainzTools' folder.", font(11.0), p.text3);
    y + 24.0 - r.top()
}

fn text_w(_app: &mut App, ui: &mut Ui, r: Rect, wd: &mut Widget, cx: &Cx) {
    let p = cx.p;
    let t = wd.s("text").to_string();
    let size = [14.0, 20.0, 30.0, 46.0][wd.i("size", 2).min(3)];
    let col = if wd.b("accent", false) { cx.acc } else { p.text };
    let (al, x) = match wd.i("align", 0) {
        1 => (egui::Align::Center, r.center().x),
        2 => (egui::Align::RIGHT, r.right() - 4.0),
        _ => (egui::Align::LEFT, r.left() + 4.0),
    };
    let f = if size >= 30.0 { semi(size) } else { font(size) };
    let mut job = egui::text::LayoutJob::simple(t, f, col, r.width() - 8.0);
    job.halign = al;
    let g = ui.painter().layout_job(job);
    ui.painter().with_clip_rect(r).galley(pos2(x, r.center().y - g.size().y / 2.0), g, col);
}
