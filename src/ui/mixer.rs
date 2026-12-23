//! Color page, Mixer tab: mix colours like real paint (spectral Kubelka-Munk), like light, or like a screen average,
//! with the reflectance spectra drawn and a paper-chromatography strip that pulls the mix apart again.
//!
//! How the paint mode works: every sRGB colour becomes a smooth reflectance spectrum (36 bands, 380-730 nm) with
//! Burns' LHTSS method (2020), which reproduces the colour exactly under D65. Paints mix in Kubelka-Munk K/S space
//! (single-constant), and the mixed spectrum goes back to sRGB through the CIE 1931 observer under D65.
//! A small residual term keeps an unmixed paint exactly its own colour.

use super::cards::{self, panel};
use super::color::{c32, hex, hsv_to_rgb, hue_bar_at, lin, oklab, parse_color, rgb_to_hsv, sv_square_at};
use super::widgets as w;
use crate::app::App;
use crate::theme::{font, glyph, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const BANDS: usize = 36;
const L0: f64 = 380.0;
const DL: f64 = 10.0;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Paint {
    pub rgb: [u8; 3],
    pub parts: u32,
}

impl Default for Paint {
    fn default() -> Self {
        Paint { rgb: [0x20, 0x40, 0xC0], parts: 1 }
    }
}

pub fn default_paints() -> Vec<Paint> {
    vec![Paint { rgb: [0x00, 0x2F, 0xA7], parts: 1 }, Paint { rgb: [0xFF, 0xD7, 0x00], parts: 1 }]
}

/// Classic artist pigments (approximate masstone colours), one click to add.
const PIGMENTS: [(&str, [u8; 3]); 12] = [
    ("Titanium white", [0xF5, 0xF5, 0xF0]),
    ("Lemon yellow", [0xFF, 0xF0, 0x3B]),
    ("Cadmium yellow", [0xFF, 0xC6, 0x00]),
    ("Cadmium orange", [0xFF, 0x6A, 0x13]),
    ("Cadmium red", [0xD3, 0x1F, 0x26]),
    ("Quinacridone magenta", [0x8E, 0x1F, 0x5C]),
    ("Dioxazine violet", [0x4A, 0x1E, 0x6E]),
    ("Ultramarine blue", [0x12, 0x2A, 0x9C]),
    ("Phthalo blue", [0x0D, 0x1B, 0x5C]),
    ("Phthalo green", [0x12, 0x5E, 0x4A]),
    ("Burnt sienna", [0x8A, 0x3B, 0x1E]),
    ("Ivory black", [0x22, 0x20, 0x1E]),
];

pub const MODES: [&str; 3] = ["Paint", "Light", "Screen average"];

#[derive(Default)]
pub struct State {
    cache: HashMap<[u8; 3], [f64; BANDS]>,
    /// chromatography run started at (app time); None = run on next show
    run_t0: Option<f64>,
    hex_edit: String,
    hex_for: Option<[u8; 3]>,
    shown_frame: u64,
}

// ---------------------------------------------------------------- the spectral engine

/// CIE 1931 2° observer, Wyman-Sloan-Shirley multi-lobe fit (JCGT 2013); within ~1% of the tables.
fn cmf(l: f64) -> [f64; 3] {
    let g = |x: f64, mu: f64, s1: f64, s2: f64| {
        let t = (x - mu) / if x < mu { s1 } else { s2 };
        (-0.5 * t * t).exp()
    };
    [
        1.056 * g(l, 599.8, 37.9, 31.0) + 0.362 * g(l, 442.0, 16.0, 26.7) - 0.065 * g(l, 501.1, 20.4, 26.2),
        0.821 * g(l, 568.8, 46.9, 40.5) + 0.286 * g(l, 530.9, 16.3, 31.1),
        1.217 * g(l, 437.0, 11.8, 36.0) + 0.681 * g(l, 459.0, 26.0, 13.8),
    ]
}

/// CIE D65 relative spectral power, 380-730 nm in 10 nm steps.
const D65: [f64; BANDS] = [
    49.9755, 54.6482, 82.7549, 91.486, 93.4318, 86.6823, 104.865, 117.008, 117.812, 114.861, 115.923, 108.811, 109.354, 107.802, 104.79, 107.689, 104.405, 104.046, 100.0, 96.3342, 95.788, 88.6856, 90.0062, 89.5991, 87.6987, 83.2886, 83.6992, 80.0268, 80.2146, 82.2778, 78.2842, 69.7213, 71.6091, 74.349, 61.604, 69.8856,
];

const XYZ_TO_RGB: [[f64; 3]; 3] = [[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]];

/// T: reflectance (36) -> linear sRGB (3) under D65. A perfect white (all ones) maps to exactly (1, 1, 1).
fn t_matrix() -> &'static [[f64; BANDS]; 3] {
    static T: OnceLock<[[f64; BANDS]; 3]> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = [[0.0; BANDS]; 3];
        for i in 0..BANDS {
            let xyz = cmf(L0 + DL * i as f64);
            for (k, row) in XYZ_TO_RGB.iter().enumerate() {
                t[k][i] = D65[i] * (row[0] * xyz[0] + row[1] * xyz[1] + row[2] * xyz[2]);
            }
        }
        for row in t.iter_mut() {
            let s: f64 = row.iter().sum();
            for v in row.iter_mut() {
                *v /= s;
            }
        }
        t
    })
}

