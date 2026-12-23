//! Home is a dashboard: boards of widgets on a 24-column grid. Customize turns on the editor: drag to move, drag a
//! corner or edge to resize, the panel on the right changes the selected widget (or the board when nothing is
//! selected), Add widget opens the library. Widgets push each other down instead of overlapping; a "floating" widget
//! (pictures by default) can sit anywhere, in front of or behind the cards. Everything saves with the rest of
//! state.json; pictures are copied into `<data>\dashboard\images` so they keep working when the original moves.
//!
//! The widgets themselves live in `kinds.rs`.

pub mod actions;
pub mod kinds;
pub mod sky;

use crate::app::App;
use crate::sys::image as img;
use crate::theme::{font, glyph, icon, semi, Palette};
use crate::ui::cards;
use crate::ui::widgets::{self as w, MenuItem};
use egui::{pos2, vec2, Align2, Color32, Id, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

pub const COLS: i32 = 24;
pub const ROW: f32 = 40.0;
pub const GAP: f32 = 12.0;
const MAX_ROWS: i32 = 400;
const INSP_W: f32 = 312.0;
const BAR_H: f32 = 40.0;

/// Accent choices for a widget (the first swatch is "the theme's").
const ACCENTS: [[u8; 3]; 8] = [[0x4F, 0xB3, 0xF6], [0x9C, 0x7B, 0xF2], [0x4F, 0xC9, 0x7E], [0xF2, 0xA3, 0x3A], [0xE8, 0x6A, 0xC5], [0x4C, 0xC2, 0xA0], [0xF0, 0x52, 0x5F], [0xF2, 0xC1, 0x4E]];

// ---------------------------------------------------------------- model (saved)

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    pub label: String,
    /// "page:<slug>", "act:picker|ruler|protractor", a path, or a URL
    pub target: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    pub id: u64,
    pub kind: String,
    /// grid cells: column, row, width, height
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// floats: never pushes or gets pushed, may overlap
    pub free: bool,
    /// a floating widget drawn behind the cards (a decoration)
    pub back: bool,
    /// 0 the board's card style, 1 solid, 2 glass, 3 no card
    pub style: u8,
    pub accent: Option<[u8; 3]>,
    /// free text (notes, the calculator's sum, the find box)
    pub text: String,
    pub list: Vec<Link>,
    pub opts: BTreeMap<String, serde_json::Value>,
    /// the Actions widget's buttons
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<actions::Action>,
}

