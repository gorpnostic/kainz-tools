//! The sound picker: a flyout listing the built-in sounds by group and your own, with a play button on each, and
//! "Add a sound file". Picking a row selects it and plays it (like a phone's ringtone list); clicking outside
//! closes it. One picker serves Settings, the timer panel, each timer and the alarm editor (`Target`).

use super::cards;
use crate::app::App;
use crate::sys::sounds::{self, Mode};
use crate::theme::{font, glyph, icon, semi};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Settings: the sound everything uses unless it picks its own
    Default,
    /// the Timers page's "new timer" panel
    TimerDraft,
    Timer(u64),
    AlarmForm,
}

pub struct Popup {
    pos: egui::Pos2,
    target: Target,
    /// offer "Default (...)" as the first row
    allow_default: bool,
    opened: f64,
}

pub fn open(app: &mut App, pos: egui::Pos2, target: Target, _current: &str, allow_default: bool) {
    app.sound_popup = Some(Popup { pos, target, allow_default, opened: app.now });
}

pub fn is_open(app: &App) -> bool {
    app.sound_popup.is_some()
}

pub fn close(app: &mut App) {
    if app.sound_popup.take().is_some() && sounds::playing().is_some_and(|(_, m)| m == Mode::Preview) {
        sounds::stop();
    }
}

fn current(app: &App, t: Target) -> String {
    match t {
        Target::Default => app.s.alarms.sound.clone(),
        Target::TimerDraft => app.timer.sound.clone(),
        Target::Timer(id) => app.s.timers.iter().find(|x| x.id == id).map(|x| x.sound.clone()).unwrap_or_default(),
        Target::AlarmForm => app.alarms.form.as_ref().map(|f| f.a.sound.clone()).unwrap_or_default(),
    }
}

fn apply(app: &mut App, t: Target, id: &str) {
    match t {
        Target::Default => app.s.alarms.sound = id.to_string(),
        Target::TimerDraft => app.timer.sound = id.to_string(),
        Target::Timer(tid) => {
            if let Some(x) = app.s.timers.iter_mut().find(|x| x.id == tid) {
                x.sound = id.to_string();
            }
        }
        Target::AlarmForm => {
            if let Some(f) = app.alarms.form.as_mut() {
                f.a.sound = id.to_string();
            }
        }
    }
}

/// Try a sound at the Settings volume (again = stop).
pub fn preview(app: &App, id: &str) {
    let id = if id.is_empty() { sounds::resolve(&app.s.alarms.sound, "") } else { id.to_string() };
    if sounds::playing().is_some_and(|(p, m)| p == id && m == Mode::Preview) {
        sounds::stop();
    } else {
        sounds::play_bg(&id, app.s.volume.max(0.15), Mode::Preview);
    }
}

enum Act {
    Pick(String),
    Play(String),
    Remove(String),
    Add,
}

