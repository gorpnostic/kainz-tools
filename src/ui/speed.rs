//! Internet speed test page: a 270-degree gauge on a stretched speed scale, download and upload cards with their
//! speed curves, latency idle and under load (with a bufferbloat grade), what the line is good for, the
//! provider and test server, and past results. The test itself is `sys::speedtest` (Cloudflare's endpoints).

use super::cards::{button_at, panel};
use super::widgets::{self as w, MenuItem};
use crate::app::App;
use crate::sys::speedtest::{self, Live, Phase, Test};
use crate::theme::{font, glyph, icon, light, mix, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

pub const G_SPEED: &str = "\u{EC4A}";
const G_DOWN: &str = "\u{E896}";
const G_UP: &str = "\u{E898}";
const G_PING: &str = "\u{E9D9}";
/// download: blue into aqua, upload: amber into coral (the Network page's blue / orange)
pub const DOWN: (Color32, Color32) = (Color32::from_rgb(0x3D, 0x9C, 0xF5), Color32::from_rgb(0x38, 0xE0, 0xC8));
pub const UP: (Color32, Color32) = (Color32::from_rgb(0xF7, 0xB8, 0x4A), Color32::from_rgb(0xF5, 0x6A, 0x5A));
/// the gauge's marks, Mbps, evenly spaced around the arc
const TICKS: [f64; 9] = [0.0, 5.0, 10.0, 50.0, 100.0, 250.0, 500.0, 750.0, 1000.0];
const A0: f32 = -0.75 * PI;
const A1: f32 = 0.75 * PI;
const HISTORY_MAX: usize = 200;

/// One finished test, kept in state.json. Speeds in bits per second.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    /// unix ms
    pub t: i64,
    pub down: f64,
    pub up: f64,
    pub ping: f32,
    pub jitter: f32,
    pub down_lat: f32,
    pub up_lat: f32,
    pub isp: String,
    pub server: String,
    pub used: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// newest last
    pub history: Vec<Run>,
}

#[derive(Default)]
pub struct State {
    test: Option<Test>,
    live: Option<Live>,
    recorded: bool,
    /// the gauge needle (0..1 along the arc) and the big number, eased
    shown: f32,
    shown_num: f64,
    last_t: f64,
    /// still easing: keep repainting
    moving: bool,
    reveal_ip: bool,
    /// screenshot runs: a made-up test instead of a real one
    pub demo: Option<Live>,
}

impl State {
    /// A test is running (repaint fast).
    pub fn busy(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.running()) || self.demo.as_ref().is_some_and(|l| l.running())
    }
    pub fn moving(&self) -> bool {
        self.moving
    }
}

pub fn start(app: &mut App) {
    if app.cli.demo {
        return;
    }
    if let Some(t) = &app.speed.test {
        t.cancel();
    }
    app.speed.test = Some(Test::start());
    app.speed.live = None;
    app.speed.recorded = false;
}

pub fn cancel(app: &mut App) {
    if let Some(t) = &app.speed.test {
        t.cancel();
    }
}

/// Pull the running test's numbers; file a finished one into history. Call once a frame from anything showing it.
pub fn pump(app: &mut App) {
    let Some(t) = &app.speed.test else { return };
    let l = t.snapshot();
    if l.phase == Phase::Done && !app.speed.recorded {
        app.speed.recorded = true;
        let m = l.meta.clone().unwrap_or_default();
        app.s.speed.history.push(Run {
            t: crate::sys::now_ms(),
            down: l.down.unwrap_or(0.0),
            up: l.up.unwrap_or(0.0),
            ping: l.ping.unwrap_or(0.0),
            jitter: l.jitter.unwrap_or(0.0),
            down_lat: l.down_loaded().unwrap_or(0.0),
            up_lat: l.up_loaded().unwrap_or(0.0),
            isp: m.isp.clone(),
            server: server_name(&m),
            used: l.used,
        });
        let n = app.s.speed.history.len();
        if n > HISTORY_MAX {
            app.s.speed.history.drain(..n - HISTORY_MAX);
        }
    }
    app.speed.live = Some(l);
}

fn server_name(m: &speedtest::Meta) -> String {
    match (m.server_city.is_empty(), m.server_code.is_empty()) {
        (false, false) => format!("{} ({})", m.server_city, m.server_code),
        (true, false) => m.server_code.clone(),
        (false, true) => m.server_city.clone(),
        _ => String::new(),
    }
}

/// What to show: the running (or just finished) test, else the last saved result as a finished test.
pub fn view(app: &App) -> Option<Live> {
    if let Some(d) = &app.speed.demo {
        return Some(d.clone());
    }
    match &app.speed.live {
        Some(l) if l.phase != Phase::Cancelled || app.s.speed.history.is_empty() => Some(l.clone()),
        _ => app.s.speed.history.last().map(from_run),
    }
}

fn from_run(r: &Run) -> Live {
    let mut l = Live::blank();
    l.phase = Phase::Done;
    l.down = Some(r.down);
    l.up = Some(r.up);
    l.ping = Some(r.ping);
    l.jitter = Some(r.jitter);
    l.down_lat = vec![r.down_lat];
    l.up_lat = vec![r.up_lat];
    l.used = r.used;
    l.meta = Some(speedtest::Meta { isp: r.isp.clone(), ip: String::new(), server_city: r.server.clone(), server_code: String::new() });
    l
}