impl Widget {
    pub fn b(&self, k: &str, d: bool) -> bool {
        self.opts.get(k).and_then(|v| v.as_bool()).unwrap_or(d)
    }
    pub fn n(&self, k: &str, d: f32) -> f32 {
        self.opts.get(k).and_then(|v| v.as_f64()).map_or(d, |v| v as f32)
    }
    pub fn i(&self, k: &str, d: usize) -> usize {
        self.opts.get(k).and_then(|v| v.as_u64()).map_or(d, |v| v as usize)
    }
    pub fn s(&self, k: &str) -> &str {
        self.opts.get(k).and_then(|v| v.as_str()).unwrap_or("")
    }
    pub fn set(&mut self, k: &str, v: impl Into<serde_json::Value>) {
        self.opts.insert(k.to_string(), v.into());
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    /// an id in the images folder ("" = none)
    pub image: String,
    /// 0 fill, 1 fit, 2 tile
    pub fit: u8,
    /// 0..0.85: how far it fades toward the window colour (keeps text readable)
    pub dim: f32,
    /// 0 sharp, 1 soft, 2 strong
    pub blur: u8,
}

impl Default for Background {
    fn default() -> Self {
        Background { image: String::new(), fit: 0, dim: 0.3, blur: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Board {
    pub name: String,
    pub widgets: Vec<Widget>,
    pub bg: Background,
    /// card style for widgets set to "Board": 1 solid, 2 glass
    pub cards: u8,
}

impl Default for Board {
    fn default() -> Self {
        Board { name: "Board".into(), widgets: Vec::new(), bg: Background::default(), cards: 1 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub boards: Vec<Board>,
    pub active: usize,
    pub next_id: u64,
}

impl Default for Saved {
    fn default() -> Self {
        let mut next = 1;
        let home = starter(&mut next, 0);
        Saved { boards: vec![home], active: 0, next_id: next }
    }
}

pub const STARTERS: [&str; 3] = ["Home", "System monitor", "Focus"];

/// A ready-made board: 0 Home, 1 System monitor, 2 Focus.
pub fn starter(next: &mut u64, which: usize) -> Board {
    let mut mk = |kind: &str, x: i32, y: i32, wd: i32, ht: i32| {
        let mut v = kinds::make(kind, *next);
        *next += 1;
        (v.x, v.y, v.w, v.h) = (x, y, wd, ht);
        v.free = false;
        v
    };
    let widgets = match which {
        1 => vec![
            mk("cpu", 0, 0, 8, 4),
            mk("gpu", 8, 0, 8, 4),
            mk("memory", 16, 0, 8, 4),
            mk("network", 0, 4, 9, 5),
            mk("speedtest", 9, 4, 7, 5),
            mk("system", 16, 4, 8, 5),
            mk("disks", 0, 9, 8, 5),
            mk("appupdates", 8, 9, 8, 5),
            mk("clock", 16, 9, 8, 5),
        ],
        2 => {
            let mut c = mk("clock", 0, 0, 8, 6);
            c.set("style", 1u64);
            vec![c, mk("timers", 8, 0, 8, 6), mk("stopwatch", 16, 0, 8, 6), mk("notes", 0, 6, 16, 7), mk("calc", 16, 6, 8, 3), mk("shortcuts", 16, 9, 8, 4)]
        }
        _ => vec![
            mk("greeting", 0, 0, 24, 2),
            mk("weather", 0, 2, 8, 5),
            mk("system", 8, 2, 8, 5),
            mk("timers", 16, 2, 8, 5),
            mk("tools", 0, 7, 16, 10),
            mk("notes", 16, 7, 8, 5),
            mk("calendar", 16, 12, 8, 5),
            mk("network", 0, 17, 8, 5),
            mk("clipboard", 8, 17, 8, 5),
            mk("shortcuts", 16, 17, 8, 5),
        ],
    };
    let name = match which {
        1 => "System",
        2 => "Focus",
        _ => "Home",
    };
    Board { name: name.into(), widgets, ..Default::default() }
}

// ---------------------------------------------------------------- layout

fn hit(a: &Widget, b: &Widget) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Push grid widgets down until nothing overlaps. `fixed` (the one being dragged or added) keeps its place.
pub fn settle(ws: &mut [Widget], fixed: Option<u64>) {
    for v in ws.iter_mut() {
        v.w = v.w.clamp(1, COLS);
        v.x = v.x.clamp(0, COLS - v.w);
        v.y = v.y.clamp(0, MAX_ROWS);
    }
    let mut placed: Vec<usize> = (0..ws.len()).filter(|&i| !ws[i].free && fixed == Some(ws[i].id)).collect();
    let mut order: Vec<usize> = (0..ws.len()).filter(|&i| !ws[i].free && fixed != Some(ws[i].id)).collect();
    order.sort_by_key(|&i| (ws[i].y, ws[i].x));
    for i in order {
        while let Some(&j) = placed.iter().find(|&&j| hit(&ws[i], &ws[j])) {
            ws[i].y = ws[j].y + ws[j].h;
        }
        placed.push(i);
    }
}

/// Slide every grid widget up as far as it goes (Tidy up).
pub fn compact(ws: &mut [Widget]) {
    let mut order: Vec<usize> = (0..ws.len()).filter(|&i| !ws[i].free).collect();
    order.sort_by_key(|&i| (ws[i].y, ws[i].x));
    let mut placed: Vec<usize> = Vec::new();
    for i in order {
        while ws[i].y > 0 {
            ws[i].y -= 1;
            if placed.iter().any(|&j| hit(&ws[i], &ws[j])) {
                ws[i].y += 1;
                break;
            }
        }
        placed.push(i);
    }
}

/// The first place (top to bottom, left to right) where a `w` x `h` widget fits without overlapping.
pub fn free_spot(ws: &[Widget], wd: i32, ht: i32) -> (i32, i32) {
    let wd = wd.clamp(1, COLS);
    for y in 0..MAX_ROWS {
        for x in 0..=(COLS - wd) {
            let probe = Widget { x, y, w: wd, h: ht, ..Default::default() };
            if !ws.iter().any(|o| !o.free && hit(&probe, o)) {
                return (x, y);
            }
        }
    }
    (0, ws.iter().map(|o| o.y + o.h).max().unwrap_or(0))
}

fn cell_rect(origin: Pos2, cw: f32, v: &Widget) -> Rect {
    Rect::from_min_size(
        pos2(origin.x + v.x as f32 * (cw + GAP), origin.y + v.y as f32 * (ROW + GAP)),
        vec2(v.w as f32 * cw + (v.w - 1).max(0) as f32 * GAP, v.h as f32 * ROW + (v.h - 1).max(0) as f32 * GAP),
    )
}

// ---------------------------------------------------------------- runtime state

pub struct Cx<'a> {
    pub p: &'a Palette,
    /// the widget can be used (not editing, not a library preview)
    pub live: bool,
    /// drawn as a library preview
    pub preview: bool,
    pub acc: Color32,
    pub id: Id,
}

struct Drag {
    id: u64,
    /// 0 move, 1 corner, 2 right edge, 3 bottom edge
    mode: u8,
    /// pointer minus the widget's top-left when the drag began
    grab: Vec2,
    orig: Vec<Widget>,
}

enum Slot {
    Loading,
    Failed,
    Ready(Box<Pic>),
}

struct Pic {
    w: usize,
    h: usize,
    /// full size (at most 2048 px) down to ~8 px, halving each time
    levels: Vec<(usize, usize, Vec<u8>)>,
    tex: Vec<Option<TextureHandle>>,
    blur: [Option<TextureHandle>; 3],
}

#[derive(Default)]
struct Images {
    slots: HashMap<String, Slot>,
    inbox: Arc<Mutex<Vec<(String, Result<(usize, usize, Vec<u8>), String>)>>>,
    gallery: Vec<String>,
    gallery_at: Option<f64>,
}

#[derive(Default)]
pub struct State {
    pub edit: bool,
    pub sel: Option<u64>,
    drag: Option<Drag>,
    pub library: bool,
    lib_cat: usize,
    lib_q: String,
    lib_opened: bool,
    /// the library adds to Overlays instead of the board
    pub lib_target: bool,
    hist: Vec<(Vec<Board>, usize)>,
    fut: Vec<(Vec<Board>, usize)>,
    last: Option<(Vec<Board>, usize)>,
    imgs: Images,
    /// where each widget is drawn right now (relative to the grid's top-left), easing toward its cell
    anim: HashMap<u64, Rect>,
    anim_board: usize,
    /// a widget that was just added: it grows into place
    pop: Option<u64>,
    scroll_to: Option<u64>,
    /// grid top-left and column width from the last frame (dropped files land under the pointer)
    geo: Option<(Pos2, f32)>,
    /// (dest rect, uv, blurred texture) of a filled background: glass cards show it through
    bg_map: Option<(Rect, Rect, egui::TextureId)>,
    pub drives: Vec<crate::sys::diskscan::Drive>,
    pub drives_at: f64,
    pub url_draft: String,
    rename: Option<(usize, String, bool)>,
    insp_h: f32,
    lib_h: f32,
    last_t: f64,
    /// the Actions editor, and "run this?" for actions that ask first
    pub action_edit: Option<actions::Edit>,
    pub action_ask: Option<(u64, usize)>,
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn board(app: &App) -> &Board {
    &app.s.dash.boards[app.s.dash.active]
}

fn board_mut(app: &mut App) -> &mut Board {
    let a = app.s.dash.active;
    &mut app.s.dash.boards[a]
}

// ---------------------------------------------------------------- the page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let ctx = ui.ctx().clone();
    if app.s.dash.boards.is_empty() {
        let mut n = app.s.dash.next_id;
        app.s.dash.boards.push(starter(&mut n, 0));
        app.s.dash.next_id = n;
    }
    app.s.dash.active = app.s.dash.active.min(app.s.dash.boards.len() - 1);
    pump_images(app);
    let dt = ((app.now - app.dash.last_t) as f32).clamp(0.0, 0.1);
    app.dash.last_t = app.now;
    take_drops(app, &ctx);

    background(app, ui, content);
    living_sky(app, ui, content);

    let t = ease(ctx.animate_bool_with_time(Id::new("dash-insp"), app.dash.edit, 0.22));
    let insp_w = INSP_W * t;
    let bar = Rect::from_min_size(pos2(content.left() + 28.0, content.top() + 8.0), vec2(content.width() - 56.0 - insp_w, BAR_H));
    top_bar(app, ui, bar);
    let body = Rect::from_min_max(pos2(content.left() + 28.0, bar.bottom() + 14.0), pos2(content.right() - 28.0 - insp_w, content.bottom() - 20.0));
    grid(app, ui, body, dt);
    if insp_w > 1.0 {
        inspector(app, ui, Rect::from_min_max(pos2(content.right() - insp_w, content.top()), pos2(content.right() - insp_w + INSP_W, content.bottom())));
    }
    if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
        let r = content.shrink(16.0);
        ui.painter().rect_filled(r, w::r(10), app.pal.accent.gamma_multiply(0.10));
        dashed(ui.painter(), r, app.pal.accent);
        ui.painter().text(r.center() - vec2(0.0, 14.0), Align2::CENTER_CENTER, glyph::IMPORT, icon(28.0), app.pal.accent);
        ui.painter().text(r.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, "Drop pictures or files to put them on the board", semi(15.0), app.pal.text);
    }
    if app.dash.library && app.dash.lib_target {
        // opened for Overlays, then you came here
        app.dash.library = false;
        app.dash.lib_target = false;
    }
    if app.dash.library {
        library(app, &ctx, content);
    } else {
        app.dash.lib_opened = false;
    }
    let dialog = app.dash.action_edit.is_some() || app.dash.action_ask.is_some();
    actions::dialogs(app, ui);
    if !dialog {
        keys(app, &ctx);
    }
    checkpoint(app, &ctx);
}

/// The sky behind a greeting at the top of the board (not over a background picture).
fn living_sky(app: &App, ui: &Ui, content: Rect) {
    let b = board(app);
    if !b.bg.image.is_empty() {
        return;
    }
    let Some(g) = b.widgets.iter().find(|v| v.kind == "greeting" && v.y == 0 && v.b("sky", true)) else { return };
    // the grid's top last frame tells how far the board is scrolled
    let body_top = content.top() + 8.0 + BAR_H + 14.0;
    let scrolled = app.dash.geo.map(|(o, _)| (body_top - o.y).max(0.0)).unwrap_or(0.0);
    let bottom = body_top + (g.y + g.h) as f32 * (ROW + GAP) + 120.0 - scrolled;
    if bottom <= content.top() {
        return;
    }
    sky::paint(app, ui, Rect::from_min_max(content.min, pos2(content.right(), bottom)));
}

fn background(app: &mut App, ui: &mut Ui, content: Rect) {
    app.dash.bg_map = None;
    let bg = board(app).bg.clone();
    if bg.image.is_empty() {
        return;
    }
    let ctx = ui.ctx().clone();
    let tex = match bg.blur {
        0 => image_tex(app, &ctx, &bg.image, content.width().max(content.height())),
        b => blur_tex(app, &ctx, &bg.image, b),
    };
    let Some((tid, size)) = tex else { return };
    let p = app.pal.clone();
    match bg.fit {
        2 => {
            let ppp = ctx.pixels_per_point();
            let ts = (size / ppp).max(vec2(32.0, 32.0));
            let nx = (content.width() / ts.x).ceil() as i32;
            let ny = (content.height() / ts.y).ceil() as i32;
            if nx * ny <= 400 {
                for j in 0..ny {
                    for i in 0..nx {
                        let r = Rect::from_min_size(content.min + vec2(i as f32 * ts.x, j as f32 * ts.y), ts);
                        egui::Image::new(egui::load::SizedTexture::new(tid, size)).paint_at(ui, r);
                    }
                }
            }
        }
        f => {
            let (dst, uv) = kinds::fit_rect(content, size, if f == 1 { 1 } else { 0 });
            egui::Image::new(egui::load::SizedTexture::new(tid, size)).uv(uv).paint_at(ui, dst);
            if f == 0 {
                if let Some((gt, _)) = blur_tex(app, &ctx, &bg.image, 2) {
                    app.dash.bg_map = Some((dst, uv, gt));
                }
            }
        }
    }
    if bg.dim > 0.0 {
        ui.painter().rect_filled(content, 0.0, p.window.gamma_multiply(bg.dim.clamp(0.0, 0.9)));
    }
}

// ---------------------------------------------------------------- top bar: boards + customize

fn top_bar(app: &mut App, ui: &mut Ui, bar: Rect) {
    let p = app.pal.clone();
    let cy = bar.center().y;
    let mut right = bar.right();
    if app.dash.edit {
        let done = Rect::from_min_size(pos2(right - 84.0, cy - 16.0), vec2(84.0, 32.0));
        if cards::button_at(ui, &p, done, Id::new("dash-done"), "Done", true, true) {
            leave_edit(app);
        }
        right = done.left() - 8.0;
        let add = Rect::from_min_size(pos2(right - 136.0, cy - 16.0), vec2(136.0, 32.0));
        if cards::icon_text_button(ui, &p, add, Id::new("dash-add"), glyph::ADD, "Add widget", false) {
            app.dash.library = true;
        }
        right = add.left() - 8.0;
        let redo = Rect::from_min_size(pos2(right - 32.0, cy - 16.0), vec2(32.0, 32.0));
        if !app.dash.fut.is_empty() && cards::tool_button(ui, &p, redo, Id::new("dash-redo"), "\u{E7A6}", "Redo (Ctrl+Y)") {
            redo_step(app);
        }
        let undo = Rect::from_min_size(pos2(redo.left() - 34.0, cy - 16.0), vec2(32.0, 32.0));
        if !app.dash.hist.is_empty() && cards::tool_button(ui, &p, undo, Id::new("dash-undo"), "\u{E7A7}", "Undo (Ctrl+Z)") {
            undo_step(app);
        }
        right = undo.left() - 12.0;
    } else {
        let cz = Rect::from_min_size(pos2(right - 128.0, cy - 16.0), vec2(128.0, 32.0));
        if cards::icon_text_button(ui, &p, cz, Id::new("dash-customize"), glyph::EDIT, "Customize", false) {
            enter_edit(app);
        }
        right = cz.left() - 12.0;
    }

    // board tabs
    let n = app.s.dash.boards.len();
    let mut x = bar.left();
    let mut switch = None;
    for i in 0..n {
        if let Some((ri, mut text, first)) = app.dash.rename.clone() {
            if ri == i {
                let r = Rect::from_min_size(pos2(x, cy - 16.0), vec2(170.0, 32.0));
                let id = Id::new("dash-rename");
                let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r));
                if first {
                    cui.memory_mut(|m| m.request_focus(id));
                }
                let resp = w::text_box(&mut cui, &p, r, id, &mut text, "Board name", None);
                app.dash.rename = Some((i, text.clone(), false));
                if resp.lost_focus() || (!first && !resp.has_focus() && !cui.memory(|m| m.has_focus(id))) {
                    let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if !cancel && !text.trim().is_empty() {
                        app.s.dash.boards[i].name = text.trim().chars().take(40).collect();
                    }
                    app.dash.rename = None;
                }
                x = r.right() + 4.0;
                continue;
            }
        }
        let name = app.s.dash.boards[i].name.clone();
        let on = i == app.s.dash.active;
        let g = ui.painter().layout_no_wrap(name.clone(), if on { semi(14.0) } else { font(14.0) }, p.text);
        let r = Rect::from_min_size(pos2(x, cy - 16.0), vec2(g.size().x + 28.0, 32.0));
        if r.right() > right - 40.0 {
            break;
        }
        let resp = ui.interact(r, Id::new(("dash-tab", i)), Sense::click());
        if on {
            ui.painter().rect_filled(r, w::r(6), p.control);
            ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
            ui.painter().rect_filled(Rect::from_center_size(pos2(r.center().x, r.bottom() - 2.5), vec2(16.0, 3.0)), w::r(2), p.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, w::r(6), p.hover);
        }
        ui.painter().galley(pos2(r.left() + 14.0, cy - g.size().y / 2.0 - 1.0), g, if on { p.text } else { p.text2 });
        if resp.clicked() {
            switch = Some(i);
        }
        if resp.double_clicked() {
            app.dash.rename = Some((i, name.clone(), true));
        }
        if resp.secondary_clicked() {
            let mut items = vec![MenuItem::act(w::sid(format!("dbt:ren:{i}")), "Rename", glyph::EDIT), MenuItem::act(w::sid(format!("dbt:dup:{i}")), "Duplicate", glyph::COPY)];
            if i > 0 {
                items.push(MenuItem::act(w::sid(format!("dbt:left:{i}")), "Move left", ""));
            }
            if i + 1 < n {
                items.push(MenuItem::act(w::sid(format!("dbt:right:{i}")), "Move right", ""));
            }
            items.push(MenuItem::Sep);
            items.push(MenuItem::act_if(w::sid(format!("dbt:del:{i}")), "Delete board", glyph::DELETE, n > 1));
            app.open_menu(ui.ctx(), r.left_bottom() + vec2(0.0, 4.0), items);
        }
        x = r.right() + 4.0;
    }
    let plus = Rect::from_min_size(pos2(x + 2.0, cy - 16.0), vec2(32.0, 32.0));
    if cards::tool_button(ui, &p, plus, Id::new("dash-newboard"), glyph::ADD, "New board") {
        let mut items = vec![MenuItem::act("dbn:blank", "Blank board", glyph::ADD), MenuItem::act("dbn:copy", format!("Copy of {}", board(app).name), glyph::COPY), MenuItem::Sep, w::menu_caption("Ready-made")];
        for (k, s) in STARTERS.iter().enumerate() {
            items.push(MenuItem::act(w::sid(format!("dbn:s{k}")), *s, ""));
        }
        app.open_menu(ui.ctx(), plus.left_bottom() + vec2(0.0, 4.0), items);
    }
    if app.dash.edit && right - plus.right() > 360.0 {
        ui.painter().text(pos2(right, cy), Align2::RIGHT_CENTER, "Drag to move \u{00B7} drag a corner to resize", font(12.0), p.text3);
    }
    if let Some(i) = switch {
        set_board(app, i);
    }
    if let Some(pick) = app.take_pick("dbt:") {
        let mut it = pick.split(':').skip(1);
        let (act, i) = (it.next().unwrap_or(""), it.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0));
        if i < app.s.dash.boards.len() {
            match act {
                "ren" => app.dash.rename = Some((i, app.s.dash.boards[i].name.clone(), true)),
                "dup" => duplicate_board(app, i),
                "left" if i > 0 => {
                    app.s.dash.boards.swap(i, i - 1);
                    app.s.dash.active = i - 1;
                }
                "right" if i + 1 < app.s.dash.boards.len() => {
                    app.s.dash.boards.swap(i, i + 1);
                    app.s.dash.active = i + 1;
                }
                "del" => delete_board(app, i),
                _ => {}
            }
        }
    }
    if let Some(pick) = app.take_pick("dbn:") {
        let mut next = app.s.dash.next_id;
        let b = match &pick[4..] {
            "blank" => Board { name: unique_name(app, "Board"), ..Default::default() },
            "copy" => {
                duplicate_board(app, app.s.dash.active);
                return;
            }
            s => {
                let k = s.trim_start_matches('s').parse::<usize>().unwrap_or(0);
                let mut b = starter(&mut next, k);
                b.name = unique_name(app, &b.name);
                b
            }
        };
        app.s.dash.next_id = next;
        app.s.dash.boards.push(b);
        set_board(app, app.s.dash.boards.len() - 1);
        if pick == "dbn:blank" {
            app.dash.edit = true;
            app.dash.library = true;
        }
    }
}

fn unique_name(app: &App, base: &str) -> String {
    let taken = |n: &str| app.s.dash.boards.iter().any(|b| b.name == n);
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|k| format!("{base} {k}")).find(|n| !taken(n)).unwrap_or_default()
}

fn set_board(app: &mut App, i: usize) {
    if i != app.s.dash.active {
        app.s.dash.active = i;
        app.dash.sel = None;
        app.dash.drag = None;
    }
}

fn duplicate_board(app: &mut App, i: usize) {
    let mut b = app.s.dash.boards[i].clone();
    for v in b.widgets.iter_mut() {
        v.id = app.s.dash.next_id;
        app.s.dash.next_id += 1;
    }
    b.name = unique_name(app, &format!("{} copy", b.name));
    app.s.dash.boards.insert(i + 1, b);
    set_board(app, i + 1);
}

fn delete_board(app: &mut App, i: usize) {
    if app.s.dash.boards.len() <= 1 {
        return;
    }
    let name = app.s.dash.boards.remove(i).name;
    app.dash.sel = None;
    app.s.dash.active = app.s.dash.active.min(app.s.dash.boards.len() - 1);
    app.toast(format!("Deleted \u{201C}{name}\u{201D}. Ctrl+Z brings it back"));
}

fn enter_edit(app: &mut App) {
    app.dash.edit = true;
    app.dash.sel = None;
}

fn leave_edit(app: &mut App) {
    app.dash.edit = false;
    app.dash.sel = None;
    app.dash.drag = None;
    app.dash.library = false;
}

// ---------------------------------------------------------------- the grid

