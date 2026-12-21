//! Graphing calculator: several functions of x, pan (drag), zoom (wheel at the cursor), a trace under the mouse,
//! and marked roots, turning points and intersections (hover one for its coordinates).

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::App;
use crate::calc;
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Func {
    pub text: String,
    pub color: usize,
    pub visible: bool,
}

impl Default for Func {
    fn default() -> Self {
        Func { text: String::new(), color: 0, visible: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub funcs: Vec<Func>,
    /// centre x, centre y, pixels per unit
    pub view: [f64; 3],
    pub deg: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { funcs: vec![Func { text: "sin(x)".into(), color: 0, visible: true }, Func { text: "x^2/4 - 1".into(), color: 1, visible: true }], view: [0.0, 0.0, 60.0], deg: false }
    }
}

#[derive(Default)]
pub struct State {
    cache: Vec<(String, Result<calc::Node, String>)>,
}

pub const COLORS: [Color32; 6] = [
    Color32::from_rgb(0x4C, 0xC2, 0xFF),
    Color32::from_rgb(0xFF, 0x7A, 0x90),
    Color32::from_rgb(0x6C, 0xCB, 0x5F),
    Color32::from_rgb(0xF2, 0xA3, 0x3A),
    Color32::from_rgb(0xB1, 0x8C, 0xFF),
    Color32::from_rgb(0x3F, 0xD0, 0xC9),
];

const EXAMPLES: [&str; 8] = ["sin(x)", "x^2", "1/x", "sqrt(x)", "e^(-x^2)", "tan(x)", "abs(x)", "ln(x)"];

fn parsed(st: &mut State, i: usize, text: &str) -> Result<calc::Node, String> {
    if st.cache.len() <= i {
        st.cache.resize_with(i + 1, || (String::from("\u{0}"), Err(String::new())));
    }
    if st.cache[i].0 != text {
        st.cache[i] = (text.to_string(), calc::parse_fn(text));
    }
    st.cache[i].1.clone()
}

/// A "nice" grid step (1, 2 or 5 x 10^k) so lines are ~`px` apart.
fn nice_step(units_per_px: f64, px: f64) -> f64 {
    let raw = units_per_px * px;
    let e = raw.log10().floor();
    let base = 10f64.powf(e);
    let m = raw / base;
    base * if m < 1.5 {
        1.0
    } else if m < 3.5 {
        2.0
    } else if m < 7.5 {
        5.0
    } else {
        10.0
    }
}

fn label(v: f64, step: f64) -> String {
    if v.abs() < step * 1e-6 {
        return "0".into();
    }
    let dec = (-step.log10().floor()).max(0.0) as usize;
    if v.abs() >= 1e6 || v.abs() < 1e-4 {
        format!("{v:.1e}")
    } else {
        format!("{:.*}", dec, v)
    }
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let body = crate::app::page_title(ui, &p, content, "Graphing", "Drag to pan, scroll to zoom, double-click to reset");

    let list_w = 300.0f32.min(body.width() * 0.4);
    let lr = Rect::from_min_size(body.min, vec2(list_w, body.height()));
    let plot = Rect::from_min_max(pos2(lr.right() + 20.0, body.top()), body.max);

    // ---- functions list
    panel(ui, &p, lr);
    cards::caption(ui, &p, lr.min + vec2(16.0, 14.0), "Functions");
    let mut y = lr.top() + 42.0;
    let mut remove = None;
    let n = app.s.graph.funcs.len();
    for i in 0..n {
        let row = Rect::from_min_size(pos2(lr.left() + 10.0, y), vec2(lr.width() - 20.0, 40.0));
        let f = &mut app.s.graph.funcs[i];
        let col = COLORS[f.color % COLORS.len()];
        // colour dot = visibility toggle
        let dot = Rect::from_center_size(pos2(row.left() + 14.0, row.center().y), vec2(24.0, 24.0));
        let dr = ui.interact(dot, Id::new("gdot").with(i), Sense::click());
        if f.visible {
            ui.painter().circle_filled(dot.center(), 7.0, col);
        } else {
            ui.painter().circle_stroke(dot.center(), 6.5, Stroke::new(1.5, col));
        }
        if dr.clicked() {
            f.visible = !f.visible;
        }
        dr.on_hover_text(if f.visible { "Hide" } else { "Show" });
        let tb = Rect::from_min_max(pos2(row.left() + 32.0, row.top() + 4.0), pos2(row.right() - 34.0, row.bottom() - 4.0));
        ui.painter().text(pos2(tb.left() - 2.0, tb.center().y), Align2::RIGHT_CENTER, "", font(12.0), p.text3);
        let mut text = f.text.clone();
        w::text_box(ui, &p, tb, Id::new("gfn").with(i), &mut text, "e.g. sin(x)", None);
        app.s.graph.funcs[i].text = text.clone();
        let x = Rect::from_center_size(pos2(row.right() - 14.0, row.center().y), vec2(28.0, 28.0));
        if cards::tool_button(ui, &p, x, Id::new("gdel").with(i), glyph::DISMISS, "Remove") {
            remove = Some(i);
        }
        if let Err(e) = parsed(&mut app.graph, i, &text) {
            if !text.trim().is_empty() {
                y += 40.0;
                ui.painter().text(pos2(tb.left() + 4.0, y + 6.0), Align2::LEFT_CENTER, e, font(11.0), Color32::from_rgb(0xFF, 0x99, 0xA4));
                y += 2.0;
            } else {
                y += 40.0;
            }
        } else {
            y += 40.0;
        }
        y += 4.0;
    }
    if let Some(i) = remove {
        app.s.graph.funcs.remove(i);
        app.graph.cache.clear();
    }
    let add = Rect::from_min_size(pos2(lr.left() + 16.0, y + 6.0), vec2(lr.width() - 32.0, 32.0));
    if app.s.graph.funcs.len() < 8 && cards::icon_text_button(ui, &p, add, Id::new("gadd"), glyph::ADD, "Add function", false) {
        let used: Vec<usize> = app.s.graph.funcs.iter().map(|f| f.color).collect();
        let color = (0..COLORS.len()).find(|c| !used.contains(c)).unwrap_or(0);
        app.s.graph.funcs.push(Func { text: String::new(), color, visible: true });
    }
    // examples
    let ey = add.bottom() + 22.0;
    if lr.bottom() - ey > 90.0 {
        cards::caption(ui, &p, pos2(lr.left() + 16.0, ey), "Try");
        let mut cx = lr.left() + 16.0;
        let mut cy = ey + 26.0;
        for ex in EXAMPLES {
            let g = ui.painter().layout_no_wrap(ex.to_string(), font(12.0), p.text);
            let cw = g.size().x + 20.0;
            if cx + cw > lr.right() - 12.0 {
                cx = lr.left() + 16.0;
                cy += 34.0;
            }
            if cy > lr.bottom() - 30.0 {
                break;
            }
            let r = Rect::from_min_size(pos2(cx, cy), vec2(cw, 28.0));
            let resp = ui.interact(r, Id::new("gex").with(ex), Sense::click());
            w::paint_button(ui, &p, r, &resp, "", false, true);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, ex, font(12.0), p.text);
            if resp.clicked() {
                if let Some(f) = app.s.graph.funcs.iter_mut().find(|f| f.text.trim().is_empty()) {
                    f.text = ex.into();
                } else if app.s.graph.funcs.len() < 8 {
                    let used: Vec<usize> = app.s.graph.funcs.iter().map(|f| f.color).collect();
                    let color = (0..COLORS.len()).find(|c| !used.contains(c)).unwrap_or(0);
                    app.s.graph.funcs.push(Func { text: ex.into(), color, visible: true });
                }
            }
            cx += cw + 6.0;
        }
        // angle mode for trig
        let seg = Rect::from_min_size(pos2(lr.left() + 16.0, lr.bottom() - 46.0), vec2(lr.width() - 32.0, 30.0));
        if let Some(i) = cards::segmented(ui, &p, seg, Id::new("gdeg"), &["Radians", "Degrees"], app.s.graph.deg as usize) {
            app.s.graph.deg = i == 1;
        }
    }

