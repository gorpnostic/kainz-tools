//! The living sky behind Home's greeting: the colour of the sky right now where your weather place is (night,
//! blue hour, sunrise, day, sunset), dimmed by clouds, with stars and the real moon phase at night and the sun's
//! glow by day. It fades into the page, so the cards sit on the page as before.

use crate::app::App;
use crate::theme::Palette;
use chrono::{Local, Timelike};
use egui::{pos2, vec2, Color32, Mesh, Pos2, Rect, Shape, Ui};

/// What the sky looks like at this moment.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    /// rough sun elevation in degrees (negative below the horizon)
    pub elev: f32,
    /// 0 at sunrise .. 1 at sunset (outside 0..1 at night)
    pub day_frac: f32,
    /// 0 clear .. 1 overcast
    pub cloud: f32,
    /// moon age as a fraction of the synodic month (0 new, 0.5 full)
    pub moon: f32,
}

fn minutes(iso: &str) -> Option<f32> {
    // "2026-12-23T08:15" -> 495
    let t = iso.split('T').nth(1)?;
    let (h, m) = t.split_once(':')?;
    Some(h.parse::<f32>().ok()? * 60.0 + m.get(..2)?.parse::<f32>().ok()?)
}

/// Cloud cover from a WMO weather code.
fn cloudiness(code: i32) -> f32 {
    match code {
        0 => 0.0,
        1 => 0.2,
        2 => 0.45,
        3 => 0.85,
        45 | 48 => 0.9,
        51..=67 | 80..=82 | 95..=99 => 0.92,
        71..=77 | 85 | 86 => 0.8,
        _ => 0.3,
    }
}

/// Moon age 0..1 (0 new, 0.5 full), from the mean synodic month since the new moon of 2000-01-06 18:14 UTC.
pub fn moon_age(now_ms: i64) -> f32 {
    let days = (now_ms as f64 / 86_400_000.0) - 10_962.759_7; // 2000-01-06 18:14 UTC in days since 1970
    (days / 29.530_588_853).rem_euclid(1.0) as f32
}

