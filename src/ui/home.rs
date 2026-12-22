//! Home's tool tiles: the classic tile look (now drawn by the dashboard's "All tools" widget) and each tool's
//! live one-liner. The Home page itself is the dashboard in `dash/`.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::theme::{font, semi};
use egui::{self, pos2, vec2, Align2, Color32, Rect, Stroke, StrokeKind, Ui};

/// One tool tile: hue glow, badge, title, blurb and the live line. `h` is the hover amount (0..1).
pub fn tile_paint(app: &App, ui: &Ui, r: Rect, pg: Page, now: i64, h: f32) {
    let p = &app.pal;
    panel(ui, p, r);
    if h > 0.0 {
        ui.painter().rect_filled(r.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.7 * h));
        ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, pg.hue().gamma_multiply(0.5 * h)), StrokeKind::Inside);
    }
    // a soft hue glow in the corner, the tile's identity; it swells on hover
    cards::glow(ui.painter(), r.shrink(1.0), pos2(r.right() - 18.0, r.top() + 18.0), r.width().min(150.0 + 40.0 * h), pg.hue(), 0.14 + 0.1 * h);
    cards::badge(ui.painter(), pos2(r.left() + 34.0, r.top() + 34.0), 18.0, pg.glyph(), pg.hue());
    let clip = ui.painter().with_clip_rect(r.shrink(6.0).intersect(ui.clip_rect()));
    clip.text(pos2(r.left() + 18.0, r.top() + 70.0), Align2::LEFT_CENTER, pg.title(), semi(15.0), p.text);
    // blurb wraps to two lines on tall tiles
    let (txt, swatch) = tile_state(app, pg, now);
    // the blurb gives way to the live line on short tiles
    if txt.is_empty() || r.height() >= 136.0 {
        let mut job = egui::text::LayoutJob::simple(pg.blurb().to_string(), font(12.0), p.text2, r.width() - 36.0);
        job.wrap.max_rows = if r.height() < 146.0 || !txt.is_empty() { 1 } else { 2 };
        let g = ui.painter().layout_job(job);
        clip.galley(pos2(r.left() + 18.0, r.top() + 84.0), g, p.text2);
    }
    if !txt.is_empty() {
        let ly = r.bottom() - 20.0;
        let mut x = r.left() + 18.0;
        if let Some(c) = swatch {
            let sr = Rect::from_center_size(pos2(x + 6.0, ly), vec2(12.0, 12.0));
            ui.painter().rect_filled(sr, w::r(3), c);
            x += 18.0;
        }
        clip.text(pos2(x, ly), Align2::LEFT_CENTER, txt, font(12.0), pg.hue());
    }
}

pub fn tile_state(app: &App, pg: Page, now: i64) -> (String, Option<Color32>) {
    match pg {
        Page::Color => {
            let c = super::color::current(app);
            (super::color::hex(c), Some(super::color::c32(c)))
        }
        Page::Timer => {
            let run: Vec<i64> = app.s.timers.iter().filter(|t| t.running()).map(|t| t.left_ms(now)).collect();
            if app.s.timers.iter().any(|t| t.ringing) {
                ("Time's up".into(), None)
            } else if let Some(n) = run.iter().min() {
                (format!("{} running \u{00B7} next {}", run.len(), super::timer::fmt_short(*n)), None)
            } else if !app.s.timers.is_empty() {
                (format!("{} saved", app.s.timers.len()), None)
            } else {
                (String::new(), None)
            }
        }
        Page::Stopwatch => {
            let e = app.s.watch.elapsed(now);
            if e > 0 {
                (format!("{}{}", super::stopwatch::fmt_full(e), if app.s.watch.running() { "" } else { " paused" }), None)
            } else {
                (String::new(), None)
            }
        }
        Page::Calendar => (super::calendar::tile_line(app), None),
        Page::Calc => app.s.calc.history.first().map(|(e, v)| (format!("{e} = {v}"), None)).unwrap_or_default(),
        Page::Graph => {
            let n = app.s.graph.funcs.iter().filter(|f| !f.text.trim().is_empty()).count();
            (if n > 0 { format!("{n} function{}", if n == 1 { "" } else { "s" }) } else { String::new() }, None)
        }
        Page::Compress => {
            if let Some(j) = &app.compress.job {
                if !j.done.load(std::sync::atomic::Ordering::Relaxed) {
                    return (format!("{} {:.0}%", j.title, j.frac() * 100.0), None);
                }
            }
            ("Discord-size videos in one click".into(), None)
        }
        Page::Convert => {
            let c = app.s.convert.cat;
            (format!("Last: {}", super::convert::CATS[c].0), None)
        }
        Page::Toolbox => ("6 tools".into(), None),
        Page::Clipboard => (super::clipboard::tile_line(app), None),
        Page::Hardware => (super::hardware::tile_line(), None),
        Page::Network => (super::network::tile_line(), None),
        Page::Speed => (super::speed::tile_line(app), None),
        Page::Disk => (super::disk::tile_line(app), None),
        Page::Apps => (super::apps::tile_line(app), None),
        Page::Auth => (super::auth::tile_line(app), None),
        Page::Alarms => (super::alarms::tile_line(app), None),
        Page::Fitness => (super::fitness::tile_line(app), None),
        Page::Calories => (super::calories::tile_line(app), None),
        _ => (String::new(), None),
    }
}
