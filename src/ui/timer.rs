//! Timers: as many countdowns as you like, each a card with a progress ring. Deadlines are wall-clock times, so
//! they keep going while the app is closed; the alarm thread rings them even when the window is minimised.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, light, semi};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Timer {
    pub id: u64,
    pub name: String,
    pub total_ms: i64,
    /// running: when it ends (unix ms)
    pub end_ms: Option<i64>,
    /// paused: what's left
    pub left_ms: i64,
    pub ringing: bool,
    pub rang_at: i64,
    /// sound id (sys::sounds); empty = the default from Settings
    pub sound: String,
}

impl Timer {
    pub fn running(&self) -> bool {
        self.end_ms.is_some() && !self.ringing
    }
    pub fn left_ms(&self, now: i64) -> i64 {
        match self.end_ms {
            Some(e) if !self.ringing => (e - now).max(0),
            _ if self.ringing => 0,
            _ => self.left_ms,
        }
    }
    pub fn start(&mut self, now: i64) {
        if self.left_ms <= 0 {
            self.left_ms = self.total_ms;
        }
        self.end_ms = Some(now + self.left_ms);
        self.ringing = false;
    }
    pub fn pause(&mut self, now: i64) {
        self.left_ms = self.left_ms(now);
        self.end_ms = None;
    }
    pub fn reset(&mut self) {
        self.end_ms = None;
        self.left_ms = self.total_ms;
        self.ringing = false;
    }
}

pub struct State {
    pub h: f32,
    pub m: f32,
    pub s: f32,
    pub name: String,
    /// the sound for the next timer started from the panel
    pub sound: String,
}

impl Default for State {
    fn default() -> Self {
        State { h: 0.0, m: 5.0, s: 0.0, name: String::new(), sound: String::new() }
    }
}

pub fn fmt_short(ms: i64) -> String {
    let s = (ms + 999) / 1000; // round up: 0.4 s left still shows 0:01
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

fn fmt_total(ms: i64) -> String {
    let s = ms / 1000;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(format!("{h} h"));
    }
    if m > 0 {
        parts.push(format!("{m} min"));
    }
    if sec > 0 {
        parts.push(format!("{sec} s"));
    }
    if parts.is_empty() {
        "0 s".into()
    } else {
        parts.join(" ")
    }
}

/// Every frame, any page: mark finished timers, hand deadlines to the alarm thread.
pub fn tick(app: &mut App) {
    let now = crate::sys::now_ms();
    let mut done = Vec::new();
    for t in app.s.timers.iter_mut() {
        if t.running() && t.left_ms(now) == 0 {
            t.ringing = true;
            t.rang_at = t.end_ms.unwrap_or(now);
            t.left_ms = 0;
            done.push(if t.name.is_empty() { fmt_total(t.total_ms) } else { t.name.clone() });
        }
    }
    for d in done {
        app.toast(format!("Time's up: {d}"));
    }
    // the deadlines go to the alarm thread from alarms::tick, with the alarms
}

pub fn add(app: &mut App, name: &str, ms: i64, start: bool) {
    let now = crate::sys::now_ms();
    let id = app.s.next_timer_id;
    app.s.next_timer_id += 1;
    let mut t = Timer { id, name: name.to_string(), total_ms: ms, left_ms: ms, ..Default::default() };
    if start {
        t.start(now);
    }
    app.s.timers.insert(0, t);
}