fn grid(app: &mut App, ui: &mut Ui, body: Rect, dt: f32) {
    let edit = app.dash.edit;
    let cw = ((body.width() - GAP * (COLS - 1) as f32) / COLS as f32).max(6.0);
    let rows = board(app).widgets.iter().map(|v| v.y + v.h).max().unwrap_or(0) + if edit { 4 } else { 0 };
    let height = (rows as f32 * (ROW + GAP)).max(body.height() - 4.0);
    crate::ui::scroll_body(ui, body, "dash-grid", height, |ui, r| grid_inner(app, ui, r, cw, rows, dt));
}

fn grid_inner(app: &mut App, ui: &mut Ui, r: Rect, cw: f32, rows: i32, dt: f32) {
    let ctx = ui.ctx().clone();
    let p = app.pal.clone();
    let edit = app.dash.edit;
    let origin = r.min;
    app.dash.geo = Some((origin, cw));
    let ai = app.s.dash.active;
    if app.dash.anim_board != ai {
        app.dash.anim.clear();
        app.dash.anim_board = ai;
    }
    let ptr = ctx.input(|i| i.pointer.interact_pos());
    let down = ctx.input(|i| i.pointer.primary_down());

    // empty space: click deselects, right-click offers the editor
    let bgr = ui.interact(r, Id::new("dash-bg"), Sense::click());
    if bgr.clicked() && edit {
        app.dash.sel = None;
    }
    if bgr.secondary_clicked() {
        let items = if edit {
            vec![MenuItem::act("dbg:add", "Add widget", glyph::ADD), MenuItem::act("dbg:tidy", "Tidy up", ""), MenuItem::Sep, MenuItem::act("dbg:done", "Done", glyph::CHECK)]
        } else {
            vec![MenuItem::act("dbg:edit", "Customize dashboard", glyph::EDIT), MenuItem::act("dbg:add", "Add widget", glyph::ADD)]
        };
        app.open_menu(&ctx, ptr.unwrap_or(r.center()), items);
    }

    // the cell grid, faintly, while editing
    let clip = ui.clip_rect();
    if edit {
        let dot = p.text3.gamma_multiply(if p.dark { 0.35 } else { 0.5 });
        for row in 0..=rows {
            let y = origin.y + row as f32 * (ROW + GAP) - GAP / 2.0;
            if y < clip.top() - 4.0 || y > clip.bottom() + 4.0 {
                continue;
            }
            for c in 0..=COLS {
                let x = origin.x + c as f32 * (cw + GAP) - GAP / 2.0;
                ui.painter().rect_filled(Rect::from_center_size(pos2(x, y), vec2(2.0, 2.0)), 0.0, dot);
            }
        }
    }

    drag_update(app, origin, cw, ptr, down);

    // ghost where the dragged widget will land
    if let Some(d) = &app.dash.drag {
        if let Some(v) = board(app).widgets.iter().find(|v| v.id == d.id) {
            let g = cell_rect(origin, cw, v);
            ui.painter().rect_filled(g, w::r(8), p.accent.gamma_multiply(0.12));
            ui.painter().rect_stroke(g, w::r(8), Stroke::new(1.5, p.accent.gamma_multiply(0.7)), StrokeKind::Inside);
        }
    }

    // draw order: decorations behind, the grid, floating ones in front, the dragged one on top
    let ws = board(app).widgets.clone();
    let drag_id = app.dash.drag.as_ref().map(|d| d.id);
    let mut order: Vec<usize> = (0..ws.len()).collect();
    order.sort_by_key(|&i| {
        let v = &ws[i];
        if Some(v.id) == drag_id {
            3
        } else if v.free && v.back {
            0
        } else if v.free {
            2
        } else {
            1
        }
    });
    let k = 1.0 - (-dt * 18.0).exp();
    let mut moving = false;
    for i in order {
        let v = ws[i].clone();
        let target = cell_rect(origin, cw, &v).translate(-origin.to_vec2());
        let pop = app.dash.pop == Some(v.id);
        let cur = app.dash.anim.entry(v.id).or_insert_with(|| if pop { Rect::from_center_size(target.center(), target.size() * 0.86) } else { target });
        let dragging_this = app.dash.drag.as_ref().filter(|d| d.id == v.id);
        if let (Some(d), Some(pt)) = (dragging_this, ptr) {
            if d.mode == 0 {
                *cur = Rect::from_min_size(pt - d.grab - origin.to_vec2(), cur.size() + (target.size() - cur.size()) * k);
            } else {
                *cur = Rect::from_min_max(cur.min.lerp(target.min, k), cur.max.lerp(target.max, k));
            }
            moving = true;
        } else {
            let (a, b) = (cur.min.lerp(target.min, k), cur.max.lerp(target.max, k));
            if (a - target.min).length() + (b - target.max).length() < 0.6 {
                *cur = target;
            } else {
                *cur = Rect::from_min_max(a, b);
                moving = true;
            }
        }
        let rect = cur.translate(origin.to_vec2());
        if pop {
            app.dash.pop = None;
        }
        if app.dash.scroll_to == Some(v.id) {
            ui.scroll_to_rect(cell_rect(origin, cw, &v).expand(GAP), None);
            app.dash.scroll_to = None;
        }
        if !clip.intersects(rect.expand(12.0)) && app.dash.sel != Some(v.id) {
            continue;
        }
        draw_widget(app, ui, rect, v, edit);
    }
    if moving {
        ctx.request_repaint();
    }

    // auto-scroll while dragging near the top or bottom edge
    if let (Some(_), Some(pt)) = (&app.dash.drag, ptr) {
        let speed = if pt.y > clip.bottom() - 48.0 { -((pt.y - (clip.bottom() - 48.0)) / 4.0).min(14.0) } else if pt.y < clip.top() + 32.0 { ((clip.top() + 32.0 - pt.y) / 4.0).min(14.0) } else { 0.0 };
        if speed != 0.0 {
            ui.scroll_with_delta(vec2(0.0, speed));
            ctx.request_repaint();
        }
    }

    // empty board
    if ws.is_empty() {
        let c = pos2(r.center().x, r.top() + 170.0);
        ui.painter().circle_filled(c - vec2(0.0, 56.0), 30.0, p.accent.gamma_multiply(0.14));
        ui.painter().text(c - vec2(0.0, 56.0), Align2::CENTER_CENTER, "\u{F0E2}", icon(24.0), p.accent);
        ui.painter().text(c, Align2::CENTER_CENTER, "This board is empty", semi(18.0), p.text);
        ui.painter().text(c + vec2(0.0, 26.0), Align2::CENTER_CENTER, "Add clocks, system stats, notes, pictures and more", font(13.0), p.text2);
        let b = Rect::from_center_size(c + vec2(0.0, 70.0), vec2(150.0, 34.0));
        if cards::icon_text_button(ui, &p, b, Id::new("dash-empty-add"), glyph::ADD, "Add widget", true) {
            app.dash.edit = true;
            app.dash.library = true;
        }
    }

    if let Some(pick) = app.take_pick("dbg:") {
        match pick {
            "dbg:add" => {
                app.dash.edit = true;
                app.dash.library = true;
            }
            "dbg:edit" => enter_edit(app),
            "dbg:tidy" => compact(&mut board_mut(app).widgets),
            "dbg:done" => leave_edit(app),
            _ => {}
        }
    }
    if let Some(pick) = app.take_pick("dw:") {
        let mut it = pick.split(':').skip(1);
        let (act, id) = (it.next().unwrap_or(""), it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0));
        match act {
            "edit" => {
                app.dash.edit = true;
                app.dash.sel = Some(id);
            }
            "dup" => duplicate(app, id),
            "del" => remove(app, id),
            "front" | "back" => layer(app, id, act == "back"),
            _ => {}
        }
    }
}

/// The card behind a widget, in its style.
fn card_bg(app: &App, ui: &Ui, r: Rect, style: u8, p: &Palette) {
    match style {
        3 => {}
        2 => {
            if let Some((dst, uv, tid)) = app.dash.bg_map {
                let u = |x: f32| uv.min.x + ((x - dst.min.x) / dst.width()).clamp(0.0, 1.0) * uv.width();
                let v = |y: f32| uv.min.y + ((y - dst.min.y) / dst.height()).clamp(0.0, 1.0) * uv.height();
                let cuv = Rect::from_min_max(pos2(u(r.left()), v(r.top())), pos2(u(r.right()), v(r.bottom())));
                egui::Image::new(egui::load::SizedTexture::new(tid, r.size())).uv(cuv).corner_radius(8).paint_at(ui, r);
                ui.painter().rect_filled(r, w::r(8), p.card.gamma_multiply(if p.dark { 0.55 } else { 0.62 }));
                ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, if p.dark { Color32::from_white_alpha(26) } else { Color32::from_white_alpha(150) }), StrokeKind::Inside);
            } else {
                ui.painter().rect_filled(r, w::r(8), p.card.gamma_multiply(0.72));
                ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
            }
        }
        _ => {
            ui.painter().rect_filled(r, w::r(8), p.card);
            ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        }
    }
}

fn draw_widget(app: &mut App, ui: &mut Ui, rect: Rect, mut v: Widget, edit: bool) {
    let p = app.pal.clone();
    let spec = kinds::spec(&v.kind);
    let style = if v.style == 0 { board(app).cards.max(1) } else { v.style };
    card_bg(app, ui, rect, style, &p);
    let acc = v.accent.map_or(p.accent, |c| Color32::from_rgb(c[0], c[1], c[2]));
    let id = Id::new(("dw", v.id));
    let clip = rect.intersect(ui.clip_rect());
    if let Some(spec) = spec {
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(("dwc", v.id)));
        cui.set_clip_rect(clip);
        let before = v.clone();
        let cx = Cx { p: &p, live: !edit, preview: false, acc, id };
        (spec.draw)(app, &mut cui, rect, &mut v, &cx);
        if v != before {
            if let Some(slot) = board_mut(app).widgets.iter_mut().find(|x| x.id == v.id) {
                // only what the widget itself changes; the grid owns the position
                slot.text = v.text.clone();
                slot.list = v.list.clone();
                slot.opts = v.opts.clone();
            }
        }
    } else {
        ui.painter().with_clip_rect(clip).text(rect.center(), Align2::CENTER_CENTER, format!("Unknown widget \u{201C}{}\u{201D}", v.kind), font(12.0), p.text3);
    }

    // live: right-click for the widget's menu (without stealing clicks from what's inside it)
    let hovered = ui.rect_contains_pointer(rect) && ui.clip_rect().contains(ui.ctx().pointer_hover_pos().unwrap_or_default());
    if !edit {
        if hovered && ui.input(|i| i.pointer.secondary_clicked()) && app.menu.is_none() {
            let pos = ui.ctx().pointer_hover_pos().unwrap_or(rect.center());
            let mut items = vec![MenuItem::act(w::sid(format!("dw:edit:{}", v.id)), "Customize this widget", glyph::EDIT), MenuItem::act(w::sid(format!("dw:dup:{}", v.id)), "Duplicate", glyph::COPY)];
            if v.free {
                items.push(MenuItem::act(w::sid(format!("dw:{}:{}", if v.back { "front" } else { "back" }, v.id)), if v.back { "Bring in front of cards" } else { "Send behind cards" }, ""));
            }
            items.push(MenuItem::Sep);
            items.push(MenuItem::act(w::sid(format!("dw:del:{}", v.id)), "Remove", glyph::DELETE));
            app.open_menu(ui.ctx(), pos, items);
        }
        return;
    }

    // ---- editing: the whole widget is a handle
    let sel = app.dash.sel == Some(v.id);
    let resp = ui.interact(rect, Id::new(("dwe", v.id)), Sense::click_and_drag());
    if resp.clicked() {
        app.dash.sel = Some(v.id);
    }
    if resp.drag_started() {
        let from = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
        start_drag(app, v.id, 0, from.map_or(Vec2::ZERO, |pt| pt - rect.min));
    }
    if resp.secondary_clicked() {
        app.dash.sel = Some(v.id);
        let pos = resp.interact_pointer_pos().unwrap_or(rect.center());
        let mut items = vec![MenuItem::act(w::sid(format!("dw:dup:{}", v.id)), "Duplicate", glyph::COPY)];
        if v.free {
            items.push(MenuItem::act(w::sid(format!("dw:{}:{}", if v.back { "front" } else { "back" }, v.id)), if v.back { "Bring in front of cards" } else { "Send behind cards" }, ""));
        }
        items.push(MenuItem::Sep);
        items.push(MenuItem::act(w::sid(format!("dw:del:{}", v.id)), "Remove", glyph::DELETE));
        app.open_menu(ui.ctx(), pos, items);
    }
    let dragging = app.dash.drag.as_ref().is_some_and(|d| d.id == v.id);
    if resp.hovered() && app.dash.drag.is_none() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if dragging && app.dash.drag.as_ref().is_some_and(|d| d.mode == 0) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        // lifted: a soft shadow under it
        for k in 1..=4 {
            ui.painter().rect_stroke(rect.expand(k as f32 * 1.5).translate(vec2(0.0, k as f32)), w::r(8 + k as u8 * 2), Stroke::new(1.5, Color32::from_black_alpha(14)), StrokeKind::Outside);
        }
    }
    let painter = ui.painter().clone();
    if sel || dragging {
        painter.rect_stroke(rect, w::r(8), Stroke::new(2.0, p.accent), StrokeKind::Outside);
    } else if resp.hovered() {
        painter.rect_stroke(rect, w::r(8), Stroke::new(1.0, p.text3), StrokeKind::Outside);
    } else if style == 3 || v.free {
        dashed(&painter, rect, p.text3.gamma_multiply(0.6));
    }
    if !sel || dragging {
        return;
    }

    // resize handles: right edge, bottom edge, corner (registered last so they win)
    let handles = [
        (2u8, Rect::from_center_size(pos2(rect.right(), rect.center().y), vec2(10.0, (rect.height() - 40.0).max(10.0))), egui::CursorIcon::ResizeHorizontal),
        (3u8, Rect::from_center_size(pos2(rect.center().x, rect.bottom()), vec2((rect.width() - 40.0).max(10.0), 10.0)), egui::CursorIcon::ResizeVertical),
        (1u8, Rect::from_center_size(rect.right_bottom(), vec2(22.0, 22.0)), egui::CursorIcon::ResizeNwSe),
    ];
    for (mode, hr, cur) in handles {
        let h = ui.interact(hr, Id::new(("dwr", v.id, mode)), Sense::drag());
        if h.hovered() {
            ui.ctx().set_cursor_icon(cur);
        }
        if h.drag_started() {
            start_drag(app, v.id, mode, Vec2::ZERO);
        }
    }
    let knob = |c: Pos2, sz: Vec2| {
        let r = Rect::from_center_size(c, sz);
        painter.rect_filled(r, w::r((sz.x.min(sz.y) / 2.0) as u8), p.window);
        painter.rect_filled(r.shrink(2.0), w::r((sz.x.min(sz.y) / 2.0 - 2.0) as u8), p.accent);
    };
    knob(pos2(rect.right(), rect.center().y), vec2(8.0, 26.0));
    knob(pos2(rect.center().x, rect.bottom()), vec2(26.0, 8.0));
    knob(rect.right_bottom(), vec2(14.0, 14.0));

    // little toolbar in the top-right corner
    let tb = Rect::from_min_size(pos2(rect.right() - 8.0 - 66.0, rect.top() + 8.0), vec2(66.0, 32.0));
    if tb.left() > rect.left() + 8.0 {
        painter.rect_filled(tb, w::r(6), p.flyout);
        painter.rect_stroke(tb, w::r(6), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
        let b1 = Rect::from_min_size(tb.min + vec2(2.0, 2.0), vec2(30.0, 28.0));
        let b2 = Rect::from_min_size(tb.min + vec2(34.0, 2.0), vec2(30.0, 28.0));
        if cards::tool_button(ui, &p, b1, Id::new(("dwdup", v.id)), glyph::COPY, "Duplicate (Ctrl+D)") {
            duplicate(app, v.id);
        }
        if cards::tool_button(ui, &p, b2, Id::new(("dwdel", v.id)), glyph::DELETE, "Remove (Delete)") {
            remove(app, v.id);
        }
    }
}

