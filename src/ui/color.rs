//! Color page, Picker tab: screen eyedropper (Ctrl+Alt+C anywhere), SV square + hue bar, every format with copy buttons,
//! tints/shades, harmonies, WCAG contrast, recent picks.

use super::cards::{self, panel};
use super::colorlab as lab;
use super::widgets as w;
use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// h 0..360, s 0..1, v 0..1
    pub hsv: [f32; 3],
    pub history: Vec<[u8; 3]>,
    /// 0 picker, 1 palette, 2 gradient, 3 contrast, 4 mixer
    pub tab: usize,
    pub pal: Vec<[u8; 3]>,
    pub pal_lock: Vec<bool>,
    pub pal_scheme: usize,
    pub pal_seed: u64,
    pub grad: Vec<lab::Stop>,
    pub grad_angle: f32,
    pub grad_radial: bool,
    pub grad_srgb: bool,
    pub grad_center: [f32; 2],
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    /// Mixer tab
    pub mix: Vec<super::mixer::Paint>,
    pub mix_mode: usize,
    pub mix_sel: usize,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            hsv: [205.0, 0.62, 0.96],
            history: Vec::new(),
            tab: 0,
            pal: Vec::new(),
            pal_lock: Vec::new(),
            pal_scheme: 0,
            pal_seed: 0,
            grad: lab::default_stops(),
            grad_angle: 135.0,
            grad_radial: false,
            grad_srgb: false,
            grad_center: [0.5, 0.5],
            fg: [0xFF, 0x5A, 0x36],
            bg: [0xFF, 0xFF, 0xFF],
            mix: super::mixer::default_paints(),
            mix_mode: 0,
            mix_sel: 0,
        }
    }
}

#[derive(Default)]
pub struct State {
    pub input: String,
    pub input_err: bool,
    /// where the next screen pick goes: 0 the picker, 1 contrast text, 2 contrast background, 3 gradient stop
    pub pick_into: u8,
    pub lab: lab::State,
    pub mix: super::mixer::State,
}

// ---------------------------------------------------------------- colour math

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = (h.rem_euclid(360.0)) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [((r + m) * 255.0).round() as u8, ((g + m) * 255.0).round() as u8, ((b + m) * 255.0).round() as u8]
}

pub fn rgb_to_hsv(c: [u8; 3]) -> [f32; 3] {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    [h, if max == 0.0 { 0.0 } else { d / max }, max]
}

pub fn rgb_to_hsl(c: [u8; 3]) -> [f32; 3] {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    [rgb_to_hsv(c)[0], s, l]
}