const PRESETS: [(&str, i64); 9] = [("1 min", 60), ("3 min", 180), ("5 min", 300), ("10 min", 600), ("15 min", 900), ("Focus 25", 1500), ("30 min", 1800), ("45 min", 2700), ("1 hour", 3600)];

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let hue = Page::Timer.hue();
    let now = crate::sys::now_ms();
    let running = app.s.timers.iter().filter(|t| t.running()).count();
    let sub = if running > 0 { format!("{running} running") } else { String::new() };
    let body = crate::app::page_title(ui, &p, content, "Timers", &sub);

    // ---- new timer panel
    let top = Rect::from_min_size(body.min, vec2(body.width(), 172.0));
    panel(ui, &p, top);
    cards::caption(ui, &p, top.min + vec2(20.0, 16.0), "New timer");
    // H : M : S spinners
    let mut x = top.left() + 20.0;
    let y = top.top() + 44.0;
    let st = &mut app.timer;
    for (i, (v, max, label)) in [(&mut st.h, 99.0, "hours"), (&mut st.m, 59.0, "min"), (&mut st.s, 59.0, "sec")].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, y), vec2(84.0, 96.0));
        spinner(ui, &p, r, Id::new("tspin").with(i), v, max, label);
        x += 84.0;
        if i < 2 {
            ui.painter().text(pos2(x + 8.0, y + 44.0), Align2::CENTER_CENTER, ":", light(40.0), p.text3);
            x += 16.0;
        }
    }
    // name + start
    let nx = x + 24.0;
    let nw = (top.right() - 20.0 - nx).clamp(120.0, 260.0);
    let nr = Rect::from_min_size(pos2(nx, y + 6.0), vec2(nw - 40.0, 32.0));
    w::text_box(ui, &p, nr, Id::new("tname"), &mut app.timer.name, "Name (optional)", None);
    let sb = Rect::from_min_size(pos2(nr.right() + 8.0, y + 6.0), vec2(32.0, 32.0));
    let sname = if app.timer.sound.is_empty() { format!("Sound: default ({})", crate::sys::sounds::name(&app.s.alarms.sound)) } else { format!("Sound: {}", crate::sys::sounds::name(&app.timer.sound)) };
    if sound_button(ui, &p, sb, Id::new("tsound"), !app.timer.sound.is_empty(), &sname) {
        super::sounds::open(app, sb.left_bottom() + vec2(0.0, 4.0), super::sounds::Target::TimerDraft, "", true);
    }
    let total = ((app.timer.h * 3600.0 + app.timer.m * 60.0 + app.timer.s) * 1000.0) as i64;
    let sr = Rect::from_min_size(pos2(nx, y + 50.0), vec2(nw, 32.0));
    if cards::icon_text_button(ui, &p, sr, Id::new("tstart"), glyph::PLAY, "Start", true) && total > 0 {
        let name = app.timer.name.trim().to_string();
        add(app, &name, total, true);
        app.s.timers[0].sound = app.timer.sound.clone();
        app.timer.name.clear();
    }
    // presets, wrapping on the right
    let px0 = nx + nw + 28.0;
    if top.right() - px0 > 200.0 {
        cards::caption(ui, &p, pos2(px0, top.top() + 16.0), "Quick start");
        let mut cx = px0;
        let mut cy = top.top() + 44.0;
        for (label, secs) in PRESETS {
            let g = ui.painter().layout_no_wrap(label.to_string(), font(13.0), p.text);
            let cw = g.size().x + 26.0;
            if cx + cw > top.right() - 16.0 {
                cx = px0;
                cy += 38.0;
                if cy > top.bottom() - 34.0 {
                    break;
                }
            }
            let r = Rect::from_min_size(pos2(cx, cy), vec2(cw, 30.0));
            let resp = ui.interact(r, Id::new("preset").with(label), Sense::click());
            w::paint_button(ui, &p, r, &resp, "", false, true);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font(13.0), p.text);
            if resp.clicked() {
                let name = if label.starts_with("Focus") { "Focus".to_string() } else { String::new() };
                add(app, &name, secs * 1000, true);
                app.s.timers[0].sound = app.timer.sound.clone();
            }
            cx += cw + 8.0;
        }
    }

    // ---- timer cards
    let grid = Rect::from_min_max(pos2(body.left(), top.bottom() + 20.0), body.max);
    if app.s.timers.is_empty() {
        let c = grid.center() - vec2(0.0, 40.0);
        cards::badge(ui.painter(), c, 34.0, glyph::CLOCK, hue);
        ui.painter().text(c + vec2(0.0, 58.0), Align2::CENTER_CENTER, "No timers yet", semi(16.0), p.text);
        ui.painter().text(c + vec2(0.0, 82.0), Align2::CENTER_CENTER, "Pick a quick start above, or set a time and press Start", font(13.0), p.text2);
        return;
    }
    let mut gui = ui.new_child(egui::UiBuilder::new().max_rect(grid));
    gui.set_clip_rect(grid.expand2(vec2(4.0, 0.0)));
    let cols = ((grid.width() + 16.0) / 296.0).floor().max(1.0) as usize;
    let cw = (grid.width() - 16.0 * (cols as f32 - 1.0)) / cols as f32;
    let ch = 300.0;
    let rows = app.s.timers.len().div_ceil(cols);
    let mut remove = None;
    let mut sound_at = None;
    egui::ScrollArea::vertical().id_salt("timers").auto_shrink([false, false]).show(&mut gui, |ui| {
        let (area, _) = ui.allocate_exact_size(vec2(grid.width(), rows as f32 * (ch + 16.0)), Sense::hover());
        for (i, t) in app.s.timers.iter_mut().enumerate() {
            let r = Rect::from_min_size(pos2(area.left() + (i % cols) as f32 * (cw + 16.0), area.top() + (i / cols) as f32 * (ch + 16.0)), vec2(cw, ch));
            match timer_card(ui, &app.pal, r, t, now, app.now, hue) {
                CardAct::Remove => remove = Some(i),
                CardAct::Sound(pos) => sound_at = Some((t.id, pos)),
                CardAct::None => {}
            }
        }
    });
    if let Some(i) = remove {
        app.s.timers.remove(i);
    }
    if let Some((id, pos)) = sound_at {
        super::sounds::open(app, pos, super::sounds::Target::Timer(id), "", true);
    }
}

