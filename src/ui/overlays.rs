//! Overlays: dashboard widgets in their own tiny always-on-top windows, on the desktop. Each one is a borderless
//! Win11 card (rounded by DWM, no taskbar button, doesn't steal focus) that you drag anywhere; right-click one to
//! customize it here. They run on the main window's egui context (immediate viewports, see backend.rs), so they
//! keep updating with the main window hidden in the tray.

use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, semi, Palette};
use crate::ui::cards;
use crate::ui::dash::{self, kinds, Widget, GAP, ROW};
use crate::ui::widgets as w;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId};
use serde::{Deserialize, Serialize};

pub const GLYPH: &str = "\u{EE49}";
/// Widgets that don't make sense as an overlay (too big, or they edit the board).
pub const NOT_KINDS: [&str; 4] = ["greeting", "tools", "image", "actions"];
/// Widgets you type into: their windows may take focus.
const TYPED: [&str; 3] = ["notes", "calc", "find"];
/// One grid cell's width in an overlay (the board's columns are about this wide).
const CELL: f32 = 32.0;
const INSP_W: f32 = 300.0;

pub fn hue() -> Color32 {
    Color32::from_rgb(0x6C, 0x8C, 0xFF)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub w: Widget,
    pub on: bool,
    /// top-left on the desktop, in points
    pub pos: Option<[f32; 2]>,
    /// 40..100
    pub opacity: f32,
    /// clicks go through to the window behind
    pub through: bool,
}

impl Default for Overlay {
    fn default() -> Self {
        Overlay { w: Widget::default(), on: true, pos: None, opacity: 100.0, through: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub list: Vec<Overlay>,
    /// the master switch
    pub show: bool,
    /// hide them while a game or a full-screen app is in front
    pub hide_fullscreen: bool,
    pub next_id: u64,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { list: Vec::new(), show: true, hide_fullscreen: true, next_id: 1 }
    }
}

#[derive(Default)]
pub struct State {
    pub sel: Option<u64>,
    /// (checked at, something full-screen is in front)
    fs: (f64, bool),
    list_h: f32,
    insp_h: f32,
}

/// Window size for a widget of w x h cells, in points.
pub fn px(v: &Widget) -> Vec2 {
    vec2(v.w as f32 * CELL + (v.w - 1).max(0) as f32 * GAP, v.h as f32 * ROW + (v.h - 1).max(0) as f32 * GAP)
}

/// The desktop's work area (without the taskbar), in points.
fn work_area() -> Rect {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    let s = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0;
    if r.right <= r.left {
        return Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1040.0));
    }
    Rect::from_min_max(pos2(r.left as f32 / s, r.top as f32 / s), pos2(r.right as f32 / s, r.bottom as f32 / s))
}

/// A game or full-screen app (or presentation / quiet mode) is in front.
fn fullscreen_now() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    match unsafe { SHQueryUserNotificationState() } {
        Ok(s) => s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE,
        Err(_) => false,
    }
}

fn vid(id: u64) -> ViewportId {
    ViewportId::from_hash_of(("kt-ovl", id))
}

/// Add an overlay of `kind`, below the others in the top-right corner, and select it.
pub fn add(app: &mut App, kind: &str) -> u64 {
    let id = app.s.overlays.next_id.max(1);
    app.s.overlays.next_id = id + 1;
    let mut v = kinds::make(kind, id);
    // overlays start small: between the widget's smallest and its board size
    if let Some(s) = kinds::spec(kind) {
        (v.w, v.h) = mid(s);
    }
    let pos = free_pos(app, px(&v));
    app.s.overlays.list.push(Overlay { w: v, pos: Some(pos), ..Default::default() });
    app.overlays.sel = Some(id);
    app.dash.library = false;
    app.dash.lib_target = false;
    id
}

fn mid(s: &kinds::Spec) -> (i32, i32) {
    ((s.min.0 + s.size.0 + 1) / 2, (s.min.1 + s.size.1 + 1) / 2)
}

