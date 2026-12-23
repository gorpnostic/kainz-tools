//! A small CPU rasteriser for egui's output (textured, vertex-coloured triangles, premultiplied alpha, gamma-space
//! blending like egui's GPU painters). No GPU driver gets loaded at all, which is most of why the window opens fast
//! and the process stays small. Frames are only painted when something changed (about once a second when idle).

use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{Color32, TextureId, TexturesDelta};
use std::collections::HashMap;

struct Tex {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
    linear: bool,
}

pub struct Raster {
    pub w: usize,
    pub h: usize,
    /// 0x00RRGGBB, what softbuffer presents
    pub fb: Vec<u32>,
    tex: HashMap<TextureId, Tex>,
}

impl Raster {
    pub fn new() -> Raster {
        Raster {
            w: 0,
            h: 0,
            fb: Vec::new(),
            tex: HashMap::new(),
        }
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        if w != self.w || h != self.h {
            self.w = w;
            self.h = h;
            self.fb = vec![0; w * h];
        }
    }

    pub fn set_textures(&mut self, d: &TexturesDelta) {
        for (id, deltas) in &d.set {
            for delta in deltas.iter() {
                let egui::ImageData::Color(img) = &delta.image;
                let linear = delta.options.magnification == egui::TextureFilter::Linear;
                match delta.pos {
                    None => {
                        let px = img.pixels.iter().map(|c| c.to_array()).collect();
                        self.tex.insert(
                            *id,
                            Tex {
                                w: img.size[0],
                                h: img.size[1],
                                px,
                                linear,
                            },
                        );
                    }
                    Some([x0, y0]) => {
                        if let Some(t) = self.tex.get_mut(id) {
                            for y in 0..img.size[1] {
                                for x in 0..img.size[0] {
                                    let (tx, ty) = (x0 + x, y0 + y);
                                    if tx < t.w && ty < t.h {
                                        t.px[ty * t.w + tx] =
                                            img.pixels[y * img.size[0] + x].to_array();
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Drops freed textures and marks the delta as handled (debug builds of egui insist on that).
    pub fn free_textures(&mut self, d: &mut TexturesDelta) {
        for id in &d.free {
            self.tex.remove(id);
        }
        d.clear();
    }

    pub fn render(&mut self, prims: &[ClippedPrimitive], ppp: f32, clear: Color32) {
        let mut fb = std::mem::take(&mut self.fb);
        self.render_into(&mut fb, self.w, self.h, prims, ppp, clear);
        self.fb = fb;
    }

    /// Paint into another window's framebuffer (an overlay), with the same textures.
    pub fn render_into(&self, fb: &mut [u32], w: usize, h: usize, prims: &[ClippedPrimitive], ppp: f32, clear: Color32) {
        let c = pack(clear.to_array());
        // flatten to (clip, mesh, texture) once
        let mut jobs: Vec<([i32; 4], &egui::epaint::Mesh, &Tex)> = Vec::with_capacity(prims.len());
        for cp in prims {
            let Primitive::Mesh(mesh) = &cp.primitive else {
                continue;
            };
            let clip = [
                ((cp.clip_rect.min.x * ppp).round().max(0.0) as i32),
                ((cp.clip_rect.min.y * ppp).round().max(0.0) as i32),
                ((cp.clip_rect.max.x * ppp).round().min(w as f32) as i32),
                ((cp.clip_rect.max.y * ppp).round().min(h as f32) as i32),
            ];
            if clip[0] >= clip[2] || clip[1] >= clip[3] {
                continue;
            }
            let Some(tex) = self.tex.get(&mesh.texture_id) else {
                continue;
            };
            jobs.push((clip, mesh, tex));
        }
        // horizontal bands, one per thread; every band walks all triangles but only touches its own rows
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(1, 8);
        let band_h = h.div_ceil(threads).max(16);
        let jobs = &jobs;
        std::thread::scope(|sc| {
            for (bi, band) in fb.chunks_mut(band_h * w).enumerate() {
                let by0 = (bi * band_h) as i32;
                let by1 = by0 + (band.len() / w.max(1)) as i32;
                sc.spawn(move || {
                    band.fill(c);
                    for (clip, mesh, tex) in jobs.iter() {
                        let cy0 = clip[1].max(by0);
                        let cy1 = clip[3].min(by1);
                        if cy0 >= cy1 {
                            continue;
                        }
                        let clip = [clip[0], cy0, clip[2], cy1];
                        for tri in mesh.indices.chunks_exact(3) {
                            let v = [
                                &mesh.vertices[tri[0] as usize],
                                &mesh.vertices[tri[1] as usize],
                                &mesh.vertices[tri[2] as usize],
                            ];
                            triangle(band, w, by0, v, ppp, clip, tex);
                        }
                    }
                });
            }
        });
    }

    /// RGBA (opaque) copy of the frame, for screenshots.
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.fb.len() * 4);
        for &p in &self.fb {
            out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
        }
        out
    }
}

/// Fill one triangle into `fb` (rows `y_off..`), restricted to `clip` (already limited to this band).
fn triangle(
    fb: &mut [u32],
    w: usize,
    y_off: i32,
    v: [&Vertex; 3],
    ppp: f32,
    clip: [i32; 4],
    tex: &Tex,
) {
    // on a 1/1024 px grid, in f64: every edge value below is exact, so a pixel sitting right on a shared corner
    // (the middle of a circle's fan) belongs to one triangle instead of being painted by several
    let grid = |v: f32| ((v * ppp) as f64 * 1024.0).round() / 1024.0;
    let mut p = v.map(|v| (grid(v.pos.x), grid(v.pos.y)));
    let mut vv = v;
    let mut area = edge(p[0], p[1], p[2]);
    if area == 0.0 {
        return;
    }
    if area < 0.0 {
        p.swap(1, 2);
        vv.swap(1, 2);
        area = -area;
    }
    let x0 = (p[0].0.min(p[1].0).min(p[2].0).floor() as i32).max(clip[0]);
    let x1 = (p[0].0.max(p[1].0).max(p[2].0).ceil() as i32).min(clip[2]);
    let y0 = (p[0].1.min(p[1].1).min(p[2].1).floor() as i32).max(clip[1]);
    let y1 = (p[0].1.max(p[1].1).max(p[2].1).ceil() as i32).min(clip[3]);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let inv = 1.0 / area;
    // edge i is opposite vertex i: w_i(px, py) = c_i + a_i * px + b_i * py
    let e = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let mut ea = [0f64; 3];
    let mut eb = [0f64; 3];
    let mut ec = [0f64; 3];
    let mut tl = [false; 3];
    for i in 0..3 {
        let (a, b) = e[i];
        // evaluate every edge in one canonical direction and negate, so two triangles sharing
        // an edge get bit-identical (negated) coefficients: no pixel gaps along the seam
        let flip = (b.1, b.0) < (a.1, a.0);
        let (ca, cb) = if flip { (b, a) } else { (a, b) };
        let (fa, fb) = (ca.1 - cb.1, cb.0 - ca.0);
        let fc = -(fa * ca.0 + fb * ca.1);
        let sg = if flip { -1.0 } else { 1.0 };
        ea[i] = sg * fa;
        eb[i] = sg * fb;
        ec[i] = sg * fc;
        tl[i] = top_left(a, b);
    }
    let same_col = vv[0].color == vv[1].color && vv[1].color == vv[2].color;
    let same_uv = vv[0].uv == vv[1].uv && vv[1].uv == vv[2].uv;
    let constant = if same_col && same_uv {
        Some(mul(
            sample(tex, vv[0].uv.x, vv[0].uv.y),
            vv[0].color.to_array(),
        ))
    } else {
        None
    };
    if let Some(src) = constant {
        if src == [0, 0, 0, 0] {
            return;
        }
    }
    let flat_tex = if same_uv { Some(sample(tex, vv[0].uv.x, vv[0].uv.y)) } else { None };
    let cols = [
        vv[0].color.to_array(),
        vv[1].color.to_array(),
        vv[2].color.to_array(),
    ];
    for y in y0..y1 {
        let py = y as f64 + 0.5;
        // span where all three edge functions are inside
        let mut xl = x0;
        let mut xr = x1;
        for i in 0..3 {
            let base = ec[i] + eb[i] * py; // w = base + a * px
            let a = ea[i];
            if a == 0.0 {
                if !(base > 0.0 || (base == 0.0 && tl[i])) {
                    xl = xr;
                }
                continue;
            }
            // px where w crosses zero; pixel centre px = x + 0.5
            let xz = -base / a - 0.5;
            if a > 0.0 {
                let s = if tl[i] {
                    xz.ceil()
                } else {
                    xz.floor() + 1.0
                };
                xl = xl.max(s as i32);
            } else {
                let s = if tl[i] {
                    xz.floor() + 1.0
                } else {
                    xz.ceil()
                };
                xr = xr.min(s as i32);
            }
        }
        if xl >= xr {
            continue;
        }
        let row = &mut fb[(y - y_off) as usize * w..(y - y_off + 1) as usize * w];
        match constant {
            Some(src) if src[3] == 255 => row[xl as usize..xr as usize].fill(pack(src)),
            Some(src) => {
                for d in &mut row[xl as usize..xr as usize] {
                    *d = blend(src, *d);
                }
            }
            // one colour, varying uv (pictures, text): u and v are affine along the row, so step them in
            // 16.16 fixed point and filter with integer bilinear instead of float barycentrics per pixel
            None if same_col => {
                let px0 = xl as f64 + 0.5;
                let l = [0, 1, 2].map(|i| ((ec[i] + ea[i] * px0 + eb[i] * py) * inv) as f32);
                let step = ea.map(|a| (a * inv) as f32);
                let (tw, th) = (tex.w.max(1) as f32, tex.h.max(1) as f32);
                let u = l[0] * vv[0].uv.x + l[1] * vv[1].uv.x + l[2] * vv[2].uv.x;
                let v = l[0] * vv[0].uv.y + l[1] * vv[1].uv.y + l[2] * vv[2].uv.y;
                let du = step[0] * vv[0].uv.x + step[1] * vv[1].uv.x + step[2] * vv[2].uv.x;
                let dv = step[0] * vv[0].uv.y + step[1] * vv[1].uv.y + step[2] * vv[2].uv.y;
                let mut fx = ((u * tw - 0.5) * 65536.0) as i64;
                let mut fy = ((v * th - 0.5) * 65536.0) as i64;
                let dfx = (du * tw * 65536.0) as i64;
                let dfy = (dv * th * 65536.0) as i64;
                let c = cols[0];
                let white = c == [255; 4];
                for d in &mut row[xl as usize..xr as usize] {
                    let t = sample_fx(tex, fx, fy);
                    let src = if white { t } else { mul(t, c) };
                    if src[3] == 255 {
                        *d = pack(src);
                    } else if src != [0; 4] {
                        *d = blend(src, *d);
                    }
                    fx += dfx;
                    fy += dfy;
                }
            }
            None => {
                let px0 = xl as f64 + 0.5;
                let mut wv = [0, 1, 2].map(|i| ((ec[i] + ea[i] * px0 + eb[i] * py) * inv) as f32);
                let step = ea.map(|a| (a * inv) as f32);
                for d in &mut row[xl as usize..xr as usize] {
                    let [l0, l1, l2] = wv;
                    // gradients (one uv, colours vary) sample the texture once per triangle
                    let t = match flat_tex {
                        Some(t) => t,
                        None => {
                            let u = l0 * vv[0].uv.x + l1 * vv[1].uv.x + l2 * vv[2].uv.x;
                            let v2 = l0 * vv[0].uv.y + l1 * vv[1].uv.y + l2 * vv[2].uv.y;
                            sample(tex, u, v2)
                        }
                    };
                    let c = if same_col {
                        cols[0]
                    } else {
                        let f = |k: usize| {
                            (l0 * cols[0][k] as f32
                                + l1 * cols[1][k] as f32
                                + l2 * cols[2][k] as f32
                                + 0.5)
                                .clamp(0.0, 255.0) as u8
                        };
                        [f(0), f(1), f(2), f(3)]
                    };
                    let src = mul(t, c);
                    if src[3] != 0 || src[0] != 0 || src[1] != 0 || src[2] != 0 {
                        *d = blend(src, *d);
                    }
                    wv[0] += step[0];
                    wv[1] += step[1];
                    wv[2] += step[2];
                }
            }
        }
    }
}

#[inline]
fn edge(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

/// Top-left fill rule (with y down and our winding), so shared edges are drawn exactly once.
#[inline]
fn top_left(a: (f64, f64), b: (f64, f64)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    (dy == 0.0 && dx < 0.0) || dy > 0.0
}

#[inline]
fn pack(c: [u8; 4]) -> u32 {
    ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32
}

#[inline]
fn mul(t: [u8; 4], c: [u8; 4]) -> [u8; 4] {
    let m = |a: u8, b: u8| ((a as u32 * b as u32 + 127) / 255) as u8;
    [m(t[0], c[0]), m(t[1], c[1]), m(t[2], c[2]), m(t[3], c[3])]
}

#[inline]
fn blend(s: [u8; 4], d: u32) -> u32 {
    if s[3] == 255 {
        return pack(s);
    }
    let ia = 255 - s[3] as u32;
    let ch = |sc: u8, dc: u32| (sc as u32 + (dc * ia + 127) / 255).min(255);
    (ch(s[0], (d >> 16) & 255) << 16) | (ch(s[1], (d >> 8) & 255) << 8) | ch(s[2], d & 255)
}

/// Texel lookup at 16.16 fixed-point texel coordinates (already offset by half a texel): nearest or integer
/// bilinear, clamped at the edges like `sample`.
#[inline]
fn sample_fx(t: &Tex, fx: i64, fy: i64) -> [u8; 4] {
    if t.w == 0 || t.h == 0 {
        return [255; 4];
    }
    let (mw, mh) = (t.w as i64 - 1, t.h as i64 - 1);
    if !t.linear {
        let x = ((fx + 32768) >> 16).clamp(0, mw) as usize;
        let y = ((fy + 32768) >> 16).clamp(0, mh) as usize;
        return t.px[y * t.w + x];
    }
    let (xi, yi) = (fx >> 16, fy >> 16);
    let ax = ((fx >> 8) & 255) as u32;
    let ay = ((fy >> 8) & 255) as u32;
    let (x0, x1) = (xi.clamp(0, mw) as usize, (xi + 1).clamp(0, mw) as usize);
    let (y0, y1) = (yi.clamp(0, mh) as usize, (yi + 1).clamp(0, mh) as usize);
    let p00 = t.px[y0 * t.w + x0];
    if ax == 0 && ay == 0 {
        return p00;
    }
    let p10 = t.px[y0 * t.w + x1];
    let p01 = t.px[y1 * t.w + x0];
    let p11 = t.px[y1 * t.w + x1];
    let (bx, by) = (256 - ax, 256 - ay);
    let mut o = [0u8; 4];
    for k in 0..4 {
        let top = p00[k] as u32 * bx + p10[k] as u32 * ax;
        let bot = p01[k] as u32 * bx + p11[k] as u32 * ax;
        o[k] = ((top * by + bot * ay + 32768) >> 16) as u8;
    }
    o
}

#[inline]
fn sample(t: &Tex, u: f32, v: f32) -> [u8; 4] {
    if t.w == 0 || t.h == 0 {
        return [255; 4];
    }
    let fx = u * t.w as f32 - 0.5;
    let fy = v * t.h as f32 - 0.5;
    if !t.linear {
        let x = (fx + 0.5).floor().clamp(0.0, (t.w - 1) as f32) as usize;
        let y = (fy + 0.5).floor().clamp(0.0, (t.h - 1) as f32) as usize;
        return t.px[y * t.w + x];
    }
    let x0f = fx.floor();
    let y0f = fy.floor();
    let ax = fx - x0f;
    let ay = fy - y0f;
    let cl = |v: f32, m: usize| v.clamp(0.0, (m - 1) as f32) as usize;
    let (x0, x1) = (cl(x0f, t.w), cl(x0f + 1.0, t.w));
    let (y0, y1) = (cl(y0f, t.h), cl(y0f + 1.0, t.h));
    if ax < 1e-3 && ay < 1e-3 {
        return t.px[y0 * t.w + x0];
    }
    let p00 = t.px[y0 * t.w + x0];
    let p10 = t.px[y0 * t.w + x1];
    let p01 = t.px[y1 * t.w + x0];
    let p11 = t.px[y1 * t.w + x1];
    let mut o = [0u8; 4];
    for k in 0..4 {
        let top = p00[k] as f32 + (p10[k] as f32 - p00[k] as f32) * ax;
        let bot = p01[k] as f32 + (p11[k] as f32 - p01[k] as f32) * ax;
        o[k] = (top + (bot - top) * ay + 0.5) as u8;
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fan around a corner that lands exactly on a pixel's middle paints every pixel once.
    #[test]
    fn a_fan_paints_each_pixel_once() {
        let tex = Tex { w: 1, h: 1, px: vec![[255; 4]], linear: false };
        for (cx, cy, r) in [(285.5f32, 695.5f32, 14.0f32), (1000.5, 700.5, 13.5), (40.25, 40.5, 9.0)] {
            let (w, h) = (1100, 760);
            let mut fb = vec![0u32; w * h];
            let at = |x: f32, y: f32| Vertex { pos: egui::pos2(x, y), uv: egui::pos2(0.0, 0.0), color: Color32::from_rgba_premultiplied(100, 0, 0, 100) };
            let ring: Vec<Vertex> = (0..40).map(|i| (i as f32 / 40.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| at(cx - r + c * r, cy + s * r)).collect();
            for i in 1..39 {
                triangle(&mut fb, w, 0, [&ring[0], &ring[i], &ring[i + 1]], 1.0, [0, 0, w as i32, h as i32], &tex);
            }
            assert!(fb.iter().all(|p| *p == 0 || (*p >> 16) == 100), "painted twice at {cx},{cy}");
        }
    }
}
