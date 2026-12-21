//! Color page tabs past the picker: palette generator, gradient generator, contrast checker.
//! Everything perceptual runs in OKLab/OKLCH (from color.rs), gamut-mapped back into sRGB by trimming chroma.

use super::cards::{self, panel};
use super::color::{self as col, c32, contrast, hex, oklab, parse_color};
use super::widgets as w;
use crate::app::App;
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stop {
    pub c: [u8; 3],
    /// 0..1 along the gradient
    pub at: f32,
}

pub fn default_stops() -> Vec<Stop> {
    vec![
        Stop { c: [0xFF, 0x5A, 0x36], at: 0.0 },
        Stop { c: [0xE8, 0x6A, 0xC5], at: 0.5 },
        Stop { c: [0x4C, 0xC2, 0xFF], at: 1.0 },
    ]
}

#[derive(Default)]
pub struct State {
    pub grad_sel: usize,
    pub grad_hex: String,
    pub fg_in: String,
    pub bg_in: String,
    /// when the palette last regenerated (columns fade in)
    pub pal_t: f64,
}

// ---------------------------------------------------------------- OKLCH helpers

pub fn lch(c: [u8; 3]) -> [f32; 3] {
    let [l, a, b] = oklab(c);
    [l, (a * a + b * b).sqrt(), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

/// OKLCH -> sRGB, trimming chroma (binary search) until it fits instead of clipping channels (which shifts hue).
pub fn oklch(l: f32, c: f32, h: f32) -> [u8; 3] {
    let l = l.clamp(0.0, 1.0);
    let (s, co) = h.to_radians().sin_cos();
    let fits = |c: f32| col::oklab_linear(l, c * co, c * s).iter().all(|v| (-0.0005..=1.0005).contains(v));
    let mut c = c.max(0.0);
    if !fits(c) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..14 {
            let m = (lo + hi) / 2.0;
            if fits(m) {
                lo = m
            } else {
                hi = m
            }
        }
        c = lo;
    }
    col::from_oklab(l, c * co, c * s)
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

/// Readable text colour on `c` (white or near-black, whichever contrasts more).
fn ink(c: [u8; 3]) -> [u8; 3] {
    let (wh, bk) = ([255, 255, 255], [0x14, 0x14, 0x18]);
    if contrast(c, wh) >= contrast(c, bk) {
        wh
    } else {
        bk
    }
}

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// -1..1
    fn s(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
    fn f(&mut self) -> f32 {
        (self.s() + 1.0) / 2.0
    }
}

fn new_seed() -> u64 {
    let b = crate::sys::random_bytes(8);
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]).max(1)
}

// ---------------------------------------------------------------- palette generator

pub const SCHEMES: [&str; 7] = ["Analogous", "Mono", "Complement", "Triadic", "Tetradic", "Split", "Surprise"];

/// Five colours around `base`. Seed 0 = the exact scheme; any other seed jitters it (and Surprise picks its own
/// base and scheme). The base itself stays in the middle slot unless it's Surprise.
pub fn generate(base: [u8; 3], scheme: usize, seed: u64) -> [[u8; 3]; 5] {
    let mut rng = Rng::new(seed);
    let [mut l0, mut c0, mut h0] = lch(base);
    let surprise = scheme == 6;
    let scheme = if surprise {
        h0 = rng.f() * 360.0;
        l0 = 0.55 + rng.f() * 0.22;
        c0 = 0.08 + rng.f() * 0.1;
        (rng.next() % 6) as usize
    } else {
        scheme
    };
    c0 = c0.max(0.035); // greys still get a hint of hue
    let up = 0.95 - l0;
    // (hue offset, lightness offset, chroma multiplier)
    let plan: [(f32, f32, f32); 5] = match scheme {
        0 => [(-50.0, 0.12, 0.7), (-25.0, 0.05, 0.9), (0.0, 0.0, 1.0), (25.0, -0.06, 0.9), (50.0, -0.14, 0.75)],
        1 => [(0.0, up * 0.82, 0.25), (0.0, up * 0.45, 0.6), (0.0, 0.0, 1.0), (0.0, -l0 * 0.3, 0.85), (0.0, -l0 * 0.55, 0.6)],
        2 => [(0.0, 0.22, 0.45), (0.0, 0.1, 0.8), (0.0, 0.0, 1.0), (180.0, 0.0, 0.9), (180.0, -0.16, 0.8)],
        3 => [(240.0, 0.14, 0.55), (120.0, 0.04, 0.9), (0.0, 0.0, 1.0), (120.0, -0.14, 0.8), (240.0, -0.04, 0.9)],
        4 => [(90.0, 0.1, 0.8), (270.0, 0.0, 0.9), (0.0, 0.0, 1.0), (180.0, 0.0, 0.9), (0.0, -0.3, 0.45)],
        _ => [(150.0, 0.14, 0.7), (0.0, 0.22, 0.4), (0.0, 0.0, 1.0), (210.0, 0.0, 0.9), (150.0, -0.16, 0.8)],
    };
    let mut out = [[0u8; 3]; 5];
    for (i, &(dh, dl, cm)) in plan.iter().enumerate() {
        let keep = i == 2 && !surprise;
        if keep {
            out[i] = base;
            // advance the rng anyway so jitter on the other slots doesn't depend on this branch
            rng.next();
            continue;
        }
        let (jh, jl, jc) = if seed != 0 { (rng.s() * 12.0, rng.s() * 0.05, 1.0 + rng.s() * 0.18) } else { (0.0, 0.0, 1.0) };
        out[i] = oklch((l0 + dl + jl).clamp(0.2, 0.97), c0 * cm * jc, h0 + dh + jh);
    }
    out
}

fn sync_palette(app: &mut App) {
    let base = col::current(app);
    let c = &mut app.s.color;
    let had = c.pal.len();
    c.pal.resize(5, [0; 3]);
    c.pal_lock.resize(5, false);
    let g = generate(base, c.pal_scheme.min(6), c.pal_seed);
    for i in 0..5 {
        if !c.pal_lock[i] || i >= had {
            c.pal[i] = g[i];
        }
    }
}

fn regenerate(app: &mut App) {
    app.s.color.pal_seed = new_seed();
    app.color.lab.pal_t = app.now;
}