enum CardAct {
    None,
    Remove,
    Sound(egui::Pos2),
}

/// A 32 px button with a music note; lit when a sound other than the default is picked.
fn sound_button(ui: &mut Ui, p: &crate::theme::Palette, r: Rect, id: Id, custom: bool, tip: &str) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    w::paint_button(ui, p, r, &resp, "", false, true);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, super::alarms::MUSIC, icon(14.0), if custom { p.accent } else { p.text2 });
    resp.on_hover_text(tip).clicked()
}

/// HH/MM/SS spinner: chevrons, wheel, drag.
pub(crate) fn spinner(ui: &mut Ui, p: &crate::theme::Palette, r: Rect, id: Id, v: &mut f32, max: f32, label: &str) {
    let resp = ui.interact(r, id, Sense::click_and_drag());
    if resp.hovered() {
        ui.painter().rect_filled(r, w::r(6), p.hover.gamma_multiply(0.6));
        let d = ui.input(|i| i.smooth_scroll_delta.y);
        if d.abs() > 0.5 {
            *v += d.signum();
        }
    }
    if resp.dragged() {
        let acc = ui.ctx().data_mut(|d| {
            let a = d.get_temp_mut_or(id.with("acc"), 0.0f32);
            *a -= resp.drag_delta().y;
            let steps = (*a / 8.0).trunc();
            *a -= steps * 8.0;
            steps
        });
        *v += acc;
    }
    let up = Rect::from_min_size(r.min, vec2(r.width(), 22.0));
    let dn = Rect::from_min_size(pos2(r.left(), r.bottom() - 22.0), vec2(r.width(), 22.0));
    for (k, (br, g)) in [(up, glyph::CHEVRON_UP_SMALL), (dn, glyph::CHEVRON_DOWN_SMALL)].iter().enumerate() {
        let b = ui.interact(*br, id.with(("b", k)), Sense::click());
        ui.painter().text(br.center(), Align2::CENTER_CENTER, *g, icon(10.0), if b.hovered() { p.text } else { p.text3 });
        if b.clicked() {
            *v += if k == 0 { 1.0 } else { -1.0 };
        }
    }
    // wrap around like a clock
    if *v > max {
        *v = 0.0;
    }
    if *v < 0.0 {
        *v = max;
    }
    ui.painter().text(pos2(r.center().x, r.center().y - 4.0), Align2::CENTER_CENTER, format!("{:02}", *v as i32), light(40.0), p.text);
    ui.painter().text(pos2(r.center().x, r.center().y + 22.0), Align2::CENTER_CENTER, label, font(11.0), p.text3);
}