fn to_rgb_lin(r: &[f64; BANDS]) -> [f64; 3] {
    let t = t_matrix();
    [0, 1, 2].map(|k| (0..BANDS).map(|i| t[k][i] * r[i]).sum())
}

fn lin3(c: [u8; 3]) -> [f64; 3] {
    c.map(|v| lin(v) as f64)
}

fn unlin(c: f64) -> u8 {
    let v = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.max(0.0).powf(1.0 / 2.4) - 0.055 };
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Solve a small dense system in place (Gaussian elimination, partial pivoting).
fn solve(a: &mut [Vec<f64>], b: &mut [f64]) -> bool {
    let n = b.len();
    for c in 0..n {
        let piv = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        if a[piv][c].abs() < 1e-14 {
            return false;
        }
        a.swap(c, piv);
        b.swap(c, piv);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    for c in (0..n).rev() {
        let s: f64 = (c + 1..n).map(|k| a[c][k] * b[k]).sum();
        b[c] = (b[c] - s) / a[c][c];
    }
    true
}

/// Burns' LHTSS: the smoothest reflectance curve (0..1) with exactly this linear-sRGB colour under D65.
pub fn spectrum(c: [u8; 3]) -> [f64; BANDS] {
    let target = lin3(c);
    if target.iter().all(|v| *v >= 1.0 - 1e-9) {
        return [1.0; BANDS];
    }
    // the curve can only approach 0 and 1, so aim a hair inside
    let rgb = target.map(|v| v.clamp(1e-4, 1.0 - 1e-4));
    let t = t_matrix();
    let n = BANDS;
    let mut z = vec![0.0f64; n];
    let mut lam = [0.0f64; 3];
    for _ in 0..80 {
        let th: Vec<f64> = z.iter().map(|v| v.tanh()).collect();
        let sech2: Vec<f64> = z.iter().map(|v| 1.0 / v.cosh().powi(2)).collect();
        let d0: Vec<f64> = th.iter().map(|v| (v + 1.0) / 2.0).collect();
        let d1: Vec<f64> = sech2.iter().map(|v| v / 2.0).collect();
        let d2: Vec<f64> = (0..n).map(|i| -sech2[i] * th[i]).collect();
        let tl: Vec<f64> = (0..n).map(|i| t[0][i] * lam[0] + t[1][i] * lam[1] + t[2][i] * lam[2]).collect();
        // F = [D z + d1 T' lam ; T d0 - rgb]
        let mut f = vec![0.0; n + 3];
        for i in 0..n {
            let dz = 4.0 * z[i] - if i > 0 { 2.0 * z[i - 1] } else { 0.0 } - if i + 1 < n { 2.0 * z[i + 1] } else { 0.0 } - if i == 0 || i == n - 1 { 2.0 * z[i] } else { 0.0 };
            f[i] = dz + d1[i] * tl[i];
        }
        for k in 0..3 {
            f[n + k] = (0..n).map(|i| t[k][i] * d0[i]).sum::<f64>() - rgb[k];
        }
        if f.iter().all(|v| v.abs() < 1e-9) {
            break;
        }
        // J = [D + diag(d2 * T' lam), diag(d1) T' ; T diag(d1), 0]
        let mut j = vec![vec![0.0; n + 3]; n + 3];
        for i in 0..n {
            j[i][i] = if i == 0 || i == n - 1 { 2.0 } else { 4.0 } + d2[i] * tl[i];
            if i > 0 {
                j[i][i - 1] = -2.0;
            }
            if i + 1 < n {
                j[i][i + 1] = -2.0;
            }
            for k in 0..3 {
                j[i][n + k] = d1[i] * t[k][i];
                j[n + k][i] = t[k][i] * d1[i];
            }
        }
        let mut delta: Vec<f64> = f.iter().map(|v| -v).collect();
        if !solve(&mut j, &mut delta) || delta.iter().any(|v| !v.is_finite()) {
            break;
        }
        // damp huge steps near the edge of the gamut
        let big = delta[..n].iter().fold(0.0f64, |a, v| a.max(v.abs()));
        let s = if big > 4.0 { 4.0 / big } else { 1.0 };
        for i in 0..n {
            z[i] += s * delta[i];
        }
        for k in 0..3 {
            lam[k] += s * delta[n + k];
        }
    }
    let mut out = [0.0; BANDS];
    for i in 0..n {
        out[i] = ((z[i].tanh() + 1.0) / 2.0).clamp(1e-6, 1.0);
    }
    out
}

fn ks(r: f64) -> f64 {
    let r = r.clamp(1e-6, 1.0);
    (1.0 - r) * (1.0 - r) / (2.0 * r)
}

fn ks_inv(k: f64) -> f64 {
    1.0 + k - (k * k + 2.0 * k).sqrt()
}

/// Spectral paint mix (Kubelka-Munk, single constant). `items`: (spectrum, colour, parts).
/// Single-constant KM treats every pigment as scattering the same, so dark paints swamp light ones far more
/// than real paint does. Like spectral.js, each paint's share is weighted by its luminance (here Y^0.75), a
/// stand-in for tinting strength: 1:1 ultramarine and yellow gives green, and black still beats white.
fn km(items: &[(&[f64; BANDS], [u8; 3], f64)]) -> ([u8; 3], [f64; BANDS]) {
    let items: Vec<(&[f64; BANDS], [u8; 3], f64)> = items
        .iter()
        .map(|(s, c, wt)| {
            let l = lin3(*c);
            let y = (0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]).max(0.003);
            (*s, *c, wt * y.powf(0.75))
        })
        .collect();
    let tot: f64 = items.iter().map(|i| i.2).sum::<f64>().max(1e-12);
    let mut r = [0.0; BANDS];
    for b in 0..BANDS {
        let k: f64 = items.iter().map(|(s, _, wt)| wt / tot * ks(s[b])).sum();
        r[b] = ks_inv(k);
    }
    let mut lin = to_rgb_lin(&r);
    // residual: what each spectrum misses of its own colour, mixed linearly (keeps pure paints exact)
    for (s, c, wt) in &items {
        let own = to_rgb_lin(s);
        let tgt = lin3(*c);
        for k in 0..3 {
            lin[k] += wt / tot * (tgt[k] - own[k]);
        }
    }
    (lin.map(unlin), r)
}

