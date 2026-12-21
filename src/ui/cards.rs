//! Windows 11 Settings-style cards (from KainzProcesses) plus a few shared drawing helpers: arcs/rings, tool
//! chips, drop zones, progress bars, segmented controls.

use super::widgets::{self as w, MenuItem};
use crate::app::App;
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};

pub const CARD_H: f32 = 66.0;
pub const ROW_H: f32 = 52.0;

pub fn paint_card(ui: &Ui, p: &Palette, r: Rect, radius: CornerRadius) {
    ui.painter().rect_filled(r, radius, p.card);
    ui.painter().rect_stroke(r, radius, Stroke::new(1.0, p.card_border), StrokeKind::Inside);
}

/// A card with icon, title and subtitle; returns its rect.
pub fn card(ui: &mut Ui, p: &Palette, width: f32, glyph_s: &str, title: &str, sub: &str, radius: CornerRadius) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(width, CARD_H), Sense::hover());
    paint_card(ui, p, r, radius);
    ui.painter().text(pos2(r.left() + 32.0, r.center().y), Align2::CENTER_CENTER, glyph_s, icon(20.0), p.text);
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 260.0, r.bottom())));
    if sub.is_empty() {
        clip.text(pos2(r.left() + 66.0, r.center().y), Align2::LEFT_CENTER, title, font(14.0), p.text);
    } else {
        clip.text(pos2(r.left() + 66.0, r.center().y - 9.0), Align2::LEFT_CENTER, title, font(14.0), p.text);
        clip.text(pos2(r.left() + 66.0, r.center().y + 10.0), Align2::LEFT_CENTER, sub, font(12.0), p.text2);
    }
    r
}

pub fn section(ui: &mut Ui, p: &Palette, text: &str, first: bool) {
    ui.add_space(if first { 0.0 } else { 14.0 });
    let (r, _) = ui.allocate_exact_size(vec2(300.0, 38.0), Sense::hover());
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, text, semi(14.0), p.text);
}

/// Combo on the right of a card; opens `items` as a menu.
pub fn combo(app: &mut App, ui: &mut Ui, r: Rect, id: &str, value: &str, items: Vec<MenuItem>) {
    let p = app.pal.clone();
    let tw = ui.painter().layout_no_wrap(value.to_string(), font(14.0), p.text).size().x;
    let bw = (tw + 48.0).clamp(140.0, 300.0);
    let br = Rect::from_min_size(pos2(r.right() - 24.0 - bw, r.center().y - 16.0), vec2(bw, 32.0));
    if w::combo_box(ui, &p, br, Id::new(id), value, true).clicked() {
        app.open_menu(ui.ctx(), br.left_bottom(), items);
    }
}

/// On/Off label + toggle on the right of a card. Returns true when flipped.
pub fn toggle_right(ui: &mut Ui, p: &Palette, r: Rect, id: &str, on: &mut bool) -> bool {
    let tr = Rect::from_min_size(pos2(r.right() - 24.0 - 92.0, r.center().y - 16.0), vec2(92.0, 32.0));
    ui.painter().text(pos2(tr.left() + 8.0, tr.center().y), Align2::LEFT_CENTER, if *on { "On" } else { "Off" }, font(14.0), p.text);
    let before = *on;
    w::toggle(ui, p, Rect::from_min_size(pos2(tr.right() - 44.0, tr.top()), vec2(44.0, 32.0)), Id::new(id), on);
    before != *on
}

/// Button on the right of a card. Returns clicked.
pub fn button_right(ui: &mut Ui, p: &Palette, r: Rect, id: &str, text: &str, accent: bool) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(14.0), p.text);
    let bw = (g.size().x + 28.0).max(96.0);
    let br = Rect::from_min_size(pos2(r.right() - 24.0 - bw, r.center().y - 16.0), vec2(bw, 32.0));
    let resp = ui.interact(br, Id::new(id), Sense::click());
    w::paint_button(ui, p, br, &resp, text, accent, true);
    resp.clicked()
}

/// Scrolling page body with the Settings-style title. `f` draws the cards (width given).
pub fn page(app: &mut App, ui: &mut Ui, content: Rect, title: &str, f: impl FnOnce(&mut App, &mut Ui, f32)) {
    let p = app.pal.clone();
    // the card column tops out at 1000 px; on wider windows it sits in the middle, title included
    let full = content.width() - 28.0 - 12.0 - 16.0;
    let wdt = full.min(1000.0);
    let x0 = content.left() + 28.0 + ((full - wdt) / 2.0).max(0.0).floor();
    ui.painter().text(pos2(x0, content.top() + 30.0), Align2::LEFT_CENTER, title, semi(24.0), p.text);
    let area = Rect::from_min_max(pos2(x0, content.top() + 64.0), pos2((x0 + wdt + 16.0).min(content.right() - 12.0), content.bottom()));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    cui.set_clip_rect(area);
    egui::ScrollArea::vertical().id_salt(("page", title)).auto_shrink([false, false]).show(&mut cui, |ui| {
        f(app, ui, wdt);
        ui.add_space(24.0);
    });
}