pub fn palette_tab(app: &mut App, ui: &mut Ui, body: Rect) {
    let p = app.pal.clone();
    sync_palette(app);

    // ---- controls
    let seg_w = (body.width() - 340.0).clamp(360.0, 600.0);
    let sr = Rect::from_min_size(body.min, vec2(seg_w, 34.0));
    if let Some(i) = cards::segmented(ui, &p, sr, Id::new("pscheme"), &SCHEMES, app.s.color.pal_scheme) {
        app.s.color.pal_scheme = i;
        // Surprise wants a fresh roll; the others start from the exact scheme
        app.s.color.pal_seed = if i == 6 { new_seed() } else { 0 };
        app.color.lab.pal_t = app.now;
        sync_palette(app);
    }
    let gb = Rect::from_min_size(pos2(body.right() - 138.0, body.top()), vec2(138.0, 34.0));
    let typing = ui.memory(|m| m.focused().is_some());
    if cards::icon_text_button(ui, &p, gb, Id::new("pgen"), glyph::SPARKLE, "Generate", true) || (!typing && ui.input(|i| i.key_pressed(egui::Key::Space))) {
        regenerate(app);
        sync_palette(app);
    }
    let pal = app.s.color.pal.clone();
    let mb = Rect::from_min_size(pos2(gb.left() - 46.0, body.top() + 1.0), vec2(38.0, 32.0));
    if cards::tool_button(ui, &p, mb, Id::new("pexport"), glyph::MORE, "Export palette") {
        let items = vec![
            w::MenuItem::act("lab:css", "Copy as CSS variables", glyph::COPY),
            w::MenuItem::act("lab:hex", "Copy hex list", glyph::COPY),
            w::MenuItem::Sep,
            w::MenuItem::act("lab:gpl", "Save .gpl (Aseprite, GIMP, Krita)", glyph::DOWNLOAD),
            w::MenuItem::act("lab:lospec", "Save .hex (Lospec)", glyph::DOWNLOAD),
            w::MenuItem::act("lab:png", "Save swatch .png", glyph::DOWNLOAD),
        ];
        app.open_menu(ui.ctx(), mb.left_bottom(), items);
    }
    if let Some(id) = app.take_pick("lab:") {
        col::export_palette(app, &id.replacen("lab:", "pal:", 1), &pal);
    }
    let sb = Rect::from_min_size(pos2(mb.left() - 42.0, body.top() + 1.0), vec2(38.0, 32.0));
    if cards::tool_button(ui, &p, sb, Id::new("psave"), glyph::STAR, "Save all five to Recent") {
        for c in pal.iter().rev() {
            col::remember(app, *c);
        }
        app.toast("Saved the palette to Recent");
    }
    let hint = if sb.left() - sr.right() > 170.0 { "Space rolls a new one" } else { "" };
    ui.painter().text(pos2(sr.right() + 16.0, sr.center().y), Align2::LEFT_CENTER, hint, font(12.0), p.text3);

    // ---- the strip
    let prev_h = if body.height() > 560.0 { 176.0 } else { 0.0 };
    let strip = Rect::from_min_max(pos2(body.left(), body.top() + 50.0), pos2(body.right(), body.bottom() - if prev_h > 0.0 { prev_h + 16.0 } else { 0.0 }));
    let gap = 10.0;
    let cw = (strip.width() - gap * 4.0) / 5.0;
    let fade = (((app.now - app.color.lab.pal_t) / 0.35) as f32).clamp(0.0, 1.0);
    let mut copy = None;
    let mut base = None;
    for (i, c) in pal.iter().enumerate() {
        let cr = Rect::from_min_size(pos2(strip.left() + i as f32 * (cw + gap), strip.top()), vec2(cw, strip.height()));
        let resp = ui.interact(cr, Id::new("pcol").with(i), Sense::click());
        let locked = app.s.color.pal_lock[i];
        // staggered fade-in after a roll; locked columns don't move
        let t = if locked { 1.0 } else { ((fade * 1.6 - i as f32 * 0.15).clamp(0.0, 1.0)).powf(0.6) };
        let shown = c32(*c).gamma_multiply(0.35 + 0.65 * t);
        ui.painter().rect_filled(cr, w::r(10), if p.dark { Color32::BLACK } else { Color32::WHITE });
        ui.painter().rect_filled(cr, w::r(10), shown);
        if resp.hovered() {
            ui.painter().rect_stroke(cr, w::r(10), Stroke::new(1.0, Color32::from_white_alpha(40)), StrokeKind::Inside);
        }
        let ik = c32(ink(*c));
        let soft = ik.gamma_multiply(0.72);
        let by = cr.bottom() - 34.0;
        ui.painter()
            .text(pos2(cr.center().x, by - 22.0), Align2::CENTER_CENTER, hex(*c), semi(if cw > 140.0 { 20.0 } else { 16.0 }), ik);
        ui.painter().text(pos2(cr.center().x, by + 2.0), Align2::CENTER_CENTER, col::name_for(*c), font(12.0), soft);
        // buttons (lock, copy, open in picker) show on hover; a locked column always shows its lock
        let inside = ui.rect_contains_pointer(cr);
        let bw = 34.0;
        let row = Rect::from_center_size(pos2(cr.center().x, cr.top() + 30.0), vec2(bw * 3.0 + 8.0, 32.0));
        let btns = [(glyph::LOCK, "Lock (keeps it when you generate)"), (glyph::COPY, "Copy hex"), (glyph::EYEDROPPER, "Open in picker")];
        for (k, (g, tip)) in btns.iter().enumerate() {
            let on = k == 0 && locked;
            if !inside && !on {
                continue;
            }
            // alone (not hovered) the lock sits centred
            let br = if inside {
                Rect::from_min_size(pos2(row.left() + k as f32 * (bw + 4.0), row.top()), vec2(bw, 32.0))
            } else {
                Rect::from_center_size(row.center(), vec2(bw, 32.0))
            };
            let r = ui.interact(br, Id::new("pbtn").with((i, k)), Sense::click());
            if r.hovered() || on {
                ui.painter().rect_filled(br, w::r(6), ik.gamma_multiply(if on { 0.22 } else { 0.14 }));
            }
            ui.painter().text(br.center(), Align2::CENTER_CENTER, *g, icon(14.0), if on || r.hovered() { ik } else { soft });
            if r.clicked() {
                match k {
                    0 => app.s.color.pal_lock[i] = !locked,
                    1 => copy = Some(*c),
                    _ => base = Some(*c),
                }
            }
            r.on_hover_text(*tip);
        }
        if resp.clicked() {
            copy = Some(*c);
        }
    }
    if let Some(c) = copy {
        app.copy(&hex(c));
    }
    if let Some(c) = base {
        col::set_rgb(app, c);
        app.s.color.tab = 0;
    }

    // ---- in use: light and dark mock cards built from the palette's roles
    if prev_h > 0.0 {
        let pr = Rect::from_min_size(pos2(body.left(), body.bottom() - prev_h), vec2(body.width(), prev_h));
        panel(ui, &p, pr);
        cards::caption(ui, &p, pr.min + vec2(16.0, 14.0), "In use");
        let mut by_l: Vec<[u8; 3]> = pal.clone();
        by_l.sort_by(|a, b| lch(*b)[0].total_cmp(&lch(*a)[0]));
        let (lightest, darkest) = (by_l[0], by_l[4]);
        let mut by_c: Vec<[u8; 3]> = by_l[1..4].to_vec();
        by_c.sort_by(|a, b| lch(*b)[1].total_cmp(&lch(*a)[1]));
        let (acc, acc2) = (by_c[0], by_c[1]);
        let lw = (pr.width() - 48.0) / 2.0;
        let mr = Rect::from_min_size(pr.min + vec2(16.0, 40.0), vec2(lw, pr.height() - 56.0));
        let lbg = mix(lightest, [255, 255, 255], 0.55);
        let dl = lch(darkest);
        let dbg = oklch(0.2, dl[1] * 0.5, dl[2]);
        mock(ui, mr, lbg, darkest, acc, acc2, &pal, "Light");
        mock(ui, mr.translate(vec2(lw + 16.0, 0.0)), dbg, mix(lightest, [255, 255, 255], 0.4), acc, acc2, &pal, "Dark");
    }
}