/// "221.53" (big number) / "221.5" (cards).
pub fn mbps(bps: f64, big: bool) -> String {
    let m = bps / 1e6;
    match () {
        _ if m >= 1000.0 => format!("{m:.0}"),
        _ if big || m < 10.0 => format!("{m:.2}"),
        _ => format!("{m:.1}"),
    }
}

/// Where a speed sits on the gauge, 0..1: evenly spaced marks, linear between them.
pub fn frac(m: f64) -> f32 {
    if m <= 0.0 {
        return 0.0;
    }
    for i in 0..TICKS.len() - 1 {
        if m <= TICKS[i + 1] {
            return (i as f64 + (m - TICKS[i]) / (TICKS[i + 1] - TICKS[i])) as f32 / (TICKS.len() - 1) as f32;
        }
    }
    1.0
}

fn at(c: Pos2, r: f32, a: f32) -> Pos2 {
    pos2(c.x + r * a.sin(), c.y - r * a.cos())
}

/// An arc from a0 to a1 (0 = 12 o'clock, clockwise) with round ends, coloured along its length by `col(t)`.
fn arc(painter: &egui::Painter, c: Pos2, r: f32, thick: f32, a0: f32, a1: f32, col: impl Fn(f32) -> Color32) {
    let span = a1 - a0;
    if span <= 1e-4 {
        return;
    }
    let n = ((span * r / 3.0).ceil() as usize).clamp(4, 400);
    let mut mesh = Mesh::default();
    let (ri, ro) = (r - thick / 2.0, r + thick / 2.0);
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let a = a0 + span * t;
        let k = col(t);
        mesh.colored_vertex(at(c, ri, a), k);
        mesh.colored_vertex(at(c, ro, a), k);
        if i > 0 {
            let b = i as u32 * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b + 1, b);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.circle_filled(at(c, r, a0), thick / 2.0, col(0.0));
    painter.circle_filled(at(c, r, a1), thick / 2.0, col(1.0));
}

fn ease(cur: f32, target: f32, dt: f32, rate: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-dt * rate).exp())
}

/// The gauge at centre `c`, radius `r`: track, coloured fill up to `f`, needle. `labels` draws the scale.
pub fn gauge(painter: &egui::Painter, p: &Palette, c: Pos2, r: f32, f: f32, cols: (Color32, Color32), labels: bool, needle: bool) {
    let thick = (r * 0.1).clamp(5.0, 18.0);
    let track = if p.dark { p.g(0x34) } else { p.g(0xE4) };
    arc(painter, c, r, thick, A0, A1, |_| track);
    let a = A0 + (A1 - A0) * f.clamp(0.0, 1.0);
    if f > 0.002 {
        // a soft halo under the fill, then the fill; the colour runs along the whole scale so it brightens as it climbs
        arc(painter, c, r, thick * 2.2, A0, a, |t| mix(cols.0, cols.1, t * f).gamma_multiply(if p.dark { 0.10 } else { 0.08 }));
        arc(painter, c, r, thick, A0, a, |t| mix(cols.0, cols.1, t * f));
    }
    if labels {
        let lr = r - thick / 2.0 - 18.0 - r * 0.04;
        for (i, v) in TICKS.iter().enumerate() {
            let tf = i as f32 / (TICKS.len() - 1) as f32;
            let ta = A0 + (A1 - A0) * tf;
            let passed = tf <= f + 1e-4 && f > 0.0;
            painter.text(at(c, lr, ta), Align2::CENTER_CENTER, format!("{v}"), font((r * 0.075).clamp(10.0, 13.0)), if passed { p.text } else { p.text3 });
            // a short tick just inside the track
            let (t0, t1) = (r - thick / 2.0 - 5.0, r - thick / 2.0 - 2.0);
            painter.line_segment([at(c, t0, ta), at(c, t1, ta)], Stroke::new(1.0, if passed { p.text3 } else { p.divider }));
        }
    }
    if needle {
        let tip_r = r - thick / 2.0 - if labels { 34.0 + r * 0.04 } else { 6.0 };
        let base_r = r * 0.12;
        let dir = vec2(a.sin(), -a.cos());
        let side = vec2(dir.y, -dir.x);
        let (b, t) = (c + dir * base_r, c + dir * tip_r);
        let tip_col = mix(cols.0, cols.1, f);
        let mut m = Mesh::default();
        let wb = (r * 0.03).clamp(2.5, 5.0);
        m.colored_vertex(b + side * wb, tip_col.gamma_multiply(0.0));
        m.colored_vertex(b - side * wb, tip_col.gamma_multiply(0.0));
        m.colored_vertex(t + side * 0.8, tip_col);
        m.colored_vertex(t - side * 0.8, tip_col);
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 3, 2);
        painter.add(Shape::mesh(m));
        painter.circle_filled(c, (r * 0.04).clamp(3.0, 6.0), tip_col);
    }
}