// ---------------------------------------------------------------- drawing helpers

/// Arc from angle a0 to a1 (radians, 0 = 12 o'clock, clockwise).
pub fn arc(painter: &egui::Painter, c: Pos2, r: f32, a0: f32, a1: f32, stroke: Stroke) {
    let span = a1 - a0;
    if span.abs() < 1e-3 {
        return;
    }
    let n = ((span.abs() * r / 3.0).ceil() as usize).clamp(4, 256);
    let pts: Vec<Pos2> = (0..=n).map(|i| {
        let a = a0 + span * i as f32 / n as f32;
        pos2(c.x + r * a.sin(), c.y - r * a.cos())
    }).collect();
    painter.add(Shape::line(pts, stroke));
}

/// Progress ring: track + arc (frac 0..1) with round-ish ends.
pub fn ring(painter: &egui::Painter, c: Pos2, r: f32, width: f32, frac: f32, track: Color32, col: Color32) {
    painter.circle_stroke(c, r, Stroke::new(width, track));
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let a1 = std::f32::consts::TAU * f;
        arc(painter, c, r, 0.0, a1, Stroke::new(width, col));
        painter.circle_filled(pos2(c.x, c.y - r), width / 2.0, col);
        painter.circle_filled(pos2(c.x + r * a1.sin(), c.y - r * a1.cos()), width / 2.0, col);
    }
}