/// One widget on its own in `r`: an overlay window, or its preview on the Overlays page. No card (the window is
/// the card). `live` false draws it without taking clicks.
pub fn paint_overlay(app: &mut App, ui: &mut Ui, r: Rect, v: &mut Widget, live: bool) {
    let p = app.pal.clone();
    let acc = v.accent.map_or(p.accent, |c| Color32::from_rgb(c[0], c[1], c[2]));
    let Some(spec) = kinds::spec(&v.kind) else { return };
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("ovw", v.id, live)));
    cui.set_clip_rect(r.intersect(ui.clip_rect()));
    let cx = Cx { p: &p, live, preview: false, acc, id: Id::new(("ovl", v.id)) };
    (spec.draw)(app, &mut cui, r, v, &cx);
}

fn dashed(painter: &egui::Painter, r: Rect, col: Color32) {
    let q = r.shrink(0.5);
    let dash = |a: Pos2, b: Pos2| {
        let len = a.distance(b);
        let n = (len / 9.0).max(1.0) as usize;
        for i in 0..n {
            let t0 = i as f32 / n as f32;
            let t1 = (i as f32 + 0.5) / n as f32;
            painter.line_segment([a.lerp(b, t0), a.lerp(b, t1)], Stroke::new(1.0, col));
        }
    };
    dash(q.left_top() + vec2(8.0, 0.0), q.right_top() - vec2(8.0, 0.0));
    dash(q.left_bottom() + vec2(8.0, 0.0), q.right_bottom() - vec2(8.0, 0.0));
    dash(q.left_top() + vec2(0.0, 8.0), q.left_bottom() - vec2(0.0, 8.0));
    dash(q.right_top() + vec2(0.0, 8.0), q.right_bottom() - vec2(0.0, 8.0));
}

fn start_drag(app: &mut App, id: u64, mode: u8, grab: Vec2) {
    app.dash.sel = Some(id);
    app.dash.drag = Some(Drag { id, mode, grab, orig: board(app).widgets.clone() });
}

/// Move / resize the dragged widget to the cell under the pointer; the others make room. Starts each frame from
/// the layout as it was when the drag began, so widgets slide back when you move on.
fn drag_update(app: &mut App, origin: Pos2, cw: f32, ptr: Option<Pos2>, down: bool) {
    let Some(d) = &app.dash.drag else { return };
    if !down {
        app.dash.drag = None;
        return;
    }
    let Some(pt) = ptr else { return };
    let mut ws = d.orig.clone();
    let Some(i) = ws.iter().position(|v| v.id == d.id) else {
        app.dash.drag = None;
        return;
    };
    let min = kinds::spec(&ws[i].kind).map_or((1, 1), |s| s.min);
    if d.mode == 0 {
        let tl = pt - d.grab;
        ws[i].x = (((tl.x - origin.x) / (cw + GAP)).round() as i32).clamp(0, COLS - ws[i].w);
        ws[i].y = (((tl.y - origin.y) / (ROW + GAP)).round() as i32).clamp(0, MAX_ROWS);
    } else {
        let o = cell_rect(origin, cw, &ws[i]).min;
        if d.mode != 3 {
            ws[i].w = (((pt.x - o.x + GAP) / (cw + GAP)).round() as i32).clamp(min.0.min(COLS - ws[i].x), COLS - ws[i].x);
        }
        if d.mode != 2 {
            ws[i].h = (((pt.y - o.y + GAP) / (ROW + GAP)).round() as i32).clamp(min.1, 60);
        }
    }
    let id = d.id;
    if !ws[i].free {
        settle(&mut ws, Some(id));
    }
    board_mut(app).widgets = ws;
}

pub fn add_widget(app: &mut App, kind: &str, image: Option<&str>, at: Option<(i32, i32)>) -> u64 {
    let id = app.s.dash.next_id;
    app.s.dash.next_id += 1;
    let mut v = kinds::make(kind, id);
    if let Some(im) = image {
        v.set("image", im);
        // a picture keeps its shape: height from its aspect at about 6 columns
        if let Some((iw, ih)) = image_size(app, im) {
            let px_w = v.w as f32 * 34.0 + (v.w - 1) as f32 * GAP;
            v.h = (((px_w * ih / iw.max(1.0)) + GAP) / (ROW + GAP)).round().clamp(2.0, 14.0) as i32;
        }
    }
    let ws = &mut board_mut(app).widgets;
    match at {
        Some((x, y)) => {
            v.x = x.clamp(0, COLS - v.w);
            v.y = y.max(0);
        }
        None => (v.x, v.y) = free_spot(ws, v.w, v.h),
    }
    let free = v.free;
    ws.push(v);
    if !free {
        settle(ws, Some(id));
    }
    app.dash.sel = Some(id);
    app.dash.edit = true;
    app.dash.library = false;
    app.dash.pop = Some(id);
    app.dash.scroll_to = Some(id);
    id
}

fn duplicate(app: &mut App, id: u64) {
    let nid = app.s.dash.next_id;
    let ws = &mut board_mut(app).widgets;
    let Some(i) = ws.iter().position(|v| v.id == id) else { return };
    let mut c = ws[i].clone();
    c.id = nid;
    if c.free {
        c.x = (c.x + 1).min(COLS - c.w);
        c.y += 1;
    } else {
        c.y += c.h;
    }
    ws.insert(i + 1, c);
    if !ws[i + 1].free {
        settle(ws, Some(nid));
    }
    app.s.dash.next_id += 1;
    app.dash.sel = Some(nid);
    app.dash.pop = Some(nid);
    app.dash.scroll_to = Some(nid);
}

fn remove(app: &mut App, id: u64) {
    board_mut(app).widgets.retain(|v| v.id != id);
    app.dash.anim.remove(&id);
    if app.dash.sel == Some(id) {
        app.dash.sel = None;
    }
}

/// Floating widget behind (`back`) or in front of the cards; also moves it to the end of its group.
fn layer(app: &mut App, id: u64, back: bool) {
    let ws = &mut board_mut(app).widgets;
    if let Some(i) = ws.iter().position(|v| v.id == id) {
        let mut v = ws.remove(i);
        v.back = back;
        ws.push(v);
    }
}

fn take_drops(app: &mut App, ctx: &egui::Context) {
    let files: Vec<std::path::PathBuf> = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect();
    if files.is_empty() {
        return;
    }
    let cell = match (app.dash.geo, ctx.input(|i| i.pointer.hover_pos())) {
        (Some((o, cw)), Some(pt)) => Some((((pt.x - o.x) / (cw + GAP)).floor().max(0.0) as i32, ((pt.y - o.y) / (ROW + GAP)).floor().max(0.0) as i32)),
        _ => None,
    };
    let mut links = Vec::new();
    let mut added = 0;
    for (n, f) in files.iter().enumerate() {
        if img::is_image(f) {
            if let Some(id) = import_path(app, f) {
                // wait for it to load so the widget gets the right shape
                if let Ok((w0, h0, px)) = img::decode(&img::path_of(&id), 2048) {
                    app.dash.imgs.slots.insert(id.clone(), Slot::Ready(Box::new(Pic::new(w0, h0, px))));
                }
                add_widget(app, "image", Some(&id), cell.map(|(x, y)| (x + n as i32, y + n as i32)));
                added += 1;
            }
        } else {
            let label = f.file_stem().or(f.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| f.to_string_lossy().to_string());
            links.push(Link { label, target: f.to_string_lossy().to_string() });
        }
    }
    if !links.is_empty() {
        let n = links.len() as i32;
        let id = add_widget(app, "shortcuts", None, cell);
        if let Some(v) = board_mut(app).widgets.iter_mut().find(|v| v.id == id) {
            v.list = links;
            v.w = (n * 3).clamp(3, 12);
        }
        settle(&mut board_mut(app).widgets, Some(id));
        added += 1;
    }
    if added > 0 {
        app.toast(if added == 1 { "Added to the board".to_string() } else { format!("Added {added} things to the board") });
    }
}

// ---------------------------------------------------------------- keys + undo

fn keys(app: &mut App, ctx: &egui::Context) {
    if ctx.memory(|m| m.focused().is_some()) || app.menu.is_some() {
        return;
    }
    if app.dash.library {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.dash.library = false;
        }
        return;
    }
    if !app.dash.edit {
        return;
    }
    let (esc, del, undo, redo, dup) = ctx.input(|i| {
        let c = i.modifiers.command;
        (
            i.key_pressed(egui::Key::Escape),
            i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
            c && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
            c && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
            c && i.key_pressed(egui::Key::D),
        )
    });
    if undo {
        undo_step(app);
    }
    if redo {
        redo_step(app);
    }
    if esc {
        if app.dash.sel.is_some() {
            app.dash.sel = None;
        } else {
            leave_edit(app);
        }
        return;
    }
    let Some(id) = app.dash.sel else { return };
    if del {
        remove(app, id);
        return;
    }
    if dup {
        duplicate(app, id);
        return;
    }
    let (dx, dy, shift) = ctx.input(|i| {
        let x = i.key_pressed(egui::Key::ArrowRight) as i32 - i.key_pressed(egui::Key::ArrowLeft) as i32;
        let y = i.key_pressed(egui::Key::ArrowDown) as i32 - i.key_pressed(egui::Key::ArrowUp) as i32;
        (x, y, i.modifiers.shift)
    });
    if dx != 0 || dy != 0 {
        let ws = &mut board_mut(app).widgets;
        if let Some(v) = ws.iter_mut().find(|v| v.id == id) {
            let min = kinds::spec(&v.kind).map_or((1, 1), |s| s.min);
            if shift {
                v.w = (v.w + dx).clamp(min.0.min(COLS - v.x), COLS - v.x);
                v.h = (v.h + dy).clamp(min.1, 60);
            } else {
                v.x = (v.x + dx).clamp(0, COLS - v.w);
                v.y = (v.y + dy).max(0);
            }
            if !v.free {
                settle(ws, Some(id));
            }
        }
    }
}

