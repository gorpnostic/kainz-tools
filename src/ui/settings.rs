//! Settings: you, appearance, tools, Find, connections, extras, hotkeys, timer sound, about.

use super::cards::{self, card, section};
use super::themes;
use super::widgets::{self as w, MenuItem};
use crate::app::{App, ThemeMode};
use crate::theme::{font, glyph, Palette};
use egui::{pos2, vec2, Align2, Id, Rect, Sense, Stroke, StrokeKind, Ui};

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let ctx = ui.ctx().clone();
    if app.frames_on_page_is_first() {
        // pick up theme files added or removed by hand
        app.reload_themes();
    }
    if let Some(id) = app.take_pick("theme:") {
        pick(app, &ctx, Pick::Mode(ThemeMode::from_slug(id.trim_start_matches("theme:")).unwrap_or(ThemeMode::System)));
    }
    if let Some(id) = app.take_pick("ctheme:") {
        pick(app, &ctx, Pick::Custom(id.trim_start_matches("ctheme:").to_string()));
    }
    if let Some(id) = app.take_pick("fe:") {
        app.s.find.engine = id.trim_start_matches("fe:").parse().unwrap_or(0);
        app.find.recheck();
    }
    cards::page(app, ui, content, "Settings", |app, ui, wd| {
        let p = app.pal.clone();
        section(ui, &p, "You", true);
        let r = card(ui, &p, wd, glyph::USERS, "Your name", "The Home greeting uses it. Stays on this PC", w::r(4));
        let nr = Rect::from_min_size(pos2(r.right() - 24.0 - 260.0, r.center().y - 16.0), vec2(260.0, 32.0));
        w::text_box(ui, &p, nr, Id::new("set-name"), &mut app.s.user_name, "Your name", None);
        ui.advance_cursor_after_rect(r);
        ui.add_space(4.0);
        let known = super::profile::line(app);
        let sub = if known.is_empty() { "Birthday, height, weight, diet: for your calorie goal, Fitness, the calendar and Ask AI" } else { &known };
        let r = card(ui, &p, wd, super::profile::GLYPH, "Your profile", sub, w::r(4));
        if cards::button_right(ui, &p, r, "set-profile", if app.s.profile.filled { "Edit" } else { "Fill it in" }, false) {
            super::profile::open(app);
        }
        ui.add_space(4.0);
        let r = card(ui, &p, wd, glyph::RESTART, "Setup", "Run the first-start steps again: tools, calendars, extras", w::r(4));
        if cards::button_right(ui, &p, r, "set-setup", "Run setup again", false) {
            app.setup = Some(super::setup::State::new(app, 0));
        }

        section(ui, &p, "Appearance", false);
        let r = card(ui, &p, wd, "\u{E790}", "App theme", "Windows light or dark, Kainz Code's themes, or your own", w::r(4));
        let mut items: Vec<MenuItem> = ThemeMode::ALL.iter().map(|t| MenuItem::check(w::sid(format!("theme:{}", t.slug())), t.name(), app.s.theme == *t)).collect();
        if !app.themes.is_empty() {
            items.push(MenuItem::Sep);
            for t in &app.themes {
                items.push(MenuItem::check(w::sid(format!("ctheme:{}", t.id)), t.spec.name.clone(), app.s.theme == ThemeMode::Custom && app.s.custom_theme == t.id));
            }
        }
        let label = match app.s.theme {
            ThemeMode::Custom => app.themes.iter().find(|t| t.id == app.s.custom_theme).map(|t| t.spec.name.clone()).unwrap_or_else(|| "Custom".into()),
            t => t.name().to_string(),
        };
        cards::combo(app, ui, r, "theme", &label, items);
        ui.add_space(10.0);
        if let Some(act) = gallery(app, ui, wd) {
            pick(app, &ctx, act);
        }
        if app.theme_edit.is_some() {
            ui.add_space(4.0);
            themes::editor(app, ui, wd);
            ui.add_space(10.0);
        }
        ui.add_space(10.0);
        ui.add_space(4.0);
        let r = card(ui, &p, wd, "\u{E8D3}", "Size", "Text and controls. Ctrl+plus and Ctrl+minus work anywhere, Ctrl+0 resets", w::r(4));
        let auto = (crate::sys::auto_zoom() * 100.0).round() as u32;
        let cur = app.s.ui_scale;
        let mut items = vec![MenuItem::check("uiscale:0", format!("Auto ({auto}%)"), cur == 0), MenuItem::Sep];
        for v in [75u32, 90, 100, 110, 125, 150, 175, 200, 250] {
            items.push(MenuItem::check(w::sid(format!("uiscale:{v}")), format!("{v}%"), cur == v));
        }
        let label = if cur == 0 { format!("Auto ({auto}%)") } else { format!("{cur}%") };
        cards::combo(app, ui, r, "uiscale", &label, items);
        if let Some(pick) = app.take_pick("uiscale:") {
            let v: u32 = pick["uiscale:".len()..].parse().unwrap_or(0);
            app.s.ui_scale = v;
            let z = if v == 0 { crate::sys::auto_zoom() } else { v as f32 / 100.0 };
            ctx.set_zoom_factor(z);
            app.zoom_seen = Some(z);
        }
        ui.add_space(4.0);
        let r = card(ui, &p, wd, "\u{E718}", "Always on top", "Keep KainzTools above other windows. Ctrl+M shrinks it to a mini card", w::r(4));
        cards::toggle_right(ui, &p, r, "aot", &mut app.s.always_on_top);

        section(ui, &p, "Tools", false);
        let mut picks: Vec<bool> = crate::app::Page::NAV.iter().map(|pg| app.shown(*pg)).collect();
        if super::setup::tool_grid(ui, &p, wd, "set-tool", &mut picks) {
            for (pg, on) in crate::app::Page::NAV.iter().zip(picks) {
                if pg.hideable() && app.shown(*pg) != on {
                    app.set_shown(*pg, on);
                }
            }
        }

        section(ui, &p, "Find", false);
        find_cards(app, ui, wd);

        section(ui, &p, "Ask AI", false);
        super::ask::settings(app, ui, wd);

        section(ui, &p, "Connections", false);
        super::setup::connections(app, ui, wd);

        section(ui, &p, "Extras", false);
        super::setup::extras_panel(app, ui, wd, None);
        ui.add_space(4.0);
        super::setup::windows_panel(app, ui, wd);

        section(ui, &p, "Hotkeys", false);
        let sub = if crate::sys::hotkeys::failed() && app.s.hotkeys { "Another app already uses one of them" } else { "Ctrl+Alt+C picks a color, Ctrl+Alt+R measures the screen, Ctrl+Alt+A asks AI, Ctrl+Alt+T shows this window" };
        let r = card(ui, &p, wd, glyph::KEYBOARD, "Global hotkeys", sub, w::r(4));
        if cards::toggle_right(ui, &p, r, "hk", &mut app.s.hotkeys) {
            crate::sys::hotkeys::set_enabled(app.s.hotkeys);
        }
        ui.add_space(4.0);
        let r = card(ui, &p, wd, glyph::EYEDROPPER, "Copy the color when you pick it", "The hex code goes straight to the clipboard", w::r(4));
        if cards::toggle_right(ui, &p, r, "cop", &mut app.s.copy_on_pick) {
            crate::sys::picker::COPY_ON_PICK.store(app.s.copy_on_pick, std::sync::atomic::Ordering::Relaxed);
        }

        section(ui, &p, "Timers and alarms", false);
        let r = card(ui, &p, wd, super::alarms::MUSIC, "Sound", "Timers, alarms and reminders use it unless they pick their own", w::r(4));
        let label = crate::sys::sounds::name(&app.s.alarms.sound);
        let br = egui::Rect::from_min_size(egui::pos2(r.right() - 24.0 - 200.0, r.center().y - 16.0), egui::vec2(200.0, 32.0));
        if w::combo_box(ui, &p, br, egui::Id::new("snd-default"), &label, true).clicked() {
            super::sounds::open(app, br.left_bottom() + egui::vec2(0.0, 4.0), super::sounds::Target::Default, "", false);
        }
        ui.add_space(4.0);
        let r = card(ui, &p, wd, "\u{E767}", "Volume", "Plays even when KainzTools is minimized or in the tray", w::r(4));
        let mut v = app.s.volume * 100.0;
        let br = egui::Rect::from_min_size(egui::pos2(r.right() - 24.0 - 150.0 - 108.0, r.center().y - 16.0), egui::vec2(96.0, 32.0));
        if cards::button_at(ui, &p, br, egui::Id::new("chime-test"), "Test", false, true) {
            super::sounds::preview(app, "");
        }
        let sr = egui::Rect::from_min_size(egui::pos2(r.right() - 24.0 - 150.0, r.center().y - 16.0), egui::vec2(150.0, 32.0));
        if w::stepper(ui, &p, sr, egui::Id::new("vol"), &mut v, 10.0, 0.0, 100.0, "%") {
            app.s.volume = v / 100.0;
        }
        ui.add_space(4.0);
        let r = card(ui, &p, wd, super::alarms::GLYPH, "Alarms ring for", "Then they stop by themselves. Snooze or stop one from the banner; the tray menu can stop it too", w::r(4));
        let cur = app.s.alarms.ring_for;
        let items = [1u32, 2, 5, 10, 15, 30].iter().map(|m| MenuItem::check(w::sid(format!("ringfor:{m}")), format!("{m} min"), *m == cur)).collect();
        cards::combo(app, ui, r, "ringfor", &format!("{cur} min"), items);
        if let Some(pick) = app.take_pick("ringfor:") {
            app.s.alarms.ring_for = pick["ringfor:".len()..].parse().unwrap_or(5);
        }

        section(ui, &p, "About", false);
        let r = card(ui, &p, wd, glyph::FOLDER, "Data folder", &crate::sys::data_dir().display().to_string(), w::r(4));
        if cards::button_right(ui, &p, r, "open-data", "Open", false) {
            let d = crate::sys::data_dir();
            let _ = std::fs::create_dir_all(&d);
            let _ = std::process::Command::new("explorer").arg(&d).spawn();
        }
        ui.add_space(4.0);
        use crate::sys::update::{self, Check};
        let (sub, label) = match update::state() {
            None => (format!("By Kainz. CPU-rendered, last frame {:.1} ms", app.frame_ms), "Check for updates"),
            Some(Check::Busy) => ("Asking GitHub\u{2026}".to_string(), "Checking\u{2026}"),
            Some(Check::Current(t)) => (format!("You have the latest version ({})", if t.is_empty() { env!("CARGO_PKG_VERSION") } else { t.as_str() }), "Check again"),
            Some(Check::Newer(t, _)) => (format!("{t} is out"), "Download"),
            Some(Check::Failed(e)) => (e, "Try again"),
        };
        let r = card(ui, &p, wd, "\u{E946}", &format!("KainzTools {}", env!("CARGO_PKG_VERSION")), &sub, w::r(4));
        if cards::button_right(ui, &p, r, "upd", label, matches!(update::state(), Some(Check::Newer(..)))) && !app.cli.demo && app.cli.shot.is_none() {
            match update::state() {
                Some(Check::Newer(_, url)) => {
                    crate::sys::shell::open(&url);
                }
                Some(Check::Busy) => {}
                _ => update::check(),
            }
        }
    });
    delete_dialog(app, ui);
}