pub fn lin(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn unlin(c: f32) -> u8 {
    let v = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.max(0.0).powf(1.0 / 2.4) - 0.055 };
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn oklab(c: [u8; 3]) -> [f32; 3] {
    let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

/// OKLab -> linear sRGB, unclamped (values outside 0..1 are out of gamut).
pub fn oklab_linear(l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

pub fn from_oklab(l: f32, a: f32, b: f32) -> [u8; 3] {
    let [r, g, b] = oklab_linear(l, a, b);
    [unlin(r), unlin(g), unlin(b)]
}

pub fn luminance(c: [u8; 3]) -> f32 {
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// "#abc", "#aabbcc", "aabbcc", "rgb(1,2,3)", "1, 2, 3", "hsl(200, 50%, 40%)"
pub fn parse_color(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().to_lowercase();
    let h = t.trim_start_matches('#');
    if h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()) {
        let v = u32::from_str_radix(h, 16).ok()?;
        return Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
    }
    if h.len() == 3 && h.chars().all(|c| c.is_ascii_hexdigit()) {
        let d: Vec<u8> = h.chars().map(|c| c.to_digit(16).unwrap() as u8 * 17).collect();
        return Some([d[0], d[1], d[2]]);
    }
    let nums: Vec<f32> = t.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
    if nums.len() >= 3 {
        if t.starts_with("hsl") {
            let (hh, ss, ll) = (nums[0], nums[1] / 100.0, nums[2] / 100.0);
            let v = ll + ss * ll.min(1.0 - ll);
            let sv = if v == 0.0 { 0.0 } else { 2.0 * (1.0 - ll / v) };
            return Some(hsv_to_rgb(hh, sv, v));
        }
        if nums[..3].iter().all(|v| *v <= 1.0) && t.contains('.') {
            return Some([(nums[0] * 255.0).round() as u8, (nums[1] * 255.0).round() as u8, (nums[2] * 255.0).round() as u8]);
        }
        return Some([nums[0].min(255.0) as u8, nums[1].min(255.0) as u8, nums[2].min(255.0) as u8]);
    }
    None
}

pub fn current(app: &App) -> [u8; 3] {
    let h = app.s.color.hsv;
    hsv_to_rgb(h[0], h[1], h[2])
}

pub fn set_rgb(app: &mut App, c: [u8; 3]) {
    let mut hsv = rgb_to_hsv(c);
    // keep the hue when the new colour is grey (so the square doesn't jump to red)
    if hsv[1] == 0.0 {
        hsv[0] = app.s.color.hsv[0];
    }
    app.s.color.hsv = hsv;
}

pub fn remember(app: &mut App, c: [u8; 3]) {
    let h = &mut app.s.color.history;
    h.retain(|x| *x != c);
    h.insert(0, c);
    h.truncate(30);
}

/// Every frame: finished screen picks.
pub fn pump(app: &mut App) {
    for r in crate::sys::picker::take_results() {
        let into = std::mem::take(&mut app.color.pick_into);
        if let Some(c) = r {
            match into {
                1 => app.s.color.fg = c,
                2 => app.s.color.bg = c,
                3 => {
                    let i = app.color.lab.grad_sel.min(app.s.color.grad.len().saturating_sub(1));
                    if let Some(s) = app.s.color.grad.get_mut(i) {
                        s.c = c;
                    }
                }
                _ => set_rgb(app, c),
            }
            remember(app, c);
            app.toast(if app.s.copy_on_pick { format!("Picked and copied {}", hex(c)) } else { format!("Picked {}", hex(c)) });
        }
    }
}

// ---------------------------------------------------------------- palette export

pub fn export_palette(app: &mut App, id: &str, hist: &[[u8; 3]]) {
    let hexes: Vec<String> = hist.iter().map(|c| hex(*c)).collect();
    let save = |name: &str, ext: &str, bytes: Vec<u8>| -> Option<String> {
        let f = rfd::FileDialog::new().set_file_name(format!("{name}.{ext}")).add_filter(ext, &[ext]).save_file()?;
        std::fs::write(&f, bytes).ok()?;
        Some(f.file_name()?.to_string_lossy().to_string())
    };
    match id {
        "pal:css" => {
            let css = hexes.iter().enumerate().map(|(i, h)| format!("  --color-{}: {};", i + 1, h.to_lowercase())).collect::<Vec<_>>().join("\n");
            app.copy(&format!(":root {{\n{css}\n}}"));
        }
        "pal:hex" => app.copy(&hexes.join(", ")),
        "pal:gpl" => {
            let mut t = String::from("GIMP Palette\nName: KainzTools\nColumns: 8\n#\n");
            for (c, h) in hist.iter().zip(&hexes) {
                t += &format!("{:3} {:3} {:3}\t{}\n", c[0], c[1], c[2], h);
            }
            if let Some(n) = save("kainztools", "gpl", t.into_bytes()) {
                app.toast(format!("Saved {n}"));
            }
        }
        "pal:lospec" => {
            let t: String = hexes.iter().map(|h| h[1..].to_lowercase() + "\n").collect();
            if let Some(n) = save("kainztools", "hex", t.into_bytes()) {
                app.toast(format!("Saved {n}"));
            }
        }
        "pal:png" => {
            // one 32 px square per colour, 8 per row
            let (cols, cell) = (8usize.min(hist.len()).max(1), 32usize);
            let rows = hist.len().div_ceil(cols);
            let (wd, ht) = (cols * cell, rows * cell);
            let mut px = vec![0u8; wd * ht * 4];
            for (i, c) in hist.iter().enumerate() {
                let (cx, cy) = ((i % cols) * cell, (i / cols) * cell);
                for y in cy..cy + cell {
                    for x in cx..cx + cell {
                        let k = (y * wd + x) * 4;
                        px[k..k + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
            }
            if let Some(f) = rfd::FileDialog::new().set_file_name("kainztools-palette.png").add_filter("png", &["png"]).save_file() {
                crate::png::write(&f.to_string_lossy(), wd, ht, &px);
                app.toast("Saved palette PNG");
            }
        }
        "pal:clear" => {
            app.s.color.history.clear();
            app.toast("Cleared recent colors");
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- page

pub const TABS: [&str; 5] = ["Picker", "Palette", "Gradient", "Contrast", "Mixer"];

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let body = crate::app::page_title(ui, &p, content, "Color", "");
    let picking = crate::sys::picker::active();
    let cur = if picking && app.color.pick_into == 0 { crate::sys::picker::live() } else { current(app) };

    // tabs next to the title
    let tw = ui.painter().layout_no_wrap("Color".into(), semi(24.0), p.text).size().x;
    if let Some(i) = w::pivot(ui, &p, pos2(content.left() + 28.0 + tw + 18.0, content.top() + 13.0), &TABS, app.s.color.tab, Id::new("ctab")) {
        app.s.color.tab = i;
    }

    // pick button, top right of the title row
    let pb = Rect::from_min_size(pos2(body.right() - 196.0, content.top() + 14.0), vec2(196.0, 34.0));
    let pick_text = if picking { "Picking... (Esc)" } else { "Pick from screen" };
    if cards::icon_text_button(ui, &p, pb, Id::new("pick"), glyph::EYEDROPPER, pick_text, true) && !picking {
        app.color.pick_into = 0;
        crate::sys::picker::start();
    }
    if body.width() > 900.0 {
        ui.painter().text(pos2(pb.left() - 14.0, pb.center().y), Align2::RIGHT_CENTER, "Ctrl+Alt+C from anywhere", font(12.0), p.text3);
    }

    match app.s.color.tab {
        1 => return lab::palette_tab(app, ui, body),
        2 => return lab::gradient_tab(app, ui, body),
        3 => return lab::contrast_tab(app, ui, body),
        4 => return super::mixer::tab(app, ui, body),
        _ => {}
    }

    let left_w = 340.0f32.min(body.width() * 0.45);
    let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
    let right = Rect::from_min_max(pos2(left.right() + 20.0, body.top()), body.max);

    // ---- left: square + hue + input + recent
    // square SV field, hue bar under it, 16px padding all round
    let sq_side = left_w - 32.0;
    let sq_panel = Rect::from_min_size(left.min, vec2(left_w, 16.0 + sq_side * 0.86 + 16.0 + 14.0 + 16.0));
    panel(ui, &p, sq_panel);
    let sq = Rect::from_min_size(sq_panel.min + vec2(16.0, 16.0), vec2(sq_side, sq_side * 0.86));
    sv_square(app, ui, sq);
    let hr = Rect::from_min_size(pos2(sq.left(), sq.bottom() + 16.0), vec2(sq.width(), 14.0));
    hue_bar(app, ui, hr);

    // type / paste a colour
    let ir = Rect::from_min_size(pos2(left.left(), sq_panel.bottom() + 16.0), vec2(left_w, 32.0));
    let resp = w::text_box(ui, &p, ir, Id::new("cinput"), &mut app.color.input, "Type or paste #hex, rgb(), hsl() to convert", None);
    if resp.changed() {
        match parse_color(&app.color.input) {
            Some(c) => {
                set_rgb(app, c);
                app.color.input_err = false;
            }
            None => app.color.input_err = !app.color.input.trim().is_empty(),
        }
    }
    if resp.lost_focus() && !app.color.input_err && !app.color.input.trim().is_empty() {
        let c = current(app);
        remember(app, c);
        app.color.input.clear();
    }
    if app.color.input_err {
        ui.painter().text(pos2(ir.right() - 10.0, ir.center().y), Align2::RIGHT_CENTER, "not a color", font(12.0), Color32::from_rgb(0xFF, 0x99, 0xA4));
    }

    // recent picks
    let rr = Rect::from_min_max(pos2(left.left(), ir.bottom() + 16.0), pos2(left.right(), left.bottom()));
    if rr.height() > 60.0 {
        panel(ui, &p, rr);
        cards::caption(ui, &p, rr.min + vec2(16.0, 14.0), "Recent");
        let hist = app.s.color.history.clone();
        // export the palette (Aseprite / GIMP / Krita read .gpl; Lospec uses .hex)
        if !hist.is_empty() {
            let mb = Rect::from_min_size(pos2(rr.right() - 44.0, rr.top() + 6.0), vec2(36.0, 28.0));
            if cards::tool_button(ui, &p, mb, Id::new("palmenu"), glyph::MORE, "Export palette") {
                let items = vec![
                    w::MenuItem::act("pal:css", "Copy as CSS variables", glyph::COPY),
                    w::MenuItem::act("pal:hex", "Copy hex list", glyph::COPY),
                    w::MenuItem::Sep,
                    w::MenuItem::act("pal:gpl", "Save .gpl (Aseprite, GIMP, Krita)", glyph::DOWNLOAD),
                    w::MenuItem::act("pal:lospec", "Save .hex (Lospec)", glyph::DOWNLOAD),
                    w::MenuItem::act("pal:png", "Save swatch .png", glyph::DOWNLOAD),
                    w::MenuItem::Sep,
                    w::MenuItem::act("pal:clear", "Clear recent", glyph::DELETE),
                ];
                app.open_menu(ui.ctx(), mb.left_bottom(), items);
            }
        }
        if let Some(id) = app.take_pick("pal:") {
            export_palette(app, id, &hist);
        }
        if hist.is_empty() {
            ui.painter().text(pos2(rr.left() + 16.0, rr.top() + 52.0), Align2::LEFT_CENTER, "Picked and saved colors land here", font(12.0), p.text3);
        }
        let cell = 30.0;
        let gap = 8.0;
        let per = ((rr.width() - 32.0 + gap) / (cell + gap)).floor().max(1.0) as usize;
        for (i, c) in hist.iter().enumerate() {
            let x = rr.left() + 16.0 + (i % per) as f32 * (cell + gap);
            let y = rr.top() + 40.0 + (i / per) as f32 * (cell + gap);
            if y + cell > rr.bottom() - 8.0 {
                break;
            }
            let cr = Rect::from_min_size(pos2(x, y), vec2(cell, cell));
            let r = ui.interact(cr, Id::new("hist").with(i), Sense::click());
            swatch(ui.painter(), &p, cr, *c, r.hovered());
            if r.clicked() {
                set_rgb(app, *c);
            }
            if r.secondary_clicked() {
                app.copy(&hex(*c));
            }
            r.on_hover_text(format!("{}  (right-click copies)", hex(*c)));
        }
    }

    // ---- right: preview + values
    let pv = Rect::from_min_size(right.min, vec2(right.width(), 132.0));
    panel(ui, &p, pv);
    let big = Rect::from_min_size(pv.min + vec2(16.0, 16.0), vec2(160.0, 100.0));
    ui.painter().rect_filled(big, w::r(6), c32(cur));
    ui.painter().rect_stroke(big, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    let tx = big.right() + 20.0;
    ui.painter().text(pos2(tx, pv.top() + 34.0), Align2::LEFT_CENTER, hex(cur), semi(26.0), p.text);
    ui.painter().text(pos2(tx, pv.top() + 64.0), Align2::LEFT_CENTER, name_for(cur), font(13.0), p.text2);
    // contrast chips
    let mut cx = tx;
    for (bg, label) in [([255u8, 255, 255], "on white"), ([0u8, 0, 0], "on black")] {
        let ratio = contrast(cur, bg);
        let grade = if ratio >= 7.0 { "AAA" } else if ratio >= 4.5 { "AA" } else if ratio >= 3.0 { "AA large" } else { "Fail" };
        let chip = Rect::from_min_size(pos2(cx, pv.top() + 86.0), vec2(132.0, 30.0));
        ui.painter().rect_filled(chip, w::r(6), c32(bg));
        ui.painter().text(pos2(chip.left() + 10.0, chip.center().y), Align2::LEFT_CENTER, "Aa", semi(15.0), c32(cur));
        let tc = if bg[0] == 255 { Color32::from_gray(40) } else { Color32::from_gray(220) };
        ui.painter().text(pos2(chip.left() + 38.0, chip.center().y), Align2::LEFT_CENTER, format!("{ratio:.1}  {grade}"), font(12.0), tc);
        ui.painter().rect_stroke(chip, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        cx += 140.0;
        let _ = label;
    }
    let save = Rect::from_min_size(pos2(pv.right() - 16.0 - 40.0, pv.top() + 16.0), vec2(40.0, 32.0));
    if cards::tool_button(ui, &p, save, Id::new("csave"), glyph::STAR, "Save to Recent") {
        let c = current(app);
        remember(app, c);
        app.toast(format!("Saved {}", hex(c)));
    }

    // values
    let vals = values(cur);
    let vr = Rect::from_min_size(pos2(right.left(), pv.bottom() + 16.0), vec2(right.width(), 16.0 + 36.0 * vals.len() as f32));
    panel(ui, &p, vr);
    let half = right.width() > 640.0;
    let rows_per_col = if half { vals.len().div_ceil(2) } else { vals.len() };
    let vr = if half { Rect::from_min_size(vr.min, vec2(vr.width(), 16.0 + 36.0 * rows_per_col as f32)) } else { vr };
    let mut copied = None;
    for (i, (label, v)) in vals.iter().enumerate() {
        let (col, row) = (i / rows_per_col, i % rows_per_col);
        let cw = if half { (vr.width() - 24.0) / 2.0 } else { vr.width() - 16.0 };
        let r = Rect::from_min_size(pos2(vr.left() + 8.0 + col as f32 * (cw + 8.0), vr.top() + 8.0 + row as f32 * 36.0), vec2(cw, 34.0));
        if cards::value_row(ui, &p, r, Id::new("val").with(i), label, v) {
            copied = Some(v.clone());
        }
    }
    if let Some(v) = copied {
        app.copy(&v);
    }

    // shades + harmonies
    let sr = Rect::from_min_max(pos2(right.left(), vr.bottom() + 16.0), right.max);
    if sr.height() > 120.0 {
        panel(ui, &p, sr);
        cards::caption(ui, &p, sr.min + vec2(16.0, 14.0), "Tints and shades");
        let lab = oklab(cur);
        let n = 11;
        let sw = (sr.width() - 32.0) / n as f32;
        let mut pick = None;
        for i in 0..n {
            let l = 0.97 - i as f32 * (0.97 - 0.18) / (n - 1) as f32;
            // keep chroma, fade it a little at the extremes so the ends don't clip
            let k = 1.0 - ((l - 0.6).abs() / 0.45).powi(2).min(0.9);
            let c = from_oklab(l, lab[1] * k, lab[2] * k);
            let cr = Rect::from_min_size(pos2(sr.left() + 16.0 + i as f32 * sw, sr.top() + 40.0), vec2(sw - 4.0, 34.0));
            let r = ui.interact(cr, Id::new("shade").with(i), Sense::click());
            ui.painter().rect_filled(cr, w::r(4), c32(c));
            if r.hovered() {
                ui.painter().rect_stroke(cr.expand(2.0), w::r(6), Stroke::new(1.5, p.text), StrokeKind::Inside);
            }
            if r.clicked() {
                pick = Some(c);
            }
            r.on_hover_text(hex(c));
        }
        let hy = sr.top() + 92.0;
        if sr.bottom() - hy > 64.0 {
            cards::caption(ui, &p, pos2(sr.left() + 16.0, hy), "Harmonies");
            let hsv = rgb_to_hsv(cur);
            let sets: [(&str, Vec<f32>); 4] = [("Complement", vec![0.0, 180.0]), ("Analogous", vec![-30.0, 0.0, 30.0]), ("Triadic", vec![0.0, 120.0, 240.0]), ("Split", vec![0.0, 150.0, 210.0])];
            let gw = (sr.width() - 32.0 - 3.0 * 16.0) / 4.0;
            for (gi, (name, offs)) in sets.iter().enumerate() {
                let gx = sr.left() + 16.0 + gi as f32 * (gw + 16.0);
                let cw = gw / offs.len() as f32;
                for (k, o) in offs.iter().enumerate() {
                    let c = hsv_to_rgb(hsv[0] + o, hsv[1], hsv[2]);
                    let cr = Rect::from_min_size(pos2(gx + k as f32 * cw, hy + 26.0), vec2(cw - 3.0, 30.0));
                    let r = ui.interact(cr, Id::new("harm").with((gi, k)), Sense::click());
                    ui.painter().rect_filled(cr, w::r(4), c32(c));
                    if r.hovered() {
                        ui.painter().rect_stroke(cr.expand(2.0), w::r(6), Stroke::new(1.5, p.text), StrokeKind::Inside);
                    }
                    if r.clicked() {
                        pick = Some(c);
                    }
                    r.on_hover_text(hex(c));
                }
                ui.painter().text(pos2(gx, hy + 70.0), Align2::LEFT_CENTER, *name, font(12.0), p.text2);
            }
        }
        if let Some(c) = pick {
            set_rgb(app, c);
            app.copy(&hex(c));
        }
    }
    let _ = (icon(1.0), Page::Color);
}

fn values(c: [u8; 3]) -> Vec<(&'static str, String)> {
    let hsl = rgb_to_hsl(c);
    let hsv = rgb_to_hsv(c);
    let lab = oklab(c);
    let ch = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    let hue = lab[2].atan2(lab[1]).to_degrees().rem_euclid(360.0);
    vec![
        ("HEX", hex(c)),
        ("RGB", format!("rgb({}, {}, {})", c[0], c[1], c[2])),
        ("HSL", format!("hsl({:.0}, {:.0}%, {:.0}%)", hsl[0], hsl[1] * 100.0, hsl[2] * 100.0)),
        ("HSV", format!("hsv({:.0}, {:.0}%, {:.0}%)", hsv[0], hsv[1] * 100.0, hsv[2] * 100.0)),
        ("OKLCH", format!("oklch({:.1}% {:.3} {:.0})", lab[0] * 100.0, ch, hue)),
        ("Float", format!("{:.3}, {:.3}, {:.3}", c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0)),
        ("Linear", format!("{:.4}, {:.4}, {:.4}", lin(c[0]), lin(c[1]), lin(c[2]))),
        ("Int", format!("{}", (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)),
    ]
}

/// A rough, friendly name ("Deep blue", "Light warm grey").
pub fn name_for(c: [u8; 3]) -> String {
    let hsl = rgb_to_hsl(c);
    let (h, s, l) = (hsl[0], hsl[1], hsl[2]);
    let tone = if l < 0.12 {
        "Near black"
    } else if l > 0.94 {
        "Near white"
    } else {
        ""
    };
    if !tone.is_empty() {
        return tone.into();
    }
    let light = if l < 0.3 { "Deep " } else if l > 0.72 { "Light " } else { "" };
    let name = match h {
        _ if s < 0.12 => "grey",
        h if h < 12.0 => "red",
        h if h < 35.0 => "orange",
        h if h < 50.0 => "amber",
        h if h < 66.0 => "yellow",
        h if h < 90.0 => "lime",
        h if h < 150.0 => "green",
        h if h < 175.0 => "teal",
        h if h < 200.0 => "cyan",
        h if h < 245.0 => "blue",
        h if h < 275.0 => "indigo",
        h if h < 300.0 => "violet",
        h if h < 335.0 => "pink",
        _ => "red",
    };
    let soft = if (0.12..0.35).contains(&s) { "muted " } else { "" };
    let s = format!("{light}{soft}{name}");
    let mut ch = s.chars();
    ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
}

fn swatch(painter: &egui::Painter, p: &Palette, r: Rect, c: [u8; 3], hot: bool) {
    painter.rect_filled(r, w::r(6), c32(c));
    painter.rect_stroke(r, w::r(6), Stroke::new(1.0, if hot { p.text } else { p.card_border }), StrokeKind::Inside);
}

fn sv_square(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    sv_square_at(ui, &p, r, Id::new("svsq"), &mut app.s.color.hsv);
}

/// Saturation / value square for `hsv` (hue fixed). Returns true while it changes the colour.
pub fn sv_square_at(ui: &mut Ui, p: &Palette, r: Rect, id: Id, hsv: &mut [f32; 3]) -> bool {
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let mut changed = false;
    if let (true, Some(pp)) = (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on(), resp.interact_pointer_pos()) {
        hsv[1] = ((pp.x - r.left()) / r.width()).clamp(0.0, 1.0);
        hsv[2] = 1.0 - ((pp.y - r.top()) / r.height()).clamp(0.0, 1.0);
        changed = true;
    }
    let [h, s, v] = *hsv;
    // vertex-coloured grid; colours are exact at the vertices, interpolated between
    let n = 16;
    let mut mesh = Mesh::default();
    for j in 0..=n {
        for i in 0..=n {
            let (fs, fv) = (i as f32 / n as f32, 1.0 - j as f32 / n as f32);
            mesh.colored_vertex(pos2(r.left() + r.width() * i as f32 / n as f32, r.top() + r.height() * j as f32 / n as f32), c32(hsv_to_rgb(h, fs, fv)));
        }
    }
    for j in 0..n {
        for i in 0..n {
            let a = (j * (n + 1) + i) as u32;
            let b = a + 1;
            let c = a + n as u32 + 1;
            let d = c + 1;
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(b, d, c);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    // round the corners by painting the card colour over them
    ui.painter().rect_stroke(r.expand(4.0), w::r(10), Stroke::new(7.0, p.card), StrokeKind::Inside);
    let at = pos2(r.left() + s * r.width(), r.top() + (1.0 - v) * r.height());
    ui.painter().circle_stroke(at, 8.0, Stroke::new(1.0, Color32::from_black_alpha(140)));
    ui.painter().circle_stroke(at, 7.0, Stroke::new(2.0, Color32::WHITE));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    changed
}

fn hue_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    hue_bar_at(ui, &p, r, Id::new("huebar"), &mut app.s.color.hsv);
}

/// The rainbow strip under the square: drags `hsv[0]`. Returns true while it changes the colour.
pub fn hue_bar_at(ui: &mut Ui, p: &Palette, r: Rect, id: Id, hsv: &mut [f32; 3]) -> bool {
    let resp = ui.interact(r.expand2(vec2(0.0, 6.0)), id, Sense::click_and_drag());
    let mut changed = false;
    if let (true, Some(pp)) = (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on(), resp.interact_pointer_pos()) {
        hsv[0] = ((pp.x - r.left()) / r.width()).clamp(0.0, 0.9999) * 360.0;
        changed = true;
    }
    let mut mesh = Mesh::default();
    let segs = 12;
    for i in 0..=segs {
        let x = r.left() + r.width() * i as f32 / segs as f32;
        let c = c32(hsv_to_rgb(360.0 * i as f32 / segs as f32, 1.0, 1.0));
        mesh.colored_vertex(pos2(x, r.top()), c);
        mesh.colored_vertex(pos2(x, r.bottom()), c);
    }
    for i in 0..segs as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    ui.painter().add(Shape::mesh(mesh));
    ui.painter().rect_stroke(r.expand(2.0), w::r(9), Stroke::new(3.0, p.card), StrokeKind::Inside);
    let x = r.left() + hsv[0] / 360.0 * r.width();
    let thumb = Rect::from_center_size(pos2(x, r.center().y), vec2(8.0, r.height() + 8.0));
    ui.painter().rect_filled(thumb, w::r(4), Color32::WHITE);
    ui.painter().rect_stroke(thumb, w::r(4), Stroke::new(1.0, Color32::from_black_alpha(120)), StrokeKind::Outside);
    let _: Option<Pos2> = None;
    changed
}
