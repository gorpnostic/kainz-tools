//! Custom themes: three colours (background, text, accent), dark or light, and a border strength. Each one is a
//! small JSON file in `<data>\themes`, so a theme can be shared by sending the file; dropping a theme file anywhere
//! on the window adds it. The editor sits in Settings under the theme tiles and previews live on the whole app.

use super::cards::{self, paint_card};
use super::color::{c32, contrast, hex, hsv_to_rgb, hue_bar_at, parse_color, rgb_to_hsv, sv_square_at};
use super::widgets as w;
use crate::app::{App, ThemeMode};
use crate::theme::{font, glyph, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The file format. `kainztools_theme` marks the file as a theme (format version 1), so any other .json dropped on
/// the window is left alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeSpec {
    pub kainztools_theme: u32,
    pub name: String,
    pub kind: Kind,
    pub background: String,
    pub text: String,
    pub accent: String,
    /// 0 = Windows' soft edges, 1 = strong edges on cards, controls and dividers
    #[serde(default)]
    pub borders: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Dark,
    Light,
}

impl ThemeSpec {
    pub fn parse(json: &str) -> Option<ThemeSpec> {
        let s: ThemeSpec = serde_json::from_str(json).ok()?;
        (s.kainztools_theme >= 1 && !s.name.trim().is_empty() && s.colors().is_some()).then_some(s)
    }

    /// [background, text, accent]
    pub fn colors(&self) -> Option<[[u8; 3]; 3]> {
        Some([parse_color(&self.background)?, parse_color(&self.text)?, parse_color(&self.accent)?])
    }

    pub fn palette(&self) -> Palette {
        let [bg, text, accent] = self.colors().unwrap_or([[0x20; 3], [0xFF; 3], [0x60, 0xCD, 0xFF]]);
        Palette::custom(self.kind == Kind::Dark, c32(bg), c32(text), c32(accent), self.borders)
    }
}

/// A theme found in the themes folder. `id` is the file name without `.json`.
pub struct Entry {
    pub id: String,
    pub spec: ThemeSpec,
    pub pal: Palette,
}

pub fn dir() -> PathBuf {
    crate::sys::data_dir().join("themes")
}

pub fn load_file(path: &Path) -> Option<ThemeSpec> {
    let s = std::fs::read_to_string(path).ok()?;
    ThemeSpec::parse(s.trim_start_matches('\u{FEFF}'))
}

/// Every valid theme in the folder, by name. Broken files are skipped.
pub fn load_all() -> Vec<Entry> {
    let mut out: Vec<Entry> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let path = f.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
                return None;
            }
            let spec = load_file(&path)?;
            let id = path.file_stem()?.to_string_lossy().into_owned();
            let pal = spec.palette();
            Some(Entry { id, spec, pal })
        })
        .collect();
    out.sort_by_key(|e| e.spec.name.to_lowercase());
    out
}

/// "Ocean Night!" -> "ocean-night"
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.trim().chars().flat_map(|c| c.to_lowercase()) {
        if c.is_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s: String = s.trim_end_matches('-').chars().take(40).collect();
    if s.is_empty() { "theme".into() } else { s }
}

/// A file name for `name` that isn't taken (`keep` is the theme being saved over, which may keep its own).
fn free_id(name: &str, keep: Option<&str>) -> String {
    let base = slug(name);
    let taken = |id: &str| Some(id) != keep && dir().join(format!("{id}.json")).exists();
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|id| !taken(id)).unwrap()
}

fn write(spec: &ThemeSpec, id: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(spec).map_err(|e| e.to_string())?;
    std::fs::write(dir().join(format!("{id}.json")), json + "\n").map_err(|e| e.to_string())
}

/// Saves `spec`, over `old` when editing; a rename moves the file. Returns the id.
pub fn save(spec: &ThemeSpec, old: Option<&str>) -> Result<String, String> {
    let id = free_id(&spec.name, old);
    write(spec, &id)?;
    if let Some(o) = old.filter(|o| *o != id) {
        let _ = std::fs::remove_file(dir().join(format!("{o}.json")));
    }
    Ok(id)
}