/// A little app card in the palette's colours: avatar, heading, text lines, two buttons, swatch dots.
#[allow(clippy::too_many_arguments)]
fn mock(ui: &Ui, r: Rect, bg: [u8; 3], fg: [u8; 3], acc: [u8; 3], acc2: [u8; 3], pal: &[[u8; 3]], label: &str) {
    let pt = ui.painter();
    pt.rect_filled(r, w::r(8), c32(bg));
    let muted = c32(mix(fg, bg, 0.45));
    let faint = c32(mix(fg, bg, 0.82));
    let x = r.left() + 18.0;
    pt.circle_filled(pos2(x + 15.0, r.top() + 30.0), 15.0, c32(acc2));
    pt.text(pos2(x + 15.0, r.top() + 30.0), Align2::CENTER_CENTER, "K", semi(14.0), c32(ink(acc2)));
    pt.text(pos2(x + 42.0, r.top() + 22.0), Align2::LEFT_CENTER, "Weekend build", semi(15.0), c32(fg));
    pt.text(pos2(x + 42.0, r.top() + 40.0), Align2::LEFT_CENTER, format!("{label} theme \u{00B7} 5 colors"), font(11.0), muted);
    let lw = r.width() - 36.0;
    pt.rect_filled(Rect::from_min_size(pos2(x, r.top() + 60.0), vec2(lw * 0.78, 7.0)), w::r(3), faint);
    pt.rect_filled(Rect::from_min_size(pos2(x, r.top() + 74.0), vec2(lw * 0.55, 7.0)), w::r(3), faint);
    let b1 = Rect::from_min_size(pos2(x, r.bottom() - 40.0), vec2(104.0, 28.0));
    pt.rect_filled(b1, w::r(14), c32(acc));
    pt.text(b1.center(), Align2::CENTER_CENTER, "Get started", semi(12.0), c32(ink(acc)));
    let b2 = Rect::from_min_size(pos2(b1.right() + 8.0, b1.top()), vec2(70.0, 28.0));
    pt.rect_stroke(b2, w::r(14), Stroke::new(1.5, c32(acc2)), StrokeKind::Inside);
    pt.text(b2.center(), Align2::CENTER_CENTER, "Later", semi(12.0), c32(if contrast(acc2, bg) >= 3.0 { acc2 } else { fg }));
    for (i, c) in pal.iter().enumerate() {
        let c0 = pos2(r.right() - 18.0 - (4 - i) as f32 * 16.0, r.bottom() - 26.0);
        pt.circle_filled(c0, 6.0, c32(*c));
        pt.circle_stroke(c0, 6.0, Stroke::new(1.0, c32(mix(bg, fg, 0.15))));
    }
}

// ---------------------------------------------------------------- gradient generator

/// 256-entry colour ramp for the stops (OKLab or plain sRGB blending).
fn lut(stops: &[Stop], srgb: bool) -> Vec<[u8; 3]> {
    let mut s = stops.to_vec();
    s.sort_by(|a, b| a.at.total_cmp(&b.at));
    let labs: Vec<[f32; 3]> = s.iter().map(|x| oklab(x.c)).collect();
    (0..256)
        .map(|i| {
            let t = i as f32 / 255.0;
            if s.is_empty() {
                return [0; 3];
            }
            if t <= s[0].at {
                return s[0].c;
            }
            for k in 1..s.len() {
                if t <= s[k].at {
                    let span = (s[k].at - s[k - 1].at).max(1e-5);
                    let f = (t - s[k - 1].at) / span;
                    if srgb {
                        return mix(s[k - 1].c, s[k].c, f);
                    }
                    let (a, b) = (labs[k - 1], labs[k]);
                    return col::from_oklab(a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f);
                }
            }
            s[s.len() - 1].c
        })
        .collect()
}

/// Gradient position 0..1 of a point, CSS rules: angle 0 = to top, clockwise; radial = circle to the farthest corner.
fn grad_t(app_s: &col::Saved, r: Rect, pt: Pos2) -> f32 {
    if app_s.grad_radial {
        let c = pos2(r.left() + r.width() * app_s.grad_center[0], r.top() + r.height() * app_s.grad_center[1]);
        let far = [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].iter().map(|k| k.distance(c)).fold(1.0f32, f32::max);
        (pt.distance(c) / far).clamp(0.0, 1.0)
    } else {
        let a = app_s.grad_angle.to_radians();
        let d = vec2(a.sin(), -a.cos());
        let len = (r.width() * a.sin()).abs() + (r.height() * a.cos()).abs();
        (((pt - r.center()).dot(d)) / len.max(1.0) + 0.5).clamp(0.0, 1.0)
    }
}