/// Records an undo step whenever the boards changed and nothing is mid-gesture (a drag or typing is one step).
fn checkpoint(app: &mut App, ctx: &egui::Context) {
    if app.dash.drag.is_some() || ctx.input(|i| i.pointer.any_down()) || ctx.memory(|m| m.focused().is_some()) {
        return;
    }
    let active = app.s.dash.active;
    let changed = app.dash.last.as_ref().map(|l| l.0 != app.s.dash.boards);
    match changed {
        None => app.dash.last = Some((app.s.dash.boards.clone(), active)),
        Some(true) => {
            if let Some(prev) = app.dash.last.replace((app.s.dash.boards.clone(), active)) {
                app.dash.hist.push(prev);
            }
            if app.dash.hist.len() > 80 {
                app.dash.hist.remove(0);
            }
            app.dash.fut.clear();
        }
        Some(false) => {
            if let Some(l) = &mut app.dash.last {
                l.1 = active;
            }
        }
    }
}

fn undo_step(app: &mut App) {
    if let Some(prev) = app.dash.hist.pop() {
        app.dash.fut.push((app.s.dash.boards.clone(), app.s.dash.active));
        restore(app, prev);
    }
}

fn redo_step(app: &mut App) {
    if let Some(next) = app.dash.fut.pop() {
        app.dash.hist.push((app.s.dash.boards.clone(), app.s.dash.active));
        restore(app, next);
    }
}

fn restore(app: &mut App, (boards, active): (Vec<Board>, usize)) {
    app.s.dash.boards = boards;
    app.s.dash.active = active.min(app.s.dash.boards.len().saturating_sub(1));
    app.dash.last = Some((app.s.dash.boards.clone(), app.s.dash.active));
    app.dash.drag = None;
    if let Some(id) = app.dash.sel {
        if !board(app).widgets.iter().any(|v| v.id == id) {
            app.dash.sel = None;
        }
    }
}

// ---------------------------------------------------------------- inspector (right panel)

fn inspector(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    ui.painter().rect_filled(r, 0.0, p.flyout);
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(1.0, r.height())), 0.0, p.flyout_border);
    let inner = Rect::from_min_max(pos2(r.left() + 1.0, r.top()), r.max);
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("dash-insp-c"));
    cui.set_clip_rect(inner.intersect(ui.clip_rect()));
    // swallow clicks so the grid below doesn't deselect
    cui.interact(inner, Id::new("dash-insp-bg"), Sense::click());
    egui::ScrollArea::vertical().id_salt("dash-insp").auto_shrink([false, false]).show(&mut cui, |ui| {
        let h = app.dash.insp_h.max(inner.height());
        let (area, _) = ui.allocate_exact_size(vec2(inner.width(), h), Sense::hover());
        let x0 = area.left() + 22.0;
        let wd = area.width() - 44.0;
        let y0 = area.top() + 18.0;
        let sel = app.dash.sel.filter(|id| board(app).widgets.iter().any(|v| v.id == *id));
        let end = match sel {
            Some(id) => widget_panel(app, ui, x0, wd, y0, id),
            None => board_panel(app, ui, x0, wd, y0),
        };
        app.dash.insp_h = end - area.top() + 28.0;
    });
}

pub fn label(ui: &Ui, p: &Palette, x: f32, y: f32, text: &str) {
    ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, text, font(12.0), p.text2);
}

pub fn heading(ui: &Ui, p: &Palette, x: f32, wd: f32, y: f32, text: &str) -> f32 {
    ui.painter().rect_filled(Rect::from_min_size(pos2(x, y), vec2(wd, 1.0)), 0.0, p.divider);
    ui.painter().text(pos2(x, y + 22.0), Align2::LEFT_CENTER, text, semi(13.0), p.text);
    y + 42.0
}

/// A label over a full-width dropdown (for widget extras). Draws in the top 52 px of `r`.
pub fn row_combo(app: &mut App, ui: &mut Ui, r: Rect, title: &str, id: &str, value: &str, items: Vec<MenuItem>) {
    let p = app.pal.clone();
    label(ui, &p, r.left(), r.top() + 8.0, title);
    let br = Rect::from_min_size(pos2(r.left(), r.top() + 18.0), vec2(r.width(), 32.0));
    if w::combo_box(ui, &p, br, Id::new(("dcombo", id)), value, true).clicked() {
        app.open_menu(ui.ctx(), br.left_bottom() + vec2(0.0, 4.0), items);
    }
}

pub fn slider(ui: &mut Ui, p: &Palette, r: Rect, id: Id, v: &mut f32, lo: f32, hi: f32) -> bool {
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(r.left() + 10.0, r.center().y - 2.0), pos2(r.right() - 10.0, r.center().y + 2.0));
    let mut changed = false;
    if resp.is_pointer_button_down_on() || resp.dragged() {
        if let Some(pt) = resp.interact_pointer_pos() {
            let t = ((pt.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let nv = lo + t * (hi - lo);
            if (nv - *v).abs() > 1e-4 {
                *v = nv;
                changed = true;
            }
        }
    }
    let t = ((*v - lo) / (hi - lo)).clamp(0.0, 1.0);
    let tx = track.left() + t * track.width();
    ui.painter().rect_filled(track, w::r(2), p.control_border_bottom);
    ui.painter().rect_filled(Rect::from_min_max(track.min, pos2(tx, track.bottom())), w::r(2), p.accent);
    let c = pos2(tx, track.center().y);
    ui.painter().circle_filled(c, 10.0, if p.dark { p.g(0x45) } else { Color32::WHITE });
    ui.painter().circle_stroke(c, 10.0, Stroke::new(1.0, p.control_border));
    ui.painter().circle_filled(c, if resp.hovered() || resp.dragged() { 7.0 } else { 5.5 }, p.accent);
    changed
}

/// The selected widget's own settings (its Opt list and extra panel), under a "Widget" heading. Returns the new y.
pub fn widget_options(app: &mut App, ui: &mut Ui, x0: f32, wd: f32, mut y: f32, v: &mut Widget) -> f32 {
    let p = app.pal.clone();
    let Some(spec) = kinds::spec(&v.kind) else { return y };
    if let Some(pick) = app.take_pick("dopt:") {
        let rest = &pick[5..];
        if let Some((k, j)) = rest.rsplit_once(':') {
            if let Ok(j) = j.parse::<u64>() {
                v.set(k, j);
            }
        }
    }
    if !spec.opts.is_empty() || spec.extra.is_some() {
        y = heading(ui, &p, x0, wd, y, "Widget");
    }
    for o in spec.opts {
        match o {
            kinds::Opt::Toggle(k, l, d) => {
                ui.painter().text(pos2(x0, y + 16.0), Align2::LEFT_CENTER, *l, font(13.0), p.text);
                let mut on = v.b(k, *d);
                if w::toggle(ui, &p, Rect::from_min_size(pos2(x0 + wd - 44.0, y), vec2(44.0, 32.0)), Id::new(("dopt-t", *k)), &mut on).clicked() {
                    v.set(k, on);
                }
                y += 40.0;
            }
            kinds::Opt::Choice(k, l, choices, d) => {
                label(ui, &p, x0, y + 8.0, l);
                let cur = v.i(k, *d).min(choices.len() - 1);
                let r = Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0));
                if choices.len() <= 4 {
                    if let Some(j) = cards::segmented(ui, &p, r, Id::new(("dopt-c", *k)), choices, cur) {
                        v.set(k, j as u64);
                    }
                } else if w::combo_box(ui, &p, r, Id::new(("dopt-cb", *k)), choices[cur], true).clicked() {
                    let items = choices.iter().enumerate().map(|(j, c)| MenuItem::check(w::sid(format!("dopt:{k}:{j}")), *c, j == cur)).collect();
                    app.open_menu(ui.ctx(), r.left_bottom() + vec2(0.0, 4.0), items);
                }
                y += 60.0;
            }
            kinds::Opt::Slider(k, l, lo, hi, d) => {
                let mut val = v.n(k, *d);
                label(ui, &p, x0, y + 8.0, l);
                ui.painter().text(pos2(x0 + wd, y + 8.0), Align2::RIGHT_CENTER, format!("{val:.0}"), font(12.0), p.text);
                if slider(ui, &p, Rect::from_min_size(pos2(x0 - 6.0, y + 16.0), vec2(wd + 12.0, 30.0)), Id::new(("dopt-s", *k)), &mut val, *lo, *hi) {
                    v.set(k, val.round() as f64);
                }
                y += 54.0;
            }
            kinds::Opt::Text(k, l, _) => {
                label(ui, &p, x0, y + 8.0, l);
                let mut s = v.s(k).to_string();
                let r = Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0));
                let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(r));
                w::text_box(&mut cui, &p, r, Id::new(("dopt-x", *k)), &mut s, "", None);
                if s != v.s(k) {
                    v.set(k, s);
                }
                y += 60.0;
            }
        }
    }
    if let Some(extra) = spec.extra {
        let er = Rect::from_min_size(pos2(x0, y), vec2(wd, 900.0));
        let mut eui = ui.new_child(egui::UiBuilder::new().max_rect(er).id_salt(("dextra", v.id)));
        let used = extra(app, &mut eui, er, v);
        y += used + 10.0;
    }
    y
}

/// The accent swatches (the first is the theme's). Returns the new y.
pub fn accent_row(ui: &mut Ui, p: &Palette, x0: f32, wd: f32, y: f32, v: &mut Widget) -> f32 {
    label(ui, p, x0, y + 8.0, "Accent");
    let s = 26.0;
    let gap = ((wd - 9.0 * s) / 8.0).max(2.0);
    for k in 0..9 {
        let c = pos2(x0 + s / 2.0 + k as f32 * (s + gap), y + 34.0);
        let col = if k == 0 { p.accent } else { Color32::from_rgb(ACCENTS[k - 1][0], ACCENTS[k - 1][1], ACCENTS[k - 1][2]) };
        let on = if k == 0 { v.accent.is_none() } else { v.accent == Some(ACCENTS[k - 1]) };
        let resp = ui.interact(Rect::from_center_size(c, vec2(s, s)), Id::new(("dacc", k)), Sense::click());
        if on {
            ui.painter().circle_stroke(c, s / 2.0, Stroke::new(2.0, p.text));
        }
        ui.painter().circle_filled(c, if on { s / 2.0 - 4.0 } else if resp.hovered() { s / 2.0 - 1.0 } else { s / 2.0 - 2.0 }, col);
        if k == 0 {
            ui.painter().text(c, Align2::CENTER_CENTER, "\u{E790}", icon(11.0), ink(col));
        }
        if resp.clicked() {
            v.accent = if k == 0 { None } else { Some(ACCENTS[k - 1]) };
        }
        if k == 0 {
            resp.on_hover_text("Theme accent");
        }
    }
    y + 60.0
}

fn widget_panel(app: &mut App, ui: &mut Ui, x0: f32, wd: f32, mut y: f32, id: u64) -> f32 {
    let p = app.pal.clone();
    let Some(i) = board(app).widgets.iter().position(|v| v.id == id) else { return y };
    let mut v = board(app).widgets[i].clone();
    let before = v.clone();
    let Some(spec) = kinds::spec(&v.kind) else { return y };

    // header
    cards::badge(ui.painter(), pos2(x0 + 18.0, y + 18.0), 18.0, spec.glyph, spec.hue);
    ui.painter().text(pos2(x0 + 46.0, y + 9.0), Align2::LEFT_CENTER, spec.name, semi(16.0), p.text);
    let mut job = egui::text::LayoutJob::simple(spec.desc.to_string(), font(12.0), p.text2, wd - 80.0);
    job.wrap.max_rows = 2;
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(x0 + 46.0, y + 20.0), g, p.text2);
    let close = Rect::from_min_size(pos2(x0 + wd - 30.0, y - 2.0), vec2(30.0, 30.0));
    if cards::tool_button(ui, &p, close, Id::new("dinsp-close"), glyph::DISMISS, "Board settings") {
        app.dash.sel = None;
        return y;
    }
    y += 58.0;

    y = widget_options(app, ui, x0, wd, y, &mut v);

    // look
    y = heading(ui, &p, x0, wd, y + 4.0, "Look");
    label(ui, &p, x0, y + 8.0, "Card");
    if let Some(j) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0)), Id::new("dlook-card"), &["Board", "Solid", "Glass", "None"], v.style.min(3) as usize) {
        v.style = j as u8;
    }
    y += 60.0;
    y = accent_row(ui, &p, x0, wd, y, &mut v);

    // placement
    y = heading(ui, &p, x0, wd, y, "Placement");
    ui.painter().text(pos2(x0, y + 9.0), Align2::LEFT_CENTER, "Float freely", font(13.0), p.text);
    ui.painter().text(pos2(x0, y + 27.0), Align2::LEFT_CENTER, "Sits anywhere, even over other widgets", font(11.0), p.text3);
    let mut free = v.free;
    if w::toggle(ui, &p, Rect::from_min_size(pos2(x0 + wd - 44.0, y + 2.0), vec2(44.0, 32.0)), Id::new("dfree"), &mut free).clicked() {
        v.free = free;
    }
    y += 46.0;
    if v.free {
        if let Some(j) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x0, y), vec2(wd, 32.0)), Id::new("dlayer"), &["Behind cards", "In front"], if v.back { 0 } else { 1 }) {
            v.back = j == 0;
        }
        y += 42.0;
    }
    ui.painter().text(pos2(x0, y + 8.0), Align2::LEFT_CENTER, format!("{} \u{00D7} {} cells \u{00B7} arrows move, Shift+arrows resize", v.w, v.h), font(11.0), p.text3);
    y += 26.0;
    let bw = (wd - 8.0) / 2.0;
    let mut act = None;
    if cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(x0, y), vec2(bw, 32.0)), Id::new("dinsp-dup"), glyph::COPY, "Duplicate", false) {
        act = Some(false);
    }
    if cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(x0 + bw + 8.0, y), vec2(bw, 32.0)), Id::new("dinsp-del"), glyph::DELETE, "Remove", false) {
        act = Some(true);
    }
    y += 40.0;

    if v != before {
        let unfloat = before.free && !v.free;
        let ws = &mut board_mut(app).widgets;
        if let Some(slot) = ws.iter_mut().find(|x| x.id == id) {
            *slot = v;
        }
        if unfloat {
            settle(ws, Some(id));
        }
    }
    match act {
        Some(false) => duplicate(app, id),
        Some(true) => remove(app, id),
        None => {}
    }
    y
}