/// Copies a dropped theme file into the folder. Returns its name; the same theme twice isn't copied again.
pub fn import(path: &Path) -> Result<String, String> {
    let spec = load_file(path).ok_or("That file isn't a KainzTools theme")?;
    if load_all().iter().any(|e| e.spec == spec) {
        return Ok(spec.name);
    }
    let id = free_id(&spec.name, None);
    write(&spec, &id)?;
    Ok(spec.name)
}

// ---------------------------------------------------------------- editor

pub struct Edit {
    /// the theme being changed, None for a new one
    pub id: Option<String>,
    pub name: String,
    pub dark: bool,
    /// [background, text, accent]
    pub cols: [[u8; 3]; 3],
    pub borders: f32,
    role: usize,
    hsv: [f32; 3],
    hex: String,
    /// frames left to keep scrolling the editor into view (the page's height settles over the first frames)
    fresh: u8,
    applied: Option<(bool, [[u8; 3]; 3], i32)>,
}

impl Edit {
    fn new(id: Option<String>, name: String, dark: bool, cols: [[u8; 3]; 3], borders: f32) -> Edit {
        let mut e = Edit { id, name, dark, cols, borders, role: 0, hsv: [0.0; 3], hex: String::new(), fresh: 4, applied: None };
        e.select(0);
        e
    }

    fn select(&mut self, role: usize) {
        self.role = role;
        self.hsv = rgb_to_hsv(self.cols[role]);
        self.hex = hex(self.cols[role]);
    }

    /// the colour changed from outside the picker (preset, shuffle, flip): keep the picker in step
    fn resync(&mut self) {
        self.select(self.role);
    }

    pub fn palette(&self) -> Palette {
        Palette::custom(self.dark, c32(self.cols[0]), c32(self.cols[1]), c32(self.cols[2]), self.borders)
    }

    fn spec(&self) -> ThemeSpec {
        ThemeSpec {
            kainztools_theme: 1,
            name: self.name.trim().to_string(),
            kind: if self.dark { Kind::Dark } else { Kind::Light },
            background: hex(self.cols[0]),
            text: hex(self.cols[1]),
            accent: hex(self.cols[2]),
            borders: (self.borders * 100.0).round() / 100.0,
        }
    }
}

/// What a colour looks like once drawn over `bg` (palette text is often translucent).
fn solid(c: Color32, bg: Color32) -> [u8; 3] {
    let a = c.a() as f32 / 255.0;
    let f = |v: u8, b: u8| (v as f32 + b as f32 * (1.0 - a)).round().min(255.0) as u8;
    [f(c.r(), bg.r()), f(c.g(), bg.g()), f(c.b(), bg.b())]
}

/// A new theme starts from whatever the app looks like right now.
pub fn start_new(app: &mut App) {
    let p = &app.pal;
    let bg = solid(p.window, Color32::BLACK);
    let cols = [bg, solid(p.text, c32(bg)), solid(p.accent, c32(bg))];
    let taken: Vec<String> = app.themes.iter().map(|e| e.spec.name.to_lowercase()).collect();
    let name = (1..).map(|n| if n == 1 { "My theme".to_string() } else { format!("My theme {n}") }).find(|n| !taken.contains(&n.to_lowercase())).unwrap();
    app.theme_edit = Some(Edit::new(None, name, p.dark, cols, 0.0));
}

pub fn start_edit(app: &mut App, id: &str) {
    if let Some(t) = app.themes.iter().find(|t| t.id == id) {
        if let Some(cols) = t.spec.colors() {
            app.theme_edit = Some(Edit::new(Some(t.id.clone()), t.spec.name.clone(), t.spec.kind == Kind::Dark, cols, t.spec.borders));
        }
    }
}

/// Removes a theme file; the app falls back to the system theme if it was the one in use.
pub fn delete(app: &mut App, id: &str, ctx: &egui::Context) {
    let name = app.themes.iter().find(|t| t.id == id).map(|t| t.spec.name.clone()).unwrap_or_else(|| id.to_string());
    match std::fs::remove_file(dir().join(format!("{id}.json"))) {
        Ok(()) => app.toast(format!("Deleted \u{201C}{name}\u{201D}")),
        Err(e) => app.toast(format!("Couldn't delete \u{201C}{name}\u{201D}: {e}")),
    }
    if app.theme_edit.as_ref().is_some_and(|e| e.id.as_deref() == Some(id)) {
        app.theme_edit = None;
    }
    if app.s.theme == ThemeMode::Custom && app.s.custom_theme == id {
        app.s.theme = ThemeMode::System;
    }
    app.reload_themes();
    app.apply_theme(ctx);
}