    plot_area(app, ui, plot);
}

struct Mark {
    at: (f64, f64),
    kind: &'static str,
    col: Color32,
}

fn plot_area(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    let deg = app.s.graph.deg;
    ui.painter().rect_filled(r, w::r(8), if p.dark { p.g(0x1C) } else { Color32::WHITE });
    ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    let inner = r.shrink(1.0);
    let resp = ui.interact(inner, Id::new("plot"), Sense::click_and_drag());

    // ---- view: pan / zoom
    let [mut cx, mut cy, mut sc] = app.s.graph.view;
    if resp.dragged() {
        let d = resp.drag_delta();
        cx -= d.x as f64 / sc;
        cy += d.y as f64 / sc;
    }
    if resp.hovered() {
        let wheel = ui.input(|i| i.smooth_scroll_delta.y + i.zoom_delta().ln() * 200.0);
        if wheel.abs() > 0.1 {
            if let Some(m) = resp.hover_pos() {
                let wx = cx + (m.x - inner.center().x) as f64 / sc;
                let wy = cy - (m.y - inner.center().y) as f64 / sc;
                let f = (wheel as f64 * 0.0025).exp();
                sc = (sc * f).clamp(1e-3, 1e7);
                cx = wx - (m.x - inner.center().x) as f64 / sc;
                cy = wy + (m.y - inner.center().y) as f64 / sc;
            }
        }
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Crosshair });
    }
    if resp.double_clicked() {
        cx = 0.0;
        cy = 0.0;
        sc = 60.0;
    }
    app.s.graph.view = [cx, cy, sc];
    let to_px = |x: f64, y: f64| pos2(inner.center().x + ((x - cx) * sc) as f32, inner.center().y - ((y - cy) * sc) as f32);
    let to_wx = |px: f32| cx + (px - inner.center().x) as f64 / sc;

    let painter = ui.painter().with_clip_rect(inner);
    // ---- grid
    let step = nice_step(1.0 / sc, 90.0);
    let minor = step / 5.0;
    let x0 = to_wx(inner.left());
    let x1 = to_wx(inner.right());
    let y1 = cy + (inner.height() / 2.0) as f64 / sc;
    let y0 = cy - (inner.height() / 2.0) as f64 / sc;
    let grid_minor = if p.dark { p.g(0x24) } else { p.g(0xF2) };
    let grid_major = if p.dark { p.g(0x30) } else { p.g(0xE2) };
    let axis = if p.dark { p.g(0x80) } else { p.g(0x70) };
    for (st, col) in [(minor, grid_minor), (step, grid_major)] {
        if st * sc < 6.0 {
            continue;
        }
        let mut gx = (x0 / st).floor() * st;
        while gx <= x1 {
            let px = to_px(gx, 0.0).x;
            painter.line_segment([pos2(px, inner.top()), pos2(px, inner.bottom())], Stroke::new(1.0, col));
            gx += st;
        }
        let mut gy = (y0 / st).floor() * st;
        while gy <= y1 {
            let py = to_px(0.0, gy).y;
            painter.line_segment([pos2(inner.left(), py), pos2(inner.right(), py)], Stroke::new(1.0, col));
            gy += st;
        }
    }
    // axes (pinned to the edge when off-screen, for the labels)
    let ax_y = to_px(0.0, 0.0).y;
    let ax_x = to_px(0.0, 0.0).x;
    if inner.y_range().contains(ax_y) {
        painter.line_segment([pos2(inner.left(), ax_y), pos2(inner.right(), ax_y)], Stroke::new(1.3, axis));
    }
    if inner.x_range().contains(ax_x) {
        painter.line_segment([pos2(ax_x, inner.top()), pos2(ax_x, inner.bottom())], Stroke::new(1.3, axis));
    }
    let ly = ax_y.clamp(inner.top() + 4.0, inner.bottom() - 18.0);
    let lx = ax_x.clamp(inner.left() + 6.0, inner.right() - 40.0);
    let mut gx = (x0 / step).floor() * step;
    while gx <= x1 {
        if gx.abs() > step * 1e-6 {
            let px = to_px(gx, 0.0).x;
            painter.text(pos2(px, ly + 4.0), Align2::CENTER_TOP, label(gx, step), font(11.0), p.text3);
        }
        gx += step;
    }
    let mut gy = (y0 / step).floor() * step;
    while gy <= y1 {
        let py = to_px(0.0, gy).y;
        if gy.abs() > step * 1e-6 {
            painter.text(pos2(lx + 5.0, py), Align2::LEFT_CENTER, label(gy, step), font(11.0), p.text3);
        } else {
            painter.text(pos2(lx + 5.0, py + 4.0), Align2::LEFT_TOP, "0", font(11.0), p.text3);
        }
        gy += step;
    }

    // ---- curves + interesting points
    let w_px = inner.width().max(1.0) as usize;
    let mut samples: Vec<(usize, Vec<f64>, calc::Node)> = Vec::new();
    let funcs = app.s.graph.funcs.clone();
    for (i, f) in funcs.iter().enumerate() {
        if !f.visible || f.text.trim().is_empty() {
            continue;
        }
        let Ok(node) = parsed(&mut app.graph, i, &f.text) else { continue };
        let ys: Vec<f64> = (0..=w_px).map(|k| calc::eval(&node, to_wx(inner.left() + k as f32), 0.0, deg)).collect();
        samples.push((i, ys, node));
    }
    let mut marks: Vec<Mark> = Vec::new();
    let max_jump = inner.height() as f64 * 1.5 / sc;
    for (i, ys, node) in &samples {
        let col = COLORS[funcs[*i].color % COLORS.len()];
        let mut seg: Vec<Pos2> = Vec::new();
        let flush = |seg: &mut Vec<Pos2>| {
            if seg.len() >= 2 {
                painter.add(Shape::line(std::mem::take(seg), Stroke::new(2.2, col)));
            }
            seg.clear();
        };
        for k in 0..=w_px {
            let y = ys[k];
            if !y.is_finite() {
                flush(&mut seg);
                continue;
            }
            if k > 0 && ys[k - 1].is_finite() && (y - ys[k - 1]).abs() > max_jump {
                flush(&mut seg);
            }
            let py = to_px(0.0, y).y.clamp(inner.top() - 2000.0, inner.bottom() + 2000.0);
            seg.push(pos2(inner.left() + k as f32, py));
        }
        flush(&mut seg);
        // roots + turning points
        for k in 1..w_px {
            let (a, b) = (ys[k - 1], ys[k]);
            if !(a.is_finite() && b.is_finite()) || (a - b).abs() > max_jump {
                continue;
            }
            let xa = to_wx(inner.left() + k as f32 - 1.0);
            let xb = to_wx(inner.left() + k as f32);
            if a == 0.0 || a.signum() != b.signum() && b != 0.0 {
                let x = bisect(|x| calc::eval(node, x, 0.0, deg), xa, xb);
                marks.push(Mark { at: (x, 0.0), kind: "Root", col });
            }
            if k + 1 <= w_px && ys[k + 1].is_finite() {
                let (d0, d1) = (b - a, ys[k + 1] - b);
                if d0.signum() != d1.signum() && d0 != 0.0 && d1 != 0.0 && (d0 - d1).abs() < max_jump * 0.1 {
                    marks.push(Mark { at: (xb, b), kind: if d0 > 0.0 { "Maximum" } else { "Minimum" }, col });
                }
            }
        }
        // y-intercept
        if x0 < 0.0 && x1 > 0.0 {
            let v = calc::eval(node, 0.0, 0.0, deg);
            if v.is_finite() {
                marks.push(Mark { at: (0.0, v), kind: "y-intercept", col });
            }
        }
    }
    // intersections between pairs
    for a in 0..samples.len() {
        for b in a + 1..samples.len() {
            let (ya, yb) = (&samples[a].1, &samples[b].1);
            for k in 1..=w_px {
                let d0 = ya[k - 1] - yb[k - 1];
                let d1 = ya[k] - yb[k];
                if d0.is_finite() && d1.is_finite() && d0.signum() != d1.signum() && (d0 - d1).abs() < max_jump {
                    let (na, nb) = (&samples[a].2, &samples[b].2);
                    let x = bisect(|x| calc::eval(na, x, 0.0, deg) - calc::eval(nb, x, 0.0, deg), to_wx(inner.left() + k as f32 - 1.0), to_wx(inner.left() + k as f32));
                    marks.push(Mark { at: (x, calc::eval(na, x, 0.0, deg)), kind: "Intersection", col: p.text });
                }
            }
        }
    }
    marks.truncate(400);
    let hover = resp.hover_pos().filter(|_| !resp.dragged());
    let mut hot: Option<&Mark> = None;
    for m in &marks {
        let at = to_px(m.at.0, m.at.1);
        if !inner.contains(at) {
            continue;
        }
        painter.circle_filled(at, 4.0, if p.dark { p.g(0x1C) } else { Color32::WHITE });
        painter.circle_stroke(at, 4.0, Stroke::new(1.8, m.col));
        if let Some(h) = hover {
            if h.distance(at) < 9.0 {
                hot = Some(m);
            }
        }
    }
    // ---- trace under the mouse
    if let Some(h) = hover {
        if let Some(m) = hot {
            let at = to_px(m.at.0, m.at.1);
            painter.circle_filled(at, 6.0, m.col);
            tag(&painter, &p, at + vec2(10.0, -10.0), &format!("{}  ({}, {})", m.kind, short(m.at.0), short(m.at.1)), m.col);
        } else {
            painter.line_segment([pos2(h.x, inner.top()), pos2(h.x, inner.bottom())], Stroke::new(1.0, axis.gamma_multiply(0.5)));
            let x = to_wx(h.x);
            let mut ty = inner.top() + 12.0;
            tag(&painter, &p, pos2(h.x + 10.0, ty), &format!("x = {}", short(x)), p.text2);
            for (i, _, node) in &samples {
                let col = COLORS[funcs[*i].color % COLORS.len()];
                let y = calc::eval(node, x, 0.0, deg);
                if !y.is_finite() {
                    continue;
                }
                let at = to_px(x, y);
                if inner.contains(at) {
                    painter.circle_filled(at, 4.5, col);
                }
                ty += 26.0;
                tag(&painter, &p, pos2(h.x + 10.0, ty), &format!("y = {}", short(y)), col);
            }
        }
    }

    // zoom buttons, top right
    let mut bx = inner.right() - 40.0;
    for (k, (g, tip)) in [(glyph::RESET, "Reset view"), ("\u{E71F}", "Zoom out"), ("\u{E8A3}", "Zoom in")].iter().enumerate() {
        let br = Rect::from_min_size(pos2(bx, inner.top() + 8.0), vec2(32.0, 32.0));
        ui.painter().rect_filled(br, w::r(6), p.card.gamma_multiply(0.92));
        if cards::tool_button(ui, &p, br, Id::new("gz").with(k), g, tip) {
            let v = &mut app.s.graph.view;
            match k {
                0 => *v = [0.0, 0.0, 60.0],
                1 => v[2] /= 1.5,
                _ => v[2] *= 1.5,
            }
        }
        bx -= 38.0;
    }
    let _ = (semi(1.0), icon(1.0));
}

fn bisect(f: impl Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let mut fa = f(a);
    for _ in 0..50 {
        let m = (a + b) / 2.0;
        let fm = f(m);
        if fm == 0.0 || !fm.is_finite() {
            return m;
        }
        if fa.signum() == fm.signum() {
            a = m;
            fa = fm;
        } else {
            b = m;
        }
    }
    (a + b) / 2.0
}

fn short(v: f64) -> String {
    if v.abs() < 1e-9 {
        return "0".into();
    }
    if v.abs() >= 1e5 || v.abs() < 1e-3 {
        return format!("{v:.3e}");
    }
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn tag(painter: &egui::Painter, p: &Palette, at: Pos2, text: &str, col: Color32) {
    let g = painter.layout_no_wrap(text.to_string(), font(12.0), p.text);
    let r = Rect::from_min_size(pos2(at.x, at.y - 11.0), vec2(g.size().x + 20.0, 22.0));
    painter.rect_filled(r, w::r(6), p.flyout);
    painter.rect_stroke(r, w::r(6), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
    painter.circle_filled(pos2(r.left() + 8.0, r.center().y), 3.0, col);
    painter.galley(pos2(r.left() + 15.0, r.center().y - g.size().y / 2.0), g, p.text);
}