fn ink(c: Color32) -> Color32 {
    kinds::ink_on(c)
}

fn board_panel(app: &mut App, ui: &mut Ui, x0: f32, wd: f32, mut y: f32) -> f32 {
    let p = app.pal.clone();
    ui.painter().text(pos2(x0, y + 9.0), Align2::LEFT_CENTER, "Board", semi(16.0), p.text);
    ui.painter().text(pos2(x0, y + 30.0), Align2::LEFT_CENTER, "Click a widget to change it", font(12.0), p.text2);
    y += 52.0;
    label(ui, &p, x0, y + 8.0, "Name");
    let mut name = board(app).name.clone();
    let nr = Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(nr));
    w::text_box(&mut cui, &p, nr, Id::new("dboard-name"), &mut name, "Board name", None);
    if name != board(app).name && !name.trim().is_empty() {
        board_mut(app).name = name.chars().take(40).collect();
    }
    y += 60.0;
    label(ui, &p, x0, y + 8.0, "Cards");
    let cur = if board(app).cards == 2 { 1 } else { 0 };
    if let Some(j) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0)), Id::new("dboard-cards"), &["Solid", "Glass"], cur) {
        board_mut(app).cards = if j == 1 { 2 } else { 1 };
    }
    y += 64.0;

    y = heading(ui, &p, x0, wd, y, "Background");
    let bg = board(app).bg.clone();
    if !bg.image.is_empty() {
        let pr = Rect::from_min_size(pos2(x0, y), vec2(wd, (wd * 0.5).round()));
        ui.painter().rect_filled(pr, w::r(6), p.control);
        if let Some((tid, size)) = image_tex(app, &ui.ctx().clone(), &bg.image, wd * 1.5) {
            let (_, uv) = kinds::fit_rect(pr, size, 0);
            egui::Image::new(egui::load::SizedTexture::new(tid, size)).uv(uv).corner_radius(6).paint_at(ui, pr);
        }
        y = pr.bottom() + 10.0;
    }
    let bw = (wd - 8.0) / 2.0;
    let choose = Rect::from_min_size(pos2(x0, y), vec2(if bg.image.is_empty() { wd } else { bw }, 32.0));
    if cards::icon_text_button(ui, &p, choose, Id::new("dbg-choose"), glyph::IMPORT, if bg.image.is_empty() { "Choose a picture..." } else { "Change..." }, bg.image.is_empty()) {
        if let Some(id) = import_dialog(app) {
            board_mut(app).bg.image = id;
        }
    }
    if !bg.image.is_empty() && cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(x0 + bw + 8.0, y), vec2(bw, 32.0)), Id::new("dbg-remove"), glyph::DISMISS, "Remove", false) {
        board_mut(app).bg.image.clear();
    }
    y += 42.0;
    let (gh, pick) = picture_grid(app, ui, x0, y, wd, &bg.image);
    if let Some(id) = pick {
        board_mut(app).bg.image = id;
    }
    y += gh;
    if !bg.image.is_empty() {
        label(ui, &p, x0, y + 8.0, "Fit");
        if let Some(j) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0)), Id::new("dbg-fit"), &["Fill", "Fit", "Tile"], bg.fit.min(2) as usize) {
            board_mut(app).bg.fit = j as u8;
        }
        y += 60.0;
        label(ui, &p, x0, y + 8.0, "Blur");
        if let Some(j) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x0, y + 18.0), vec2(wd, 32.0)), Id::new("dbg-blur"), &["Off", "Soft", "Strong"], bg.blur.min(2) as usize) {
            board_mut(app).bg.blur = j as u8;
        }
        y += 60.0;
        let mut dim = bg.dim * 100.0;
        label(ui, &p, x0, y + 8.0, "Dim");
        ui.painter().text(pos2(x0 + wd, y + 8.0), Align2::RIGHT_CENTER, format!("{dim:.0}%"), font(12.0), p.text);
        if slider(ui, &p, Rect::from_min_size(pos2(x0 - 6.0, y + 16.0), vec2(wd + 12.0, 30.0)), Id::new("dbg-dim"), &mut dim, 0.0, 85.0) {
            board_mut(app).bg.dim = dim.round() / 100.0;
        }
        y += 56.0;
    }

    y = heading(ui, &p, x0, wd, y, "Layout");
    let mut act = 0;
    if cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(x0, y), vec2(bw, 32.0)), Id::new("dboard-tidy"), "\u{E8CB}", "Tidy up", false) {
        act = 1;
    }
    if cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(x0 + bw + 8.0, y), vec2(bw, 32.0)), Id::new("dboard-dup"), glyph::COPY, "Duplicate", false) {
        act = 2;
    }
    y += 40.0;
    let many = app.s.dash.boards.len() > 1;
    if many && cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(x0, y), vec2(wd, 32.0)), Id::new("dboard-del"), glyph::DELETE, "Delete this board", false) {
        act = 3;
    }
    if many {
        y += 40.0;
    }
    let mut job = egui::text::LayoutJob::simple("Changes save by themselves. Ctrl+Z undoes, Esc finishes.".to_string(), font(11.0), p.text3, wd);
    job.wrap.max_rows = 3;
    let g = ui.painter().layout_job(job);
    let gh = g.size().y;
    ui.painter().galley(pos2(x0, y + 4.0), g, p.text3);
    y += gh + 8.0;
    match act {
        1 => compact(&mut board_mut(app).widgets),
        2 => duplicate_board(app, app.s.dash.active),
        3 => delete_board(app, app.s.dash.active),
        _ => {}
    }
    y
}

/// Thumbnails of every imported picture, 4 per row; returns (height used, the one clicked).
fn picture_grid(app: &mut App, ui: &mut Ui, x0: f32, y: f32, wd: f32, current: &str) -> (f32, Option<String>) {
    let p = app.pal.clone();
    let all = gallery(app);
    if all.is_empty() {
        return (0.0, None);
    }
    let ctx = ui.ctx().clone();
    let s = (wd - 3.0 * 6.0) / 4.0;
    let mut pick = None;
    for (i, id) in all.iter().take(16).enumerate() {
        let tr = Rect::from_min_size(pos2(x0 + (i % 4) as f32 * (s + 6.0), y + (i / 4) as f32 * (s + 6.0)), vec2(s, s));
        let resp = ui.interact(tr, Id::new(("dpic", i)), Sense::click());
        ui.painter().rect_filled(tr, w::r(4), p.control);
        if let Some((tid, size)) = image_tex(app, &ctx, id, s * 2.0) {
            let (_, uv) = kinds::fit_rect(tr, size, 0);
            egui::Image::new(egui::load::SizedTexture::new(tid, size)).uv(uv).corner_radius(4).paint_at(ui, tr);
        }
        let on = current == id;
        if on || resp.hovered() {
            ui.painter().rect_stroke(tr, w::r(4), Stroke::new(if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.text3 }), StrokeKind::Inside);
        }
        if resp.clicked() {
            pick = Some(id.clone());
        }
    }
    let rows = all.len().min(16).div_ceil(4);
    (rows as f32 * (s + 6.0) + 6.0, pick)
}

// ---------------------------------------------------------------- widget library

pub fn library(app: &mut App, ctx: &egui::Context, content: Rect) {
    let p = app.pal.clone();
    let t = ease(ctx.animate_bool_with_time(Id::new("dash-lib-t"), true, 0.16));
    let first = !app.dash.lib_opened;
    app.dash.lib_opened = true;
    egui::Area::new(Id::new("dash-lib-smoke")).fade_in(false).order(egui::Order::Foreground).fixed_pos(content.min).show(ctx, |ui| {
        ui.set_min_size(content.size());
        ui.painter().rect_filled(content, 0.0, Color32::from_black_alpha(((if p.dark { 150.0 } else { 90.0 }) * t) as u8));
        if ui.interact(content, Id::new("dash-lib-out"), Sense::click()).clicked() {
            app.dash.library = false;
        }
    });
    let size = vec2((content.width() - 48.0).min(1080.0), (content.height() - 40.0).min(760.0));
    let pr = Rect::from_center_size(content.center() + vec2(0.0, 12.0 * (1.0 - t)), size);
    egui::Area::new(Id::new("dash-lib")).fade_in(false).order(egui::Order::Tooltip).fixed_pos(pr.min).show(ctx, |ui| {
        ui.set_min_size(pr.size());
        ui.multiply_opacity(t);
        lib_body(app, ui, pr, first);
    });
}

