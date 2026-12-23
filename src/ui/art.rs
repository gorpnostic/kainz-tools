//! Colored icons: the weather set and Ask AI's twinkle (assets/icons.png, drawn by tools/icons/make.py) and the AI
//! logos. Each is scaled to the exact pixel size it's shown at, once, so small ones stay sharp.

use egui::{pos2, vec2, Color32, ColorImage, Id, Pos2, Rect, TextureHandle, TextureOptions};
use std::sync::OnceLock;

const CELL: usize = 192;

/// In the order of the columns in icons.png.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    Sun,
    Moon,
    MostlyDay,
    MostlyNight,
    PartlyDay,
    PartlyNight,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Sleet,
    Snow,
    Storm,
    Ask,
    // separate files
    Claude,
    OpenAi,
}
const COLS: usize = 14;

fn decode(bytes: &[u8]) -> (usize, Vec<u8>) {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut rd = d.read_info().expect("built-in icon");
    let mut px = vec![0; rd.output_buffer_size().expect("icon size")];
    let i = rd.next_frame(&mut px).expect("built-in icon");
    px.truncate(i.buffer_size());
    (i.width as usize, px)
}

/// The source square as premultiplied RGBA.
fn source(a: Art, light: bool) -> (usize, Vec<[f32; 4]>) {
    if matches!(a, Art::Claude | Art::OpenAi) {
        let (n, px) = decode(if a == Art::Claude { include_bytes!("../../assets/ai/claude.png") } else { include_bytes!("../../assets/ai/openai.png") });
        return (n, px.iter().map(|v| [*v as f32; 4]).collect());
    }
    static SHEET: OnceLock<(usize, Vec<u8>)> = OnceLock::new();
    let (w, px) = SHEET.get_or_init(|| decode(include_bytes!("../../assets/icons.png")));
    let (x0, y0) = (a as usize * CELL, light as usize * CELL);
    let mut out = Vec::with_capacity(CELL * CELL);
    for y in 0..CELL {
        for x in 0..CELL {
            let i = ((y0 + y) * w + x0 + x) * 4;
            let k = px[i + 3] as f32 / 255.0;
            out.push([px[i] as f32 * k, px[i + 1] as f32 * k, px[i + 2] as f32 * k, px[i + 3] as f32]);
        }
    }
    (CELL, out)
}

/// Area average down to n x n (each target pixel is the mean of what it covers).
fn shrink(src: &[[f32; 4]], from: usize, n: usize) -> ColorImage {
    let k = from as f32 / n as f32;
    // per target pixel: the source pixels it covers and how much of each
    let spans: Vec<Vec<(usize, f32)>> = (0..n)
        .map(|i| {
            let (a, b) = (i as f32 * k, (i + 1) as f32 * k);
            (a as usize..(b.ceil() as usize).min(from)).map(|s| (s, (b.min(s as f32 + 1.0) - a.max(s as f32)) / k)).collect()
        })
        .collect();
    let mut px = Vec::with_capacity(n * n);
    for ys in &spans {
        for xs in &spans {
            let mut c = [0.0f32; 4];
            for (y, wy) in ys {
                for (x, wx) in xs {
                    let s = src[y * from + x];
                    for j in 0..4 {
                        c[j] += s[j] * wy * wx;
                    }
                }
            }
            let c = c.map(|v| v.round().clamp(0.0, 255.0) as u8);
            px.push(Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]));
        }
    }
    ColorImage::new([n, n], px)
}

/// The twinkle's gradient, made from the theme's accent: lighter at the top left, a step further round the color wheel at the bottom right (blue goes to violet, green to teal).
fn twinkle(src: &mut [[f32; 4]], n: usize, accent: Color32) {
    // grey accents (Graphite) get the usual blue
    let accent = if egui::ecolor::Hsva::from(accent).s < 0.15 { Color32::from_rgb(0x4C, 0xC2, 0xFF) } else { accent };
    let from = accent.lerp_to_gamma(Color32::WHITE, 0.35);
    let mut h = egui::ecolor::Hsva::from(accent);
    h.h = (h.h + 0.07).fract();
    h.v = h.v.max(0.85);
    let to = Color32::from(h);
    for (i, p) in src.iter_mut().enumerate() {
        let t = ((i % n + i / n) as f32 / (2 * n) as f32 * 1.3 - 0.1).clamp(0.0, 1.0);
        let c = from.lerp_to_gamma(to, t);
        let k = p[3] / 255.0;
        *p = [c.r() as f32 * k, c.g() as f32 * k, c.b() as f32 * k, p[3]];
    }
}

/// Draws `a` in a square of side `s` around `c`. `light`: for light backgrounds. `tint`: white keeps its colors.
/// The twinkle gets a gradient made from it.
pub fn draw(pt: &egui::Painter, c: Pos2, s: f32, a: Art, light: bool, tint: Color32) {
    let ctx = pt.ctx();
    let ppp = ctx.pixels_per_point();
    let n = ((s * ppp).round() as usize).clamp(4, 512);
    // the twinkle's colors are in the texture, everything else is tinted while drawing
    let (baked, tint) = if a == Art::Ask { (tint, Color32::WHITE) } else { (Color32::WHITE, tint) };
    let id = Id::new(("art", a, light, n, baked));
    let t = ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let (from, mut src) = source(a, light);
        if a == Art::Ask {
            twinkle(&mut src, from, baked);
        }
        let t = ctx.load_texture(format!("art-{a:?}-{light}-{n}"), shrink(&src, from, n), TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    // on whole pixels, or the exact size was for nothing
    let side = n as f32 / ppp;
    let snap = |v: f32| (v * ppp).round() / ppp;
    let r = Rect::from_min_size(pos2(snap(c.x - side / 2.0), snap(c.y - side / 2.0)), vec2(side, side));
    pt.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_there() {
        assert_eq!(Art::Ask as usize + 1, COLS);
        for a in [Art::Sun, Art::Moon, Art::MostlyDay, Art::MostlyNight, Art::PartlyDay, Art::PartlyNight, Art::Cloudy, Art::Fog, Art::Drizzle, Art::Rain, Art::Sleet, Art::Snow, Art::Storm, Art::Ask, Art::Claude, Art::OpenAi] {
            for light in [false, true] {
                let (from, src) = source(a, light);
                assert_eq!(src.len(), from * from);
                let full: f32 = src.iter().map(|p| p[3]).sum::<f32>() / src.len() as f32;
                assert!(full > 25.0, "{a:?} is nearly empty");
                // shrinking keeps the overall weight
                let im = shrink(&src, from, 22);
                let small = im.pixels.iter().map(|p| p.a() as f32).sum::<f32>() / im.pixels.len() as f32;
                assert!((full - small).abs() < 1.5, "{a:?} {full} {small}");
            }
        }
    }
}