/// Screenshot runs (`--page settings --tab 1|2`): the editor open on a dark or a light idea.
pub fn demo(app: &mut App, tab: usize) {
    let (name, dark, bg, text, accent) = if tab == 2 { IDEAS[6] } else { IDEAS[0] };
    let mut e = Edit::new(None, format!("{name} (mine)"), dark, [rgb(bg), rgb(text), rgb(accent)], if tab == 2 { 0.4 } else { 0.0 });
    e.select(2);
    app.theme_edit = Some(e);
}

fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Starting points: (name, dark, background, text, accent)
const IDEAS: [(&str, bool, u32, u32, u32); 10] = [
    ("Ocean", true, 0x0B1B2B, 0xDCE9F5, 0x3FB6FF),
    ("Ember", true, 0x1A1311, 0xF2E6DF, 0xFF7A45),
    ("Rose", true, 0x1C1418, 0xF3E4EA, 0xFF6B9A),
    ("Matcha", true, 0x131911, 0xE5EDDF, 0xA7D86E),
    ("Dusk", true, 0x15141F, 0xE6E4F2, 0xA78BFA),
    ("Carbon", true, 0x0A0A0A, 0xF2F2F2, 0xFF5A36),
    ("Paper", false, 0xF6F1E7, 0x2A2520, 0xC2571A),
    ("Mint", false, 0xEEF6F2, 0x1C2B25, 0x12936B),
    ("Sky", false, 0xEEF3FA, 0x1B2433, 0x2F6FE4),
    ("Lilac", false, 0xF3F0FA, 0x25203A, 0x7A5AF8),
];

/// Quick colours next to the hex box, per role and kind.
fn quick(role: usize, dark: bool) -> &'static [u32] {
    match (role, dark) {
        (0, true) => &[0x0B0B0C, 0x15171C, 0x101418, 0x17131A, 0x1A1612, 0x0F1A17],
        (0, false) => &[0xFFFFFF, 0xF6F6F4, 0xF1F4F9, 0xF7F2EA, 0xF0F5F1, 0xF5F0F7],
        (1, true) => &[0xFFFFFF, 0xEDEDEE, 0xE2E8F0, 0xF2E6DF, 0xE5EDDF, 0xE6E4F2],
        (1, false) => &[0x111111, 0x1F2328, 0x2A2520, 0x1C2B25, 0x1B2433, 0x25203A],
        (_, true) => &[0x60CDFF, 0x38BDF8, 0x7BD389, 0xFFD23F, 0xFF7A45, 0xFF6B9A, 0xA78BFA, 0x2DD4BF],
        _ => &[0x005FB8, 0x0E7490, 0x2F7D32, 0xB7791F, 0xC2571A, 0xC42B5E, 0x7A5AF8, 0x0F766E],
    }
}

/// A random but matching set: one hue for the background and text, the accent next to it or opposite.
fn shuffle(e: &mut Edit) {
    let b = crate::sys::random_bytes(4);
    let f = |i: usize| b[i] as f32 / 255.0;
    let h = f(0) * 360.0;
    let ah = h + [0.0, 30.0, 150.0, 180.0, 210.0][b[1] as usize % 5];
    if e.dark {
        e.cols = [hsv_to_rgb(h, 0.22 + 0.25 * f(2), 0.09 + 0.05 * f(3)), hsv_to_rgb(h, 0.07, 0.93), hsv_to_rgb(ah, 0.5 + 0.3 * f(3), 0.96)];
    } else {
        e.cols = [hsv_to_rgb(h, 0.03 + 0.06 * f(2), 0.97), hsv_to_rgb(h, 0.35, 0.16), hsv_to_rgb(ah, 0.7 + 0.2 * f(3), 0.62 + 0.15 * f(2))];
    }
    e.resync();
}

enum Done {
    Keep,
    Cancel,
    Save,
    Delete,
}

pub const HEIGHT: f32 = 456.0;