/// Smooth radial glow inside `r` (vertex-coloured grid, no banding). Alpha falls off
/// quadratically from `c` to `rad`.
pub fn glow(painter: &egui::Painter, r: Rect, c: Pos2, rad: f32, col: Color32, strength: f32) {
    let (nx, ny) = (((r.width() / 14.0).ceil() as usize).max(2), ((r.height() / 14.0).ceil() as usize).max(2));
    let mut mesh = egui::Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let mut p = pos2(r.left() + r.width() * i as f32 / nx as f32, r.top() + r.height() * j as f32 / ny as f32);
            // pull corner vertices onto the card's rounded corner (r=8) so nothing pokes out
            if (i == 0 || i == nx) && (j == 0 || j == ny) {
                p += vec2(if i == 0 { 2.6 } else { -2.6 }, if j == 0 { 2.6 } else { -2.6 });
            }
            let t = (1.0 - p.distance(c) / rad).max(0.0);
            let a = strength * t * t;
            mesh.colored_vertex(p, col.gamma_multiply(a));
        }
    }
    let row = (nx + 1) as u32;
    for j in 0..ny as u32 {
        for i in 0..nx as u32 {
            let a = j * row + i;
            mesh.add_triangle(a, a + 1, a + row);
            mesh.add_triangle(a + 1, a + row + 1, a + row);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Icon in a soft tinted circle (tool identity mark).
pub fn badge(painter: &egui::Painter, c: Pos2, r: f32, g: &str, hue: Color32) {
    painter.circle_filled(c, r, hue.gamma_multiply(0.18));
    painter.text(c, Align2::CENTER_CENTER, g, icon(r * 0.95), hue);
}

/// Thin progress bar.
pub fn progress(painter: &egui::Painter, p: &Palette, r: Rect, frac: f32, col: Color32) {
    painter.rect_filled(r, w::r((r.height() / 2.0) as u8), p.control_border_bottom);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let fr = Rect::from_min_size(r.min, vec2((r.width() * f).max(r.height()), r.height()));
        painter.rect_filled(fr, w::r((r.height() / 2.0) as u8), col);
    }
}

/// Segmented control (pill row). Returns the clicked index.
pub fn segmented(ui: &mut Ui, p: &Palette, r: Rect, id: Id, labels: &[&str], sel: usize) -> Option<usize> {
    ui.painter().rect_filled(r, w::r(6), p.control);
    ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
    let n = labels.len().max(1) as f32;
    let cw = (r.width() - 4.0) / n;
    let mut out = None;
    for (i, l) in labels.iter().enumerate() {
        let cr = Rect::from_min_size(pos2(r.left() + 2.0 + cw * i as f32, r.top() + 2.0), vec2(cw, r.height() - 4.0));
        let resp = ui.interact(cr, id.with(i), Sense::click());
        let on = i == sel;
        if on {
            ui.painter().rect_filled(cr, w::r(4), if p.dark { p.g(0x45) } else { Color32::WHITE });
            ui.painter().rect_stroke(cr, w::r(4), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(cr, w::r(4), p.hover);
        }
        ui.painter().text(cr.center(), Align2::CENTER_CENTER, *l, if on { semi(13.0) } else { font(13.0) }, if on { p.text } else { p.text2 });
        if resp.clicked() {
            out = Some(i);
        }
    }
    out
}

/// Small icon button with a tooltip (transparent until hovered).
pub fn tool_button(ui: &mut Ui, p: &Palette, r: Rect, id: Id, g: &str, tip: &str) -> bool {
    let resp = w::icon_button(ui, p, r, id, g, 14.0);
    let clicked = resp.clicked();
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    clicked
}

/// Fluent button at a rect (standard or accent), returns clicked.
pub fn button_at(ui: &mut Ui, p: &Palette, r: Rect, id: Id, text: &str, accent: bool, enabled: bool) -> bool {
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    w::paint_button(ui, p, r, &resp, text, accent, enabled);
    enabled && resp.clicked()
}

/// Button with a leading icon.
pub fn icon_text_button(ui: &mut Ui, p: &Palette, r: Rect, id: Id, g: &str, text: &str, accent: bool) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    w::paint_button(ui, p, r, &resp, "", accent, true);
    let col = if accent { p.on_accent } else { p.text };
    let tg = ui.painter().layout_no_wrap(text.to_string(), font(14.0), col);
    let total = 16.0 + 8.0 + tg.size().x;
    let x = r.center().x - total / 2.0;
    ui.painter().text(pos2(x + 8.0, r.center().y), Align2::CENTER_CENTER, g, icon(14.0), col);
    ui.painter().galley(pos2(x + 24.0, r.center().y - tg.size().y / 2.0), tg, col);
    resp.clicked()
}

/// Dashed drop zone; returns the response (click = browse).
pub fn drop_zone(ui: &mut Ui, p: &Palette, r: Rect, id: Id, title: &str, sub: &str, g: &str, hot: bool) -> egui::Response {
    let resp = ui.interact(r, id, Sense::click());
    let hov = resp.hovered() || hot;
    ui.painter().rect_filled(r, w::r(8), if hot { p.accent.gamma_multiply(0.12) } else if hov { p.hover } else { p.card });
    // dashes
    let col = if hot { p.accent } else { p.text3.gamma_multiply(0.7) };
    let dash = |a: Pos2, b: Pos2| {
        let len = a.distance(b);
        let n = (len / 10.0) as usize;
        for i in 0..n {
            let t0 = i as f32 / n as f32;
            let t1 = (i as f32 + 0.55) / n as f32;
            ui.painter().line_segment([a.lerp(b, t0), a.lerp(b, t1)], Stroke::new(1.2, col));
        }
    };
    let q = r.shrink(1.0);
    dash(q.left_top() + vec2(8.0, 0.0), q.right_top() - vec2(8.0, 0.0));
    dash(q.left_bottom() + vec2(8.0, 0.0), q.right_bottom() - vec2(8.0, 0.0));
    dash(q.left_top() + vec2(0.0, 8.0), q.left_bottom() - vec2(0.0, 8.0));
    dash(q.right_top() + vec2(0.0, 8.0), q.right_bottom() - vec2(0.0, 8.0));
    let c = r.center();
    ui.painter().text(pos2(c.x, c.y - 22.0), Align2::CENTER_CENTER, g, icon(26.0), if hot { p.accent } else { p.text2 });
    ui.painter().text(pos2(c.x, c.y + 12.0), Align2::CENTER_CENTER, title, semi(14.0), p.text);
    ui.painter().text(pos2(c.x, c.y + 32.0), Align2::CENTER_CENTER, sub, font(12.0), p.text2);
    resp
}

/// One value row: label on the left, monospace-ish value, copy button. Returns true if copy clicked.
pub fn value_row(ui: &mut Ui, p: &Palette, r: Rect, id: Id, label: &str, value: &str) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, w::r(4), p.hover);
    }
    ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, label, font(12.0), p.text2);
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(r.left() + 70.0, r.top()), pos2(r.right() - 36.0, r.bottom())));
    clip.text(pos2(r.left() + 70.0, r.center().y), Align2::LEFT_CENTER, value, font(14.0), p.text);
    let cb = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(28.0, 28.0));
    let c = ui.interact(cb, id.with("c"), Sense::click());
    if c.hovered() {
        ui.painter().rect_filled(cb, w::r(4), p.hover);
    }
    ui.painter().text(cb.center(), Align2::CENTER_CENTER, glyph::COPY, icon(13.0), if resp.hovered() || c.hovered() { p.text } else { p.text3 });
    c.clicked() || resp.clicked()
}

/// Card background at a rect (radius 8).
pub fn panel(ui: &Ui, p: &Palette, r: Rect) {
    ui.painter().rect_filled(r, w::r(8), p.card);
    ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
}

/// Panel caption (small semibold) at the top-left of a panel.
pub fn caption(ui: &Ui, p: &Palette, at: Pos2, text: &str) {
    ui.painter().text(at, Align2::LEFT_TOP, text, semi(13.0), p.text2);
}