/// Top-right of the work area, under the overlays already on that edge.
fn free_pos(app: &App, size: Vec2) -> [f32; 2] {
    let wa = work_area();
    let x = wa.right() - 16.0 - size.x;
    let mut y = wa.top() + 16.0;
    let mut placed: Vec<Rect> = app.s.overlays.list.iter().filter_map(|o| o.pos.map(|p| Rect::from_min_size(pos2(p[0], p[1]), px(&o.w)))).collect();
    placed.sort_by(|a, b| a.top().total_cmp(&b.top()));
    for r in placed {
        let me = Rect::from_min_size(pos2(x, y), size);
        if r.expand(6.0).intersects(me) {
            y = r.bottom() + 12.0;
        }
    }
    if y + size.y > wa.bottom() {
        y = wa.top() + 16.0;
    }
    [x, y]
}

/// Snap to a corner of the work area: 0 top-left, 1 top-right, 2 bottom-left, 3 bottom-right.
fn snap(o: &mut Overlay, corner: usize) {
    let wa = work_area();
    let s = px(&o.w);
    let x = if corner % 2 == 0 { wa.left() + 16.0 } else { wa.right() - 16.0 - s.x };
    let y = if corner < 2 { wa.top() + 16.0 } else { wa.bottom() - 16.0 - s.y };
    o.pos = Some([x, y]);
}

// ---------------------------------------------------------------- the windows

/// Every root frame: open, update and close the overlay windows.
pub fn run(app: &mut App, ctx: &egui::Context) {
    if app.cli.shot.is_some() {
        return;
    }
    for v in crate::backend::take_closed() {
        if let Some(o) = app.s.overlays.list.iter_mut().find(|o| vid(o.w.id) == v) {
            o.on = false;
        }
    }
    if app.s.overlays.hide_fullscreen && app.now - app.overlays.fs.0 > 1.0 {
        app.overlays.fs = (app.now, fullscreen_now());
    }
    let hidden = !app.s.overlays.show || (app.s.overlays.hide_fullscreen && app.overlays.fs.1);
    let any = !hidden && app.s.overlays.list.iter().any(|o| o.on);
    crate::backend::set_overlays_live(any);
    if app.s.overlays.hide_fullscreen && app.s.overlays.list.iter().any(|o| o.on) && app.s.overlays.show {
        // keep checking for games even with nothing else going on
        ctx.request_repaint_after(std::time::Duration::from_millis(1000));
    }
    if !any {
        return;
    }
    let p = app.pal.clone();
    for i in 0..app.s.overlays.list.len() {
        let o = &app.s.overlays.list[i];
        if !o.on {
            continue;
        }
        let id = o.w.id;
        let size = px(&o.w);
        let typed = TYPED.contains(&o.w.kind.as_str());
        // test runs park them off-screen, where only layered windows keep their pixels for PrintWindow
        let alpha = (o.opacity.clamp(40.0, 100.0) / 100.0 * 255.0).round() as u8;
        let alpha = if app.cli.ovl_test { alpha.min(254) } else { alpha };
        crate::backend::overlay_style(
            vid(id),
            crate::backend::OvlStyle { alpha, through: o.through, no_activate: !typed, dark: p.dark, bg: p.card },
        );
        let mut b = ViewportBuilder::default()
            .with_title(kinds::spec(&o.w.kind).map_or("Overlay", |s| s.name))
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false)
            .with_inner_size(size);
        if app.cli.ovl_test {
            b = b.with_position([-9000.0 + i as f32 * 420.0, 120.0]);
        } else if let Some([x, y]) = o.pos {
            b = b.with_position([x, y]);
        }
        ctx.show_viewport_immediate(vid(id), b, |ui, _| overlay_ui(app, ui, id));
    }
}