/// One timer card.
fn timer_card(ui: &mut Ui, p: &crate::theme::Palette, r: Rect, t: &mut Timer, now: i64, anim: f64, hue: Color32) -> CardAct {
    let id = Id::new("timer").with(t.id);
    panel(ui, p, r);
    let painter = ui.painter().clone();
    let left = t.left_ms(now);
    let frac = if t.total_ms > 0 { left as f32 / t.total_ms as f32 } else { 0.0 };
    // name + total
    let title = if t.name.is_empty() { fmt_total(t.total_ms) } else { t.name.clone() };
    painter.text(pos2(r.left() + 18.0, r.top() + 22.0), Align2::LEFT_CENTER, &title, semi(14.0), p.text);
    let del = Rect::from_center_size(pos2(r.right() - 22.0, r.top() + 22.0), vec2(30.0, 30.0));
    let deleted = cards::tool_button(ui, p, del, id.with("del"), glyph::DISMISS, "Remove");
    let sb = Rect::from_center_size(pos2(r.right() - 54.0, r.top() + 22.0), vec2(30.0, 30.0));
    let stip = if t.sound.is_empty() { "Sound: default".to_string() } else { format!("Sound: {}", crate::sys::sounds::name(&t.sound)) };
    let sresp = w::icon_button(ui, p, sb, id.with("snd"), super::alarms::MUSIC, 13.0);
    if !t.sound.is_empty() {
        ui.painter().circle_filled(sb.right_top() + vec2(-6.0, 6.0), 3.0, p.accent);
    }
    let sound_click = sresp.clicked();
    sresp.on_hover_text(stip);

    // ring
    let c = pos2(r.center().x, r.top() + 136.0);
    let rad = 82.0;
    let col = if t.ringing { p.accent } else if t.running() { hue } else { p.text3 };
    if t.ringing {
        let pulse = (((anim * 3.0).sin() * 0.5 + 0.5) as f32) * 0.35 + 0.1;
        painter.circle_filled(c, rad + 6.0, p.accent.gamma_multiply(pulse * 0.35));
    }
    cards::ring(&painter, c, rad, 6.0, if t.ringing { 1.0 } else { frac }, p.control_border_bottom, col);
    if t.ringing {
        painter.text(c - vec2(0.0, 10.0), Align2::CENTER_CENTER, "Time's up", light(28.0), p.text);
        let ago = ((now - t.rang_at) / 1000).max(0);
        let agos = if ago < 60 { format!("{ago} s ago") } else { format!("{} min ago", ago / 60) };
        painter.text(c + vec2(0.0, 22.0), Align2::CENTER_CENTER, agos, font(12.0), p.text2);
    } else {
        let s = fmt_short(left);
        let size = if s.len() > 5 { 36.0 } else { 44.0 };
        painter.text(c - vec2(0.0, 6.0), Align2::CENTER_CENTER, s, light(size), p.text);
        let state = if t.running() {
            // the time it'll ring, local clock
            let end = t.end_ms.unwrap_or(now);
            let (hh, mm) = local_hm(end);
            format!("rings at {hh}:{mm:02}")
        } else if left < t.total_ms {
            "paused".into()
        } else {
            format!("of {}", fmt_short(t.total_ms))
        };
        painter.text(c + vec2(0.0, 26.0), Align2::CENTER_CENTER, state, font(12.0), p.text2);
    }

    // buttons
    let by = r.bottom() - 46.0;
    if t.ringing {
        let br = Rect::from_center_size(pos2(r.center().x, by + 16.0), vec2(r.width() - 36.0, 32.0));
        if cards::button_at(ui, p, br, id.with("dismiss"), "Dismiss", true, true) {
            t.reset();
            crate::sys::stop_sound();
        }
    } else {
        let bw = 44.0;
        let gap = 10.0;
        let total = bw * 3.0 + gap * 2.0 + 72.0 + gap;
        let mut x = r.center().x - total / 2.0;
        let play = Rect::from_min_size(pos2(x, by), vec2(72.0, 32.0));
        let resp = ui.interact(play, id.with("play"), Sense::click());
        w::paint_button(ui, p, play, &resp, "", true, true);
        ui.painter().text(play.center(), Align2::CENTER_CENTER, if t.running() { glyph::PAUSE } else { glyph::PLAY }, icon(14.0), p.on_accent);
        if resp.clicked() {
            if t.running() {
                t.pause(now);
            } else {
                t.start(now);
            }
        }
        x += 72.0 + gap;
        for (k, (g, tip)) in [(glyph::RESET, "Reset"), ("+1", "Add a minute"), ("+5", "Add 5 minutes")].iter().enumerate() {
            let br = Rect::from_min_size(pos2(x, by), vec2(bw, 32.0));
            let resp = ui.interact(br, id.with(("b", k)), Sense::click());
            w::paint_button(ui, p, br, &resp, "", false, true);
            if k == 0 {
                ui.painter().text(br.center(), Align2::CENTER_CENTER, *g, icon(13.0), p.text);
            } else {
                ui.painter().text(br.center(), Align2::CENTER_CENTER, *g, semi(13.0), p.text);
            }
            if resp.clicked() {
                match k {
                    0 => t.reset(),
                    _ => {
                        let add = if k == 1 { 60_000 } else { 300_000 };
                        t.total_ms += add;
                        match t.end_ms {
                            Some(e) if t.running() => t.end_ms = Some(e + add),
                            _ => t.left_ms += add,
                        }
                    }
                }
            }
            resp.on_hover_text(*tip);
            x += bw + gap;
        }
    }
    let _ = Stroke::NONE;
    if deleted {
        CardAct::Remove
    } else if sound_click {
        CardAct::Sound(sb.left_bottom() + vec2(0.0, 4.0))
    } else {
        CardAct::None
    }
}

/// Local hour/minute for a unix-ms time.
pub fn local_hm(ms: i64) -> (i64, i64) {
    let off = local_offset_min();
    let mins = (ms / 60000 + off).rem_euclid(1440);
    (mins / 60, mins % 60)
}

/// Minutes east of UTC right now.
pub fn local_offset_min() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tz = TIME_ZONE_INFORMATION::default();
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
    -(bias as i64)
}
