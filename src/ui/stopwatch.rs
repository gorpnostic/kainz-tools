//! Stopwatch: a big dial with a sweeping seconds marker, laps with best / worst split. Space = start/stop,
//! L = lap, R = reset. Times are wall-clock, so it keeps counting while the app is closed.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, light, semi};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    pub start_ms: Option<i64>,
    pub acc_ms: i64,
    /// total time at each lap
    pub laps: Vec<i64>,
}

impl Watch {
    pub fn running(&self) -> bool {
        self.start_ms.is_some()
    }
    pub fn elapsed(&self, now: i64) -> i64 {
        self.acc_ms + self.start_ms.map_or(0, |s| (now - s).max(0))
    }
    pub fn toggle(&mut self, now: i64) {
        match self.start_ms.take() {
            Some(s) => self.acc_ms += (now - s).max(0),
            None => self.start_ms = Some(now),
        }
    }
    pub fn lap(&mut self, now: i64) {
        let e = self.elapsed(now);
        if e > 0 {
            self.laps.push(e);
        }
    }
    pub fn reset(&mut self) {
        *self = Watch::default();
    }
}

/// 1:23.4 (nav badge)
pub fn fmt_short(ms: i64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// (main, centiseconds) e.g. ("01:23", ".45") or ("1:01:23", ".45")
pub fn fmt_parts(ms: i64) -> (String, String) {
    let s = ms / 1000;
    let cs = (ms % 1000) / 10;
    let main = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) };
    (main, format!(".{cs:02}"))
}

pub fn fmt_full(ms: i64) -> String {
    let (a, b) = fmt_parts(ms);
    a + &b
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let hue = Page::Stopwatch.hue();
    let now = crate::sys::now_ms();
    let body = crate::app::page_title(ui, &p, content, "Stopwatch", "Space start/stop  \u{00B7}  L lap  \u{00B7}  R reset");

    // keys (only when nothing is focused, so typing elsewhere doesn't trigger them)
    if ui.ctx().memory(|m| m.focused().is_none()) && app.menu.is_none() {
        let (sp, l, r) = ui.input(|i| (i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::L), i.key_pressed(egui::Key::R)));
        if sp {
            app.s.watch.toggle(now);
        }
        if l && app.s.watch.running() {
            app.s.watch.lap(now);
        }
        if r && !app.s.watch.running() {
            app.s.watch.reset();
        }
    }
    let watch = &mut app.s.watch;
    let el = watch.elapsed(now);

    let laps_w = if body.width() > 820.0 { 340.0 } else { 0.0 };
    let dial_area = Rect::from_min_max(body.min, pos2(body.right() - laps_w - if laps_w > 0.0 { 20.0 } else { 0.0 }, body.bottom()));
    panel(ui, &p, dial_area);
    let painter = ui.painter().clone();
    // dial + button row, centred as one block
    let rad = ((dial_area.height() - 170.0) / 2.0).min(dial_area.width() / 2.0 - 50.0).clamp(90.0, 230.0);
    let block = 2.0 * (rad + 10.0) + 44.0 + 36.0;
    let c = pos2(dial_area.center().x, dial_area.center().y - block / 2.0 + rad + 10.0);

    // ticks: 60 around, every 5th longer
    for i in 0..60 {
        let a = i as f32 / 60.0 * std::f32::consts::TAU;
        let (s, co) = a.sin_cos();
        let long = i % 5 == 0;
        let r0 = rad - if long { 14.0 } else { 8.0 };
        painter.line_segment([pos2(c.x + r0 * s, c.y - r0 * co), pos2(c.x + rad * s, c.y - rad * co)], Stroke::new(if long { 2.0 } else { 1.0 }, if long { p.text2 } else { p.text3.gamma_multiply(0.6) }));
    }
    // the seconds sweep: a trail arc + a dot
    let secf = (el % 60_000) as f32 / 60_000.0;
    let a = secf * std::f32::consts::TAU;
    let tr = rad + 10.0;
    painter.circle_stroke(c, tr, Stroke::new(3.0, p.control_border_bottom.gamma_multiply(0.5)));
    if el > 0 {
        let trail = (a).min(1.2);
        let steps = 24;
        for k in 0..steps {
            let t0 = a - trail * (k as f32 + 1.0) / steps as f32;
            let t1 = a - trail * k as f32 / steps as f32;
            let fade = 1.0 - k as f32 / steps as f32;
            cards::arc(&painter, c, tr, t0, t1, Stroke::new(3.0, hue.gamma_multiply(fade)));
        }
        let dot = pos2(c.x + tr * a.sin(), c.y - tr * a.cos());
        painter.circle_filled(dot, 7.0, hue.gamma_multiply(0.25));
        painter.circle_filled(dot, 4.5, hue);
    }
    // digits
    let (main, cs) = fmt_parts(el);
    let size = if main.len() > 5 { (rad * 0.34).min(56.0) } else { (rad * 0.42).min(72.0) };
    let g1 = painter.layout_no_wrap(main.clone(), light(size), p.text);
    let g2 = painter.layout_no_wrap(cs.clone(), light(size * 0.55), p.text2);
    let tw = g1.size().x + g2.size().x;
    let base = c.y + size * 0.1;
    painter.galley(pos2(c.x - tw / 2.0, base - g1.size().y / 2.0), g1.clone(), p.text);
    painter.galley(pos2(c.x - tw / 2.0 + g1.size().x, base - g1.size().y / 2.0 + (g1.size().y - g2.size().y) * 0.78), g2, p.text2);
    // current lap under the digits
    if !watch.laps.is_empty() {
        let lap_now = el - watch.laps.last().copied().unwrap_or(0);
        painter.text(pos2(c.x, base + size * 0.78), Align2::CENTER_CENTER, format!("Lap {}  {}", watch.laps.len() + 1, fmt_full(lap_now)), font(13.0), p.text2);
    } else if el == 0 {
        painter.text(pos2(c.x, base + size * 0.78), Align2::CENTER_CENTER, "Press Space to start", font(13.0), p.text3);
    }

    // buttons
    let by = (c.y + rad + 10.0 + 44.0).min(dial_area.bottom() - 52.0);
    let bw = 120.0;
    let main_r = Rect::from_center_size(pos2(c.x + bw / 2.0 + 6.0, by + 18.0), vec2(bw, 36.0));
    let side_r = Rect::from_center_size(pos2(c.x - bw / 2.0 - 6.0, by + 18.0), vec2(bw, 36.0));
    let running = watch.running();
    if cards::icon_text_button(ui, &p, main_r, Id::new("sw-main"), if running { glyph::PAUSE } else { glyph::PLAY }, if running { "Stop" } else if el > 0 { "Resume" } else { "Start" }, true) {
        watch.toggle(now);
    }
    let (sg, st) = if running { (glyph::FLAG, "Lap") } else { (glyph::RESET, "Reset") };
    if cards::icon_text_button(ui, &p, side_r, Id::new("sw-side"), sg, st, false) {
        if running {
            watch.lap(now);
        } else {
            watch.reset();
        }
    }

    // ---- laps
    if laps_w > 0.0 {
        let lr = Rect::from_min_max(pos2(body.right() - laps_w, body.top()), body.max);
        laps_panel(ui, &p, lr, watch, el, hue);
    }
    let _ = (semi(1.0), icon(1.0), Color32::WHITE, w::r(1), Sense::hover());
}