/// The editor card. Changes show on the whole app straight away; Cancel puts the saved theme back.
pub fn editor(app: &mut App, ui: &mut Ui, wd: f32) {
    let Some(mut e) = app.theme_edit.take() else { return };
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    let (r, _) = ui.allocate_exact_size(vec2(wd, HEIGHT), Sense::hover());
    if e.fresh > 0 {
        e.fresh -= 1;
        if e.fresh == 0 {
            ui.scroll_to_rect(r, Some(egui::Align::Center));
        }
        ui.ctx().request_repaint();
    }
    // a child ui: the text boxes place themselves with ui.put, which would move the page's cursor back up
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
    let ui = &mut child;
    paint_card(ui, &p, r, w::r(8));
    let pt = ui.painter().clone();
    let (l, rr) = (r.left() + 24.0, r.right() - 24.0);
    let mut done = Done::Keep;

    // header: title, dark / light
    let y = r.top() + 20.0;
    pt.text(pos2(l, y + 16.0), Align2::LEFT_CENTER, if e.id.is_some() { "Edit theme" } else { "New theme" }, semi(16.0), p.text);
    let seg = Rect::from_min_size(pos2(rr - 180.0, y), vec2(180.0, 32.0));
    if let Some(i) = cards::segmented(ui, &p, seg, Id::new("te-kind"), &["Dark", "Light"], if e.dark { 0 } else { 1 }) {
        if (i == 0) != e.dark {
            // flipping swaps page and text, so the theme keeps its character
            e.dark = i == 0;
            e.cols.swap(0, 1);
            e.resync();
        }
    }

    let gap = 24.0;
    let colw = ((rr - l - gap) / 2.0).max(120.0);
    let rx = l + colw + gap;
    let y = y + 48.0;

    // left: name and the three colour roles
    let nr = Rect::from_min_size(pos2(l, y), vec2(colw, 32.0));
    w::text_box(ui, &p, nr, Id::new("te-name"), &mut e.name, "Theme name", None);
    if e.name.chars().count() > 40 {
        e.name = e.name.chars().take(40).collect();
    }
    const ROLES: [&str; 3] = ["Background", "Text", "Accent"];
    for (i, name) in ROLES.iter().enumerate() {
        let row = Rect::from_min_size(pos2(l, y + 48.0 + i as f32 * 46.0), vec2(colw, 42.0));
        let resp = ui.interact(row, Id::new("te-role").with(i), Sense::click());
        let on = e.role == i;
        if on {
            pt.rect_filled(row, w::r(6), p.control);
            pt.rect_stroke(row, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
            pt.rect_filled(Rect::from_center_size(pos2(row.left() + 2.5, row.center().y), vec2(3.0, 16.0)), w::r(2), p.accent);
        } else if resp.hovered() {
            pt.rect_filled(row, w::r(6), p.hover);
        }
        let sw = Rect::from_center_size(pos2(row.left() + 26.0, row.center().y), vec2(24.0, 24.0));
        pt.rect_filled(sw, w::r(5), c32(e.cols[i]));
        pt.rect_stroke(sw, w::r(5), Stroke::new(1.0, p.text3), StrokeKind::Inside);
        pt.text(pos2(row.left() + 50.0, row.center().y), Align2::LEFT_CENTER, *name, if on { semi(14.0) } else { font(14.0) }, p.text);
        pt.text(pos2(row.right() - 14.0, row.center().y), Align2::RIGHT_CENTER, hex(e.cols[i]), font(13.0), p.text2);
        if resp.clicked() && !on {
            e.select(i);
        }
    }

    // right: the picker for the selected role
    let sq = Rect::from_min_size(pos2(rx, y), vec2(colw, 128.0));
    let mut moved = sv_square_at(ui, &p, sq, Id::new("te-sv"), &mut e.hsv);
    let hb = Rect::from_min_size(pos2(rx + 6.0, sq.bottom() + 14.0), vec2(colw - 12.0, 12.0));
    moved |= hue_bar_at(ui, &p, hb, Id::new("te-hue"), &mut e.hsv);
    if moved {
        e.cols[e.role] = hsv_to_rgb(e.hsv[0], e.hsv[1], e.hsv[2]);
        e.hex = hex(e.cols[e.role]);
    }
    let hr = Rect::from_min_size(pos2(rx, hb.bottom() + 14.0), vec2(112.0, 32.0));
    let resp = w::text_box(ui, &p, hr, Id::new("te-hex"), &mut e.hex, "#RRGGBB", None);
    if resp.changed() {
        if let Some(c) = parse_color(&e.hex) {
            let hue = e.hsv[0];
            e.cols[e.role] = c;
            e.hsv = rgb_to_hsv(c);
            if e.hsv[1] < 0.001 {
                e.hsv[0] = hue;
            }
        }
    } else if !resp.has_focus() && parse_color(&e.hex) != Some(e.cols[e.role]) {
        e.hex = hex(e.cols[e.role]);
    }
    let mut x = hr.right() + 12.0;
    for &v in quick(e.role, e.dark) {
        if x + 24.0 > rx + colw {
            break;
        }
        let c = rgb(v);
        let s = Rect::from_min_size(pos2(x, hr.center().y - 12.0), vec2(24.0, 24.0));
        let resp = ui.interact(s, Id::new("te-quick").with(v), Sense::click());
        pt.rect_filled(s, w::r(12), c32(c));
        pt.rect_stroke(s, w::r(12), Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, if resp.hovered() { p.text } else { p.text3 }), StrokeKind::Inside);
        if resp.clicked() {
            e.cols[e.role] = c;
            e.resync();
        }
        x += 30.0;
    }

    // borders, and whether the text is readable
    let y = y + 196.0;
    pt.text(pos2(l, y + 16.0), Align2::LEFT_CENTER, "Borders", font(14.0), p.text);
    let word = if e.borders < 0.34 { "Soft" } else if e.borders < 0.67 { "Medium" } else { "Strong" };
    pt.text(pos2(l + colw, y + 16.0), Align2::RIGHT_CENTER, word, font(13.0), p.text2);
    let sr = Rect::from_min_max(pos2(l + 80.0, y), pos2(l + colw - 64.0, y + 32.0));
    slider(ui, &p, sr, Id::new("te-borders"), &mut e.borders);

    let tc = contrast(e.cols[0], e.cols[1]);
    let ac = contrast(e.cols[0], e.cols[2]);
    let warn = if p.dark { Color32::from_rgb(0xFC, 0xE1, 0x00) } else { Color32::from_rgb(0x9D, 0x5D, 0x00) };
    let (g, msg, col) = if tc < 4.5 {
        (glyph::WARNING, format!("Text is hard to read here ({tc:.1}:1, aim for 4.5)"), warn)
    } else if ac < 2.0 {
        (glyph::WARNING, format!("The accent barely shows on this background ({ac:.1}:1)"), warn)
    } else {
        (glyph::CHECK, format!("Easy to read: text {tc:.1}:1, accent {ac:.1}:1"), p.text2)
    };
    let clip = pt.with_clip_rect(Rect::from_min_max(pos2(rx, y), pos2(rr, y + 32.0)));
    clip.text(pos2(rx + 8.0, y + 16.0), Align2::CENTER_CENTER, g, crate::theme::icon(13.0), if g == glyph::CHECK { p.accent } else { warn });
    clip.text(pos2(rx + 24.0, y + 16.0), Align2::LEFT_CENTER, msg, font(13.0), col);

    // ideas to start from
    let y = y + 48.0;
    pt.text(pos2(l, y + 16.0), Align2::LEFT_CENTER, "Ideas", font(14.0), p.text);
    let mut x = l + 80.0;
    for (i, (name, dark, bg, text, accent)) in IDEAS.iter().enumerate() {
        if x + 44.0 > rr - 44.0 {
            break;
        }
        let chip = Rect::from_min_size(pos2(x, y + 2.0), vec2(44.0, 28.0));
        let resp = ui.interact(chip, Id::new("te-idea").with(i), Sense::click()).on_hover_text(*name);
        pt.rect_filled(chip, w::r(6), c32(rgb(*bg)));
        pt.rect_filled(Rect::from_min_size(chip.min + vec2(8.0, 9.0), vec2(16.0, 3.0)), w::r(1), c32(rgb(*text)));
        pt.rect_filled(Rect::from_min_size(chip.min + vec2(8.0, 16.0), vec2(10.0, 3.0)), w::r(1), with_a(c32(rgb(*text)), 0.5));
        pt.circle_filled(pos2(chip.right() - 11.0, chip.center().y), 5.0, c32(rgb(*accent)));
        let edge = if resp.hovered() { Stroke::new(2.0, p.text) } else { Stroke::new(1.0, p.text3) };
        pt.rect_stroke(chip, w::r(6), edge, StrokeKind::Inside);
        if resp.clicked() {
            e.dark = *dark;
            e.cols = [rgb(*bg), rgb(*text), rgb(*accent)];
            if e.id.is_none() && (e.name.starts_with("My theme") || IDEAS.iter().any(|t| t.0 == e.name) || e.name.is_empty()) {
                e.name = name.to_string();
            }
            e.resync();
        }
        x += 52.0;
    }
    let shuf = Rect::from_min_size(pos2(rr - 36.0, y), vec2(36.0, 32.0));
    if cards::tool_button(ui, &p, shuf, Id::new("te-shuffle"), "\u{E8B1}", "Surprise me: a random matching set") {
        shuffle(&mut e);
    }

    // footer: folder on the left, the actions on the right
    let fy = r.bottom() - 72.0;
    pt.rect_filled(Rect::from_min_size(pos2(r.left(), fy), vec2(r.width(), 1.0)), 0.0, p.divider);
    let by = fy + 20.0;
    let fr = Rect::from_min_size(pos2(l, by), vec2(132.0, 32.0));
    if cards::button_at(ui, &p, fr, Id::new("te-folder"), "Themes folder", false, true) {
        let _ = std::fs::create_dir_all(dir());
        let _ = std::process::Command::new("explorer").arg(dir()).spawn();
    }
    let n_btn = if e.id.is_some() { 3.0 } else { 2.0 };
    let bx = rr - n_btn * 96.0 - (n_btn - 1.0) * 8.0;
    if fr.right() + 16.0 + 280.0 < bx {
        let clip = pt.with_clip_rect(Rect::from_min_max(pos2(fr.right() + 16.0, by), pos2(bx - 16.0, by + 32.0)));
        clip.text(pos2(fr.right() + 16.0, by + 8.0), Align2::LEFT_CENTER, "Themes are small .json files.", font(12.0), p.text2);
        clip.text(pos2(fr.right() + 16.0, by + 24.0), Align2::LEFT_CENTER, "Share one, or drop one on this window to add it.", font(12.0), p.text3);
    }
    let mut bx = bx;
    if e.id.is_some() {
        if cards::button_at(ui, &p, Rect::from_min_size(pos2(bx, by), vec2(96.0, 32.0)), Id::new("te-del"), "Delete", false, true) {
            done = Done::Delete;
        }
        bx += 104.0;
    }
    if cards::button_at(ui, &p, Rect::from_min_size(pos2(bx, by), vec2(96.0, 32.0)), Id::new("te-cancel"), "Cancel", false, true) {
        done = Done::Cancel;
    }
    let ok = !e.name.trim().is_empty();
    if cards::button_at(ui, &p, Rect::from_min_size(pos2(bx + 104.0, by), vec2(96.0, 32.0)), Id::new("te-save"), "Save", true, ok) {
        done = Done::Save;
    }

    match done {
        Done::Keep => {
            let sig = (e.dark, e.cols, (e.borders * 1000.0) as i32);
            let changed = e.applied != Some(sig);
            e.applied = Some(sig);
            app.theme_edit = Some(e);
            if changed {
                app.apply_theme(&ctx);
                ctx.request_repaint();
            }
        }
        Done::Cancel => {
            app.apply_theme(&ctx);
        }
        Done::Delete => {
            app.theme_delete = e.id.clone();
            app.theme_edit = Some(e);
        }
        Done::Save => match save(&e.spec(), e.id.as_deref()) {
            Ok(id) => {
                app.toast(format!("Saved \u{201C}{}\u{201D}", e.name.trim()));
                app.s.theme = ThemeMode::Custom;
                app.s.custom_theme = id;
                app.reload_themes();
                app.apply_theme(&ctx);
            }
            Err(err) => {
                app.toast(format!("Couldn't save the theme: {err}"));
                app.theme_edit = Some(e);
            }
        },
    }
}