fn overlay_ui(app: &mut App, ui: &mut Ui, id: u64) {
    let Some(i) = app.s.overlays.list.iter().position(|o| o.w.id == id) else { return };
    let r = ui.max_rect();
    // the card itself is the drag handle (registered first so the widget's own buttons win)
    let bg = ui.interact(r, Id::new(("ovl-bg", id)), Sense::click_and_drag());
    if bg.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if bg.secondary_clicked() {
        app.overlays.sel = Some(id);
        app.set_page(Page::Overlays);
        crate::sys::request_show();
    }
    let mut v = app.s.overlays.list[i].w.clone();
    let before = v.clone();
    dash::paint_overlay(app, ui, r, &mut v, true);
    if v != before {
        if let Some(o) = app.s.overlays.list.iter_mut().find(|o| o.w.id == id) {
            o.w.text = v.text;
            o.w.list = v.list;
            o.w.opts = v.opts;
        }
    }
    // remember where it was dragged to
    let (down, outer) = ui.input(|i| (i.pointer.any_down(), i.viewport().outer_rect));
    if let (false, Some(or)) = (down, outer) {
        if let Some(o) = app.s.overlays.list.iter_mut().find(|o| o.w.id == id) {
            let cur = o.pos.unwrap_or([f32::NAN, f32::NAN]);
            if (cur[0] - or.min.x).abs() > 0.5 || (cur[1] - or.min.y).abs() > 0.5 {
                o.pos = Some([or.min.x, or.min.y]);
            }
        }
    }
}

// ---------------------------------------------------------------- the page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    let n_on = app.s.overlays.list.iter().filter(|o| o.on).count();
    let sub = if app.s.overlays.list.is_empty() {
        "Tiny widgets that float over your windows".to_string()
    } else if !app.s.overlays.show {
        "All hidden".to_string()
    } else {
        format!("{n_on} on your desktop")
    };
    let body = crate::app::page_title(ui, &p, content, "Overlays", &sub);
    if app.overlays.sel.is_some_and(|s| !app.s.overlays.list.iter().any(|o| o.w.id == s)) {
        app.overlays.sel = None;
    }

    let ab = Rect::from_min_size(pos2(body.right() - 150.0, content.top() + 14.0), vec2(150.0, 32.0));
    if cards::icon_text_button(ui, &p, ab, Id::new("ovl-add"), glyph::ADD, "Add overlay", true) {
        open_library(app);
    }

    if app.s.overlays.list.is_empty() {
        empty(app, ui, &p, body);
    } else if body.width() < 700.0 && app.overlays.sel.is_some() {
        // narrow: the settings take the page
        let h = app.overlays.insp_h;
        let sr = Rect::from_min_max(body.min, pos2(body.left() + body.width().min(420.0), body.bottom()));
        crate::ui::scroll_body(ui, sr, "ovl-insp", h, |ui, r| {
            app.overlays.insp_h = inspector(app, ui, &p, r);
        });
    } else {
        let wide = body.width() >= 700.0;
        let iw = if wide { INSP_W } else { 0.0 };
        let lr = Rect::from_min_max(body.min, pos2(body.right() - if wide { iw + 24.0 } else { 0.0 }, body.bottom()));
        let h = app.overlays.list_h;
        crate::ui::scroll_body(ui, lr, "ovl-list", h, |ui, r| {
            app.overlays.list_h = list(app, ui, &p, r);
        });
        if wide {
            let ir = Rect::from_min_max(pos2(body.right() - iw, body.top()), body.max);
            let h = app.overlays.insp_h;
            let sr = Rect::from_min_max(ir.min, pos2(ir.right() - 14.0, ir.bottom()));
            crate::ui::scroll_body(ui, sr, "ovl-insp", h, |ui, r| {
                app.overlays.insp_h = inspector(app, ui, &p, r);
            });
        }
    }

    if app.dash.library && app.dash.lib_target {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && app.menu.is_none() {
            app.dash.library = false;
            app.dash.lib_target = false;
        } else {
            dash::library(app, &ctx, content);
        }
    }
}

fn open_library(app: &mut App) {
    app.dash.library = true;
    app.dash.lib_target = true;
}

