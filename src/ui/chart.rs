//! Small charts shared by the Hardware, Network and Disk pages: live area graphs (Task Manager style), donuts and a
//! squarified treemap layout.

use crate::sys::monitor::{Series, HIST};
use crate::theme::Palette;
use egui::{pos2, vec2, Color32, Mesh, Pos2, Rect, Shape, Stroke};
use std::f32::consts::TAU;

/// Graph background with a light grid (4 rows, a column every 10 samples).
pub fn grid(painter: &egui::Painter, p: &Palette, r: Rect) {
    painter.rect_filled(r, 4.0, p.chart_bg);
    for i in 1..4 {
        let y = (r.top() + r.height() * i as f32 / 4.0).round() + 0.5;
        painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(1.0, p.grid));
    }
    for i in 1..6 {
        let x = (r.left() + r.width() * i as f32 / 6.0).round() + 0.5;
        painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.0, p.grid));
    }
}

fn points(r: Rect, data: &Series, max: f32) -> Vec<Option<Pos2>> {
    let n = data.len();
    data.iter()
        .enumerate()
        .map(|(i, v)| {
            if !v.is_finite() {
                return None;
            }
            let x = r.right() - (n - 1 - i) as f32 / (HIST - 1) as f32 * r.width();
            let y = r.bottom() - (v / max.max(1e-6)).clamp(0.0, 1.0) * (r.height() - 2.0) - 1.0;
            Some(pos2(x, y))
        })
        .collect()
}

/// Filled area under a line. NaN samples leave a gap.
pub fn area(painter: &egui::Painter, r: Rect, data: &Series, max: f32, line: Color32, fill: Color32) {
    let pts = points(r, data, max);
    let mut mesh = Mesh::default();
    let mut run: Vec<Pos2> = Vec::new();
    let flush = |run: &mut Vec<Pos2>, mesh: &mut Mesh| {
        if run.len() >= 2 {
            let base = mesh.vertices.len() as u32;
            for (i, pt) in run.iter().enumerate() {
                mesh.colored_vertex(*pt, fill);
                mesh.colored_vertex(pos2(pt.x, r.bottom()), fill);
                if i > 0 {
                    let b = base + i as u32 * 2;
                    mesh.add_triangle(b - 2, b - 1, b);
                    mesh.add_triangle(b - 1, b + 1, b);
                }
            }
            painter.add(Shape::line(run.clone(), Stroke::new(1.5, line)));
        }
        run.clear();
    };
    for pt in pts {
        match pt {
            Some(p) => run.push(p),
            None => flush(&mut run, &mut mesh),
        }
    }
    flush(&mut run, &mut mesh);
    painter.add(Shape::mesh(mesh));
}

/// A plain line (second series on the same graph).
pub fn line(painter: &egui::Painter, r: Rect, data: &Series, max: f32, col: Color32) {
    let mut run = Vec::new();
    for pt in points(r, data, max) {
        match pt {
            Some(p) => run.push(p),
            None => {
                if run.len() >= 2 {
                    painter.add(Shape::line(std::mem::take(&mut run), Stroke::new(1.5, col)));
                }
                run.clear();
            }
        }
    }
    if run.len() >= 2 {
        painter.add(Shape::line(run, Stroke::new(1.5, col)));
    }
}

/// A "nice" axis top for `v` (1, 2, 5 steps).
pub fn nice_max(v: f32) -> f32 {
    if v <= 0.0 {
        return 1.0;
    }
    let e = 10f32.powf(v.log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if v <= m * e {
            return m * e;
        }
    }
    10.0 * e
}