fn draw_gradient(painter: &egui::Painter, s: &col::Saved, lut: &[[u8; 3]], r: Rect) {
    // 24 px cells: colours are exact at the vertices and the ramp is smooth, so finer buys nothing visible
    let (nx, ny) = (((r.width() / 24.0).ceil() as usize).max(2), ((r.height() / 24.0).ceil() as usize).max(2));
    let mut mesh = Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let pt = pos2(r.left() + r.width() * i as f32 / nx as f32, r.top() + r.height() * j as f32 / ny as f32);
            let t = grad_t(s, r, pt);
            mesh.colored_vertex(pt, c32(lut[(t * 255.0).round() as usize]));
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

pub fn css(s: &col::Saved) -> String {
    let mut st = s.grad.clone();
    st.sort_by(|a, b| a.at.total_cmp(&b.at));
    let stops: Vec<String> = st.iter().map(|x| format!("{} {:.0}%", hex(x.c).to_lowercase(), x.at * 100.0)).collect();
    let space = if s.grad_srgb { "" } else { " in oklab" };
    if s.grad_radial {
        format!(
            "radial-gradient(circle at {:.0}% {:.0}%{space}, {})",
            s.grad_center[0] * 100.0,
            s.grad_center[1] * 100.0,
            stops.join(", ")
        )
    } else {
        format!("linear-gradient({:.0}deg{space}, {})", s.grad_angle, stops.join(", "))
    }
}

/// Full-size RGBA render of the gradient (for copy / save), via the LUT so it's cheap.
fn render(s: &col::Saved, wd: usize, ht: usize) -> Vec<u8> {
    let lut = lut(&s.grad, s.grad_srgb);
    let r = Rect::from_min_size(Pos2::ZERO, vec2(wd as f32, ht as f32));
    let mut px = vec![255u8; wd * ht * 4];
    for y in 0..ht {
        for x in 0..wd {
            let t = grad_t(s, r, pos2(x as f32 + 0.5, y as f32 + 0.5));
            let c = lut[(t * 255.0).round() as usize];
            let k = (y * wd + x) * 4;
            px[k..k + 3].copy_from_slice(&c);
        }
    }
    px
}

const PRESETS: [(&str, &[u32], f32); 8] = [
    ("Ember", &[0xFF5A36, 0xFFB15C, 0xFFE29A], 120.0),
    ("Lagoon", &[0x0B3D5C, 0x1E8FB3, 0x7FE3D8], 160.0),
    ("Aurora", &[0x14213D, 0x2EC4B6, 0xC6F68D], 200.0),
    ("Bloom", &[0xE86AC5, 0x9C7BF2, 0x4CC2FF], 135.0),
    ("Peach", &[0xFFECD2, 0xFCB69F], 135.0),
    ("Dusk", &[0x2B1055, 0xD53369, 0xFFB86C], 180.0),
    ("Mint", &[0xD4FC79, 0x96E6A1], 120.0),
    ("Steel", &[0x1E1E2E, 0x485563, 0x9DA9B5], 180.0),
];

fn rgb_of(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

pub fn gradient_tab(app: &mut App, ui: &mut Ui, body: Rect) {
    let p = app.pal.clone();
    if app.s.color.grad.len() < 2 {
        app.s.color.grad = default_stops();
    }
    let n = app.s.color.grad.len();
    app.color.lab.grad_sel = app.color.lab.grad_sel.min(n - 1);
    let sel = app.color.lab.grad_sel;
    let ramp = lut(&app.s.color.grad, app.s.color.grad_srgb);

    // ---- preview (drag to aim a linear one, or move the centre of a radial one)
    let ctl_h = if body.width() < 900.0 { 186.0 } else { 140.0 };
    let out_h = 112.0;
    let pv = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - ctl_h - out_h - 32.0));
    panel(ui, &p, pv);
    let gr = pv.shrink(12.0);
    draw_gradient(ui.painter(), &app.s.color, &ramp, gr);
    ui.painter().rect_stroke(gr.expand(4.0), w::r(12), Stroke::new(7.0, p.card), StrokeKind::Inside);
    let resp = ui.interact(gr, Id::new("gpv"), Sense::click_and_drag());
    if let (true, Some(pp)) = (resp.dragged() || resp.is_pointer_button_down_on(), resp.interact_pointer_pos()) {
        if app.s.color.grad_radial {
            app.s.color.grad_center = [((pp.x - gr.left()) / gr.width()).clamp(0.0, 1.0), ((pp.y - gr.top()) / gr.height()).clamp(0.0, 1.0)];
        } else {
            let d = pp - gr.center();
            if d.length() > 6.0 {
                // snap to whole degrees (and to 15s while Shift is held)
                let a = d.x.atan2(-d.y).to_degrees().rem_euclid(360.0);
                let step = if ui.input(|i| i.modifiers.shift) { 15.0 } else { 1.0 };
                app.s.color.grad_angle = ((a / step).round() * step).rem_euclid(360.0);
            }
        }
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let shadow = Stroke::new(3.5, Color32::from_black_alpha(70));
        let line = Stroke::new(2.0, Color32::from_white_alpha(230));
        if app.s.color.grad_radial {
            let c = pos2(gr.left() + gr.width() * app.s.color.grad_center[0], gr.top() + gr.height() * app.s.color.grad_center[1]);
            ui.painter().circle_stroke(c, 9.0, shadow);
            ui.painter().circle_stroke(c, 9.0, line);
        } else {
            let a = app.s.color.grad_angle.to_radians();
            let d = vec2(a.sin(), -a.cos());
            let len = gr.height().min(gr.width()) * 0.32;
            let (a0, a1) = (gr.center() - d * len, gr.center() + d * len);
            let perp = vec2(-d.y, d.x) * 7.0;
            for st in [shadow, line] {
                ui.painter().line_segment([a0, a1], st);
                ui.painter().line_segment([a1, a1 - d * 10.0 + perp], st);
                ui.painter().line_segment([a1, a1 - d * 10.0 - perp], st);
            }
        }
        let tip = if app.s.color.grad_radial {
            "Drag to move the centre".to_string()
        } else {
            format!("{:.0}\u{00B0}  \u{00B7}  drag to aim, Shift snaps", app.s.color.grad_angle)
        };
        let g = ui.painter().layout_no_wrap(tip, font(12.0), Color32::WHITE);
        let tr = Rect::from_min_size(pos2(gr.left() + 12.0, gr.bottom() - 12.0 - 26.0), vec2(g.size().x + 20.0, 26.0));
        ui.painter().rect_filled(tr, w::r(13), Color32::from_black_alpha(110));
        ui.painter().galley(pos2(tr.left() + 10.0, tr.center().y - g.size().y / 2.0), g, Color32::WHITE);
    }

    // ---- stops
    let cp = Rect::from_min_size(pos2(body.left(), pv.bottom() + 16.0), vec2(body.width(), ctl_h));
    panel(ui, &p, cp);
    cards::caption(ui, &p, cp.min + vec2(16.0, 14.0), "Stops");
    ui.painter().text(
        pos2(cp.left() + 62.0, cp.top() + 21.0),
        Align2::LEFT_CENTER,
        "click the bar to add one, right-click a handle to remove it",
        font(12.0),
        p.text3,
    );
    let bar = Rect::from_min_max(pos2(cp.left() + 24.0, cp.top() + 42.0), pos2(cp.right() - 24.0, cp.top() + 64.0));
    {
        let mut m = Mesh::default();
        for i in 0..=64 {
            let t = i as f32 / 64.0;
            let x = bar.left() + bar.width() * t;
            let c = c32(ramp[(t * 255.0).round() as usize]);
            m.colored_vertex(pos2(x, bar.top()), c);
            m.colored_vertex(pos2(x, bar.bottom()), c);
        }
        for i in 0..64u32 {
            m.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
            m.add_triangle(i * 2 + 1, i * 2 + 3, i * 2 + 2);
        }
        ui.painter().add(Shape::mesh(m));
        ui.painter().rect_stroke(bar.expand(3.0), w::r(8), Stroke::new(5.0, p.card), StrokeKind::Inside);
        ui.painter().rect_stroke(bar, w::r(5), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    }
    let bresp = ui.interact(bar, Id::new("gbar"), Sense::click());
    if bresp.clicked() && n < 8 {
        if let Some(pp) = bresp.interact_pointer_pos() {
            let t = ((pp.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
            app.s.color.grad.push(Stop {
                c: ramp[(t * 255.0).round() as usize],
                at: t,
            });
            app.color.lab.grad_sel = app.s.color.grad.len() - 1;
            app.color.lab.grad_hex.clear();
        }
    }
    let mut remove = None;
    let hy = bar.bottom() + 13.0;
    // draw the selected handle last so it sits on top
    let mut order: Vec<usize> = (0..n).filter(|i| *i != sel).collect();
    order.push(sel);
    for i in order {
        let st = app.s.color.grad[i].clone();
        let x = bar.left() + bar.width() * st.at;
        let hr = Rect::from_center_size(pos2(x, hy - 6.0), vec2(22.0, 34.0));
        let r = ui.interact(hr, Id::new("gstop").with(i), Sense::click_and_drag());
        if r.is_pointer_button_down_on() || r.clicked() {
            if app.color.lab.grad_sel != i {
                app.color.lab.grad_hex.clear();
            }
            app.color.lab.grad_sel = i;
        }
        if r.dragged() {
            if let Some(pp) = r.interact_pointer_pos() {
                app.s.color.grad[i].at = ((pp.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
            }
        }
        if r.secondary_clicked() && n > 2 {
            remove = Some(i);
        }
        let on = i == app.color.lab.grad_sel;
        let rad = if on {
            10.0
        } else if r.hovered() {
            9.0
        } else {
            8.0
        };
        ui.painter()
            .line_segment([pos2(x, bar.bottom() + 1.0), pos2(x, hy - rad)], Stroke::new(1.5, if on { p.accent } else { p.text3 }));
        ui.painter().circle_filled(pos2(x, hy), rad + 2.5, if on { p.accent } else { Color32::WHITE });
        ui.painter().circle_filled(pos2(x, hy), rad, c32(st.c));
        ui.painter().circle_stroke(pos2(x, hy), rad + 3.0, Stroke::new(1.0, Color32::from_black_alpha(90)));
        r.on_hover_text(format!("{}  {:.0}%", hex(st.c), st.at * 100.0));
    }
    if let Some(i) = remove {
        app.s.color.grad.remove(i);
        app.color.lab.grad_sel = 0;
        app.color.lab.grad_hex.clear();
    }
    let n = app.s.color.grad.len();
    let sel = app.color.lab.grad_sel.min(n - 1);

    // selected stop: swatch, hex box, eyedropper, use picker colour, delete
    let ry = cp.top() + 96.0;
    let sw = Rect::from_min_size(pos2(cp.left() + 16.0, ry), vec2(32.0, 32.0));
    let sc = app.s.color.grad[sel].c;
    ui.painter().rect_filled(sw, w::r(6), c32(sc));
    ui.painter().rect_stroke(sw, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    let hid = Id::new("ghex");
    if !ui.memory(|m| m.has_focus(hid)) {
        app.color.lab.grad_hex = hex(sc);
    }
    let hb = Rect::from_min_size(pos2(sw.right() + 8.0, ry), vec2(128.0, 32.0));
    if w::text_box(ui, &p, hb, hid, &mut app.color.lab.grad_hex, "#hex", None).changed() {
        if let Some(c) = parse_color(&app.color.lab.grad_hex) {
            app.s.color.grad[sel].c = c;
        }
    }
    let mut bx = hb.right() + 6.0;
    let mut tb = |ui: &mut Ui, g: &str, tip: &str, id: &str| {
        let r = Rect::from_min_size(pos2(bx, ry), vec2(36.0, 32.0));
        bx += 40.0;
        cards::tool_button(ui, &p, r, Id::new(id), g, tip)
    };
    if tb(ui, glyph::EYEDROPPER, "Pick this stop from the screen", "gpick") {
        app.color.pick_into = 3;
        crate::sys::picker::start();
    }
    if tb(ui, glyph::IMPORT, "Use the picker's color", "guse") {
        app.s.color.grad[sel].c = col::current(app);
    }
    if tb(ui, glyph::DELETE, "Remove stop", "gdel") && n > 2 {
        app.s.color.grad.remove(sel);
        app.color.lab.grad_sel = 0;
    }
    ui.painter().text(
        pos2(bx + 4.0, ry + 16.0),
        Align2::LEFT_CENTER,
        format!("{:.0}%", app.s.color.grad[app.color.lab.grad_sel.min(app.s.color.grad.len() - 1)].at * 100.0),
        font(13.0),
        p.text2,
    );

    // shape + blend + angle + reverse + random, right-aligned (second row when narrow)
    let (mut rx, rowy) = if body.width() < 900.0 { (cp.right() - 16.0, ry + 46.0) } else { (cp.right() - 16.0, ry) };
    let mut place = |wd: f32| {
        rx -= wd;
        let r = Rect::from_min_size(pos2(rx, rowy), vec2(wd, 32.0));
        rx -= 8.0;
        r
    };
    if cards::tool_button(ui, &p, place(36.0), Id::new("grand"), glyph::SPARKLE, "Random gradient") {
        let mut rng = Rng::new(new_seed());
        let h = rng.f() * 360.0;
        let k = 2 + (rng.next() % 2) as usize;
        let spread = 40.0 + rng.f() * 100.0;
        app.s.color.grad = (0..k)
            .map(|i| Stop {
                c: oklch(0.55 + rng.f() * 0.3, 0.1 + rng.f() * 0.08, h + spread * i as f32),
                at: i as f32 / (k - 1) as f32,
            })
            .collect();
        app.s.color.grad_angle = (rng.next() % 24) as f32 * 15.0;
        app.color.lab.grad_sel = 0;
    }
    if cards::tool_button(ui, &p, place(36.0), Id::new("grev"), glyph::SWAP, "Reverse") {
        for s in app.s.color.grad.iter_mut() {
            s.at = 1.0 - s.at;
        }
    }
    if !app.s.color.grad_radial {
        let mut a = app.s.color.grad_angle;
        w::stepper(ui, &p, place(124.0), Id::new("gang"), &mut a, 15.0, -15.0, 375.0, "\u{00B0}");
        app.s.color.grad_angle = a.rem_euclid(360.0);
    }
    if let Some(i) = cards::segmented(ui, &p, place(150.0), Id::new("gspace"), &["OKLab", "sRGB"], app.s.color.grad_srgb as usize) {
        app.s.color.grad_srgb = i == 1;
    }
    if let Some(i) = cards::segmented(ui, &p, place(150.0), Id::new("gkind"), &["Linear", "Radial"], app.s.color.grad_radial as usize) {
        app.s.color.grad_radial = i == 1;
    }

    // ---- output: CSS, image, presets
    let op = Rect::from_min_size(pos2(body.left(), cp.bottom() + 16.0), vec2(body.width(), out_h));
    panel(ui, &p, op);
    let cssv = css(&app.s.color);
    let vr = Rect::from_min_size(op.min + vec2(8.0, 8.0), vec2(op.width() - 16.0 - 2.0 * 128.0 - 16.0, 34.0));
    if cards::value_row(ui, &p, vr, Id::new("gcss"), "CSS", &cssv) {
        app.copy(&cssv);
    }
    let b1 = Rect::from_min_size(pos2(op.right() - 16.0 - 2.0 * 124.0 - 8.0, op.top() + 9.0), vec2(124.0, 32.0));
    if cards::icon_text_button(ui, &p, b1, Id::new("gcopyimg"), glyph::COPY, "Copy image", false) {
        let px = render(&app.s.color, 1920, 1080);
        if crate::sys::copy_image(1920, 1080, &px) {
            app.toast("Copied a 1920\u{00D7}1080 image");
        }
    }
    let b2 = b1.translate(vec2(132.0, 0.0));
    if cards::icon_text_button(ui, &p, b2, Id::new("gsave"), glyph::DOWNLOAD, "Save PNG", false) {
        if let Some(f) = rfd::FileDialog::new().set_file_name("gradient.png").add_filter("png", &["png"]).save_file() {
            let px = render(&app.s.color, 1920, 1080);
            crate::png::write(&f.to_string_lossy(), 1920, 1080, &px);
            app.toast("Saved gradient.png (1920\u{00D7}1080)");
        }
    }
    // presets as little gradient chips
    cards::caption(ui, &p, pos2(op.left() + 20.0, op.top() + 60.0), "Presets");
    let mut x = op.left() + 86.0;
    let cy = op.top() + 56.0;
    let mut chosen = None;
    let base = col::current(app);
    let [bl, bc, bh] = lch(base);
    let from_pick = vec![oklch((bl + 0.25).min(0.96), bc * 0.5, bh - 20.0), base, oklch((bl - 0.25).max(0.2), bc, bh + 20.0)];
    let mut chips: Vec<(String, Vec<[u8; 3]>, f32)> = vec![("From picker".into(), from_pick, 135.0)];
    chips.extend(PRESETS.iter().map(|(nm, cs, a)| (nm.to_string(), cs.iter().map(|v| rgb_of(*v)).collect(), *a)));
    for (i, (name, cs, a)) in chips.iter().enumerate() {
        let cr = Rect::from_min_size(pos2(x, cy), vec2(64.0, 28.0));
        if cr.right() > op.right() - 16.0 {
            break;
        }
        x += 72.0;
        let r = ui.interact(cr, Id::new("gpre").with(i), Sense::click());
        let tmp = col::Saved {
            grad: cs
                .iter()
                .enumerate()
                .map(|(k, c)| Stop {
                    c: *c,
                    at: k as f32 / (cs.len() - 1) as f32,
                })
                .collect(),
            grad_angle: 90.0,
            ..Default::default()
        };
        draw_gradient(ui.painter(), &tmp, &lut(&tmp.grad, false), cr);
        ui.painter().rect_stroke(cr.expand(3.0), w::r(9), Stroke::new(5.0, p.card), StrokeKind::Inside);
        ui.painter().rect_stroke(
            cr,
            w::r(6),
            Stroke::new(if r.hovered() { 1.5 } else { 1.0 }, if r.hovered() { p.text } else { p.card_border }),
            StrokeKind::Inside,
        );
        if r.clicked() {
            chosen = Some((tmp.grad.clone(), *a));
        }
        r.on_hover_text(name.as_str());
    }
    if let Some((g, a)) = chosen {
        app.s.color.grad = g;
        app.s.color.grad_angle = a;
        app.color.lab.grad_sel = 0;
    }
}

// ---------------------------------------------------------------- contrast checker

/// Nearest colour to `fg` (same hue and chroma, lightness moved) that reaches `target` against `bg`.
pub fn fix(fg: [u8; 3], bg: [u8; 3], target: f32) -> Option<[u8; 3]> {
    if contrast(fg, bg) >= target {
        return Some(fg);
    }
    let [l, c, h] = lch(fg);
    for k in 1..=200 {
        let d = k as f32 * 0.005;
        for s in [-1.0f32, 1.0] {
            let nl = l + s * d;
            if !(0.0..=1.0).contains(&nl) {
                continue;
            }
            let cc = oklch(nl, c, h);
            if contrast(cc, bg) >= target {
                return Some(cc);
            }
        }
    }
    None
}

fn color_card(app: &mut App, ui: &mut Ui, r: Rect, which: u8) {
    let p = app.pal.clone();
    panel(ui, &p, r);
    let (label, c) = if which == 1 { ("Text", app.s.color.fg) } else { ("Background", app.s.color.bg) };
    cards::caption(ui, &p, r.min + vec2(16.0, 14.0), label);
    let sw = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 40.0), vec2(48.0, 48.0));
    ui.painter().rect_filled(sw, w::r(8), c32(c));
    ui.painter().rect_stroke(sw, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    let id = Id::new("cin").with(which);
    let s = if which == 1 { &mut app.color.lab.fg_in } else { &mut app.color.lab.bg_in };
    if !ui.memory(|m| m.has_focus(id)) {
        *s = hex(c);
    }
    let tb = Rect::from_min_max(pos2(sw.right() + 12.0, sw.top()), pos2(r.right() - 16.0 - 2.0 * 40.0, sw.top() + 32.0));
    if w::text_box(ui, &p, tb, id, s, "#hex, rgb(), hsl()", None).changed() {
        if let Some(nc) = parse_color(s) {
            if which == 1 {
                app.s.color.fg = nc;
            } else {
                app.s.color.bg = nc;
            }
        }
    }
    ui.painter().text(pos2(tb.left() + 2.0, sw.bottom() - 4.0), Align2::LEFT_CENTER, col::name_for(c), font(12.0), p.text3);
    let b1 = Rect::from_min_size(pos2(tb.right() + 6.0, tb.top()), vec2(36.0, 32.0));
    if cards::tool_button(ui, &p, b1, Id::new("cpick").with(which), glyph::EYEDROPPER, "Pick from the screen") {
        app.color.pick_into = which;
        crate::sys::picker::start();
    }
    if cards::tool_button(ui, &p, b1.translate(vec2(40.0, 0.0)), Id::new("cuse").with(which), glyph::IMPORT, "Use the picker's color") {
        let cur = col::current(app);
        if which == 1 {
            app.s.color.fg = cur;
        } else {
            app.s.color.bg = cur;
        }
    }
}

fn pass_pill(ui: &Ui, p: &Palette, at: Pos2, ok: bool, label: &str) -> f32 {
    let (fill, fg, g) = if ok {
        (
            Color32::from_rgb(0x6C, 0xCB, 0x5F).gamma_multiply(if p.dark { 0.22 } else { 0.18 }),
            if p.dark { Color32::from_rgb(0x8F, 0xE0, 0x84) } else { Color32::from_rgb(0x0F, 0x7B, 0x0F) },
            glyph::CHECK,
        )
    } else {
        (
            Color32::from_rgb(0xFF, 0x99, 0xA4).gamma_multiply(if p.dark { 0.18 } else { 0.22 }),
            if p.dark { Color32::from_rgb(0xFF, 0x99, 0xA4) } else { Color32::from_rgb(0xC4, 0x2B, 0x1C) },
            glyph::DISMISS,
        )
    };
    let tg = ui.painter().layout_no_wrap(label.to_string(), semi(12.0), fg);
    let r = Rect::from_min_size(at - vec2(0.0, 12.0), vec2(tg.size().x + 38.0, 24.0));
    ui.painter().rect_filled(r, w::r(12), fill);
    ui.painter().text(pos2(r.left() + 14.0, r.center().y), Align2::CENTER_CENTER, g, icon(10.0), fg);
    ui.painter().galley(pos2(r.left() + 26.0, r.center().y - tg.size().y / 2.0), tg, fg);
    r.width()
}

pub fn contrast_tab(app: &mut App, ui: &mut Ui, body: Rect) {
    let p = app.pal.clone();
    let left_w = 340.0f32.min(body.width() * 0.42);
    let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
    let right = Rect::from_min_max(pos2(left.right() + 20.0, body.top()), body.max);

    // ---- inputs + swap
    let c1 = Rect::from_min_size(left.min, vec2(left_w, 104.0));
    color_card(app, ui, c1, 1);
    let swr = Rect::from_center_size(pos2(left.center().x, c1.bottom() + 16.0), vec2(36.0, 28.0));
    let c2 = Rect::from_min_size(pos2(left.left(), c1.bottom() + 32.0), vec2(left_w, 104.0));
    color_card(app, ui, c2, 2);
    // swap sits on the seam between the cards
    ui.painter().rect_filled(swr, w::r(14), p.card);
    ui.painter().rect_stroke(swr, w::r(14), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    if cards::tool_button(ui, &p, swr.shrink(1.0), Id::new("cswap"), glyph::SWAP, "Swap text and background") {
        std::mem::swap(&mut app.s.color.fg, &mut app.s.color.bg);
    }
    let (fg, bg) = (app.s.color.fg, app.s.color.bg);
    let ratio = contrast(fg, bg);

    // ---- suggestions: nearest passing text colour, and nearest passing background
    let sr = Rect::from_min_max(pos2(left.left(), c2.bottom() + 16.0), left.max);
    if sr.height() > 120.0 {
        panel(ui, &p, sr);
        let mut y = sr.top() + 14.0;
        let mut apply: Option<(u8, [u8; 3])> = None;
        for (which, title) in [(1u8, "Closest passing text color"), (2u8, "Closest passing background")] {
            if y + 80.0 > sr.bottom() {
                break;
            }
            cards::caption(ui, &p, pos2(sr.left() + 16.0, y), title);
            y += 28.0;
            for (lab, target) in [("AA", 4.5f32), ("AAA", 7.0)] {
                if y + 44.0 > sr.bottom() - 4.0 {
                    break;
                }
                let row = Rect::from_min_size(pos2(sr.left() + 8.0, y), vec2(sr.width() - 16.0, 44.0));
                let (moving, other) = if which == 1 { (fg, bg) } else { (bg, fg) };
                match fix(moving, other, target) {
                    Some(c) if c == moving => {
                        pass_pill(ui, &p, pos2(row.left() + 8.0, row.center().y), true, &format!("{lab} already passes"));
                    }
                    Some(c) => {
                        let (tf, tb) = if which == 1 { (c, bg) } else { (fg, c) };
                        let sw = Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 6.0), vec2(32.0, 32.0));
                        ui.painter().rect_filled(sw, w::r(6), c32(tb));
                        ui.painter().text(sw.center(), Align2::CENTER_CENTER, "Aa", semi(13.0), c32(tf));
                        ui.painter().rect_stroke(sw, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
                        ui.painter()
                            .text(pos2(sw.right() + 12.0, row.center().y - 8.0), Align2::LEFT_CENTER, format!("{lab}  {}", hex(c)), semi(13.0), p.text);
                        ui.painter().text(
                            pos2(sw.right() + 12.0, row.center().y + 9.0),
                            Align2::LEFT_CENTER,
                            format!("{:.2} : 1, same hue", contrast(tf, tb)),
                            font(12.0),
                            p.text3,
                        );
                        let ub = Rect::from_min_size(pos2(row.right() - 64.0, row.top() + 6.0), vec2(60.0, 32.0));
                        if cards::button_at(ui, &p, ub, Id::new("cfix").with((which, lab)), "Use", false, true) {
                            apply = Some((which, c));
                        }
                    }
                    None => {
                        ui.painter().text(
                            pos2(row.left() + 8.0, row.center().y),
                            Align2::LEFT_CENTER,
                            format!("{lab}  not reachable by lightness alone"),
                            font(13.0),
                            p.text3,
                        );
                    }
                }
                y += 48.0;
            }
            y += 10.0;
        }
        match apply {
            Some((1, c)) => app.s.color.fg = c,
            Some((_, c)) => app.s.color.bg = c,
            None => {}
        }
    }

    // ---- live preview
    let narrow = right.width() < 560.0;
    let res_h = if narrow { 252.0 } else { 170.0 };
    let ph = (right.height() - res_h - 16.0).max(150.0);
    let pv = Rect::from_min_size(right.min, vec2(right.width(), ph));
    ui.painter().rect_filled(pv, w::r(8), c32(bg));
    ui.painter().rect_stroke(pv, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    let (f, x) = (c32(fg), pv.left() + 28.0);
    ui.painter().text(pos2(x, pv.top() + 44.0), Align2::LEFT_CENTER, "Big headline text", semi(30.0), f);
    let body_txt = "Body copy at regular size. This is the text that has to stay readable for paragraphs, labels and settings.";
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: pv.width() - 56.0,
            max_rows: 2,
            ..Default::default()
        },
        ..egui::text::LayoutJob::simple(body_txt.into(), font(15.0), f, pv.width() - 56.0)
    };
    let g = ui.painter().layout_job(job);
    let gh = g.size().y;
    ui.painter().galley(pos2(x, pv.top() + 78.0), g, f);
    ui.painter().text(pos2(x, pv.top() + 92.0 + gh), Align2::LEFT_CENTER, "Small caption \u{00B7} 12 px", font(12.0), f);
    // a big specimen fills the open space on taller windows
    if ph > 300.0 {
        ui.painter()
            .text(pos2(pv.right() - 36.0, pv.center().y + 50.0), Align2::RIGHT_CENTER, "Aa", crate::theme::light(150.0), f);
        ui.painter().text(pos2(x, pv.center().y + 40.0), Align2::LEFT_CENTER, "0123456789", semi(22.0), f);
        ui.painter()
            .text(pos2(x, pv.center().y + 70.0), Align2::LEFT_CENTER, "The quick brown fox jumps over the lazy dog", font(13.0), f);
    }
    if ph > 200.0 {
        let b1 = Rect::from_min_size(pos2(x, pv.bottom() - 52.0), vec2(118.0, 32.0));
        ui.painter().rect_filled(b1, w::r(6), f);
        ui.painter().text(b1.center(), Align2::CENTER_CENTER, "Filled button", semi(13.0), c32(bg));
        let b2 = Rect::from_min_size(pos2(b1.right() + 10.0, b1.top()), vec2(118.0, 32.0));
        ui.painter().rect_stroke(b2, w::r(6), Stroke::new(1.5, f), StrokeKind::Inside);
        ui.painter().text(b2.center(), Align2::CENTER_CENTER, "Outline button", semi(13.0), f);
        // an icon + toggle, the "UI components" case
        let tg = Rect::from_min_size(pos2(b2.right() + 18.0, b1.top() + 6.0), vec2(40.0, 20.0));
        if tg.right() + 40.0 < pv.right() {
            ui.painter().rect_stroke(tg, w::r(10), Stroke::new(1.5, f), StrokeKind::Inside);
            ui.painter().circle_filled(pos2(tg.left() + 10.0, tg.center().y), 5.0, f);
            ui.painter().text(pos2(tg.right() + 16.0, tg.center().y), Align2::CENTER_CENTER, glyph::BELL, icon(16.0), f);
        }
    }

    // ---- results
    let rr = Rect::from_min_max(pos2(right.left(), pv.bottom() + 16.0), right.max);
    panel(ui, &p, rr);
    let grade = if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else if ratio >= 3.0 {
        "AA large only"
    } else {
        "Fails"
    };
    let gcol = if ratio >= 4.5 {
        if p.dark {
            Color32::from_rgb(0x8F, 0xE0, 0x84)
        } else {
            Color32::from_rgb(0x0F, 0x7B, 0x0F)
        }
    } else if ratio >= 3.0 {
        if p.dark {
            Color32::from_rgb(0xFC, 0xE1, 0x00)
        } else {
            Color32::from_rgb(0x9D, 0x5D, 0x00)
        }
    } else if p.dark {
        Color32::from_rgb(0xFF, 0x99, 0xA4)
    } else {
        Color32::from_rgb(0xC4, 0x2B, 0x1C)
    };
    // a rounded-down ratio never claims a pass it doesn't have
    let shown = (ratio * 100.0).floor() / 100.0;
    let big = ui.painter().layout_no_wrap(format!("{shown:.2}"), semi(40.0), p.text);
    let bw = big.size().x;
    ui.painter().galley(pos2(rr.left() + 20.0, rr.top() + 16.0), big, p.text);
    ui.painter().text(pos2(rr.left() + 26.0 + bw, rr.top() + 46.0), Align2::LEFT_BOTTOM, ": 1", font(18.0), p.text2);
    ui.painter().text(pos2(rr.left() + 20.0, rr.top() + 80.0), Align2::LEFT_CENTER, grade, semi(14.0), gcol);
    // a bar on a log scale from 1 to 21
    let barr = Rect::from_min_size(
        pos2(rr.left() + 20.0, rr.top() + 100.0),
        vec2(if narrow { rr.width() - 40.0 } else { (rr.width() * 0.32).min(220.0) }, 6.0),
    );
    cards::progress(ui.painter(), &p, barr, ratio.ln() / 21f32.ln(), gcol);
    for mark in [3.0f32, 4.5, 7.0] {
        let mx = barr.left() + barr.width() * mark.ln() / 21f32.ln();
        ui.painter().line_segment([pos2(mx, barr.top() - 3.0), pos2(mx, barr.bottom() + 3.0)], Stroke::new(1.0, p.text3));
    }

    let (tx, top) = if narrow { (rr.left() + 20.0, rr.top() + 118.0) } else { (barr.right() + 36.0, rr.top() + 12.0) };
    let rows: [(&str, &str, [(&str, f32); 2]); 3] = [
        ("Normal text", "under 24 px (19 px bold)", [("AA 4.5", 4.5), ("AAA 7", 7.0)]),
        ("Large text", "24 px and up (19 px bold)", [("AA 3", 3.0), ("AAA 4.5", 4.5)]),
        ("UI and graphics", "icons, borders, toggles", [("AA 3", 3.0), ("", 0.0)]),
    ];
    let rh = ((rr.bottom() - 12.0 - top) / 3.0).min(46.0);
    for (i, (name, sub, checks)) in rows.iter().enumerate() {
        let y = top + i as f32 * rh + rh / 2.0;
        ui.painter().text(pos2(tx, y - 8.0), Align2::LEFT_CENTER, *name, font(14.0), p.text);
        ui.painter().text(pos2(tx, y + 10.0), Align2::LEFT_CENTER, *sub, font(11.0), p.text3);
        let mut px = rr.right() - 20.0 - 84.0 - 82.0;
        for (lab, need) in checks.iter() {
            if !lab.is_empty() {
                pass_pill(ui, &p, pos2(px, y), ratio >= *need, lab);
            }
            px += 84.0;
        }
        if i < 2 {
            let ly = top + (i + 1) as f32 * rh;
            ui.painter().line_segment([pos2(tx, ly), pos2(rr.right() - 20.0, ly)], Stroke::new(1.0, p.divider));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_round_trip_and_gamut() {
        for c in [[0xFFu8, 0x5A, 0x36], [0x4C, 0xC2, 0xFF], [0x80, 0x80, 0x80], [0x10, 0x20, 0x30]] {
            let [l, ch, h] = lch(c);
            let back = oklch(l, ch, h);
            for k in 0..3 {
                assert!((back[k] as i32 - c[k] as i32).abs() <= 1, "{c:?} -> {back:?}");
            }
        }
        // way out of gamut: trims chroma instead of clipping, so the hue survives
        let o = oklch(0.7, 0.5, 145.0);
        assert!(o[1] > o[0] && o[1] > o[2], "{o:?}");
    }

    #[test]
    fn palette_keeps_base_and_fix_passes() {
        let base = [0x4C, 0xC2, 0xFF];
        for s in 0..6 {
            assert_eq!(generate(base, s, 0)[2], base);
            assert_eq!(generate(base, s, 42)[2], base);
        }
        assert_eq!(generate(base, 3, 7), generate(base, 3, 7));
        let (fg, bg) = ([0xFF, 0x5A, 0x36], [255, 255, 255]);
        let f = fix(fg, bg, 4.5).unwrap();
        assert!(contrast(f, bg) >= 4.5);
        assert!(contrast(fix(fg, bg, 7.0).unwrap(), bg) >= 7.0);
        let s = col::Saved {
            grad: default_stops(),
            grad_angle: 135.0,
            ..Default::default()
        };
        assert_eq!(css(&s), "linear-gradient(135deg in oklab, #ff5a36 0%, #e86ac5 50%, #4cc2ff 100%)");
    }
}