pub fn now(app: &App) -> Now {
    let t = Local::now();
    let m = t.hour() as f32 * 60.0 + t.minute() as f32 + t.second() as f32 / 60.0;
    let pl = crate::ui::weather::selected(app).and_then(|p| p.fc.as_ref());
    let (rise, set) = pl.and_then(|fc| fc.daily.first()).and_then(|d| Some((minutes(&d.sunrise)?, minutes(&d.sunset)?))).unwrap_or((7.0 * 60.0, 19.0 * 60.0));
    let cloud = pl.map(|fc| cloudiness(fc.current.code)).unwrap_or(0.15);
    let day_frac = (m - rise) / (set - rise).max(60.0);
    // by day: an arc peaking at noon; by night: the sun sinks ~15 degrees an hour from the nearest horizon
    let elev = if (0.0..=1.0).contains(&day_frac) {
        let peak = (((set - rise) / 60.0 - 8.0) * 6.0 + 22.0).clamp(18.0, 70.0);
        (std::f32::consts::PI * day_frac).sin() * peak
    } else {
        let to_rise = (rise - m).rem_euclid(1440.0);
        let from_set = (m - set).rem_euclid(1440.0);
        -(to_rise.min(from_set) / 4.0).min(60.0)
    };
    Now { elev, day_frac, cloud, moon: moon_age(crate::sys::now_ms()) }
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

/// (zenith, horizon) colours for a sun elevation.
fn sky_colors(elev: f32) -> ([f32; 3], [f32; 3]) {
    // keyframes: elevation, top, horizon
    const K: [(f32, [f32; 3], [f32; 3]); 7] = [
        (-18.0, [8.0, 11.0, 28.0], [17.0, 22.0, 46.0]),
        (-9.0, [14.0, 20.0, 52.0], [52.0, 46.0, 92.0]),
        (-3.0, [28.0, 38.0, 88.0], [196.0, 104.0, 86.0]),
        (2.0, [48.0, 78.0, 148.0], [244.0, 156.0, 92.0]),
        (8.0, [56.0, 108.0, 186.0], [246.0, 196.0, 140.0]),
        (18.0, [50.0, 118.0, 208.0], [140.0, 190.0, 236.0]),
        (45.0, [38.0, 112.0, 214.0], [118.0, 178.0, 240.0]),
    ];
    if elev <= K[0].0 {
        return (K[0].1, K[0].2);
    }
    for w in K.windows(2) {
        if elev <= w[1].0 {
            let t = (elev - w[0].0) / (w[1].0 - w[0].0);
            return (lerp3(w[0].1, w[1].1, t), lerp3(w[0].2, w[1].2, t));
        }
    }
    (K[6].1, K[6].2)
}

/// Make a sky colour fit the theme: clouds grey it out, the dark theme keeps it deep, the light theme pastel.
fn finish(c: [f32; 3], s: &Now, p: &Palette) -> [f32; 3] {
    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let grey = [y * 0.92, y * 0.95, y];
    let mut c = lerp3(c, grey, s.cloud * 0.72);
    if p.dark {
        c = c.map(|v| v * 0.78);
    } else {
        // pastel: the darker the sky, the more it lifts, so night is a pale lavender and dark text stays readable
        let lift = 0.5 + 0.34 * (1.0 - (y / 150.0).min(1.0));
        c = lerp3(c, [232.0, 236.0, 255.0], lift);
    }
    c
}

fn col(c: [f32; 3], a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Paint the sky into `band` (it fades out towards the bottom).
pub fn paint(app: &App, ui: &Ui, band: Rect) {
    let p = &app.pal;
    let s = if app.cli.demo { demo_now(app) } else { now(app) };
    let (top, hor) = sky_colors(s.elev);
    let (top, hor) = (finish(top, &s, p), finish(hor, &s, p));
    let painter = ui.painter().with_clip_rect(band.intersect(ui.clip_rect()));

    // gradient: zenith -> horizon glow at ~62%, then fade into the page
    let stops: [(f32, [f32; 3], f32); 5] = [(0.0, top, 1.0), (0.38, lerp3(top, hor, 0.45), 1.0), (0.62, hor, 0.92), (0.82, hor, 0.42), (1.0, hor, 0.0)];
    let mut mesh = Mesh::default();
    for (i, (t, c, a)) in stops.iter().enumerate() {
        let y = band.top() + band.height() * t;
        mesh.colored_vertex(pos2(band.left(), y), col(*c, *a));
        mesh.colored_vertex(pos2(band.right(), y), col(*c, *a));
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));

    let sec = (crate::sys::now_ms() / 1000) as u32;
    let night = ((-s.elev - 4.0) / 10.0).clamp(0.0, 1.0) * (1.0 - s.cloud * 0.85);
    let star_col = if p.dark { [235.0, 240.0, 255.0] } else { [120.0, 130.0, 170.0] };
    // stars: fixed places, a slow twinkle
    if night > 0.02 {
        for i in 0..110u32 {
            let x = band.left() + hash(i * 3 + 1) * band.width();
            let yf = hash(i * 3 + 2).powf(1.4) * 0.66;
            let y = band.top() + yf * band.height();
            let size = 0.5 + hash(i * 3 + 3).powi(3) * 1.3;
            let tw = 0.65 + 0.35 * hash(i * 7919 + sec / 2);
            let a = night * tw * (1.0 - yf * 0.9) * if p.dark { 0.9 } else { 0.55 };
            painter.circle_filled(pos2(x, y), size, col(star_col, a));
        }
    }
    // moon (in the sky from dusk to dawn here; good enough for a backdrop)
    let moon_up = ((-s.elev - 2.0) / 6.0).clamp(0.0, 1.0);
    if moon_up > 0.0 {
        let c = pos2(band.left() + band.width() * 0.7, band.top() + band.height() * 0.24);
        moon(&painter, c, 12.0, s.moon, moon_up * (1.0 - s.cloud * 0.6), p.dark);
    }
    // the sun's glow by day, low and warm near the horizon
    if (-4.0..=90.0).contains(&s.elev) && (0.0..=1.0).contains(&s.day_frac) {
        let x = band.left() + band.width() * (0.08 + 0.84 * s.day_frac);
        let y = band.top() + band.height() * (0.66 - 0.5 * (std::f32::consts::PI * s.day_frac).sin());
        let warm = (1.0 - s.elev / 25.0).clamp(0.0, 1.0);
        let gc = lerp3([255.0, 246.0, 220.0], [255.0, 180.0, 110.0], warm);
        let strength = (1.0 - s.cloud * 0.8) * if p.dark { 0.42 } else { 0.55 };
        glow(&painter, pos2(x, y), 170.0, gc, strength);
        if s.cloud < 0.6 {
            let disc = lerp3(gc, [255.0, 250.0, 225.0], 0.45);
            painter.circle_filled(pos2(x, y), 11.0, col(disc, (1.0 - s.cloud * 1.2).clamp(0.0, 0.95)));
        }
    }
    // clouds: soft blobs drifting slowly
    if s.cloud > 0.15 {
        let cc = if p.dark { lerp3(hor, [200.0, 205.0, 215.0], 0.35) } else { [255.0, 255.0, 255.0] };
        let drift = (crate::sys::now_ms() as f64 / 1000.0 * 3.0) as f32;
        let n = (s.cloud * 9.0) as u32 + 2;
        for i in 0..n {
            let span = band.width() + 300.0;
            let x = band.left() - 150.0 + (hash(i * 11 + 5) * span + drift * (0.6 + hash(i * 13) * 0.8)).rem_euclid(span);
            let y = band.top() + band.height() * (0.12 + hash(i * 17 + 3) * 0.45);
            let w = 90.0 + hash(i * 19) * 120.0;
            let a = (0.10 + s.cloud * 0.14) * if p.dark { 1.0 } else { 1.8 };
            // three wide, flat puffs with soft edges: no outlines where they overlap
            for (kx, ky, kw) in [(-0.42, 0.06, 0.75), (0.0, -0.05, 1.0), (0.45, 0.05, 0.7)] {
                puff(&painter, pos2(x + kx * w, y + ky * w), vec2(w * kw, w * kw * 0.34), cc, a);
            }
        }
    }
}

/// The moon with its phase (lit side on the right while it grows, as seen from the northern hemisphere).
fn moon(painter: &egui::Painter, c: Pos2, r: f32, age: f32, a: f32, dark: bool) {
    let lit = if dark { [244.0, 240.0, 224.0] } else { [255.0, 253.0, 240.0] };
    glow(painter, c, r * 4.2, lit, a * 0.16);
    // the dark part, faintly (earthshine)
    painter.circle_filled(c, r, col([90.0, 100.0, 130.0], a * 0.28));
    let k = (std::f32::consts::TAU * age).cos(); // 1 new, -1 full
    let side = if age < 0.5 { 1.0 } else { -1.0 };
    let mut mesh = Mesh::default();
    let n = 32;
    for i in 0..=n {
        let th = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / n as f32;
        let (sn, cs) = th.sin_cos();
        mesh.colored_vertex(c + vec2(side * r * cs, r * sn), col(lit, a));
        mesh.colored_vertex(c + vec2(side * k * r * cs, r * sn), col(lit, a));
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Screenshot runs: a fixed sky with `KT_SKY=night|sunrise|day|cloudy|sunset`, otherwise the real time.
fn demo_now(app: &App) -> Now {
    match std::env::var("KT_SKY").unwrap_or_default().as_str() {
        "night" => Now { elev: -30.0, day_frac: -0.3, cloud: 0.05, moon: 0.36 },
        "sunrise" => Now { elev: 1.0, day_frac: 0.02, cloud: 0.2, moon: 0.36 },
        "day" => Now { elev: 30.0, day_frac: 0.42, cloud: 0.1, moon: 0.36 },
        "cloudy" => Now { elev: 25.0, day_frac: 0.6, cloud: 0.85, moon: 0.36 },
        "sunset" => Now { elev: -2.0, day_frac: 1.03, cloud: 0.15, moon: 0.36 },
        _ => now(app),
    }
}

/// A soft round glow: `c` at full strength in the middle, fading to nothing at `r` (no visible rings).
fn glow(painter: &egui::Painter, at: Pos2, r: f32, c: [f32; 3], a: f32) {
    puff(painter, at, vec2(r, r), c, a);
}

/// `glow` stretched to an ellipse with radii `r`.
fn puff(painter: &egui::Painter, at: Pos2, r: egui::Vec2, c: [f32; 3], a: f32) {
    let mut mesh = Mesh::default();
    let rings = [(0.0, 1.0), (0.18, 0.72), (0.4, 0.36), (0.65, 0.12), (1.0, 0.0)];
    let n = 40;
    mesh.colored_vertex(at, col(c, a));
    for (ri, &(f, k)) in rings.iter().enumerate().skip(1) {
        for i in 0..n {
            let th = std::f32::consts::TAU * i as f32 / n as f32;
            mesh.colored_vertex(at + vec2(th.cos() * r.x, th.sin() * r.y) * f, col(c, a * k));
        }
        let base = 1 + (ri as u32 - 1) * n;
        for i in 0..n {
            let j = (i + 1) % n;
            if ri == 1 {
                mesh.add_triangle(0, base + i, base + j);
            } else {
                let pb = base - n;
                mesh.add_triangle(pb + i, base + i, base + j);
                mesh.add_triangle(pb + i, base + j, pb + j);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moon_phase_known_dates() {
        // full moon 2024-04-23 23:49 UTC, new moon 2024-05-08 03:22 UTC
        let full = chrono::DateTime::parse_from_rfc3339("2024-04-23T23:49:00Z").unwrap().timestamp_millis();
        let new = chrono::DateTime::parse_from_rfc3339("2024-05-08T03:22:00Z").unwrap().timestamp_millis();
        assert!((moon_age(full) - 0.5).abs() < 0.04, "{}", moon_age(full));
        let a = moon_age(new);
        assert!(a < 0.04 || a > 0.96, "{a}");
    }

    #[test]
    fn sky_gets_brighter_with_the_sun() {
        let lum = |e: f32| {
            let (t, _) = sky_colors(e);
            t[0] + t[1] + t[2]
        };
        assert!(lum(-30.0) < lum(-5.0) && lum(-5.0) < lum(5.0) && lum(5.0) < lum(30.0) + 30.0);
        assert_eq!(minutes("2026-12-23T08:15"), Some(495.0));
    }
}