/// Status line words for a phase.
fn status(l: Option<&Live>) -> (String, bool) {
    match l {
        None => ("Ready when you are".into(), false),
        Some(l) => match l.phase {
            Phase::Meta => ("Finding the nearest server...".into(), true),
            Phase::Ping => ("Measuring ping...".into(), true),
            Phase::Down => ("Testing download...".into(), true),
            Phase::Up => ("Testing upload...".into(), true),
            Phase::Done => ("Done".into(), false),
            Phase::Failed => (if l.error.is_empty() { "The test failed".into() } else { l.error.clone() }, false),
            Phase::Cancelled => ("Cancelled".into(), false),
        },
    }
}

/// Rough share of the whole test done, 0..1.
fn progress(l: &Live) -> f32 {
    let run = 9.0;
    match l.phase {
        Phase::Meta => 0.02,
        Phase::Ping => 0.03 + 0.09 * (l.pings.len() as f32 / 20.0),
        Phase::Down => 0.12 + 0.44 * (l.phase_t / run).min(1.0) as f32,
        Phase::Up => 0.56 + 0.44 * (l.phase_t / run).min(1.0) as f32,
        _ => 1.0,
    }
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let v = view(app);
    let dt = if app.speed.last_t > 0.0 { (app.now - app.speed.last_t).clamp(0.0, 0.1) as f32 } else { 1.0 };
    app.speed.last_t = app.now;

    let sub = match &v {
        Some(l) => match l.meta.as_ref().map(server_name).filter(|s| !s.is_empty()) {
            Some(s) => format!("Cloudflare  \u{00B7}  {s}"),
            None => "Cloudflare speed test".into(),
        },
        None => "Download, upload and ping against Cloudflare's nearest server".into(),
    };
    let body = crate::app::page_title(ui, &p, content, "Speed test", &sub);
    let gap = 16.0;
    let wide = body.width() >= 880.0;
    let hero_h = 470.0;
    let (col_w, right_w) = if wide { (((body.width() - gap) * 0.5).floor(), body.width() - ((body.width() - gap) * 0.5).floor() - gap) } else { (body.width(), body.width()) };
    let card_h = 132.0;
    let lat_h = 108.0;
    let good_h = hero_h - card_h - lat_h - gap * 2.0;
    let n_hist = app.s.speed.history.len().min(8);
    let hist_h = 70.0 + n_hist.max(1) as f32 * 34.0;
    let conn_h: f32 = 262.0;
    let row2 = if wide { conn_h.max(hist_h) } else { 0.0 };
    let total = if wide { hero_h + gap + row2 } else { hero_h + card_h + lat_h + good_h + conn_h + hist_h + gap * 5.0 };

    super::scroll_body(ui, body, "speed-scroll", total, |ui, r| {
        let hero = Rect::from_min_size(r.min, vec2(col_w, hero_h));
        let (rx, ry) = if wide { (hero.right() + gap, r.top()) } else { (r.left(), hero.bottom() + gap) };
        let cw = ((right_w - gap) / 2.0).floor();
        let dn_r = Rect::from_min_size(pos2(rx, ry), vec2(cw, card_h));
        let up_r = Rect::from_min_size(pos2(rx + cw + gap, ry), vec2(right_w - cw - gap, card_h));
        let lat_r = Rect::from_min_size(pos2(rx, dn_r.bottom() + gap), vec2(right_w, lat_h));
        let good_r = Rect::from_min_size(pos2(rx, lat_r.bottom() + gap), vec2(right_w, good_h));
        let (conn_r, hist_r) = if wide {
            let y = hero.bottom() + gap;
            let cw2 = ((r.width() - gap) * 0.4).floor();
            (Rect::from_min_size(pos2(r.left(), y), vec2(cw2, row2)), Rect::from_min_size(pos2(r.left() + cw2 + gap, y), vec2(r.width() - cw2 - gap, row2)))
        } else {
            let y = good_r.bottom() + gap;
            (Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), conn_h)), Rect::from_min_size(pos2(r.left(), y + conn_h + gap), vec2(r.width(), hist_h)))
        };
        hero_panel(app, ui, &p, hero, v.as_ref(), dt);
        let active = v.as_ref().map(|l| l.phase);
        speed_card(ui, &p, dn_r, true, v.as_ref(), active == Some(Phase::Down));
        speed_card(ui, &p, up_r, false, v.as_ref(), active == Some(Phase::Up));
        latency(ui, &p, lat_r, v.as_ref());
        good_for(ui, &p, good_r, v.as_ref());
        connection(app, ui, &p, conn_r, v.as_ref());
        history(app, ui, &p, hist_r, n_hist);
    });
    if app.menu_pick == Some("spd:clear") {
        app.s.speed.history.clear();
        app.speed.live = None;
        app.speed.test = None;
        app.toast("Speed test history cleared");
    }
}