fn empty(app: &mut App, ui: &mut Ui, p: &Palette, body: Rect) {
    let c = pos2(body.center().x, body.top() + (body.height() * 0.36).clamp(120.0, 260.0));
    // a little desktop with two overlays on it
    let scr = Rect::from_center_size(c - vec2(0.0, 40.0), vec2(220.0, 124.0));
    ui.painter().rect_filled(scr, w::r(10), p.card);
    ui.painter().rect_stroke(scr, w::r(10), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    cards::glow(ui.painter(), scr, pos2(scr.left() + 40.0, scr.bottom() - 10.0), 150.0, hue(), 0.18);
    let tb = Rect::from_min_max(pos2(scr.left() + 1.0, scr.bottom() - 16.0), scr.max - vec2(1.0, 1.0));
    ui.painter().rect_filled(tb, egui::CornerRadius { nw: 0, ne: 0, sw: 9, se: 9 }, p.g(if p.dark { 0x20 } else { 0xE8 }));
    for (k, (h, col)) in [(30.0, hue()), (22.0, Color32::from_rgb(0x4F, 0xC9, 0x7E))].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(scr.right() - 56.0, scr.top() + 10.0 + k as f32 * 38.0), vec2(46.0, h));
        ui.painter().rect_filled(r, w::r(5), p.window);
        ui.painter().rect_stroke(r, w::r(5), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(6.0, 7.0), vec2(20.0, 4.0)), w::r(2), col);
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(6.0, 14.0), vec2(30.0, 3.0)), w::r(2), p.text3);
    }
    ui.painter().text(pos2(c.x, scr.bottom() + 34.0), Align2::CENTER_CENTER, "Put a tiny widget on your desktop", semi(18.0), p.text);
    ui.painter().text(pos2(c.x, scr.bottom() + 60.0), Align2::CENTER_CENTER, "Overlays stay on top of your windows. Drag them anywhere, right-click one to change it.", font(13.0), p.text2);

    let picks = [("clock", "Clock"), ("system", "System"), ("cpu", "CPU"), ("network", "Network"), ("timers", "Timers"), ("weather", "Weather")];
    let widths: Vec<f32> = picks.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), font(13.0), p.text).size().x + 50.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 8.0 * (picks.len() - 1) as f32;
    let mut x = c.x - total / 2.0;
    let y = scr.bottom() + 88.0;
    for (k, (id, l)) in picks.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, y), vec2(widths[k], 32.0));
        let g = kinds::spec(id).map_or("", |s| s.glyph);
        if cards::icon_text_button(ui, p, r, Id::new(("ovl-q", *id)), g, l, false) {
            add(app, id);
        }
        x += widths[k] + 8.0;
    }
    let br = Rect::from_center_size(pos2(c.x, y + 62.0), vec2(180.0, 32.0));
    if cards::button_at(ui, p, br, Id::new("ovl-browse"), "Browse all widgets", false, true) {
        open_library(app);
    }
}