impl State {
    fn spec(&mut self, c: [u8; 3]) -> [f64; BANDS] {
        if self.cache.len() > 256 {
            self.cache.clear();
        }
        *self.cache.entry(c).or_insert_with(|| spectrum(c))
    }
}

/// The mix in one of the three modes (0 paint, 1 light, 2 screen average). Paint mode also returns the spectrum.
fn mix(st: &mut State, paints: &[Paint], mode: usize) -> ([u8; 3], Option<[f64; BANDS]>) {
    let ps: Vec<&Paint> = paints.iter().filter(|p| p.parts > 0).collect();
    if ps.is_empty() {
        return ([0x80; 3], None);
    }
    match mode {
        1 => {
            // lamps: intensities add in linear light; parts are relative brightness
            let mx = ps.iter().map(|p| p.parts).max().unwrap_or(1) as f64;
            let mut l = [0.0; 3];
            for p in &ps {
                let c = lin3(p.rgb);
                for k in 0..3 {
                    l[k] += c[k] * p.parts as f64 / mx;
                }
            }
            let peak = l.iter().cloned().fold(0.0, f64::max);
            if peak > 1.0 {
                l = l.map(|v| v / peak);
            }
            (l.map(unlin), None)
        }
        2 => {
            // what most apps do: average the sRGB numbers
            let tot: f64 = ps.iter().map(|p| p.parts as f64).sum();
            let mut a = [0.0; 3];
            for p in &ps {
                for k in 0..3 {
                    a[k] += p.rgb[k] as f64 * p.parts as f64 / tot;
                }
            }
            (a.map(|v| v.round().clamp(0.0, 255.0) as u8), None)
        }
        _ => {
            let specs: Vec<[f64; BANDS]> = ps.iter().map(|p| st.spec(p.rgb)).collect();
            let items: Vec<(&[f64; BANDS], [u8; 3], f64)> = ps.iter().zip(specs.iter()).map(|(p, s)| (s, p.rgb, p.parts as f64)).collect();
            let (c, r) = km(&items);
            (c, Some(r))
        }
    }
}

/// The colour of pure light at `nm` (spectral locus, desaturated into sRGB, brightest channel = 1).
fn rainbow(nm: f64) -> Color32 {
    let locus = |nm: f64| {
        let x = cmf(nm);
        let mut c = [0, 1, 2].map(|k| XYZ_TO_RGB[k][0] * x[0] + XYZ_TO_RGB[k][1] * x[1] + XYZ_TO_RGB[k][2] * x[2]);
        let lo = c.iter().cloned().fold(0.0, f64::min);
        c = c.map(|v| v - lo);
        let hi = c.iter().cloned().fold(1e-9, f64::max);
        c.map(|v| v / hi)
    };
    // the fitted curves' far-violet tails lean cyan; below 440 nm blend towards violet instead
    let mut c = locus(nm.max(440.0));
    if nm < 440.0 {
        let t = ((440.0 - nm) / 50.0).clamp(0.0, 1.0);
        let v = [0.42, 0.0, 1.0];
        c = [0, 1, 2].map(|k| c[k] * (1.0 - t) + v[k] * t);
    }
    let hi = 1.0;
    // fade towards the ends of the visible range, where the eye barely sees
    let vis = (cmf(nm)[1] * 3.0).clamp(0.08, 1.0).powf(0.35);
    let [r, g, b] = c.map(|v| unlin(v / hi * vis));
    Color32::from_rgb(r, g, b)
}

/// Pseudo retention factor for chromatography: from where the pigment absorbs (absorbance centroid) plus how
/// dark it is. Real Rf depends on the dye's polarity; this keeps different pigments apart in a stable way.
fn rf(spec: &[f64; BANDS]) -> f32 {
    let (mut wsum, mut lsum) = (0.0, 0.0);
    for (i, r) in spec.iter().enumerate() {
        let a = 1.0 - r;
        wsum += a;
        lsum += a * (L0 + DL * i as f64);
    }
    let centroid = if wsum > 1e-6 { lsum / wsum } else { 555.0 };
    let dark = wsum / BANDS as f64;
    (0.12 + 0.72 * ((centroid - 470.0) / 160.0).clamp(0.0, 1.0) + 0.1 * (1.0 - dark)).clamp(0.08, 0.92) as f32
}