fn hero_panel(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, v: Option<&Live>, dt: f32) {
    panel(ui, p, r);
    let painter = ui.painter().with_clip_rect(r);
    let running = v.is_some_and(|l| l.running());
    // status + progress
    let (st, busy) = status(v);
    let err = v.is_some_and(|l| l.phase == Phase::Failed);
    painter.text(pos2(r.left() + 22.0, r.top() + 28.0), Align2::LEFT_CENTER, &st, semi(15.0), if err { Color32::from_rgb(0xE8, 0x48, 0x55) } else { p.text });
    if let Some(l) = v.filter(|_| busy) {
        let bar = Rect::from_min_size(pos2(r.left() + 22.0, r.top() + 48.0), vec2(r.width() - 44.0, 3.0));
        painter.rect_filled(bar, 2.0, if p.dark { p.g(0x34) } else { p.g(0xE4) });
        let cols = if l.phase == Phase::Up { UP } else { DOWN };
        painter.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * progress(l), 3.0)), 2.0, cols.0);
    } else if let Some(l) = v.filter(|l| l.phase == Phase::Done) {
        let when = app.s.speed.history.last().map(|h| ago(h.t)).filter(|_| !app.cli.demo).unwrap_or_else(|| "Just now".into());
        let used = if l.used > 0 { format!("  \u{00B7}  used {}", crate::sys::human_size(l.used)) } else { String::new() };
        painter.text(pos2(r.right() - 22.0, r.top() + 28.0), Align2::RIGHT_CENTER, format!("{when}{used}"), font(12.0), p.text3);
    }

    // the gauge
    let rad = ((r.width() - 80.0) / 2.0).min(150.0).max(80.0);
    let c = pos2(r.center().x, r.top() + 76.0 + rad);
    let phase = v.map(|l| l.phase);
    let cols = if phase == Some(Phase::Up) { UP } else { DOWN };
    let (target_bps, num): (f64, Option<(String, &str, &str, Color32)>) = match v {
        Some(l) if l.phase == Phase::Ping || l.phase == Phase::Meta => (0.0, l.ping.map(|ms| (format!("{ms:.0}"), "ms", G_PING, p.text2))),
        Some(l) if l.phase == Phase::Down => (l.now_bps, Some((String::new(), "Mbps", G_DOWN, DOWN.0))),
        Some(l) if l.phase == Phase::Up => (l.now_bps, Some((String::new(), "Mbps", G_UP, UP.0))),
        Some(l) => match l.down {
            Some(d) => (d, Some((String::new(), "Mbps", G_DOWN, DOWN.0))),
            None => (0.0, None),
        },
        None => (0.0, None),
    };
    let tf = frac(target_bps / 1e6);
    let st = &mut app.speed;
    st.shown = ease(st.shown, tf, dt, if running { 7.0 } else { 4.0 });
    st.shown_num += (target_bps - st.shown_num) * (1.0 - (-dt as f64 * if running { 8.0 } else { 5.0 }).exp());
    if !running && (target_bps - st.shown_num).abs() < 5e3 {
        st.shown_num = target_bps;
    }
    st.moving = (st.shown - tf).abs() > 0.0015 || (st.shown_num - target_bps).abs() > 1e4;
    let shown = st.shown;
    let shown_num = st.shown_num;
    let idle_empty = v.is_none() || (num.is_none() && !running);
    gauge(&painter, p, c, rad, shown, cols, true, !idle_empty);

    if idle_empty {
        // a big start button in the middle of the dial
        let br = rad * 0.42;
        let resp = ui.interact(Rect::from_center_size(c, vec2(br * 2.0, br * 2.0)), Id::new("spd-go"), Sense::click());
        let hov = resp.hovered();
        let grow = if hov { 1.04 } else { 1.0 };
        painter.circle_filled(c, br * grow + 10.0, p.accent.gamma_multiply(if p.dark { 0.10 } else { 0.08 }));
        painter.circle_filled(c, br * grow, if hov { p.accent.gamma_multiply(0.9) } else { p.accent });
        painter.text(pos2(c.x, c.y - 10.0), Align2::CENTER_CENTER, "Start", semi(24.0), p.on_accent);
        painter.text(pos2(c.x, c.y + 18.0), Align2::CENTER_CENTER, "about 25 s", font(12.0), p.on_accent.gamma_multiply(0.75));
        if resp.clicked() {
            start(app);
        }
        painter.text(pos2(c.x, (c.y + rad + 58.0).min(r.bottom() - 34.0)), Align2::CENTER_CENTER, "Close big downloads first for a fair result", font(12.0), p.text3);
        return;
    }

    // the number, in the gap under the dial
    if let Some((text, unit, g, col)) = num {
        let text = if text.is_empty() { mbps(shown_num, true) } else { text };
        // below the 0 and 1000 marks, between the arc's ends
        let size = (rad * 0.29).clamp(26.0, 46.0);
        let ny = c.y + rad * 0.80;
        painter.text(pos2(c.x, ny), Align2::CENTER_CENTER, text, light(size), p.text);
        let ug = painter.layout_no_wrap(unit.to_string(), font(13.0), p.text2);
        let tot = 14.0 + 6.0 + ug.size().x;
        let x = c.x - tot / 2.0;
        let y = ny + size * 0.66;
        painter.text(pos2(x + 7.0, y), Align2::CENTER_CENTER, g, icon(12.0), col);
        painter.galley(pos2(x + 20.0, y - ug.size().y / 2.0), ug, p.text2);
    }

    // start / stop under the dial
    let bw = 148.0;
    let by = (c.y + rad + 40.0).min(r.bottom() - 52.0);
    let br = Rect::from_min_size(pos2(c.x - bw / 2.0, by), vec2(bw, 36.0));
    if running {
        if button_at(ui, p, br, Id::new("spd-stop"), "Cancel", false, true) {
            cancel(app);
        }
    } else if button_at(ui, p, br, Id::new("spd-again"), if err { "Try again" } else { "Test again" }, true, true) {
        start(app);
    }
}