/// The overlay cards, each with a live preview. Returns the height used.
fn list(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) -> f32 {
    let gap = 16.0;
    let cols = ((r.width() + gap) / (280.0 + gap)).floor().max(1.0) as usize;
    let cw = (r.width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = 262.0;
    let n = app.s.overlays.list.len();
    for k in 0..n {
        let cr = Rect::from_min_size(pos2(r.left() + (k % cols) as f32 * (cw + gap), r.top() + (k / cols) as f32 * (ch + gap)), vec2(cw, ch));
        card(app, ui, p, cr, k);
    }
    n.div_ceil(cols) as f32 * (ch + gap)
}

fn card(app: &mut App, ui: &mut Ui, p: &Palette, cr: Rect, k: usize) {
    let o = app.s.overlays.list[k].clone();
    let id = o.w.id;
    let sel = app.overlays.sel == Some(id);
    let spec = kinds::spec(&o.w.kind);
    let hovered = ui.rect_contains_pointer(cr);
    ui.painter().rect_filled(cr, w::r(8), p.card);
    let border = if sel { p.accent } else if hovered { p.text3 } else { p.card_border };
    ui.painter().rect_stroke(cr, w::r(8), Stroke::new(if sel { 2.0 } else { 1.0 }, border), StrokeKind::Inside);

    // stage: a strip of "desktop" with the overlay at its real size (or scaled to fit)
    let stage = Rect::from_min_size(cr.min + vec2(1.0, 1.0), vec2(cr.width() - 2.0, 196.0));
    ui.painter().rect_filled(stage, egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, p.window);
    cards::glow(ui.painter(), stage, pos2(stage.right() - 30.0, stage.top() + 20.0), 170.0, spec.map_or(hue(), |s| s.hue), 0.12);
    let size = px(&o.w);
    let room = stage.shrink(16.0);
    let sc = (room.width() / size.x).min(room.height() / size.y).min(1.0);
    let target = Rect::from_center_size(room.center(), size * sc);
    let vr = Rect::from_min_size(target.min, size);
    let tf = egui::emath::TSTransform::new(target.min.to_vec2() * (1.0 - sc), sc);
    let vis = target.expand(8.0).intersect(ui.clip_rect()).intersect(stage);
    let mut v = o.w.clone();
    ui.with_visual_transform(tf, |ui| {
        ui.set_clip_rect(tf.inverse() * vis);
        // its window: a card with a soft shadow, faded like the real one
        for s in 1..=4 {
            ui.painter().rect_filled(vr.expand(s as f32 * 1.5).translate(vec2(0.0, s as f32 * 1.2)), w::r(8 + s as u8 * 2), Color32::from_black_alpha(if p.dark { 14 } else { 7 }));
        }
        ui.painter().rect_filled(vr, w::r(8), p.card);
        ui.painter().rect_stroke(vr, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        dash::paint_overlay(app, ui, vr, &mut v, false);
    });
    if !o.on || !app.s.overlays.show {
        ui.painter().rect_filled(stage, egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, p.window.gamma_multiply(0.55));
    }

    // name, what it's doing, on/off
    let y = stage.bottom() + 32.0;
    if let Some(s) = spec {
        cards::badge(ui.painter(), pos2(cr.left() + 24.0, y), 13.0, s.glyph, s.hue);
    }
    let name = spec.map_or("Unknown", |s| s.name);
    ui.painter().text(pos2(cr.left() + 44.0, y - 8.0), Align2::LEFT_CENTER, name, semi(14.0), p.text);
    let mut bits = vec![format!("{} \u{00D7} {}", size.x.round(), size.y.round())];
    if o.opacity < 99.5 {
        bits.push(format!("{:.0}%", o.opacity));
    }
    if o.through {
        bits.push("click-through".into());
    }
    let state = if !o.on { "Off".to_string() } else { bits.join(" \u{00B7} ") };
    ui.painter().text(pos2(cr.left() + 44.0, y + 9.0), Align2::LEFT_CENTER, state, font(12.0), p.text3);
    // the card selects; the toggle is registered after it so it wins
    if ui.interact(cr, Id::new(("ovl-card", id)), Sense::click()).clicked() {
        app.overlays.sel = Some(id);
    }
    let mut on = o.on;
    if w::toggle(ui, p, Rect::from_min_size(pos2(cr.right() - 58.0, y - 16.0), vec2(44.0, 32.0)), Id::new(("ovl-on", id)), &mut on).clicked() {
        app.s.overlays.list[k].on = on;
        app.overlays.sel = Some(id);
    }
}

/// Right column: the selected overlay's settings, or the global ones. Returns the height used.
fn inspector(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) -> f32 {
    let x0 = r.left();
    let wd = r.width();
    let mut y = r.top();
    let Some(i) = app.overlays.sel.and_then(|s| app.s.overlays.list.iter().position(|o| o.w.id == s)) else {
        return general(app, ui, p, x0, wd, y) - r.top();
    };
    let mut o = app.s.overlays.list[i].clone();
    let before = o.clone();
    let Some(spec) = kinds::spec(&o.w.kind) else { return 0.0 };

    // header
    cards::badge(ui.painter(), pos2(x0 + 18.0, y + 18.0), 18.0, spec.glyph, spec.hue);
    ui.painter().text(pos2(x0 + 46.0, y + 9.0), Align2::LEFT_CENTER, spec.name, semi(16.0), p.text);
    ui.painter().text(pos2(x0 + 46.0, y + 28.0), Align2::LEFT_CENTER, "Overlay", font(12.0), p.text2);
    let close = Rect::from_min_size(pos2(x0 + wd - 30.0, y - 2.0), vec2(30.0, 30.0));
    if cards::tool_button(ui, p, close, Id::new("ovl-insp-close"), glyph::DISMISS, "All overlays") {
        app.overlays.sel = None;
        return 60.0;
    }
    y += 58.0;

    ui.painter().text(pos2(x0, y + 16.0), Align2::LEFT_CENTER, "Show on the desktop", font(13.0), p.text);
    w::toggle(ui, p, Rect::from_min_size(pos2(x0 + wd - 44.0, y), vec2(44.0, 32.0)), Id::new("ovl-i-on"), &mut o.on);
    y += 44.0;

    // size
    dash::label(ui, p, x0, y + 8.0, "Size");
    let sizes = [spec.min, mid(spec), spec.size];
    let cur = sizes.iter().position(|s| *s == (o.w.w, o.w.h)).unwrap_or(usize::MAX);
    if let Some(j) = cards::segmented(ui, p, Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0)), Id::new("ovl-size"), &["Small", "Medium", "Large"], cur) {
        let old = px(&o.w);
        (o.w.w, o.w.h) = sizes[j];
        // grow from the corner it's closest to, so it stays on screen
        if let Some(pos) = o.pos.as_mut() {
            let wa = work_area();
            let new = px(&o.w);
            if pos[0] + old.x / 2.0 > wa.center().x {
                pos[0] += old.x - new.x;
            }
            if pos[1] + old.y / 2.0 > wa.center().y {
                pos[1] += old.y - new.y;
            }
        }
    }
    y += 60.0;

    // where: a little picture of the screen; click to move it there, or snap to a corner
    dash::label(ui, p, x0, y + 8.0, "Position");
    let me = o.w.id;
    let others = app.s.overlays.list.iter().filter(|x| x.on && x.w.id != me).map(|x| (x.pos, px(&x.w))).collect();
    y = position_map(ui, p, x0, wd, y + 20.0, &mut o, others);

    // opacity
    let mut op = o.opacity;
    dash::label(ui, p, x0, y + 8.0, "Opacity");
    ui.painter().text(pos2(x0 + wd, y + 8.0), Align2::RIGHT_CENTER, format!("{op:.0}%"), font(12.0), p.text);
    if dash::slider(ui, p, Rect::from_min_size(pos2(x0 - 6.0, y + 16.0), vec2(wd + 12.0, 30.0)), Id::new("ovl-op"), &mut op, 40.0, 100.0) {
        o.opacity = (op / 5.0).round() * 5.0;
    }
    y += 54.0;

    ui.painter().text(pos2(x0, y + 9.0), Align2::LEFT_CENTER, "Click-through", font(13.0), p.text);
    ui.painter().text(pos2(x0, y + 27.0), Align2::LEFT_CENTER, "Clicks reach the window behind it", font(11.0), p.text3);
    w::toggle(ui, p, Rect::from_min_size(pos2(x0 + wd - 44.0, y + 2.0), vec2(44.0, 32.0)), Id::new("ovl-thru"), &mut o.through);
    y += 50.0;

    // the widget's own settings
    y = dash::widget_options(app, ui, x0, wd, y, &mut o.w);
    y = dash::heading(ui, p, x0, wd, y + 4.0, "Look");
    y = dash::accent_row(ui, p, x0, wd, y, &mut o.w);

    let bw = (wd - 8.0) / 2.0;
    let mut act = None;
    if cards::icon_text_button(ui, p, Rect::from_min_size(pos2(x0, y), vec2(bw, 32.0)), Id::new("ovl-dup"), glyph::COPY, "Duplicate", false) {
        act = Some(false);
    }
    if cards::icon_text_button(ui, p, Rect::from_min_size(pos2(x0 + bw + 8.0, y), vec2(bw, 32.0)), Id::new("ovl-del"), glyph::DELETE, "Remove", false) {
        act = Some(true);
    }
    y += 44.0;

    if o != before {
        app.s.overlays.list[i] = o.clone();
    }
    match act {
        Some(true) => {
            app.s.overlays.list.remove(i);
            app.overlays.sel = None;
        }
        Some(false) => {
            let nid = app.s.overlays.next_id.max(1);
            app.s.overlays.next_id = nid + 1;
            let mut c = o;
            c.w.id = nid;
            c.pos = Some(free_pos(app, px(&c.w)));
            app.s.overlays.list.insert(i + 1, c);
            app.overlays.sel = Some(nid);
        }
        None => {}
    }
    y - r.top()
}