fn lib_body(app: &mut App, ui: &mut Ui, pr: Rect, first: bool) {
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    for k in 1..=6 {
        ui.painter().rect_filled(pr.expand(k as f32 * 2.0).translate(vec2(0.0, k as f32 * 1.5)), w::r(10 + k * 2), Color32::from_black_alpha(10));
    }
    ui.painter().rect_filled(pr, w::r(10), if p.dark { p.g(0x26) } else { p.g(0xF7) });
    ui.painter().rect_stroke(pr, w::r(10), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
    ui.interact(pr, Id::new("dash-lib-panel"), Sense::click());

    // header
    let ovl = app.dash.lib_target;
    ui.painter().text(pos2(pr.left() + 26.0, pr.top() + 34.0), Align2::LEFT_CENTER, if ovl { "Add an overlay" } else { "Add widgets" }, semi(20.0), p.text);
    let close = Rect::from_min_size(pos2(pr.right() - 48.0, pr.top() + 18.0), vec2(32.0, 32.0));
    if cards::tool_button(ui, &p, close, Id::new("dash-lib-close"), glyph::DISMISS, "Close (Esc)") {
        app.dash.library = false;
    }
    let sr = Rect::from_min_size(pos2(close.left() - 12.0 - 280.0, pr.top() + 18.0), vec2(280.0, 32.0));
    let sid = Id::new("dash-lib-q");
    if first {
        ui.memory_mut(|m| m.request_focus(sid));
    }
    let mut q = app.dash.lib_q.clone();
    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(sr));
    w::text_box(&mut sui, &p, sr, sid, &mut q, "Search widgets", Some(glyph::SEARCH));
    app.dash.lib_q = q.clone();
    let q = q.trim().to_lowercase();

    // categories
    let cats: Vec<&str> = CATS_PLUS.to_vec();
    let mut y = pr.top() + 70.0;
    let rail = 188.0;
    for (k, c) in cats.iter().enumerate() {
        let i = CAT_IDX[k];
        if ovl && i == PICS {
            continue;
        }
        let r = Rect::from_min_size(pos2(pr.left() + 14.0, y), vec2(rail - 18.0, 36.0));
        let resp = ui.interact(r, Id::new(("dlcat", i)), Sense::click());
        let on = q.is_empty() && app.dash.lib_cat == i;
        if on {
            ui.painter().rect_filled(r, w::r(5), p.hover);
            ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 2.0, r.center().y), vec2(3.0, 16.0)), w::r(2), p.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, w::r(5), p.hover.gamma_multiply(0.6));
        }
        ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::CENTER_CENTER, CAT_GLYPHS[k], icon(13.0), if on { p.accent } else { p.text2 });
        ui.painter().text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, *c, if on { semi(14.0) } else { font(14.0) }, p.text);
        let n = if i == PICS { gallery(app).len() } else { spec_count(i, ovl) };
        if n > 0 {
            ui.painter().text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, n.to_string(), font(12.0), p.text3);
        }
        if resp.clicked() {
            app.dash.lib_cat = i;
            app.dash.lib_q.clear();
        }
        y += 38.0;
    }
    ui.painter().rect_filled(Rect::from_min_size(pos2(pr.left() + rail, pr.top() + 66.0), vec2(1.0, pr.height() - 82.0)), 0.0, p.divider);

    // cards
    let area = Rect::from_min_max(pos2(pr.left() + rail + 20.0, pr.top() + 66.0), pos2(pr.right() - 6.0, pr.bottom() - 8.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt("dlib-c"));
    cui.set_clip_rect(area);
    let cat = app.dash.lib_cat;
    let pictures = q.is_empty() && cat == PICS && !ovl;
    egui::ScrollArea::vertical().id_salt(("dlib-s", cat)).auto_shrink([false, false]).show(&mut cui, |ui| {
        let h = app.dash.lib_h.max(area.height());
        let (r, _) = ui.allocate_exact_size(vec2(area.width() - 14.0, h), Sense::hover());
        let gap = 14.0;
        let cols = ((r.width() + gap) / (230.0 + gap)).floor().max(1.0) as usize;
        let cw = (r.width() - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = 232.0;
        let mut n = 0usize;
        let slot = |n: usize| Rect::from_min_size(pos2(r.left() + (n % cols) as f32 * (cw + gap), r.top() + 4.0 + (n / cols) as f32 * (ch + gap)), vec2(cw, ch));
        if pictures {
            let dz = slot(0);
            if cards::drop_zone(ui, &p, dz, Id::new("dlib-import"), "Import a picture", "or drop one on the board", glyph::IMPORT, false).clicked() {
                if let Some(id) = import_dialog(app) {
                    add_widget(app, "image", Some(&id), None);
                }
            }
            n = 1;
            for id in gallery(app) {
                let cr = slot(n);
                n += 1;
                let resp = ui.interact(cr, Id::new(("dlib-pic", &id)), Sense::click());
                ui.painter().rect_filled(cr, w::r(8), p.control);
                if let Some((tid, size)) = image_tex(app, &ctx, &id, cw * 1.2) {
                    let (_, uv) = kinds::fit_rect(cr, size, 0);
                    egui::Image::new(egui::load::SizedTexture::new(tid, size)).uv(uv).corner_radius(8).paint_at(ui, cr);
                }
                let bgb = Rect::from_min_size(pos2(cr.left() + 10.0, cr.bottom() - 42.0), vec2(124.0, 32.0));
                if resp.hovered() || ui.rect_contains_pointer(bgb) {
                    ui.painter().rect_stroke(cr, w::r(8), Stroke::new(2.0, p.accent), StrokeKind::Inside);
                    if cards::icon_text_button(ui, &p, bgb, Id::new(("dlib-bg", &id)), "\u{E7F4}", "Background", false) {
                        board_mut(app).bg.image = id.clone();
                        app.dash.library = false;
                        app.dash.edit = true;
                        app.dash.sel = None;
                        continue;
                    }
                }
                if resp.clicked() && !ui.rect_contains_pointer(bgb) {
                    add_widget(app, "image", Some(&id), None);
                }
            }
        } else {
            for (si, s) in SPECS.iter().enumerate() {
                let hit_q = !q.is_empty() && (s.name.to_lowercase().contains(&q) || s.desc.to_lowercase().contains(&q));
                if !(hit_q || (q.is_empty() && (cat == 0 || s.cat == cat))) || (ovl && crate::ui::overlays::NOT_KINDS.contains(&s.id)) {
                    continue;
                }
                let cr = slot(n);
                n += 1;
                if lib_card(app, ui, cr, si) {
                    if ovl {
                        crate::ui::overlays::add(app, s.id);
                    } else {
                        add_widget(app, s.id, None, None);
                    }
                }
            }
            if n == 0 {
                ui.painter().text(pos2(r.center().x, r.top() + 80.0), Align2::CENTER_CENTER, "No widget matches that", font(14.0), p.text2);
            }
        }
        let rows = n.div_ceil(cols).max(1);
        app.dash.lib_h = rows as f32 * (ch + gap) + 8.0;
    });
}

/// The library's rail: Health sits with the other kinds, Pictures (index PICS) last.
const CATS_PLUS: [&str; 8] = [CATS[0], CATS[1], CATS[2], CATS[6], CATS[3], CATS[4], CATS[5], "Pictures"];
const CAT_IDX: [usize; 8] = [0, 1, 2, 6, 3, 4, 5, PICS];
const CAT_GLYPHS: [&str; 8] = ["\u{F0E2}", "\u{E917}", "\u{E950}", crate::ui::fitness::GLYPH, "\u{E8A9}", "\u{E90F}", "\u{E790}", "\u{EB9F}"];
const PICS: usize = 7;

fn spec_count(cat: usize, ovl: bool) -> usize {
    SPECS.iter().filter(|s| (cat == 0 || s.cat == cat) && !(ovl && crate::ui::overlays::NOT_KINDS.contains(&s.id))).count()
}

use kinds::{CATS, SPECS};

/// One card in the library: a live preview of the widget, its name and what it does. Returns clicked.
fn lib_card(app: &mut App, ui: &mut Ui, cr: Rect, si: usize) -> bool {
    let p = app.pal.clone();
    let s = &SPECS[si];
    let hovered = ui.rect_contains_pointer(cr) && ui.clip_rect().contains(ui.ctx().pointer_hover_pos().unwrap_or_default());
    let hov = ui.ctx().animate_bool_with_time(Id::new(("dlib-h", si)), hovered, 0.12);
    ui.painter().rect_filled(cr, w::r(8), p.card);
    ui.painter().rect_stroke(cr, w::r(8), Stroke::new(1.0, if hov > 0.0 { crate::theme::mix(p.card_border, p.accent, hov) } else { p.card_border }), StrokeKind::Inside);
    // the stage: a strip of page background with the widget on it
    let stage = Rect::from_min_size(cr.min + vec2(1.0, 1.0), vec2(cr.width() - 2.0, 146.0));
    ui.painter().rect_filled(stage, egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, p.window);
    cards::glow(ui.painter(), stage, pos2(stage.right() - 30.0, stage.top() + 20.0), 160.0, s.hue, 0.10 + 0.08 * hov);
    let mut v = kinds::make(s.id, 0);
    if s.id == "image" {
        v.set("image", "demo:aurora");
    }
    let pad = 14.0;
    let inner = stage.shrink(pad);
    let sc = 0.8;
    let vsize = if s.size.1 <= 2 { vec2(inner.width(), 62.0) / sc } else { inner.size() / sc };
    let target = Rect::from_center_size(inner.center() + vec2(0.0, -3.0 * hov), vsize * sc);
    let vr = Rect::from_min_size(target.min, vsize);
    let tf = egui::emath::TSTransform::new(target.min.to_vec2() * (1.0 - sc), sc);
    let vis = target.intersect(ui.clip_rect()).intersect(stage);
    let style = if v.style == 0 { 1 } else { v.style };
    ui.with_visual_transform(tf, |ui| {
        ui.set_clip_rect(tf.inverse() * vis);
        card_bg(app, ui, vr, style, &p);
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(vr).id_salt(("dlib-pv", si)));
        cui.set_clip_rect(tf.inverse() * vis);
        let cx = Cx { p: &p, live: false, preview: true, acc: p.accent, id: Id::new(("dlp", si)) };
        (s.draw)(app, &mut cui, vr, &mut v, &cx);
    });
    // name + blurb
    cards::badge(ui.painter(), pos2(cr.left() + 24.0, stage.bottom() + 26.0), 13.0, s.glyph, s.hue);
    ui.painter().text(pos2(cr.left() + 44.0, stage.bottom() + 26.0), Align2::LEFT_CENTER, s.name, semi(14.0), p.text);
    let mut job = egui::text::LayoutJob::simple(s.desc.to_string(), font(12.0), p.text2, cr.width() - 28.0);
    job.wrap.max_rows = 2;
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(cr.left() + 14.0, stage.bottom() + 44.0), g, p.text2);
    if hov > 0.0 {
        let c = pos2(cr.right() - 22.0, stage.bottom() + 26.0);
        ui.painter().circle_filled(c, 13.0, p.accent.gamma_multiply(hov));
        ui.painter().text(c, Align2::CENTER_CENTER, glyph::ADD, icon(11.0), p.on_accent.gamma_multiply(hov));
    }
    // last, so it sits above anything the preview registered
    ui.interact(cr, Id::new(("dlib-card", si)), Sense::click()).clicked()
}

// ---------------------------------------------------------------- pictures

impl Pic {
    fn new(w: usize, h: usize, px: Vec<u8>) -> Pic {
        let levels = img::mips(w, h, px, 8);
        let n = levels.len();
        Pic { w, h, levels, tex: vec![None; n], blur: [None, None, None] }
    }
}

fn pump_images(app: &mut App) {
    let done: Vec<_> = std::mem::take(&mut *app.dash.imgs.inbox.lock().unwrap());
    for (id, res) in done {
        let slot = match res {
            Ok((w0, h0, px)) => Slot::Ready(Box::new(Pic::new(w0, h0, px))),
            Err(e) => {
                crate::log(&format!("dashboard picture {id}: {e}"));
                Slot::Failed
            }
        };
        app.dash.imgs.slots.insert(id, slot);
    }
}

fn request(app: &mut App, ctx: &egui::Context, id: &str) {
    if app.dash.imgs.slots.contains_key(id) {
        return;
    }
    if let Some((w0, h0, px)) = demo_image(id) {
        app.dash.imgs.slots.insert(id.to_string(), Slot::Ready(Box::new(Pic::new(w0, h0, px))));
        return;
    }
    app.dash.imgs.slots.insert(id.to_string(), Slot::Loading);
    let inbox = app.dash.imgs.inbox.clone();
    let ctx = ctx.clone();
    let id = id.to_string();
    std::thread::spawn(move || {
        let r = img::decode(&img::path_of(&id), 2048);
        inbox.lock().unwrap().push((id, r));
        ctx.request_repaint();
    });
}

/// The picture's texture at a size close to `want` points (smallest mip level that is still big enough), and its
/// full size. None while it loads or if it's missing.
pub fn image_tex(app: &mut App, ctx: &egui::Context, id: &str, want: f32) -> Option<(egui::TextureId, Vec2)> {
    request(app, ctx, id);
    let want = (want * ctx.pixels_per_point()).max(1.0) as usize;
    let Some(Slot::Ready(pic)) = app.dash.imgs.slots.get_mut(id) else { return None };
    let mut k = 0;
    for (i, (lw, lh, _)) in pic.levels.iter().enumerate() {
        if (*lw).max(*lh) >= want {
            k = i;
        }
    }
    let levels = &pic.levels;
    let tex = pic.tex[k].get_or_insert_with(|| {
        let (lw, lh, px) = &levels[k];
        ctx.load_texture(format!("dash-{id}-{k}"), egui::ColorImage::from_rgba_unmultiplied([*lw, *lh], px), egui::TextureOptions::LINEAR)
    });
    Some((tex.id(), vec2(pic.w as f32, pic.h as f32)))
}

/// A blurred copy: a small mip level softened, stretched back up with bilinear filtering.
fn blur_tex(app: &mut App, ctx: &egui::Context, id: &str, strength: u8) -> Option<(egui::TextureId, Vec2)> {
    request(app, ctx, id);
    let Some(Slot::Ready(pic)) = app.dash.imgs.slots.get_mut(id) else { return None };
    let s = (strength as usize).clamp(1, 2);
    let target = if s == 1 { 220 } else { 90 };
    let mut k = 0;
    for (i, (lw, lh, _)) in pic.levels.iter().enumerate() {
        if (*lw).max(*lh) >= target {
            k = i;
        }
    }
    let levels = &pic.levels;
    let tex = pic.blur[s].get_or_insert_with(|| {
        let (lw, lh, px) = &levels[k];
        let soft = img::soften(*lw, *lh, px, if s == 1 { 2 } else { 3 });
        ctx.load_texture(format!("dash-{id}-blur{s}"), egui::ColorImage::from_rgba_unmultiplied([*lw, *lh], &soft), egui::TextureOptions::LINEAR)
    });
    Some((tex.id(), vec2(pic.w as f32, pic.h as f32)))
}

fn image_size(app: &App, id: &str) -> Option<(f32, f32)> {
    match app.dash.imgs.slots.get(id) {
        Some(Slot::Ready(pic)) => Some((pic.w as f32, pic.h as f32)),
        _ => demo_image_size(id),
    }
}

pub fn image_failed(app: &App, id: &str) -> bool {
    matches!(app.dash.imgs.slots.get(id), Some(Slot::Failed))
}