fn spark(painter: &egui::Painter, r: Rect, data: &[f32], col: Color32) {
    if data.len() < 2 {
        return;
    }
    let max = data.iter().copied().fold(0.0f32, f32::max).max(0.1) * 1.1;
    // the whole run spans the width: RUN seconds of samples
    let n = ((9.0 / speedtest::SAMPLE) as usize).max(data.len());
    let pts: Vec<Pos2> = data.iter().enumerate().map(|(i, v)| pos2(r.left() + r.width() * i as f32 / (n - 1) as f32, r.bottom() - (v / max).clamp(0.0, 1.0) * r.height())).collect();
    let mut mesh = Mesh::default();
    for (i, pt) in pts.iter().enumerate() {
        mesh.colored_vertex(*pt, col.gamma_multiply(0.22));
        mesh.colored_vertex(pos2(pt.x, r.bottom()), col.gamma_multiply(0.02));
        if i > 0 {
            let b = i as u32 * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b + 1, b);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::line(pts, Stroke::new(1.5, col)));
}

fn speed_card(ui: &Ui, p: &Palette, r: Rect, down: bool, v: Option<&Live>, active: bool) {
    panel(ui, p, r);
    let cols = if down { DOWN } else { UP };
    let pt = ui.painter().with_clip_rect(r);
    if active {
        pt.rect_stroke(r, w::r(8), Stroke::new(1.5, cols.0), StrokeKind::Inside);
    }
    let ic = pos2(r.left() + 34.0, r.top() + 32.0);
    pt.circle_filled(ic, 15.0, cols.0.gamma_multiply(if p.dark { 0.2 } else { 0.14 }));
    pt.text(ic, Align2::CENTER_CENTER, if down { G_DOWN } else { G_UP }, icon(14.0), cols.0);
    pt.text(pos2(r.left() + 58.0, r.top() + 32.0), Align2::LEFT_CENTER, if down { "Download" } else { "Upload" }, semi(14.0), p.text);
    pt.text(pos2(r.right() - 18.0, r.top() + 32.0), Align2::RIGHT_CENTER, "Mbps", font(12.0), p.text3);
    let val = v.and_then(|l| if active { Some(l.now_bps) } else if down { l.down } else { l.up });
    let curve: &[f32] = match v {
        Some(l) if down => &l.down_curve,
        Some(l) => &l.up_curve,
        None => &[],
    };
    let txt = val.map(|b| mbps(b, false)).unwrap_or_else(|| "\u{2013}".into());
    pt.text(pos2(r.left() + 20.0, r.top() + 76.0), Align2::LEFT_CENTER, txt, light(36.0), if val.is_some() { p.text } else { p.text3 });
    let sr = Rect::from_min_max(pos2(r.left() + 1.0, r.bottom() - 34.0), pos2(r.right() - 1.0, r.bottom() - 8.0));
    spark(&pt, sr, curve, cols.0);
}

/// Bufferbloat grade from how much the ping grows under load.
pub fn bloat_grade(idle: f32, loaded: f32) -> (&'static str, Color32) {
    let d = (loaded - idle).max(0.0);
    match d {
        _ if d < 5.0 => ("A+", Color32::from_rgb(0x4F, 0xC9, 0x7E)),
        _ if d < 30.0 => ("A", Color32::from_rgb(0x4F, 0xC9, 0x7E)),
        _ if d < 60.0 => ("B", Color32::from_rgb(0xA8, 0xC8, 0x4A)),
        _ if d < 200.0 => ("C", Color32::from_rgb(0xF2, 0xC1, 0x4E)),
        _ if d < 400.0 => ("D", Color32::from_rgb(0xF2, 0x8C, 0x3A)),
        _ => ("F", Color32::from_rgb(0xE8, 0x48, 0x55)),
    }
}

fn latency(ui: &Ui, p: &Palette, r: Rect, v: Option<&Live>) {
    panel(ui, p, r);
    let pt = ui.painter().with_clip_rect(r);
    pt.text(pos2(r.left() + 20.0, r.top() + 24.0), Align2::LEFT_CENTER, "Latency", semi(14.0), p.text);
    let ms = |x: Option<f32>| x.map(|m| format!("{m:.0}")).unwrap_or_else(|| "\u{2013}".into());
    let idle = v.and_then(|l| l.ping);
    let dl = v.and_then(|l| l.down_loaded());
    let ul = v.and_then(|l| l.up_loaded());
    let jit = v.and_then(|l| l.jitter);
    // bufferbloat chip, once both loaded pings are in
    if let (Some(i), Some(d), Some(u)) = (idle, dl, ul) {
        let (g, col) = bloat_grade(i, d.max(u));
        let chip = format!("Bufferbloat {g}");
        let gw = pt.layout_no_wrap(chip.clone(), semi(12.0), col).size().x;
        let cr = Rect::from_min_size(pos2(r.right() - 18.0 - gw - 20.0, r.top() + 13.0), vec2(gw + 20.0, 22.0));
        pt.rect_filled(cr, 11.0, col.gamma_multiply(if p.dark { 0.16 } else { 0.13 }));
        pt.text(cr.center(), Align2::CENTER_CENTER, chip, semi(12.0), if p.dark { col } else { mix(col, Color32::BLACK, 0.35) });
    }
    let items: [(&str, &str, Color32, String); 4] = [
        ("Idle", G_PING, p.text2, ms(idle)),
        ("Downloading", G_DOWN, DOWN.0, ms(dl)),
        ("Uploading", G_UP, UP.0, ms(ul)),
        ("Jitter", "\u{E9D2}", p.text2, ms(jit)),
    ];
    let cw = (r.width() - 40.0) / 4.0;
    for (i, (k, g, col, val)) in items.iter().enumerate() {
        let x = r.left() + 20.0 + i as f32 * cw;
        pt.text(pos2(x + 6.0, r.top() + 54.0), Align2::CENTER_CENTER, *g, icon(11.0), *col);
        pt.text(pos2(x + 18.0, r.top() + 54.0), Align2::LEFT_CENTER, *k, font(12.0), p.text3);
        let vg = pt.layout_no_wrap(val.clone(), light(26.0), p.text);
        let vw = vg.size().x;
        pt.galley(pos2(x, r.top() + 82.0 - vg.size().y / 2.0), vg, if val.starts_with('\u{2013}') { p.text3 } else { p.text });
        if !val.starts_with('\u{2013}') {
            pt.text(pos2(x + vw + 4.0, r.top() + 86.0), Align2::LEFT_CENTER, "ms", font(12.0), p.text3);
        }
    }
}