/// Find's engine, what the built-in index covers, and its status.
fn find_cards(app: &mut App, ui: &mut Ui, wd: f32) {
    use crate::sys::fileindex as fx;
    let p = app.pal.clone();
    let ev_up = crate::sys::everything::running();
    let sub = match app.s.find.engine {
        1 => "Always KainzTools' own index".to_string(),
        2 => if ev_up { "Everything".into() } else { "Everything, which isn't running right now".into() },
        _ => if ev_up { "Everything is running, so Find uses it".into() } else { "The built-in index (Everything isn't running)".into() },
    };
    let r = card(ui, &p, wd, glyph::SEARCH, "Search engine", &sub, w::r(4));
    let items: Vec<MenuItem> = super::find::ENGINES.iter().enumerate().map(|(i, n)| MenuItem::check(w::sid(format!("fe:{i}")), *n, app.s.find.engine as usize == i)).collect();
    cards::combo(app, ui, r, "fe", super::find::ENGINES[(app.s.find.engine as usize).min(2)], items);
    ui.add_space(4.0);

    // drives: chips on the right, none picked = every fixed drive
    let drives = fx::fixed_drives();
    let st = fx::status();
    let sub = if st.scanning {
        format!("Indexing\u{2026} {} found so far", super::find::group(st.seen.min(u32::MAX as u64) as u32))
    } else if st.ready {
        format!("{} files and folders, updated {}", super::find::group(st.count as u32), super::speed::ago(st.built).to_lowercase())
    } else {
        "Built when Find first needs it, then refreshed every 30 minutes while you use Find".into()
    };
    let r = card(ui, &p, wd, glyph::FOLDER, "Built-in index", &sub, w::r(4));
    let mut x = r.right() - 24.0;
    let br = Rect::from_min_size(pos2(x - 110.0, r.center().y - 16.0), vec2(110.0, 32.0));
    if cards::button_at(ui, &p, br, Id::new("fx-rebuild"), if st.scanning { "Indexing\u{2026}" } else { "Rebuild" }, false, !st.scanning) && !app.cli.demo && app.cli.shot.is_none() {
        fx::rebuild(&app.s.find.index_opts());
    }
    x = br.left() - 14.0;
    for d in drives.iter().rev() {
        let on = app.s.find.drives.is_empty() || app.s.find.drives.iter().any(|c| c.eq_ignore_ascii_case(d));
        let cr = Rect::from_min_size(pos2(x - 44.0, r.center().y - 15.0), vec2(44.0, 30.0));
        x = cr.left() - 6.0;
        let resp = ui.interact(cr, Id::new("fx-drive").with(d), Sense::click());
        let (fill, fg) = if on { (p.accent, p.on_accent) } else if resp.hovered() { (p.control_hover, p.text) } else { (p.control, p.text2) };
        ui.painter().rect_filled(cr, w::r(15), fill);
        if !on {
            ui.painter().rect_stroke(cr, w::r(15), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        }
        ui.painter().text(cr.center(), Align2::CENTER_CENTER, d, font(13.0), fg);
        if resp.on_hover_text("Include this drive in the index").clicked() {
            let mut set: Vec<String> = if app.s.find.drives.is_empty() { drives.clone() } else { app.s.find.drives.clone() };
            if on {
                set.retain(|c| !c.eq_ignore_ascii_case(d));
            } else {
                set.push(d.clone());
            }
            // all of them again = the default (new drives get picked up too); never none
            if set.is_empty() {
                set.push(d.clone());
            }
            app.s.find.drives = if drives.iter().all(|d| set.iter().any(|c| c.eq_ignore_ascii_case(d))) { Vec::new() } else { set };
        }
    }
    ui.add_space(4.0);
    let r = card(ui, &p, wd, "\u{E943}", "Skip developer folders", "Leave node_modules, .git and similar out of the built-in index (smaller, faster)", w::r(4));
    cards::toggle_right(ui, &p, r, "fx-dev", &mut app.s.find.skip_dev);
}

enum Pick {
    Mode(ThemeMode),
    Custom(String),
    New,
    Edit(String),
    Delete(String),
}

/// A tile or menu choice. Picking a theme closes the editor (and drops its unsaved changes).
fn pick(app: &mut App, ctx: &egui::Context, act: Pick) {
    match act {
        Pick::Mode(t) => {
            app.theme_edit = None;
            app.s.theme = t;
        }
        Pick::Custom(id) => {
            app.theme_edit = None;
            app.s.theme = ThemeMode::Custom;
            app.s.custom_theme = id;
        }
        Pick::New => themes::start_new(app),
        Pick::Edit(id) => themes::start_edit(app, &id),
        Pick::Delete(id) => app.theme_delete = Some(id),
    }
    app.apply_theme(ctx);
}

fn delete_dialog(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.theme_delete.clone() else { return };
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    let name = app.themes.iter().find(|t| t.id == id).map(|t| t.spec.name.clone()).unwrap_or_else(|| id.clone());
    let choice = w::dialog(&ctx, &p, "Delete this theme?", 440.0, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.set_max_width(440.0 - 48.0);
            ui.add(egui::Label::new(egui::RichText::new(format!("\u{201C}{name}\u{201D} will be removed from the themes folder. This can't be undone.")).font(font(14.0)).color(p.text)).wrap());
        });
        ui.add_space(24.0);
        w::dialog_buttons(ui, &p, &[("Delete", true), ("Cancel", false)], true)
    });
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    match choice {
        Some(0) => {
            app.theme_delete = None;
            themes::delete(app, &id, &ctx);
        }
        Some(_) => app.theme_delete = None,
        None if esc => app.theme_delete = None,
        None => {}
    }
}