// ---------------------------------------------------------------- the tab

pub fn tab(app: &mut App, ui: &mut Ui, body: Rect) {
    let p = app.pal.clone();
    let now = app.now;
    if app.s.color.mix.is_empty() {
        app.s.color.mix = default_paints();
    }
    // opening the tab runs the chromatography
    let frame = ui.ctx().cumulative_frame_nr();
    if app.color.mix.shown_frame + 2 < frame {
        app.color.mix.run_t0 = None;
    }
    app.color.mix.shown_frame = frame;
    if app.color.mix.run_t0.is_none() {
        app.color.mix.run_t0 = Some(now);
    }
    app.s.color.mix_sel = app.s.color.mix_sel.min(app.s.color.mix.len() - 1);
    app.s.color.mix_mode = app.s.color.mix_mode.min(2);

    let left_w = 340.0f32.min(body.width() * 0.4);
    let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
    let right = Rect::from_min_max(pos2(left.right() + 20.0, body.top()), body.max);
    paints_panel(app, ui, &p, left);

    // ---- result
    let paints = app.s.color.mix.clone();
    let mode = app.s.color.mix_mode;
    let (res, spec) = mix(&mut app.color.mix, &paints, mode);
    let rr = Rect::from_min_size(right.min, vec2(right.width(), 170.0));
    panel(ui, &p, rr);
    let blob = Rect::from_min_size(rr.min + vec2(16.0, 16.0), vec2(138.0, 138.0));
    ui.painter().rect_filled(blob, w::r(10), c32(res));
    ui.painter().rect_stroke(blob, w::r(10), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    let tx = blob.right() + 20.0;
    if let Some(i) = w::pivot(ui, &p, pos2(tx - 6.0, rr.top() + 8.0), &MODES, mode, Id::new("mixmode")) {
        app.s.color.mix_mode = i;
    }
    let hx = hex(res);
    let hr = Rect::from_min_size(pos2(tx, rr.top() + 52.0), vec2(170.0, 38.0));
    let hresp = ui.interact(hr, Id::new("mixhex"), Sense::click());
    if hresp.hovered() {
        ui.painter().rect_filled(hr.expand(2.0), w::r(4), p.hover);
    }
    ui.painter().text(pos2(hr.left(), hr.center().y), Align2::LEFT_CENTER, &hx, crate::theme::light(30.0), p.text);
    if hresp.clicked() {
        app.copy(&hx);
    }
    hresp.on_hover_text("Click to copy");
    let blurb = match mode {
        0 => "Pigments soak up light: each one takes its share of the spectrum away, so mixes get darker and blue plus yellow makes green.",
        1 => "Lamps add light: red and green make yellow, all three make white. Parts are how bright each lamp is.",
        _ => "The sRGB numbers averaged, what most apps do. Not how paint or light behaves: blue plus yellow goes grey.",
    };
    let mut job = egui::text::LayoutJob::simple(blurb.into(), font(12.5), p.text3, rr.right() - tx - 230.0);
    job.wrap.max_rows = 3;
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(tx, rr.top() + 98.0), g, p.text3);
    // all three, side by side
    let cx = rr.right() - 214.0;
    ui.painter().text(pos2(cx, rr.top() + 18.0), Align2::LEFT_CENTER, "Same paints, other ways", semi(12.0), p.text2);
    for m in 0..3 {
        let (c, _) = mix(&mut app.color.mix, &paints, m);
        let y = rr.top() + 36.0 + m as f32 * 42.0;
        let sw = Rect::from_min_size(pos2(cx, y), vec2(34.0, 34.0));
        let resp = ui.interact(Rect::from_min_size(sw.min, vec2(200.0, 34.0)), Id::new("mixcmp").with(m), Sense::click());
        if resp.hovered() || m == mode {
            ui.painter().rect_filled(Rect::from_min_size(sw.min - vec2(4.0, 4.0), vec2(206.0, 42.0)), w::r(6), if m == mode { p.hover } else { p.control_hover });
        }
        ui.painter().rect_filled(sw, w::r(6), c32(c));
        ui.painter().rect_stroke(sw, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        ui.painter().text(pos2(sw.right() + 10.0, y + 10.0), Align2::LEFT_CENTER, MODES[m], semi(12.5), p.text);
        ui.painter().text(pos2(sw.right() + 10.0, y + 25.0), Align2::LEFT_CENTER, hex(c), egui::FontId::monospace(11.5), p.text3);
        if resp.clicked() {
            app.s.color.mix_mode = m;
        }
    }

    // ---- ramp between the first two paints
    let ramp = Rect::from_min_size(pos2(right.left(), rr.bottom() + 14.0), vec2(right.width(), 104.0));
    panel(ui, &p, ramp);
    if paints.len() >= 2 {
        ramp_rows(app, ui, &p, ramp, &paints);
    } else {
        ui.painter().text(ramp.center(), Align2::CENTER_CENTER, "Add a second paint to see the steps between them", font(13.0), p.text3);
    }

    // ---- spectrum + chromatography
    let low = Rect::from_min_max(pos2(right.left(), ramp.bottom() + 14.0), right.max);
    if low.height() < 120.0 {
        return;
    }
    let chrom_w = 170.0f32.min(low.width() * 0.3);
    let sp = Rect::from_min_max(low.min, pos2(low.right() - chrom_w - 14.0, low.bottom()));
    let ch = Rect::from_min_max(pos2(sp.right() + 14.0, low.top()), low.max);
    let specs: Vec<([f64; BANDS], [u8; 3], u32)> = paints.iter().map(|pt| (app.color.mix.spec(pt.rgb), pt.rgb, pt.parts)).collect();
    spectrum_chart(ui, &p, sp, &specs, if mode == 0 { spec.map(|s| (s, res)) } else { None });
    chromatography(app, ui, &p, ch, &specs, res);
}

fn paints_panel(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) {
    panel(ui, p, r);
    cards::caption(ui, p, r.min + vec2(16.0, 14.0), "Paints");
    let total: u32 = app.s.color.mix.iter().map(|m| m.parts).sum::<u32>().max(1);
    let mut y = r.top() + 40.0;
    let mut remove = None;
    let n = app.s.color.mix.len();
    for i in 0..n {
        let row = Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(r.width() - 16.0, 40.0));
        let sel = app.s.color.mix_sel == i;
        let resp = ui.interact(Rect::from_min_max(row.min, pos2(row.right() - 150.0, row.bottom())), Id::new("mixrow").with(i), Sense::click());
        if sel {
            ui.painter().rect_filled(row, w::r(6), p.hover);
            ui.painter().rect_filled(Rect::from_min_size(pos2(row.left(), row.top() + 10.0), vec2(3.0, 20.0)), w::r(2), p.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(row, w::r(6), p.control_hover);
        }
        if resp.clicked() {
            app.s.color.mix_sel = i;
        }
        let pt = app.s.color.mix[i].clone();
        let sw = Rect::from_min_size(pos2(row.left() + 10.0, row.top() + 6.0), vec2(28.0, 28.0));
        ui.painter().rect_filled(sw, w::r(14), c32(pt.rgb));
        ui.painter().rect_stroke(sw, w::r(14), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        let name = PIGMENTS.iter().find(|(_, c)| *c == pt.rgb).map(|(n, _)| n.to_string()).unwrap_or_else(|| hex(pt.rgb));
        ui.painter().text(pos2(sw.right() + 10.0, row.top() + 13.0), Align2::LEFT_CENTER, w::elide(ui.painter(), &name, semi(12.5), row.width() - 210.0), semi(12.5), p.text);
        ui.painter().text(pos2(sw.right() + 10.0, row.top() + 28.0), Align2::LEFT_CENTER, format!("{:.0}%", pt.parts as f32 * 100.0 / total as f32), font(11.5), p.text3);
        // parts stepper
        let st = Rect::from_min_size(pos2(row.right() - 146.0, row.top() + 5.0), vec2(108.0, 30.0));
        let mut v = pt.parts as f32;
        if w::stepper(ui, p, st, Id::new("mixparts").with(i), &mut v, 1.0, 0.0, 99.0, "") {
            app.s.color.mix[i].parts = v.round().clamp(0.0, 99.0) as u32;
        }
        if n > 1 {
            let xr = Rect::from_min_size(pos2(row.right() - 32.0, row.top() + 6.0), vec2(28.0, 28.0));
            if cards::tool_button(ui, p, xr, Id::new("mixdel").with(i), glyph::CLOSE, "Remove") {
                remove = Some(i);
            }
        }
        y += 44.0;
        if y > r.top() + 40.0 + 44.0 * 5.0 {
            break;
        }
    }
    if let Some(i) = remove {
        app.s.color.mix.remove(i);
        app.s.color.mix_sel = app.s.color.mix_sel.min(app.s.color.mix.len() - 1);
    }
    // pigments to add
    y += 6.0;
    ui.painter().text(pos2(r.left() + 16.0, y + 8.0), Align2::LEFT_CENTER, if n >= 6 { "Up to 6 paints" } else { "Add a pigment" }, semi(12.0), p.text2);
    y += 22.0;
    let cols = 6;
    let cell = ((r.width() - 32.0) / cols as f32).min(46.0);
    let mut add = None;
    for (i, (name, c)) in PIGMENTS.iter().enumerate() {
        let cr = Rect::from_min_size(pos2(r.left() + 16.0 + (i % cols) as f32 * cell, y + (i / cols) as f32 * cell), vec2(cell - 6.0, cell - 6.0));
        let resp = ui.interact(cr, Id::new("mixpig").with(i), Sense::click());
        ui.painter().rect_filled(cr, w::r(6), c32(*c));
        ui.painter().rect_stroke(cr, w::r(6), Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, if resp.hovered() { p.text } else { p.card_border }), StrokeKind::Inside);
        if resp.clicked() && n < 6 {
            add = Some(*c);
        }
        resp.on_hover_text(*name);
    }
    if let Some(c) = add {
        app.s.color.mix.push(Paint { rgb: c, parts: 1 });
        app.s.color.mix_sel = app.s.color.mix.len() - 1;
    }
    y += 2.0 * cell + 8.0;

    // ---- editor for the selected paint
    let er = Rect::from_min_max(pos2(r.left() + 16.0, y), pos2(r.right() - 16.0, r.bottom() - 14.0));
    if er.height() < 120.0 {
        return;
    }
    let sel = app.s.color.mix_sel;
    let cur = app.s.color.mix[sel].rgb;
    let hb = Rect::from_min_size(er.min, vec2(er.width(), 32.0));
    if app.color.mix.hex_for != Some(cur) {
        app.color.mix.hex_edit = hex(cur);
        app.color.mix.hex_for = Some(cur);
    }
    let hid = Id::new("mixhexin").with(sel);
    let resp = w::text_box_at(ui, p, hb, hid, &mut app.color.mix.hex_edit, "#RRGGBB");
    if resp.changed() {
        if let Some(c) = parse_color(&app.color.mix.hex_edit) {
            app.s.color.mix[sel].rgb = c;
            app.color.mix.hex_for = Some(c);
        }
    }
    let sq_h = (er.height() - 32.0 - 12.0 - 26.0).clamp(40.0, 230.0);
    let sq = Rect::from_min_size(pos2(er.left(), hb.bottom() + 12.0), vec2(er.width(), sq_h));
    let mut hsv = rgb_to_hsv(cur);
    let a = sv_square_at(ui, p, sq, Id::new("mixsv"), &mut hsv);
    let hbar = Rect::from_min_size(pos2(er.left(), sq.bottom() + 12.0), vec2(er.width(), 14.0));
    let b = hue_bar_at(ui, p, hbar, Id::new("mixhue"), &mut hsv);
    if a || b {
        app.s.color.mix[sel].rgb = hsv_to_rgb(hsv[0], hsv[1], hsv[2]);
    }
}

/// 11 steps from paint 1 to paint 2: painted (spectral) above, plain sRGB average below.
fn ramp_rows(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, paints: &[Paint]) {
    let (a, b) = (paints[0].rgb, paints[1].rgb);
    let (sa, sb) = (app.color.mix.spec(a), app.color.mix.spec(b));
    let steps = 11;
    let lx = r.left() + 110.0;
    let cw = (r.right() - 14.0 - lx) / steps as f32;
    let mut copy = None;
    for (row, label) in [(0, "Paint"), (1, "Average")] {
        let y = r.top() + 14.0 + row as f32 * 42.0;
        ui.painter().text(pos2(r.left() + 16.0, y + 17.0), Align2::LEFT_CENTER, label, semi(12.5), if row == 0 { p.text } else { p.text3 });
        for i in 0..steps {
            let t = i as f64 / (steps - 1) as f64;
            let c = if row == 0 {
                km(&[(&sa, a, 1.0 - t), (&sb, b, t)]).0
            } else {
                [0, 1, 2].map(|k| (a[k] as f64 * (1.0 - t) + b[k] as f64 * t).round() as u8)
            };
            let cr = Rect::from_min_size(pos2(lx + i as f32 * cw, y), vec2(cw - 3.0, 34.0));
            let resp = ui.interact(cr, Id::new("mixramp").with(row).with(i), Sense::click());
            ui.painter().rect_filled(cr, w::r(4), c32(c));
            if resp.hovered() {
                ui.painter().rect_stroke(cr, w::r(4), Stroke::new(2.0, p.text), StrokeKind::Inside);
            }
            if resp.clicked() {
                copy = Some(hex(c));
            }
            resp.on_hover_text(format!("{}  \u{00B7}  {:.0}% / {:.0}%", hex(c), (1.0 - t) * 100.0, t * 100.0));
        }
    }
    if let Some(c) = copy {
        app.copy(&c);
    }
}

fn spectrum_chart(ui: &mut Ui, p: &Palette, r: Rect, specs: &[([f64; BANDS], [u8; 3], u32)], mixed: Option<([f64; BANDS], [u8; 3])>) {
    panel(ui, p, r);
    cards::caption(ui, p, r.min + vec2(16.0, 14.0), "Reflectance spectrum");
    ui.painter().text(pos2(r.right() - 16.0, r.top() + 22.0), Align2::RIGHT_CENTER, "how much of each wavelength bounces back", font(11.5), p.text3);
    let plot = Rect::from_min_max(pos2(r.left() + 52.0, r.top() + 44.0), pos2(r.right() - 18.0, r.bottom() - 44.0));
    if plot.height() < 40.0 {
        return;
    }
    let x_of = |nm: f64| plot.left() + ((nm - L0) / (DL * (BANDS - 1) as f64)) as f32 * plot.width();
    let y_of = |v: f64| plot.bottom() - v.clamp(0.0, 1.0) as f32 * plot.height();
    // grid
    for (v, lab) in [(0.0, "0"), (0.5, "50%"), (1.0, "100%")] {
        let y = y_of(v);
        ui.painter().line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, p.divider));
        ui.painter().text(pos2(plot.left() - 8.0, y), Align2::RIGHT_CENTER, lab, font(11.0), p.text3);
    }
    // rainbow axis
    let bar = Rect::from_min_max(pos2(plot.left(), plot.bottom() + 6.0), pos2(plot.right(), plot.bottom() + 16.0));
    let mut mesh = Mesh::default();
    let segs = 70;
    for i in 0..=segs {
        let nm = L0 + (DL * (BANDS - 1) as f64) * i as f64 / segs as f64;
        let x = x_of(nm);
        let c = rainbow(nm);
        mesh.colored_vertex(pos2(x, bar.top()), c);
        mesh.colored_vertex(pos2(x, bar.bottom()), c);
    }
    for i in 0..segs as u32 {
        mesh.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
        mesh.add_triangle(i * 2 + 1, i * 2 + 3, i * 2 + 2);
    }
    ui.painter().add(Shape::mesh(mesh));
    for nm in [400.0, 500.0, 600.0, 700.0] {
        ui.painter().text(pos2(x_of(nm), bar.bottom() + 9.0), Align2::CENTER_CENTER, format!("{nm:.0} nm"), font(11.0), p.text3);
    }
    let curve = |s: &[f64; BANDS]| -> Vec<Pos2> { (0..BANDS).map(|i| pos2(x_of(L0 + DL * i as f64), y_of(s[i]))).collect() };
    let edge = if p.dark { Color32::from_gray(0x50) } else { Color32::from_gray(0x90) };
    for (s, c, parts) in specs {
        let mut col = c32(*c);
        if *parts == 0 {
            col = col.gamma_multiply(0.35);
        }
        let pts = curve(s);
        // very light or very dark paints need an outline to read against the card
        let lum = oklab(*c)[0];
        if (p.dark && lum < 0.35) || (!p.dark && lum > 0.85) {
            ui.painter().add(Shape::line(pts.clone(), Stroke::new(3.2, edge)));
        }
        ui.painter().add(Shape::line(pts, Stroke::new(1.8, col)));
    }
    if let Some((s, c)) = mixed {
        let pts = curve(&s);
        ui.painter().add(Shape::line(pts.clone(), Stroke::new(5.0, if p.dark { Color32::from_gray(0xF0) } else { Color32::from_gray(0x20) })));
        ui.painter().add(Shape::line(pts, Stroke::new(3.0, c32(c))));
        ui.painter().text(pos2(plot.right(), plot.top() - 8.0), Align2::RIGHT_CENTER, "thick line: the mix", font(11.0), p.text3);
    }
}