const GRADES: [&str; 5] = ["Poor", "Weak", "Okay", "Good", "Great"];

pub fn grade_col(s: u8) -> Color32 {
    match s {
        5 => Color32::from_rgb(0x4F, 0xC9, 0x7E),
        4 => Color32::from_rgb(0x8C, 0xCB, 0x4E),
        3 => Color32::from_rgb(0xF2, 0xC1, 0x4E),
        2 => Color32::from_rgb(0xF2, 0x8C, 0x3A),
        _ => Color32::from_rgb(0xE8, 0x48, 0x55),
    }
}

pub fn scores(l: &Live) -> Option<[u8; 4]> {
    let (d, u, ping) = (l.down?, l.up?, l.ping?);
    let loaded = l.down_loaded().unwrap_or(ping).max(l.up_loaded().unwrap_or(ping));
    Some(speedtest::ratings(d, u, ping, l.jitter.unwrap_or(0.0), loaded))
}

fn good_for(ui: &Ui, p: &Palette, r: Rect, v: Option<&Live>) {
    panel(ui, p, r);
    let pt = ui.painter().with_clip_rect(r);
    pt.text(pos2(r.left() + 20.0, r.top() + 24.0), Align2::LEFT_CENTER, "Good for", semi(14.0), p.text);
    let sc = v.filter(|l| l.phase == Phase::Done).and_then(scores);
    if sc.is_none() {
        pt.text(pos2(r.right() - 18.0, r.top() + 24.0), Align2::RIGHT_CENTER, "after a full test", font(12.0), p.text3);
    }
    let rows = [("Browsing", glyph::WEB, "Web pages, email, socials"), ("Gaming", glyph::GAME, "Ping, jitter, lag under load"), ("Streaming", "\u{E714}", "HD and 4K video"), ("Video calls", "\u{E8AA}", "Needs upload and steady ping")];
    let top = r.top() + 46.0;
    let rh = ((r.bottom() - 10.0 - top) / 4.0).max(30.0);
    for (i, (name, g, hint)) in rows.iter().enumerate() {
        let y = top + rh * (i as f32 + 0.5);
        let s = sc.map(|s| s[i]);
        pt.text(pos2(r.left() + 30.0, y), Align2::CENTER_CENTER, *g, icon(15.0), p.text2);
        pt.text(pos2(r.left() + 52.0, y - 8.0), Align2::LEFT_CENTER, *name, font(13.0), p.text);
        pt.text(pos2(r.left() + 52.0, y + 9.0), Align2::LEFT_CENTER, *hint, font(11.0), p.text3);
        // five dots + a word
        let word_w = 44.0;
        let dots_x = r.right() - 20.0 - word_w - 5.0 * 16.0;
        let col = s.map(grade_col);
        for d in 0..5 {
            let on = s.is_some_and(|s| d < s);
            let cpos = pos2(dots_x + d as f32 * 16.0 + 5.0, y);
            if on {
                pt.circle_filled(cpos, 5.0, col.unwrap());
            } else {
                pt.circle_stroke(cpos, 4.5, Stroke::new(1.0, if p.dark { p.g(0x50) } else { p.g(0xC8) }));
            }
        }
        pt.text(pos2(r.right() - 20.0, y), Align2::RIGHT_CENTER, s.map_or("\u{2013}", |s| GRADES[(s.clamp(1, 5) - 1) as usize]), font(12.0), if s.is_some() { p.text2 } else { p.text3 });
    }
}