/// Small previews, one per theme, each drawn in its own palette: nav, a card, an accent button. The user's own
/// themes follow the built-in ones (hover for edit / delete), then a "New theme" tile.
fn gallery(app: &mut App, ui: &mut Ui, wd: f32) -> Option<Pick> {
    let p = app.pal.clone();
    let built = ThemeMode::ALL.len();
    let n = built + app.themes.len() + 1;
    let gap = 10.0;
    let per_row = if wd >= 7.0 * 112.0 + 6.0 * gap { 7 } else { 4 };
    let tw = (wd - gap * (per_row as f32 - 1.0)) / per_row as f32;
    let th = tw * 0.62 + 26.0;
    let rows = n.div_ceil(per_row);
    let (area, _) = ui.allocate_exact_size(vec2(wd, rows as f32 * (th + gap)), Sense::hover());
    let editing = app.theme_edit.as_ref().map(|e| e.id.clone());
    let mut out = None;
    for i in 0..n {
        let r = Rect::from_min_size(pos2(area.left() + (i % per_row) as f32 * (tw + gap), area.top() + (i / per_row) as f32 * (th + gap)), vec2(tw, th));
        let shot = Rect::from_min_size(r.min, vec2(tw, tw * 0.62));
        let resp = ui.interact(r, Id::new("themepick").with(i), Sense::click());
        let label_y = shot.bottom() + 14.0;
        if i == n - 1 {
            // new theme
            let hot = resp.hovered() || editing == Some(None);
            ui.painter().rect_filled(shot, w::r(6), if hot { p.hover } else { p.control });
            ui.painter().rect_stroke(shot, w::r(6), Stroke::new(1.0, if editing == Some(None) { p.accent } else if hot { p.text3 } else { p.control_border }), StrokeKind::Inside);
            ui.painter().text(shot.center(), Align2::CENTER_CENTER, glyph::ADD, crate::theme::icon(18.0), p.text2);
            ui.painter().text(pos2(r.left() + 2.0, label_y), Align2::LEFT_CENTER, "New theme", font(12.0), p.text2);
            if resp.clicked() && editing != Some(None) {
                out = Some(Pick::New);
            }
            continue;
        }
        let (q, name, on, custom) = if i < built {
            let t = ThemeMode::ALL[i];
            (t.palette(), if t == ThemeMode::System { "System".to_string() } else { t.name().to_string() }, app.s.theme == t, None)
        } else {
            let t = &app.themes[i - built];
            (t.pal.clone(), t.spec.name.clone(), app.s.theme == ThemeMode::Custom && app.s.custom_theme == t.id, Some(t.id.clone()))
        };
        let edited = custom.is_some() && editing == Some(custom.clone());
        preview(ui, &q, shot, i == 0);
        let edge = if on || edited { Stroke::new(2.0, p.accent) } else if resp.hovered() { Stroke::new(1.0, p.text3) } else { Stroke::new(1.0, p.control_border) };
        ui.painter().rect_stroke(shot, w::r(6), edge, StrokeKind::Outside);
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 16.0, r.bottom())));
        clip.text(pos2(r.left() + 2.0, label_y), Align2::LEFT_CENTER, name, font(12.0), if on { p.text } else { p.text2 });
        if on {
            ui.painter().text(pos2(r.right() - 2.0, label_y), Align2::RIGHT_CENTER, glyph::CHECK, crate::theme::icon(11.0), p.accent);
        }
        if let Some(id) = custom {
            // edit / delete sit on the preview while the pointer is over the tile
            if ui.rect_contains_pointer(r) || edited {
                let bar = Rect::from_min_size(pos2(shot.right() - 58.0, shot.top() + 4.0), vec2(54.0, 26.0));
                ui.painter().rect_filled(bar, w::r(5), p.flyout);
                ui.painter().rect_stroke(bar, w::r(5), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
                let b1 = Rect::from_min_size(bar.min + vec2(2.0, 2.0), vec2(24.0, 22.0));
                let b2 = Rect::from_min_size(bar.min + vec2(28.0, 2.0), vec2(24.0, 22.0));
                if cards::tool_button(ui, &p, b1, Id::new("tedit").with(&id), glyph::EDIT, "Edit") {
                    out = Some(Pick::Edit(id.clone()));
                } else if cards::tool_button(ui, &p, b2, Id::new("tdel").with(&id), glyph::DELETE, "Delete") {
                    out = Some(Pick::Delete(id.clone()));
                }
            }
            if out.is_none() {
                if resp.double_clicked() {
                    out = Some(Pick::Edit(id));
                } else if resp.clicked() && !on {
                    out = Some(Pick::Custom(id));
                }
            }
        } else if resp.clicked() && !on {
            out = Some(Pick::Mode(ThemeMode::ALL[i]));
        }
    }
    out
}