fn laps_panel(ui: &mut Ui, p: &crate::theme::Palette, r: Rect, watch: &Watch, el: i64, hue: Color32) {
    panel(ui, p, r);
    cards::caption(ui, p, r.min + vec2(18.0, 16.0), "Laps");
    if watch.laps.is_empty() {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Laps show up here", font(13.0), p.text3);
        return;
    }
    // per-lap splits
    let mut splits: Vec<i64> = Vec::new();
    let mut prev = 0;
    for t in &watch.laps {
        splits.push(t - prev);
        prev = *t;
    }
    let (best, worst) = if splits.len() >= 2 {
        let b = splits.iter().enumerate().min_by_key(|x| x.1).map(|x| x.0);
        let w = splits.iter().enumerate().max_by_key(|x| x.1).map(|x| x.0);
        (b, w)
    } else {
        (None, None)
    };
    let head_y = r.top() + 50.0;
    let cols = [r.left() + 18.0, r.left() + 70.0, r.right() - 18.0];
    ui.painter().text(pos2(cols[0], head_y), Align2::LEFT_CENTER, "#", font(12.0), p.text3);
    ui.painter().text(pos2(cols[1], head_y), Align2::LEFT_CENTER, "Lap", font(12.0), p.text3);
    ui.painter().text(pos2(cols[2], head_y), Align2::RIGHT_CENTER, "Total", font(12.0), p.text3);
    ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 12.0, head_y + 14.0), vec2(r.width() - 24.0, 1.0)), 0.0, p.divider);
    let area = Rect::from_min_max(pos2(r.left() + 6.0, head_y + 18.0), pos2(r.right() - 6.0, r.bottom() - 8.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    cui.set_clip_rect(area);
    egui::ScrollArea::vertical().id_salt("laps").auto_shrink([false, false]).show(&mut cui, |ui| {
        // live lap on top, then newest first
        let live = el - watch.laps.last().copied().unwrap_or(0);
        let row = |ui: &mut Ui, n: usize, split: i64, total: i64, tag: Option<(&str, Color32)>, live_row: bool| {
            let (rr, _) = ui.allocate_exact_size(vec2(area.width(), 36.0), Sense::hover());
            let painter = ui.painter();
            let col = if live_row { p.text2 } else { p.text };
            painter.text(pos2(cols[0], rr.center().y), Align2::LEFT_CENTER, format!("{n}"), font(13.0), p.text3);
            painter.text(pos2(cols[1], rr.center().y), Align2::LEFT_CENTER, fmt_full(split), font(14.0), tag.map_or(col, |t| t.1));
            if let Some((t, c)) = tag {
                let gx = cols[1] + 84.0;
                cards_chip(painter, pos2(gx, rr.center().y), t, c);
            }
            painter.text(pos2(cols[2], rr.center().y), Align2::RIGHT_CENTER, fmt_full(total), font(13.0), p.text2);
        };
        if watch.running() || el > *watch.laps.last().unwrap_or(&0) {
            row(ui, watch.laps.len() + 1, live, el, None, true);
        }
        for (i, split) in splits.iter().enumerate().rev() {
            let tag = if Some(i) == best {
                Some(("Best", Color32::from_rgb(0x6C, 0xCB, 0x5F)))
            } else if Some(i) == worst {
                Some(("Slowest", Color32::from_rgb(0xFF, 0x99, 0xA4)))
            } else {
                None
            };
            row(ui, i + 1, *split, watch.laps[i], tag, false);
        }
    });
    let _ = hue;
}

fn cards_chip(painter: &egui::Painter, at: egui::Pos2, text: &str, col: Color32) {
    let g = painter.layout_no_wrap(text.to_string(), font(11.0), col);
    let rr = Rect::from_min_size(pos2(at.x, at.y - 9.0), vec2(g.size().x + 12.0, 18.0));
    painter.rect_filled(rr, w::r(9), col.gamma_multiply(0.16));
    painter.galley(pos2(rr.left() + 6.0, rr.center().y - g.size().y / 2.0), g, col);
}