fn connection(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, v: Option<&Live>) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 20.0, r.top() + 24.0), Align2::LEFT_CENTER, "Connection", semi(14.0), p.text);
    let m = v.and_then(|l| l.meta.clone()).unwrap_or_default();
    let dash = "\u{2013}".to_string();
    let isp = if m.isp.is_empty() { dash.clone() } else { m.isp.clone() };
    let server = match server_name(&m) {
        s if s.is_empty() => dash.clone(),
        s => format!("Cloudflare  \u{00B7}  {s}"),
    };
    let ip = if m.ip.is_empty() { dash.clone() } else if app.speed.reveal_ip { m.ip.clone() } else { "Hidden".into() };
    let used = v.filter(|l| l.used > 0).map(|l| crate::sys::human_size(l.used)).unwrap_or(dash.clone());
    let rows = [("Provider", "\u{E839}", isp), ("Public IP", glyph::WEB, ip), ("Test server", "\u{E707}", server), ("Data used", "\u{E896}", used)];
    let rh = (r.height() - 60.0) / 4.0;
    for (i, (k, g, val)) in rows.iter().enumerate() {
        let y = r.top() + 50.0 + rh * i as f32;
        let row = Rect::from_min_max(pos2(r.left() + 20.0, y), pos2(r.right() - 20.0, y + rh));
        if i > 0 {
            ui.painter().rect_filled(Rect::from_min_size(pos2(row.left(), y), vec2(row.width(), 1.0)), 0.0, p.divider);
        }
        let cy = row.center().y;
        ui.painter().text(pos2(row.left() + 8.0, cy), Align2::CENTER_CENTER, *g, icon(13.0), p.text3);
        ui.painter().text(pos2(row.left() + 26.0, cy - 9.0), Align2::LEFT_CENTER, *k, font(11.0), p.text3);
        let right = if i == 1 && !m.ip.is_empty() { 40.0 } else { 0.0 };
        ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - right, row.bottom()))).text(pos2(row.left() + 26.0, cy + 9.0), Align2::LEFT_CENTER, val, font(14.0), p.text);
        if i == 1 && !m.ip.is_empty() {
            // show / hide the IP (hidden by default: screenshots get shared)
            let br = Rect::from_center_size(pos2(row.right() - 16.0, cy), vec2(30.0, 30.0));
            let resp = ui.interact(br, Id::new("spd-ip"), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(br, w::r(4), p.hover);
            }
            ui.painter().text(br.center(), Align2::CENTER_CENTER, if app.speed.reveal_ip { "\u{ED1A}" } else { "\u{E890}" }, icon(14.0), p.text2);
            let resp = resp.on_hover_text(if app.speed.reveal_ip { "Hide" } else { "Show" });
            if resp.clicked() {
                app.speed.reveal_ip = !app.speed.reveal_ip;
            }
        }
    }
}

/// "Just now", "12 min ago", "3 h ago", "Yesterday", "Dec 18".
pub fn ago(t: i64) -> String {
    let s = (crate::sys::now_ms() - t) / 1000;
    match s {
        _ if s < 60 => "Just now".into(),
        _ if s < 3600 => format!("{} min ago", s / 60),
        _ if s < 86_400 => format!("{} h ago", s / 3600),
        _ if s < 172_800 => "Yesterday".into(),
        _ => chrono::DateTime::from_timestamp_millis(t).map(|d| d.with_timezone(&chrono::Local).format("%b %-d").to_string()).unwrap_or_default(),
    }
}

fn history(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, n: usize) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 20.0, r.top() + 24.0), Align2::LEFT_CENTER, "History", semi(14.0), p.text);
    let hist = app.s.speed.history.clone();
    if !hist.is_empty() {
        let label = if hist.len() == 1 { "1 test".to_string() } else { format!("{} tests", hist.len()) };
        let br = Rect::from_min_size(pos2(r.right() - 16.0 - 30.0, r.top() + 9.0), vec2(30.0, 30.0));
        let resp = ui.interact(br, Id::new("spd-hmenu"), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(br, w::r(4), p.hover);
        }
        ui.painter().text(br.center(), Align2::CENTER_CENTER, glyph::MORE, icon(14.0), p.text2);
        ui.painter().text(pos2(br.left() - 6.0, br.center().y), Align2::RIGHT_CENTER, label, font(12.0), p.text3);
        if resp.clicked() {
            app.open_menu(ui.ctx(), br.left_bottom(), vec![MenuItem::act("spd:clear", "Clear history", glyph::DELETE)]);
        }
    }
    let x0 = r.left() + 20.0;
    let wd = r.width() - 40.0;
    let cols = [x0, x0 + wd * 0.22, x0 + wd * 0.47, x0 + wd * 0.64, x0 + wd * 0.78];
    let hy = r.top() + 56.0;
    for (i, h) in ["When", "Download", "Upload", "Ping", "Provider"].iter().enumerate() {
        ui.painter().text(pos2(cols[i], hy), Align2::LEFT_CENTER, *h, font(12.0), p.text3);
    }
    ui.painter().rect_filled(Rect::from_min_size(pos2(x0, hy + 13.0), vec2(wd, 1.0)), 0.0, p.divider);
    if hist.is_empty() {
        ui.painter().text(pos2(x0, hy + 36.0), Align2::LEFT_CENTER, "Your results show up here", font(13.0), p.text2);
        return;
    }
    let best = hist.iter().map(|h| h.down).fold(1.0, f64::max);
    for (i, h) in hist.iter().rev().take(n).enumerate() {
        let y = hy + 34.0 + i as f32 * 34.0;
        let cell = |c: usize| Rect::from_min_max(pos2(cols[c], y - 14.0), pos2(if c + 1 < cols.len() { cols[c + 1] - 10.0 } else { x0 + wd }, y + 14.0));
        ui.painter().with_clip_rect(cell(0)).text(pos2(cols[0], y), Align2::LEFT_CENTER, ago(h.t), font(13.0), p.text2);
        // download with a bar against the best result
        let bw = (cols[2] - cols[1] - 70.0).max(16.0);
        let bar = Rect::from_min_size(pos2(cols[1], y - 2.5), vec2(bw, 5.0));
        ui.painter().rect_filled(bar, 2.5, if p.dark { p.g(0x34) } else { p.g(0xE4) });
        ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2((bw * (h.down / best) as f32).max(5.0), 5.0)), 2.5, DOWN.0);
        ui.painter().text(pos2(bar.right() + 10.0, y), Align2::LEFT_CENTER, mbps(h.down, false), font(13.0), p.text);
        ui.painter().with_clip_rect(cell(2)).text(pos2(cols[2], y), Align2::LEFT_CENTER, mbps(h.up, false), font(13.0), p.text);
        ui.painter().with_clip_rect(cell(3)).text(pos2(cols[3], y), Align2::LEFT_CENTER, format!("{:.0} ms", h.ping), font(13.0), p.text);
        ui.painter().with_clip_rect(cell(4)).text(pos2(cols[4], y), Align2::LEFT_CENTER, if h.isp.is_empty() { "\u{2013}" } else { &h.isp }, font(12.0), p.text3);
    }
}