/// A tiny KainzTools window in palette `q`. `split`: the System tile shows light on the left, dark on the right.
pub(crate) fn preview(ui: &Ui, q: &Palette, r: Rect, split: bool) {
    let paint = |q: &Palette, clip: Rect| {
        let pt = ui.painter().with_clip_rect(clip);
        pt.rect_filled(r, w::r(6), q.window);
        let nav = Rect::from_min_max(r.min, pos2(r.left() + r.width() * 0.26, r.bottom()));
        for k in 0..4 {
            let y = nav.top() + 12.0 + k as f32 * 11.0;
            if k == 1 {
                pt.rect_filled(Rect::from_min_size(pos2(nav.left() + 4.0, y - 4.0), vec2(nav.width() - 6.0, 9.0)), w::r(2), q.hover);
                pt.rect_filled(Rect::from_min_size(pos2(nav.left() + 4.0, y - 3.0), vec2(2.0, 7.0)), w::r(1), q.accent);
            }
            pt.rect_filled(Rect::from_min_size(pos2(nav.left() + 10.0, y - 1.5), vec2(nav.width() * 0.5, 3.0)), w::r(1), q.text3);
        }
        let card = Rect::from_min_max(pos2(nav.right() + 6.0, r.top() + 10.0), pos2(r.right() - 8.0, r.bottom() - 10.0));
        pt.rect_filled(card, w::r(4), q.card);
        pt.rect_stroke(card, w::r(4), Stroke::new(1.0, q.card_border), StrokeKind::Inside);
        pt.rect_filled(Rect::from_min_size(card.min + vec2(8.0, 9.0), vec2(card.width() * 0.5, 4.0)), w::r(1), q.text);
        pt.rect_filled(Rect::from_min_size(card.min + vec2(8.0, 18.0), vec2(card.width() * 0.68, 3.0)), w::r(1), q.text3);
        pt.rect_filled(Rect::from_min_size(card.min + vec2(8.0, 26.0), vec2(card.width() * 0.4, 3.0)), w::r(1), q.text3);
        let btn = Rect::from_min_size(pos2(card.left() + 8.0, card.bottom() - 15.0), vec2(card.width() * 0.36, 9.0));
        pt.rect_filled(btn, w::r(2), q.accent);
    };
    if split {
        let mid = r.center().x;
        paint(&Palette::new(false), Rect::from_min_max(r.min, pos2(mid, r.bottom())));
        paint(&Palette::new(true), Rect::from_min_max(pos2(mid, r.top()), r.max));
    } else {
        paint(q, r);
    }
}