fn with_a(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}

/// Fluent slider, 0..1.
fn slider(ui: &mut Ui, p: &Palette, r: Rect, id: Id, v: &mut f32) -> bool {
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let (x0, x1) = (r.left() + 10.0, r.right() - 10.0);
    let mut changed = false;
    if let (true, Some(pp)) = (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on(), resp.interact_pointer_pos()) {
        let nv = ((pp.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        changed = nv != *v;
        *v = nv;
    }
    let cy = r.center().y;
    let x = x0 + (x1 - x0) * *v;
    let pt = ui.painter();
    pt.rect_filled(Rect::from_min_max(pos2(x0, cy - 2.0), pos2(x1, cy + 2.0)), w::r(2), p.text3);
    pt.rect_filled(Rect::from_min_max(pos2(x0, cy - 2.0), pos2(x, cy + 2.0)), w::r(2), p.accent);
    pt.circle_filled(pos2(x, cy), 10.0, if p.dark { p.g(0x45) } else { Color32::WHITE });
    pt.circle_stroke(pos2(x, cy), 10.0, Stroke::new(1.0, p.control_border));
    let hot = resp.hovered() || resp.dragged();
    pt.circle_filled(pos2(x, cy), if resp.dragged() { 5.0 } else if hot { 7.0 } else { 6.0 }, p.accent);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_files() {
        let spec = ThemeSpec { kainztools_theme: 1, name: "Ocean night".into(), kind: Kind::Dark, background: "#0B1B2B".into(), text: "#DCE9F5".into(), accent: "#3FB6FF".into(), borders: 0.25 };
        let json = serde_json::to_string_pretty(&spec).unwrap();
        assert_eq!(ThemeSpec::parse(&json), Some(spec.clone()));
        assert!(json.contains("\"kind\": \"dark\""));
        // other JSON, bad colours and empty names are not themes
        assert!(ThemeSpec::parse("{\"name\":\"x\"}").is_none());
        assert!(ThemeSpec::parse(&json.replace("#3FB6FF", "nope")).is_none());
        assert!(ThemeSpec::parse(&json.replace("Ocean night", " ")).is_none());
        // borders may be left out
        let short = r##"{"kainztools_theme":1,"name":"Paper","kind":"light","background":"#F6F1E7","text":"#2A2520","accent":"#C2571A"}"##;
        let s = ThemeSpec::parse(short).unwrap();
        assert_eq!(s.borders, 0.0);
        assert!(!s.palette().dark);
        assert_eq!(slug("Ocean Night!"), "ocean-night");
        assert_eq!(slug("  --  "), "theme");
        // the page colour is exactly the background, in both kinds
        assert_eq!(spec.palette().window, Color32::from_rgb(0x0B, 0x1B, 0x2B));
        assert_eq!(s.palette().window, Color32::from_rgb(0xF6, 0xF1, 0xE7));
    }

    /// save, rename, import and dedupe in a throwaway folder
    #[test]
    fn theme_folder() {
        let _env = crate::sys::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("kt-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::env::set_var("KT_DATA", &root);
        let mut spec = ThemeSpec { kainztools_theme: 1, name: "Ocean night".into(), kind: Kind::Dark, background: "#0B1B2B".into(), text: "#DCE9F5".into(), accent: "#3FB6FF".into(), borders: 0.0 };
        assert_eq!(save(&spec, None).unwrap(), "ocean-night");
        assert_eq!(save(&spec, None).unwrap(), "ocean-night-2");
        // saving over itself keeps the file; a rename moves it
        assert_eq!(save(&spec, Some("ocean-night")).unwrap(), "ocean-night");
        spec.name = "Deep sea".into();
        assert_eq!(save(&spec, Some("ocean-night-2")).unwrap(), "deep-sea");
        assert!(!dir().join("ocean-night-2.json").exists());
        // a shared file: copied once, the second drop changes nothing
        let shared = root.join("from-a-friend.json");
        std::fs::write(&shared, "\u{FEFF}{\"kainztools_theme\":1,\"name\":\"Rose\",\"kind\":\"dark\",\"background\":\"#1C1418\",\"text\":\"#F3E4EA\",\"accent\":\"#FF6B9A\"}").unwrap();
        assert_eq!(import(&shared).unwrap(), "Rose");
        assert_eq!(import(&shared).unwrap(), "Rose");
        std::fs::write(dir().join("junk.json"), "{}").unwrap();
        let names: Vec<String> = load_all().into_iter().map(|e| e.spec.name).collect();
        assert_eq!(names, ["Deep sea", "Ocean night", "Rose"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
