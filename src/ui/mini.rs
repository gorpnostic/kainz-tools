//! Mini mode: the window shrinks into a small always-on-top card with the running timers and the stopwatch,
//! for keeping an eye on them over a game or a video. Ctrl+M or the pin button toggles it.

use super::cards;
use super::widgets as w;
use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, semi};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};

pub const WIDTH: f32 = 300.0;
const HEAD: f32 = 40.0;
const ROW: f32 = 58.0;
const FOOT: f32 = 48.0;

/// Window height for the current content.
pub fn height(app: &App) -> f32 {
    let rows = rows(app).max(1);
    HEAD + rows as f32 * ROW + FOOT + 6.0
}

fn rows(app: &App) -> usize {
    let now = crate::sys::now_ms();
    let timers = app.s.timers.iter().filter(|t| t.running() || t.ringing || t.left_ms(now) < t.total_ms).count().min(4);
    let watch = (app.s.watch.running() || app.s.watch.elapsed(now) > 0) as usize;
    timers + watch
}

pub fn show(app: &mut App, ui: &mut Ui, screen: Rect) {
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    let now = crate::sys::now_ms();
    ui.painter().rect_filled(screen, 0.0, p.window);
    ui.painter().rect_stroke(screen, 0.0, Stroke::new(1.0, p.card_border), StrokeKind::Inside);

    // ---- header: drag anywhere, double-click or the button goes back to the full window
    let head = Rect::from_min_size(screen.min, vec2(screen.width(), HEAD));
    let drag = ui.interact(head, Id::new("mini-head"), Sense::click_and_drag());
    if drag.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    let mut expand = drag.double_clicked();
    if let Some(t) = app.logo() {
        let ir = Rect::from_center_size(pos2(head.left() + 20.0, head.center().y), vec2(14.0, 14.0));
        ui.painter().image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    ui.painter().text(pos2(head.left() + 36.0, head.center().y), Align2::LEFT_CENTER, "KainzTools", font(12.0), p.text2);
    let eb = Rect::from_min_size(pos2(head.right() - 40.0, head.top() + 4.0), vec2(36.0, 32.0));
    if w::icon_button(ui, &p, eb, Id::new("mini-expand"), glyph::BACK_TO_WINDOW, 13.0).on_hover_text("Back to the full window (Ctrl+M)").clicked() {
        expand = true;
    }

    // ---- rows
    let mut y = head.bottom();
    let mut shown = 0;
    let idxs: Vec<usize> = (0..app.s.timers.len()).filter(|&i| {
        let t = &app.s.timers[i];
        t.running() || t.ringing || t.left_ms(now) < t.total_ms
    }).take(4).collect();
    let hue_t = Page::Timer.hue();
    for i in idxs {
        let r = Rect::from_min_size(pos2(screen.left() + 8.0, y), vec2(screen.width() - 16.0, ROW - 6.0));
        row_bg(ui, &p, r);
        let t = &mut app.s.timers[i];
        let left = t.left_ms(now);
        let frac = if t.ringing { 1.0 } else { left as f32 / t.total_ms.max(1) as f32 };
        let c = pos2(r.left() + 28.0, r.center().y);
        let col = if t.ringing { Color32::from_rgb(0xFF, 0x99, 0xA4) } else { hue_t };
        cards::ring(ui.painter(), c, 15.0, 3.0, frac, p.control_border_bottom, col);
        ui.painter().text(c, Align2::CENTER_CENTER, glyph::CLOCK, icon(11.0), col);
        let name = if t.name.is_empty() { "Timer".to_string() } else { t.name.clone() };
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 92.0, r.bottom())));
        clip.text(pos2(r.left() + 54.0, r.center().y - 10.0), Align2::LEFT_CENTER, name, font(12.0), p.text2);
        let big = if t.ringing { "Time's up".to_string() } else { super::timer::fmt_short(left) };
        let blink = t.ringing && ((app.now * 2.0) as i64) % 2 == 0;
        clip.text(pos2(r.left() + 54.0, r.center().y + 9.0), Align2::LEFT_CENTER, big, semi(18.0), if blink { col } else { p.text });
        let id = Id::new("mini-t").with(t.id);
        let b1 = Rect::from_min_size(pos2(r.right() - 84.0, r.center().y - 16.0), vec2(36.0, 32.0));
        let b2 = Rect::from_min_size(pos2(r.right() - 42.0, r.center().y - 16.0), vec2(36.0, 32.0));
        if t.ringing {
            if cards::tool_button(ui, &p, b2, id.with("ok"), glyph::CHECK, "Dismiss") {
                t.reset();
                crate::sys::stop_sound();
            }
        } else {
            let running = t.running();
            if cards::tool_button(ui, &p, b1, id.with("play"), if running { glyph::PAUSE } else { glyph::PLAY }, if running { "Pause" } else { "Resume" }) {
                if running {
                    t.pause(now);
                } else {
                    t.start(now);
                }
            }
            if cards::tool_button(ui, &p, b2, id.with("plus"), glyph::ADD, "+1 minute") {
                match t.end_ms.as_mut() {
                    Some(e) => *e += 60_000,
                    None => t.left_ms += 60_000,
                }
                t.total_ms += 60_000;
            }
        }
        y += ROW;
        shown += 1;
    }
    let watch_on = app.s.watch.running() || app.s.watch.elapsed(now) > 0;
    if watch_on {
        let r = Rect::from_min_size(pos2(screen.left() + 8.0, y), vec2(screen.width() - 16.0, ROW - 6.0));
        row_bg(ui, &p, r);
        let hue = Page::Stopwatch.hue();
        let wch = &mut app.s.watch;
        let el = wch.elapsed(now);
        let c = pos2(r.left() + 28.0, r.center().y);
        cards::ring(ui.painter(), c, 15.0, 3.0, (el % 60_000) as f32 / 60_000.0, p.control_border_bottom, hue);
        ui.painter().text(c, Align2::CENTER_CENTER, glyph::STOPWATCH, icon(11.0), hue);
        let label = if wch.laps.is_empty() { "Stopwatch".to_string() } else { format!("Lap {}", wch.laps.len() + 1) };
        ui.painter().text(pos2(r.left() + 54.0, r.center().y - 10.0), Align2::LEFT_CENTER, label, font(12.0), p.text2);
        ui.painter().text(pos2(r.left() + 54.0, r.center().y + 9.0), Align2::LEFT_CENTER, super::stopwatch::fmt_full(el), semi(18.0), p.text);
        let running = wch.running();
        let b1 = Rect::from_min_size(pos2(r.right() - 84.0, r.center().y - 16.0), vec2(36.0, 32.0));
        let b2 = Rect::from_min_size(pos2(r.right() - 42.0, r.center().y - 16.0), vec2(36.0, 32.0));
        if cards::tool_button(ui, &p, b1, Id::new("mini-w-side"), if running { glyph::FLAG } else { glyph::RESET }, if running { "Lap" } else { "Reset" }) {
            if running {
                wch.lap(now);
            } else {
                wch.reset();
            }
        }
        if cards::tool_button(ui, &p, b2, Id::new("mini-w-main"), if running { glyph::PAUSE } else { glyph::PLAY }, if running { "Stop" } else { "Resume" }) {
            wch.toggle(now);
        }
        shown += 1;
        y += ROW;
    }
    if shown == 0 {
        let r = Rect::from_min_size(pos2(screen.left() + 8.0, y), vec2(screen.width() - 16.0, ROW - 6.0));
        ui.painter().text(r.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, "Nothing running", font(13.0), p.text2);
        ui.painter().text(r.center() + vec2(0.0, 11.0), Align2::CENTER_CENTER, "Start something below", font(11.0), p.text3);
    }

    // ---- footer: quick actions
    let fy = screen.bottom() - FOOT;
    ui.painter().rect_filled(Rect::from_min_size(pos2(screen.left(), fy), vec2(screen.width(), 1.0)), 0.0, p.divider);
    let acts: [(&str, &str, &str); 4] = [(glyph::EYEDROPPER, "Pick", "pick"), (glyph::CLOCK, "+5 min", "t5"), (glyph::CLOCK, "+25", "t25"), (glyph::STOPWATCH, "Watch", "sw")];
    let bw = (screen.width() - 16.0 - 3.0 * 6.0) / 4.0;
    for (k, (g, label, key)) in acts.iter().enumerate() {
        let br = Rect::from_min_size(pos2(screen.left() + 8.0 + k as f32 * (bw + 6.0), fy + 8.0), vec2(bw, 32.0));
        let resp = ui.interact(br, Id::new("mini-act").with(k), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(br, w::r(6), p.hover);
        }
        let hue = match *key {
            "pick" => Page::Color.hue(),
            "sw" => Page::Stopwatch.hue(),
            _ => Page::Timer.hue(),
        };
        ui.painter().text(pos2(br.left() + 16.0, br.center().y), Align2::CENTER_CENTER, *g, icon(12.0), hue);
        ui.painter().text(pos2(br.left() + 28.0, br.center().y), Align2::LEFT_CENTER, *label, font(12.0), p.text);
        if resp.clicked() {
            match *key {
                "pick" => crate::sys::picker::start(),
                "t5" => super::timer::add(app, "", 5 * 60_000, true),
                "t25" => super::timer::add(app, "Focus", 25 * 60_000, true),
                _ => {
                    if !app.s.watch.running() {
                        app.s.watch.toggle(now);
                    }
                }
            }
        }
    }
    if ui.input(|i| i.key_pressed(egui::Key::Space)) && ctx.memory(|m| m.focused().is_none()) && watch_on {
        app.s.watch.toggle(now);
    }
    if expand {
        app.set_mini(&ctx, false);
    }
}

fn row_bg(ui: &Ui, p: &crate::theme::Palette, r: Rect) {
    ui.painter().rect_filled(r, w::r(6), p.card);
    ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
}