fn chromatography(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, specs: &[([f64; BANDS], [u8; 3], u32)], mixed: [u8; 3]) {
    panel(ui, p, r);
    cards::caption(ui, p, r.min + vec2(14.0, 14.0), "Chromatography");
    let shot = app.cli.shot.is_some();
    let t0 = app.color.mix.run_t0.unwrap_or(app.now);
    let dur = 7.0;
    let prog = if shot { 1.0 } else { (((app.now - t0) / dur) as f32).clamp(0.0, 1.0) };
    let ease = 1.0 - (1.0 - prog).powf(1.8);
    // the paper strip
    let strip = Rect::from_min_max(pos2(r.center().x - 34.0, r.top() + 44.0), pos2(r.center().x + 34.0, r.bottom() - 52.0));
    if strip.height() < 60.0 {
        return;
    }
    let paper = [0xF4u8, 0xF1, 0xE8];
    ui.painter().rect_filled(strip.translate(vec2(2.0, 3.0)), w::r(2), Color32::from_black_alpha(50));
    ui.painter().rect_filled(strip, w::r(2), c32(paper));
    let base = strip.bottom() - strip.height() * 0.12;
    let top = strip.top() + 10.0;
    let front = base - (base - top) * ease;
    // wet paper below the solvent front
    let wet = Rect::from_min_max(pos2(strip.left(), front), pos2(strip.right(), strip.bottom()));
    ui.painter().rect_filled(wet, w::r(2), Color32::from_rgba_unmultiplied(0x9C, 0xA8, 0xB8, 46));
    if prog < 1.0 {
        ui.painter().line_segment([pos2(strip.left(), front), pos2(strip.right(), front)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x70, 0x80, 0x98, 120)));
    }
    // pencil start line
    ui.painter().line_segment([pos2(strip.left() + 6.0, base + 8.0), pos2(strip.right() - 6.0, base + 8.0)], Stroke::new(1.0, Color32::from_gray(0x90)));
    // solvent pool at the bottom
    let pool = Rect::from_min_max(pos2(r.left() + 14.0, strip.bottom() - 8.0), pos2(r.right() - 14.0, strip.bottom() + 6.0));
    ui.painter().rect_filled(pool, w::r(3), Color32::from_rgba_unmultiplied(0x5A, 0x9B, 0xD8, 70));

    let maxp = specs.iter().map(|s| s.2).max().unwrap_or(1).max(1) as f32;
    let ps = w::r(0);
    let _ = ps;
    let travelled = base - front;
    // each pigment: a soft band at Rf times the distance the solvent went
    let mut labels = Vec::new();
    for (s, c, parts) in specs {
        if *parts == 0 {
            continue;
        }
        let f = rf(s);
        let y = base - f * travelled;
        let strength = 0.3 + 0.55 * (*parts as f32 / maxp);
        // the band's colour is the pigment soaked into paper (KM mix with the paper)
        let wet_c = km(&[(s, *c, strength as f64), (&spectrum(paper), paper, 1.0 - strength as f64)]).0;
        let spread = 3.0 + 9.0 * ease * f;
        let wdt = strip.width() * (0.34 + 0.32 * ease);
        for k in 0..7 {
            let kk = k as f32 / 6.0;
            let h = spread * (0.4 + 1.6 * kk);
            let a = (0.42 * (1.0 - kk * 0.85)).clamp(0.0, 1.0);
            let col = Color32::from_rgba_unmultiplied(wet_c[0], wet_c[1], wet_c[2], (a * 255.0) as u8);
            let e = Rect::from_center_size(pos2(strip.center().x, y), vec2(wdt * (0.7 + 0.3 * kk), h * 2.0));
            ui.painter().rect_filled(e, egui::CornerRadius::same((h.min(e.width() / 2.0)) as u8), col);
        }
        if prog > 0.85 {
            labels.push((y, f));
        }
    }
    // the starting spot fades as the pigments leave it
    let spot_a = ((1.0 - ease * 1.4).max(0.0) * 255.0) as u8;
    if spot_a > 0 {
        ui.painter().circle_filled(pos2(strip.center().x, base), 7.0, Color32::from_rgba_unmultiplied(mixed[0], mixed[1], mixed[2], spot_a));
    }
    labels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut last = f32::MIN;
    for (y, f) in labels {
        let yy = y.max(last + 14.0);
        last = yy;
        ui.painter().text(pos2(strip.right() + 6.0, yy), Align2::LEFT_CENTER, format!("Rf {f:.2}"), font(10.5), p.text3);
    }
    // run again
    let br = Rect::from_min_size(pos2(r.center().x - 50.0, r.bottom() - 40.0), vec2(100.0, 30.0));
    let resp = ui.interact(br, Id::new("mixrun"), Sense::click());
    w::paint_button(ui, p, br, &resp, if prog < 1.0 { "Running\u{2026}" } else { "Run again" }, false, true);
    if resp.clicked() {
        app.color.mix.run_t0 = Some(app.now);
    }
    if prog < 1.0 {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue(c: [u8; 3]) -> f32 {
        rgb_to_hsv(c)[0]
    }

    #[test]
    fn spectra_reproduce_their_colour() {
        for c in [[0xFF, 0xFF, 0xFF], [0x80, 0x80, 0x80], [0xD3, 0x1F, 0x26], [0x12, 0x2A, 0x9C], [0xFF, 0xD7, 0x00], [0x12, 0x5E, 0x4A], [0x22, 0x20, 0x1E], [0x00, 0x2F, 0xA7]] {
            let s = spectrum(c);
            assert!(s.iter().all(|v| (0.0..=1.0).contains(v)), "{c:?} out of range");
            let back = to_rgb_lin(&s);
            let want = lin3(c);
            for k in 0..3 {
                assert!((back[k] - want[k].clamp(1e-4, 1.0)).abs() < 2e-3, "{c:?} ch{k}: {} vs {}", back[k], want[k]);
            }
        }
        // grey is (close to) flat
        let g = spectrum([0x80, 0x80, 0x80]);
        let (lo, hi) = g.iter().fold((1.0f64, 0.0f64), |a, v| (a.0.min(*v), a.1.max(*v)));
        assert!(hi - lo < 0.02, "grey not flat: {lo}..{hi}");
    }

    #[test]
    fn blue_and_yellow_make_green() {
        let mut st = State::default();
        let paints = default_paints();
        let (paint, _) = mix(&mut st, &paints, 0);
        let (avg, _) = mix(&mut st, &paints, 2);
        let h = hue(paint);
        assert!((80.0..175.0).contains(&h), "paint mix {} hue {h}", hex(paint));
        // the screen average is a dull grey-ish, not green
        let s_avg = rgb_to_hsv(avg)[1];
        assert!(s_avg < 0.3 || !(80.0..175.0).contains(&hue(avg)), "average {}", hex(avg));
        // light: red + green lamps = yellow
        let (light, _) = mix(&mut st, &[Paint { rgb: [255, 0, 0], parts: 1 }, Paint { rgb: [0, 255, 0], parts: 1 }], 1);
        assert_eq!(light, [255, 255, 0]);
    }

    #[test]
    fn pure_paint_stays_itself_and_white_tints() {
        let mut st = State::default();
        for c in [[0xD3, 0x1F, 0x26], [0x12, 0x2A, 0x9C], [0x8A, 0x3B, 0x1E]] {
            let (m, _) = mix(&mut st, &[Paint { rgb: c, parts: 3 }, Paint { rgb: c, parts: 2 }], 0);
            for k in 0..3 {
                assert!((m[k] as i32 - c[k] as i32).abs() <= 1, "{c:?} -> {m:?}");
            }
            // adding white makes it lighter, keeps roughly the hue
            let (t, _) = mix(&mut st, &[Paint { rgb: c, parts: 1 }, Paint { rgb: [0xF5, 0xF5, 0xF0], parts: 1 }], 0);
            assert!(oklab(t)[0] > oklab(c)[0]);
        }
        // black is strong: 1 part black in 4 parts white is already well below the average lightness
        let (g, _) = mix(&mut st, &[Paint { rgb: [0x22, 0x20, 0x1E], parts: 1 }, Paint { rgb: [0xF5, 0xF5, 0xF0], parts: 4 }], 0);
        let (avg, _) = mix(&mut st, &[Paint { rgb: [0x22, 0x20, 0x1E], parts: 1 }, Paint { rgb: [0xF5, 0xF5, 0xF0], parts: 4 }], 2);
        assert!(oklab(g)[0] < oklab(avg)[0], "{} vs {}", hex(g), hex(avg));
    }

    #[test]
    fn rf_separates_pigments() {
        let blue = rf(&spectrum([0x12, 0x2A, 0x9C]));
        let yellow = rf(&spectrum([0xFF, 0xD7, 0x00]));
        assert!((blue - yellow).abs() > 0.2, "blue {blue} yellow {yellow}");
        let _ = rainbow(550.0);
    }
}