/// The screen in miniature with every overlay on it; the selected one in the accent. Returns the new y.
fn position_map(ui: &mut Ui, p: &Palette, x0: f32, wd: f32, y: f32, o: &mut Overlay, others: Vec<(Option<[f32; 2]>, Vec2)>) -> f32 {
    let wa = work_area();
    let h = (wd * wa.height() / wa.width().max(1.0)).clamp(90.0, 200.0);
    let mr = Rect::from_min_size(pos2(x0, y), vec2(wd, h));
    let s = mr.width() / wa.width().max(1.0);
    let to_map = |pos: [f32; 2], sz: Vec2| Rect::from_min_size(pos2(mr.left() + (pos[0] - wa.left()) * s, mr.top() + (pos[1] - wa.top()) * s), sz * s);
    ui.painter().rect_filled(mr, w::r(6), p.g(if p.dark { 0x1A } else { 0xE6 }));
    cards::glow(ui.painter(), mr, pos2(mr.left() + mr.width() * 0.3, mr.bottom()), mr.width() * 0.8, hue(), 0.16);
    // the taskbar, with its centred icons
    let tb = Rect::from_min_max(pos2(mr.left() + 1.0, mr.bottom() - 10.0), mr.max - vec2(1.0, 1.0));
    ui.painter().rect_filled(tb, egui::CornerRadius { nw: 0, ne: 0, sw: 5, se: 5 }, p.g(if p.dark { 0x24 } else { 0xF4 }));
    for k in 0..5 {
        let c = pos2(tb.center().x + (k as f32 - 2.0) * 9.0, tb.center().y);
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(5.0, 5.0)), w::r(1), if k == 0 { p.accent.gamma_multiply(0.8) } else { p.text3.gamma_multiply(0.6) });
    }
    ui.painter().rect_stroke(mr, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    for (pos, sz) in others {
        if let Some(pos) = pos {
            let r = to_map(pos, sz).intersect(mr);
            ui.painter().rect_filled(r, w::r(2), p.text3.gamma_multiply(0.5));
        }
    }
    let resp = ui.interact(mr, Id::new("ovl-map"), Sense::click_and_drag());
    let size = px(&o.w);
    if let Some(pt) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged()) {
        let x = wa.left() + (pt.x - mr.left()) / s - size.x / 2.0;
        let y = wa.top() + (pt.y - mr.top()) / s - size.y / 2.0;
        o.pos = Some([x.clamp(wa.left(), wa.right() - size.x).round(), y.clamp(wa.top(), wa.bottom() - size.y).round()]);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if let Some(pos) = o.pos {
        let r = to_map(pos, size);
        ui.painter().rect_filled(r, w::r(2), p.accent);
    }
    // corner snaps under the map
    let y = mr.bottom() + 8.0;
    let labels = [("\u{E742}", "Top left"), ("\u{E742}", "Top right"), ("\u{E741}", "Bottom left"), ("\u{E741}", "Bottom right")];
    let bw = (wd - 3.0 * 6.0) / 4.0;
    for (k, (_, tip)) in labels.iter().enumerate() {
        let br = Rect::from_min_size(pos2(x0 + k as f32 * (bw + 6.0), y), vec2(bw, 30.0));
        let resp = ui.interact(br, Id::new(("ovl-snap", k)), Sense::click());
        ui.painter().rect_filled(br, w::r(4), if resp.hovered() { p.control_hover } else { p.control });
        ui.painter().rect_stroke(br, w::r(4), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        // a tiny screen with the corner lit
        let ic = Rect::from_center_size(br.center(), vec2(20.0, 13.0));
        ui.painter().rect_stroke(ic, w::r(2), Stroke::new(1.0, p.text2), StrokeKind::Inside);
        let d = Rect::from_min_size(pos2(if k % 2 == 0 { ic.left() + 2.0 } else { ic.right() - 8.0 }, if k < 2 { ic.top() + 2.0 } else { ic.bottom() - 6.0 }), vec2(6.0, 4.0));
        ui.painter().rect_filled(d, w::r(1), p.accent);
        if resp.clicked() {
            snap(o, k);
        }
        resp.on_hover_text(*tip);
    }
    y + 42.0
}

/// No overlay selected: the switches that apply to all of them.
fn general(app: &mut App, ui: &mut Ui, p: &Palette, x0: f32, wd: f32, mut y: f32) -> f32 {
    cards::badge(ui.painter(), pos2(x0 + 18.0, y + 18.0), 18.0, GLYPH, hue());
    ui.painter().text(pos2(x0 + 46.0, y + 9.0), Align2::LEFT_CENTER, "All overlays", semi(16.0), p.text);
    ui.painter().text(pos2(x0 + 46.0, y + 28.0), Align2::LEFT_CENTER, "Pick one to change it", font(12.0), p.text2);
    y += 58.0;
    ui.painter().text(pos2(x0, y + 9.0), Align2::LEFT_CENTER, "Show overlays", font(13.0), p.text);
    ui.painter().text(pos2(x0, y + 27.0), Align2::LEFT_CENTER, "Turns every overlay on or off", font(11.0), p.text3);
    w::toggle(ui, p, Rect::from_min_size(pos2(x0 + wd - 44.0, y + 2.0), vec2(44.0, 32.0)), Id::new("ovl-show"), &mut app.s.overlays.show);
    y += 50.0;
    ui.painter().text(pos2(x0, y + 9.0), Align2::LEFT_CENTER, "Hide during games", font(13.0), p.text);
    ui.painter().text(pos2(x0, y + 27.0), Align2::LEFT_CENTER, "And full-screen apps or presentations", font(11.0), p.text3);
    w::toggle(ui, p, Rect::from_min_size(pos2(x0 + wd - 44.0, y + 2.0), vec2(44.0, 32.0)), Id::new("ovl-fs"), &mut app.s.overlays.hide_fullscreen);
    y += 50.0;
    y = dash::heading(ui, p, x0, wd, y + 4.0, "Tips");
    for (g, t) in [
        ("\u{E7C2}", "Drag an overlay to move it"),
        ("\u{E8B0}", "Right-click one to change it here"),
        ("\u{E8A0}", "They keep going with KainzTools in the tray"),
    ] {
        ui.painter().text(pos2(x0 + 8.0, y + 10.0), Align2::CENTER_CENTER, g, icon(13.0), p.text2);
        ui.painter().text(pos2(x0 + 26.0, y + 10.0), Align2::LEFT_CENTER, t, font(12.0), p.text2);
        y += 28.0;
    }
    y
}

/// Screenshot data: a few overlays (`--page overlays --demo --tab N`; tab 1 selects one, tab 2 shows the empty page).
pub fn demo(app: &mut App, tab: usize) {
    app.s.overlays = Saved::default();
    app.overlays = State::default();
    if tab == 2 {
        return;
    }
    for k in ["clock", "system", "network", "timers", "weather", "calendar"] {
        add(app, k);
    }
    if let Some(o) = app.s.overlays.list.get_mut(5) {
        o.on = false;
    }
    if let Some(o) = app.s.overlays.list.get_mut(2) {
        o.opacity = 85.0;
    }
    app.overlays.sel = if tab == 1 { Some(2) } else { None };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_cells() {
        let mut v = Widget { w: 6, h: 4, ..Default::default() };
        assert_eq!(px(&v), vec2(6.0 * CELL + 5.0 * GAP, 4.0 * ROW + 3.0 * GAP));
        v.w = 1;
        v.h = 1;
        assert_eq!(px(&v), vec2(CELL, ROW));
    }

    #[test]
    fn old_state_without_overlays_loads() {
        let s: Saved = serde_json::from_str("{}").unwrap();
        assert!(s.show && s.hide_fullscreen && s.list.is_empty());
        let o: Overlay = serde_json::from_str(r#"{"w":{"id":3,"kind":"clock","w":4,"h":3}}"#).unwrap();
        assert!(o.on && o.opacity == 100.0 && !o.through);
    }
}