/// Home tile / search line: the last result, or what a running test is doing.
pub fn tile_line(app: &App) -> String {
    match view(app) {
        Some(l) if l.running() => status(Some(&l)).0,
        Some(l) => match (l.down, l.up, l.ping) {
            (Some(d), Some(u), Some(p)) => format!("\u{2193} {}  \u{2191} {} Mbps  \u{00B7}  {p:.0} ms", mbps(d, false), mbps(u, false)),
            _ => "Download, upload, ping under load".into(),
        },
        None => "Download, upload, ping under load".into(),
    }
}

/// Screenshot runs: a believable test. tab 0 finished, 1 mid-download, 2 never run, 3 mid-upload.
pub fn demo(app: &mut App, tab: usize) {
    let mut l = Live::blank();
    l.meta = Some(speedtest::Meta { isp: "Example Fiber".into(), ip: "203.0.113.42".into(), server_city: "Amsterdam".into(), server_code: "AMS".into() });
    l.pings = vec![31.0, 33.0, 30.0, 34.0, 32.0, 31.0, 33.0, 35.0, 32.0, 31.0];
    l.ping = Some(32.0);
    l.jitter = Some(2.4);
    let curve = |peak: f32, n: usize, seed: f32| -> Vec<f32> {
        (0..n).map(|i| {
            let t = i as f32 * 0.1;
            let ramp = 1.0 - (-t * 2.2).exp();
            peak * ramp * (1.0 + 0.05 * (t * 7.0 + seed).sin() + 0.03 * (t * 17.0 + seed).sin())
        }).collect()
    };
    match tab {
        2 => {
            app.s.speed.history.clear();
            app.speed.demo = None;
            app.speed.shown = 0.0;
            app.speed.shown_num = 0.0;
            return;
        }
        1 => {
            l.phase = Phase::Down;
            l.phase_t = 5.2;
            l.down_curve = curve(212.0, 52, 0.3);
            l.now_bps = 214.6e6;
            l.down_lat = vec![58.0, 64.0, 71.0];
        }
        3 => {
            l.phase = Phase::Up;
            l.phase_t = 3.4;
            l.down = Some(209.42e6);
            l.down_curve = curve(212.0, 90, 0.3);
            l.down_lat = vec![58.0, 64.0, 71.0, 66.0];
            l.up_curve = curve(48.0, 34, 1.7);
            l.now_bps = 47.9e6;
            l.up_lat = vec![36.0, 41.0];
        }
        _ => {
            l.phase = Phase::Done;
            l.down = Some(209.42e6);
            l.up = Some(48.71e6);
            l.down_curve = curve(212.0, 90, 0.3);
            l.up_curve = curve(48.0, 90, 1.7);
            l.down_lat = vec![58.0, 64.0, 71.0, 66.0];
            l.up_lat = vec![36.0, 41.0, 39.0];
            l.used = 312_000_000;
        }
    }
    let now = crate::sys::now_ms();
    let run = |hours: f64, d: f64, u: f64, ping: f32| Run { t: now - (hours * 3.6e6) as i64, down: d * 1e6, up: u * 1e6, ping, jitter: 3.0, down_lat: 60.0, up_lat: 40.0, isp: "Example Fiber".into(), server: "Amsterdam (AMS)".into(), used: 300_000_000 };
    app.s.speed.history = vec![run(150.0, 187.3, 44.2, 35.0), run(76.0, 96.8, 41.0, 48.0), run(26.0, 201.5, 47.9, 31.0), run(5.0, 194.1, 46.3, 33.0)];
    if tab == 0 {
        app.s.speed.history.push(run(0.0, 209.42, 48.71, 32.0));
    }
    // the gauge starts where it ends up, so a single frame is right
    let target = match l.phase {
        Phase::Down | Phase::Up => l.now_bps,
        _ => l.down.unwrap_or(0.0),
    };
    app.speed.shown = frac(target / 1e6);
    app.speed.shown_num = target;
    app.speed.demo = Some(l);
}