/// Every imported picture, newest first (re-listed every few seconds).
pub fn gallery(app: &mut App) -> Vec<String> {
    if app.dash.imgs.gallery_at.is_none_or(|t| app.now - t > 5.0) {
        let mut g = img::all();
        if app.cli.demo {
            for d in ["demo:aurora", "demo:dunes", "demo:bloom"] {
                g.push(d.to_string());
            }
        }
        app.dash.imgs.gallery = g;
        app.dash.imgs.gallery_at = Some(app.now);
    }
    app.dash.imgs.gallery.clone()
}

/// File picker -> copied into the images folder. Returns the picture's id.
pub fn import_dialog(app: &mut App) -> Option<String> {
    if app.cli.shot.is_some() {
        return None;
    }
    let f = rfd::FileDialog::new().set_title("Choose a picture").add_filter("Pictures", &img::EXTS).pick_file()?;
    import_path(app, &f)
}

fn import_path(app: &mut App, f: &std::path::Path) -> Option<String> {
    match img::import(f) {
        Ok(id) => {
            app.dash.imgs.gallery_at = None;
            Some(id)
        }
        Err(e) => {
            app.toast(e);
            None
        }
    }
}

fn demo_image_size(id: &str) -> Option<(f32, f32)> {
    id.starts_with("demo:").then_some((1280.0, 800.0))
}

/// Built-in pictures for screenshots and the library preview (no files needed).
fn demo_image(id: &str) -> Option<(usize, usize, Vec<u8>)> {
    let kind = match id {
        "demo:aurora" => 0,
        "demo:dunes" => 1,
        "demo:bloom" => 2,
        _ => return None,
    };
    let (w0, h0) = (1280usize, 800usize);
    let mut px = vec![255u8; w0 * h0 * 4];
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    for y in 0..h0 {
        for x in 0..w0 {
            let (u, v) = (x as f32 / w0 as f32, y as f32 / h0 as f32);
            let c = match kind {
                0 => {
                    // night sky, two aurora ribbons, a dark ridge
                    let mut c = mix([0.02, 0.03, 0.09], [0.04, 0.10, 0.18], v);
                    let b1 = (-((v - 0.30 - 0.07 * (u * 7.0).sin() - 0.04 * (u * 17.0 + 1.0).sin()).powi(2) / 0.0035)).exp();
                    let b2 = (-((v - 0.46 - 0.06 * (u * 5.0 + 2.0).sin()).powi(2) / 0.008)).exp() * 0.55;
                    let fade = (1.0 - (u - 0.5).abs() * 0.8).max(0.0);
                    c = [c[0] + (0.10 * b1 + 0.45 * b2) * fade, c[1] + (0.85 * b1 + 0.25 * b2) * fade, c[2] + (0.55 * b1 + 0.85 * b2) * fade];
                    let hsh = ((x as u32).wrapping_mul(73856093) ^ (y as u32).wrapping_mul(19349663)) % 1500;
                    if hsh == 0 && v < 0.7 {
                        c = [0.9, 0.92, 1.0];
                    }
                    let ridge = 0.78 + 0.05 * (u * 9.0).sin() + 0.03 * (u * 23.0).sin();
                    if v > ridge {
                        c = mix([0.02, 0.03, 0.05], [0.01, 0.01, 0.02], (v - ridge) * 4.0);
                    }
                    c
                }
                1 => {
                    // warm dusk over layered dunes
                    let mut c = mix([0.98, 0.72, 0.45], [0.55, 0.36, 0.55], (0.55 - v).max(0.0) * 1.8);
                    let sun = (-(((u - 0.68).powi(2) + (v - 0.42).powi(2) * 1.6) / 0.004)).exp();
                    c = mix(c, [1.0, 0.95, 0.8], sun);
                    for (k, (base, amp, freq, col)) in [(0.55, 0.05, 4.0, [0.85, 0.50, 0.34]), (0.66, 0.06, 3.0, [0.72, 0.38, 0.28]), (0.80, 0.05, 2.2, [0.50, 0.25, 0.22])].iter().enumerate() {
                        if v > base + amp * (u * freq + k as f32).sin() {
                            c = mix(*col, [col[0] * 0.7, col[1] * 0.7, col[2] * 0.75], (v - base).max(0.0) * 2.0);
                        }
                    }
                    c
                }
                _ => {
                    // soft colour blobs
                    let blob = |cx: f32, cy: f32, r: f32| (-(((u - cx).powi(2) + (v - cy).powi(2)) / r)).exp();
                    let mut c = [0.10, 0.08, 0.18];
                    for (cx, cy, r, col) in [(0.2, 0.3, 0.06, [0.95, 0.35, 0.60]), (0.75, 0.25, 0.08, [0.35, 0.45, 0.98]), (0.55, 0.8, 0.07, [0.30, 0.85, 0.75]), (0.9, 0.85, 0.05, [0.98, 0.75, 0.35])] {
                        let b = blob(cx, cy, r);
                        c = [c[0] + col[0] * b * 0.8, c[1] + col[1] * b * 0.8, c[2] + col[2] * b * 0.8];
                    }
                    c
                }
            };
            let i = (y * w0 + x) * 4;
            px[i] = (c[0].clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 1] = (c[1].clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 2] = (c[2].clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    Some((w0, h0, px))
}

/// Screenshot states (--tab N on the Home page): 1 editing with a widget selected, 2 the library, 3 a board with a
/// background picture and glass cards, 4 the Pictures library.
pub fn demo(app: &mut App, tab: usize) {
    let notes = app.s.dash.boards[0].widgets.iter_mut().find(|v| v.kind == "notes");
    if let Some(n) = notes {
        n.text = "Ship the dashboard\n- drag + resize\n- pictures\n- glass cards\n\nCall Mia about Saturday".into();
    }
    match tab {
        1 => {
            app.dash.edit = true;
            app.dash.sel = app.s.dash.boards[0].widgets.iter().find(|v| v.kind == "weather").map(|v| v.id);
        }
        2 => {
            app.dash.edit = true;
            app.dash.library = true;
        }
        3 | 4 => {
            let mut next = app.s.dash.next_id;
            let mut b = starter(&mut next, 0);
            b.name = "Evening".into();
            b.bg = Background { image: "demo:aurora".into(), fit: 0, dim: 0.15, blur: 0 };
            b.cards = 2;
            if let Some(g) = b.widgets.iter_mut().find(|v| v.kind == "notes") {
                g.text = "Pictures stay put: they're copied into KainzTools' own folder.".into();
            }
            let mut pic = kinds::make("image", next);
            next += 1;
            pic.set("image", "demo:dunes");
            pic.set("radius", 14.0);
            (pic.x, pic.y, pic.w, pic.h, pic.free) = (8, 17, 8, 5, true);
            b.widgets.retain(|v| v.kind != "clipboard");
            b.widgets.push(pic);
            app.s.dash.boards.push(b);
            app.s.dash.next_id = next;
            app.s.dash.active = app.s.dash.boards.len() - 1;
            if tab == 4 {
                app.dash.edit = true;
                app.dash.library = true;
                app.dash.lib_cat = PICS;
            }
        }
        5 => {
            // the newer widgets side by side
            let mut next = app.s.dash.next_id;
            let mut mk = |kind: &str, x: i32, y: i32, wd: i32, ht: i32| {
                let mut v = kinds::make(kind, next);
                next += 1;
                (v.x, v.y, v.w, v.h, v.free) = (x, y, wd, ht, false);
                v
            };
            let widgets = vec![mk("authenticator", 0, 0, 8, 7), mk("appupdates", 8, 0, 8, 7), mk("clipboard", 16, 0, 8, 7), mk("authenticator", 0, 7, 6, 4)];
            app.s.dash.boards.push(Board { name: "Daily".into(), widgets, ..Default::default() });
            app.s.dash.next_id = next;
            app.s.dash.active = app.s.dash.boards.len() - 1;
        }
        6 | 7 => {
            // actions + alarms
            crate::ui::alarms::demo(app, 0);
            let mut next = app.s.dash.next_id;
            let mut mk = |kind: &str, x: i32, y: i32, wd: i32, ht: i32| {
                let mut v = kinds::make(kind, next);
                next += 1;
                (v.x, v.y, v.w, v.h, v.free) = (x, y, wd, ht, false);
                v
            };
            let mut big = mk("actions", 0, 0, 16, 5);
            big.actions = actions::templates();
            let small = mk("actions", 16, 0, 8, 2);
            let mut small = small;
            small.actions.truncate(2);
            let widgets = vec![big, small, mk("alarms", 16, 2, 8, 6), mk("timers", 0, 5, 8, 4), mk("clock", 8, 5, 8, 4)];
            app.s.dash.boards.push(Board { name: "Actions".into(), widgets, ..Default::default() });
            app.s.dash.next_id = next;
            app.s.dash.active = app.s.dash.boards.len() - 1;
            if tab == 7 {
                let wid = app.s.dash.boards.last().unwrap().widgets[0].id;
                app.dash.action_edit = Some(actions::Edit { wid, idx: Some(3), a: actions::templates()[3].clone() });
            }
        }
        8 | 9 => {
            // every widget at its smallest (8) or default (9) size, for checking cramped layouts
            let mut next = app.s.dash.next_id;
            let mut widgets: Vec<Widget> = Vec::new();
            for s in SPECS.iter().filter(|s| !matches!(s.id, "greeting" | "tools" | "image")) {
                let (wd, ht) = if tab == 8 { s.min } else { s.size };
                let (wd, ht) = (wd.max(4), ht.max(2));
                let mut v = kinds::make(s.id, next);
                next += 1;
                let (x, y) = free_spot(&widgets, wd, ht);
                (v.x, v.y, v.w, v.h, v.free) = (x, y, wd, ht, false);
                widgets.push(v);
            }
            app.s.dash.boards.push(Board { name: "Sizes".into(), widgets, ..Default::default() });
            app.s.dash.next_id = next;
            app.s.dash.active = app.s.dash.boards.len() - 1;
        }
        _ => {}
    }
    let mut next = app.s.dash.next_id;
    let sys = starter(&mut next, 1);
    app.s.dash.next_id = next;
    app.s.dash.boards.insert(1, sys);
    if tab >= 3 {
        app.s.dash.active = app.s.dash.boards.len() - 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wgt(id: u64, x: i32, y: i32, w: i32, h: i32) -> Widget {
        Widget { id, kind: "notes".into(), x, y, w, h, ..Default::default() }
    }

    #[test]
    fn settle_pushes_down_and_cascades() {
        let mut ws = vec![wgt(1, 0, 0, 8, 4), wgt(2, 0, 4, 8, 4), wgt(3, 8, 0, 8, 4)];
        // drop #3 onto #1's spot: #1 moves under it, #2 under #1
        ws[2].x = 0;
        ws[2].y = 1;
        settle(&mut ws, Some(3));
        assert_eq!((ws[2].x, ws[2].y), (0, 1));
        assert_eq!(ws[0].y, 5);
        assert_eq!(ws[1].y, 9);
        for a in 0..ws.len() {
            for b in a + 1..ws.len() {
                assert!(!hit(&ws[a], &ws[b]), "{a} overlaps {b}");
            }
        }
    }

    #[test]
    fn floating_widgets_are_left_alone() {
        let mut ws = vec![wgt(1, 0, 0, 8, 4), wgt(2, 2, 1, 4, 4)];
        ws[1].free = true;
        settle(&mut ws, None);
        assert_eq!((ws[1].x, ws[1].y), (2, 1));
        assert_eq!(free_spot(&ws, 8, 4), (8, 0));
    }

    #[test]
    fn compact_closes_gaps() {
        let mut ws = vec![wgt(1, 0, 3, 8, 4), wgt(2, 0, 10, 8, 2), wgt(3, 8, 6, 4, 2)];
        compact(&mut ws);
        assert_eq!(ws[0].y, 0);
        assert_eq!(ws[1].y, 4);
        assert_eq!(ws[2].y, 0);
    }

    #[test]
    fn free_spot_fills_holes_first() {
        let ws = vec![wgt(1, 0, 0, 8, 4), wgt(2, 16, 0, 8, 4)];
        assert_eq!(free_spot(&ws, 8, 4), (8, 0));
        assert_eq!(free_spot(&ws, 10, 2), (0, 4));
    }

    #[test]
    fn starters_dont_overlap_and_roundtrip() {
        let mut n = 1;
        for k in 0..STARTERS.len() {
            let b = starter(&mut n, k);
            for a in 0..b.widgets.len() {
                assert!(kinds::spec(&b.widgets[a].kind).is_some());
                assert!(b.widgets[a].x + b.widgets[a].w <= COLS);
                for c in a + 1..b.widgets.len() {
                    assert!(!hit(&b.widgets[a], &b.widgets[c]), "starter {k}: {} overlaps {}", b.widgets[a].kind, b.widgets[c].kind);
                }
            }
        }
        let s = Saved::default();
        let j = serde_json::to_string(&s).unwrap();
        let back: Saved = serde_json::from_str(&j).unwrap();
        assert_eq!(back.boards, s.boards);
        // an old state.json without "dash" still loads the starter board
        let empty: Saved = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.boards.len(), 1);
    }
}