/// One ring segment from angle a0 to a1 (radians, 0 = 12 o'clock, clockwise), inner radius ri, outer ro.
pub fn ring_segment(painter: &egui::Painter, c: Pos2, ri: f32, ro: f32, a0: f32, a1: f32, col: Color32) {
    let span = a1 - a0;
    if span <= 1e-4 {
        return;
    }
    let n = ((span * ro / 4.0).ceil() as usize).clamp(2, 256);
    let mut mesh = Mesh::default();
    for i in 0..=n {
        let a = a0 + span * i as f32 / n as f32;
        let (s, k) = a.sin_cos();
        mesh.colored_vertex(pos2(c.x + ri * s, c.y - ri * k), col);
        mesh.colored_vertex(pos2(c.x + ro * s, c.y - ro * k), col);
        if i > 0 {
            let b = i as u32 * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b + 1, b);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Which slice of a donut the point is over, given each slice's fraction.
pub fn donut_hit(c: Pos2, ri: f32, ro: f32, fracs: &[f32], at: Pos2) -> Option<usize> {
    let d = at - c;
    let rr = d.length();
    if rr < ri || rr > ro {
        return None;
    }
    let mut a = d.x.atan2(-d.y);
    if a < 0.0 {
        a += TAU;
    }
    let mut acc = 0.0;
    for (i, f) in fracs.iter().enumerate() {
        acc += f * TAU;
        if a <= acc {
            return Some(i);
        }
    }
    None
}

/// Squarified treemap: lays `sizes` (sorted biggest first) into `r`. Returns one rect per size.
pub fn treemap(sizes: &[f64], r: Rect) -> Vec<Rect> {
    let mut out = vec![Rect::NOTHING; sizes.len()];
    let total: f64 = sizes.iter().sum();
    if total <= 0.0 || r.width() < 1.0 || r.height() < 1.0 {
        return out;
    }
    let scale = (r.width() as f64 * r.height() as f64) / total;
    let areas: Vec<f64> = sizes.iter().map(|s| s * scale).collect();
    let mut rect = r;
    let mut i = 0;
    while i < areas.len() {
        let short = rect.width().min(rect.height()) as f64;
        if short <= 0.0 {
            break;
        }
        // grow the row while the worst aspect ratio improves
        let mut j = i + 1;
        let worst = |a: &[f64]| -> f64 {
            let s: f64 = a.iter().sum();
            let (mx, mn) = a.iter().fold((0f64, f64::MAX), |(mx, mn), &v| (mx.max(v), mn.min(v)));
            if mn <= 0.0 {
                return f64::MAX;
            }
            ((short * short * mx) / (s * s)).max((s * s) / (short * short * mn))
        };
        while j < areas.len() && worst(&areas[i..j + 1]) <= worst(&areas[i..j]) {
            j += 1;
        }
        let row = &areas[i..j];
        let sum: f64 = row.iter().sum();
        let thick = (sum / short) as f32;
        if rect.width() >= rect.height() {
            // a column on the left
            let mut y = rect.top();
            for (k, a) in row.iter().enumerate() {
                let h = (*a / thick as f64) as f32;
                out[i + k] = Rect::from_min_size(pos2(rect.left(), y), vec2(thick, h));
                y += h;
            }
            rect.min.x += thick;
        } else {
            let mut x = rect.left();
            for (k, a) in row.iter().enumerate() {
                let wd = (*a / thick as f64) as f32;
                out[i + k] = Rect::from_min_size(pos2(x, rect.top()), vec2(wd, thick));
                x += wd;
            }
            rect.min.y += thick;
        }
        i = j;
    }
    out
}

/// Distinct, readable colours for categories (pie slices, treemap groups). Mid-saturation so text sits on them.
pub fn cat(i: usize, dark: bool) -> Color32 {
    const DARK: [u32; 12] = [0x4CC2FF, 0x6CCB5F, 0xF7B955, 0xF06A8A, 0xA88BFA, 0x3FD1C0, 0xFF8C5A, 0x8FB8FF, 0xD7A6F5, 0x9BD86A, 0xF2D15B, 0x7FA7B5];
    const LIGHT: [u32; 12] = [0x0F6CBD, 0x2E8B3E, 0xC27C0E, 0xC23B63, 0x6E4ED6, 0x0E8A7D, 0xCC5A1F, 0x3D6FD1, 0x9A4FC2, 0x5C9A2A, 0xA88A10, 0x4D7380];
    let v = if dark { DARK[i % 12] } else { LIGHT[i % 12] };
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[cfg(test)]
mod tests {
    #[test]
    fn treemap_fills() {
        let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        let sizes = [50.0, 25.0, 12.0, 8.0, 5.0];
        let rs = super::treemap(&sizes, r);
        let area: f32 = rs.iter().map(|r| r.area()).sum();
        assert!((area - 120_000.0).abs() < 10.0, "{area}");
        for (q, s) in rs.iter().zip(sizes) {
            assert!((q.area() / 120_000.0 - s as f32 / 100.0).abs() < 0.001);
            assert!(r.expand(0.01).contains_rect(*q));
        }
        assert_eq!(super::nice_max(3.2), 5.0);
        assert_eq!(super::nice_max(120.0), 200.0);
    }
}