/// Draw the open picker (overlays, every frame).
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(pop) = app.sound_popup.as_ref() else { return };
    let (pos, target, allow_default, opened) = (pop.pos, pop.target, pop.allow_default, pop.opened);
    let p = app.pal.clone();
    let cur = current(app, target);
    let cur_shown = if cur.is_empty() && !allow_default { sounds::DEFAULT.to_string() } else { cur.clone() };
    let playing = sounds::playing().filter(|(_, m)| *m == Mode::Preview).map(|(id, _)| id);
    let customs = sounds::customs();
    let def_name = sounds::name(&app.s.alarms.sound);
    let screen = ctx.content_rect();
    let wd = 300.0;
    let rows = sounds::BUILTIN.len() + customs.len() + allow_default as usize;
    let want_h = rows as f32 * 34.0 + 4.0 * 28.0 + 64.0;
    let h = want_h.min(screen.height() - 40.0).min(470.0);
    // keep it on screen
    let x = pos.x.min(screen.right() - wd - 12.0).max(screen.left() + 12.0);
    let y = pos.y.min(screen.bottom() - 12.0 - h).max(screen.top() + 12.0);
    let rect = Rect::from_min_size(pos2(x, y), vec2(wd, h));
    let mut act: Option<Act> = None;

    egui::Area::new(Id::new("sound-pop")).fade_in(false).order(egui::Order::Debug).fixed_pos(rect.min).show(ctx, |ui| {
        let painter = ui.painter().clone();
        for k in 1..=8 {
            painter.rect_filled(rect.expand(k as f32).translate(vec2(0.0, k as f32)), crate::ui::widgets::r(8 + k), Color32::from_black_alpha(10));
        }
        painter.rect_filled(rect, crate::ui::widgets::r(8), p.flyout);
        painter.rect_stroke(rect, crate::ui::widgets::r(8), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
        // allocate (not just interact): the area's size comes from what's allocated, and egui only sends the
        // scroll wheel to the layer whose area is under the pointer
        ui.allocate_rect(rect, Sense::click());
        let list_r = Rect::from_min_max(rect.min + vec2(4.0, 4.0), pos2(rect.right() - 4.0, rect.bottom() - 52.0));
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list_r));
        lui.set_clip_rect(list_r);
        egui::ScrollArea::vertical().id_salt("sound-pop-list").auto_shrink([false, false]).show(&mut lui, |ui| {
            let w = list_r.width() - 8.0;
            let mut row = |ui: &mut egui::Ui, id: &str, label: &str, removable: bool| {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                let sel = id == cur_shown;
                if sel {
                    ui.painter().rect_filled(r, crate::ui::widgets::r(5), p.accent.gamma_multiply(if p.dark { 0.16 } else { 0.12 }));
                    ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 2.5, r.center().y), vec2(3.0, 16.0)), crate::ui::widgets::r(2), p.accent);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, crate::ui::widgets::r(5), p.hover);
                }
                // play / stop
                let pid = if id.is_empty() { sounds::resolve(&app.s.alarms.sound, "") } else { id.to_string() };
                let is_playing = playing.as_deref() == Some(pid.as_str());
                let pb = Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(26.0, 26.0));
                let presp = ui.interact(pb, Id::new("sound-pop-play").with(id), Sense::click());
                ui.painter().circle_filled(pb.center(), 12.0, if presp.hovered() || is_playing { p.accent } else { p.control });
                ui.painter().text(pb.center() + vec2(if is_playing { 0.0 } else { 1.0 }, 0.0), Align2::CENTER_CENTER, if is_playing { glyph::STOP } else { glyph::PLAY }, icon(9.0), if presp.hovered() || is_playing { p.on_accent } else { p.text2 });
                let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 34.0, r.bottom())));
                clip.text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, label, if sel { semi(13.0) } else { font(13.0) }, p.text);
                if sel && !(removable && resp.hovered()) {
                    ui.painter().text(pos2(r.right() - 16.0, r.center().y), Align2::CENTER_CENTER, glyph::CHECK, icon(12.0), p.accent);
                }
                if removable && (resp.hovered() || ui.rect_contains_pointer(Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(26.0, 26.0)))) {
                    let xb = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(26.0, 26.0));
                    if cards::tool_button(ui, &p, xb, Id::new("sound-pop-del").with(id), glyph::DELETE, "Remove from KainzTools") {
                        act = Some(Act::Remove(id.to_string()));
                        return;
                    }
                }
                if presp.clicked() {
                    act = Some(Act::Play(pid));
                } else if resp.clicked() {
                    act = Some(Act::Pick(id.to_string()));
                }
            };
            if allow_default {
                row(ui, "", &format!("Default ({def_name})"), false);
            }
            for (g, gname) in sounds::GROUPS.iter().enumerate() {
                caption(ui, &p, w, gname);
                for b in sounds::BUILTIN.iter().filter(|b| b.group == g) {
                    row(ui, b.id, b.name, false);
                }
            }
            caption(ui, &p, w, "Your sounds");
            if customs.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, "Add an mp3, wav, m4a, wma or flac", font(12.0), p.text3);
            }
            for (id, name) in &customs {
                row(ui, id, name, true);
            }
        });
        // footer
        let fr = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 52.0), rect.max);
        painter.line_segment([fr.left_top() + vec2(1.0, 0.0), fr.right_top() - vec2(1.0, 0.0)], Stroke::new(1.0, p.divider));
        let br = Rect::from_min_size(fr.min + vec2(10.0, 10.0), vec2(fr.width() - 20.0, 32.0));
        if cards::icon_text_button(ui, &p, br, Id::new("sound-pop-add"), glyph::ADD, "Add a sound file\u{2026}", false) {
            act = Some(Act::Add);
        }
    });

    match act {
        Some(Act::Pick(id)) => {
            apply(app, target, &id);
            preview_force(app, &id);
        }
        Some(Act::Play(id)) => preview(app, &id),
        Some(Act::Remove(id)) => {
            if sounds::playing().is_some_and(|(p, _)| p == id) {
                sounds::stop();
            }
            sounds::remove(&id);
            if current(app, target) == id {
                apply(app, target, "");
            }
            app.toast("Removed");
        }
        Some(Act::Add) => {
            let mut exts: Vec<&str> = sounds::EXTS.to_vec();
            exts.sort();
            if let Some(f) = rfd::FileDialog::new().set_title("Add a sound").add_filter("Sounds", &exts).pick_file() {
                match sounds::import(&f) {
                    Ok(id) => {
                        apply(app, target, &id);
                        app.toast(format!("Added {}", sounds::name(&id)));
                    }
                    Err(e) => app.toast(e),
                }
            }
        }
        None => {
            // click outside or Esc closes
            let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if (outside && app.now - opened > 0.15) || esc {
                close(app);
                if esc {
                    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                }
            }
        }
    }
}

/// Picking always plays it from the start.
fn preview_force(app: &App, id: &str) {
    let id = if id.is_empty() { sounds::resolve(&app.s.alarms.sound, "") } else { id.to_string() };
    sounds::play_bg(&id, app.s.volume.max(0.15), Mode::Preview);
}

fn caption(ui: &mut egui::Ui, p: &crate::theme::Palette, w: f32, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 12.0, r.bottom() - 9.0), Align2::LEFT_CENTER, text, semi(12.0), p.text2);
}
