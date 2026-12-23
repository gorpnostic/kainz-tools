//! Apps: pick apps from a catalog and install / update / uninstall them with winget, one at a time.
//! Category rail on the left, a card grid on the right, an action bar at the bottom while something is
//! selected or running. The engine is `sys::apps`.

use super::cards;
use super::widgets::{self as w, MenuItem};
use crate::app::App;
use crate::sys::apps::{self as ap, JobState, Op};
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use std::collections::BTreeSet;

const FILTERS: [&str; 3] = ["All", "Installed", "Updates"];
const CARD_W: f32 = 268.0;
const CARD_H: f32 = 76.0;
const GAP: f32 = 10.0;
const HEAD_H: f32 = 40.0;
const RAIL_W: f32 = 196.0;

#[derive(Default)]
pub struct State {
    pub search: String,
    /// 0 = all, else CATS index + 1
    pub cat: usize,
    pub filter: usize,
    pub sel: BTreeSet<&'static str>,
    /// apps waiting for "Uninstall?" to be confirmed
    confirm: Option<Vec<&'static str>>,
    asked: bool,
    was_working: bool,
    /// app icons as textures, sized to the exact screen pixels they're drawn at (the CPU renderer has no mipmaps)
    pub(crate) tex: std::collections::HashMap<&'static str, (egui::TextureHandle, usize)>,
}

/// Every frame: when a batch finishes while you're on another page, say how it went.
pub fn pump(app: &mut App) {
    let now = ap::working();
    if app.apps.was_working && !now && app.page != crate::app::Page::Apps {
        let js = ap::jobs();
        let ok = js.iter().filter(|j| j.state == JobState::Done).count();
        let bad = js.len() - ok;
        if let Some(j) = js.first() {
            app.toast(match (ok, bad) {
                (1, 0) => format!("{} {}", ap::def(j.id).map(|d| d.name).unwrap_or(j.id), j.op.done()),
                (n, 0) => format!("{n} apps {}", j.op.done()),
                (n, b) => format!("Apps: {n} done, {b} didn't work"),
            });
        }
    }
    app.apps.was_working = now;
}

pub fn busy() -> bool {
    ap::scan(|s| s.busy) || ap::working() || ap::ICONS_BUSY.load(std::sync::atomic::Ordering::Relaxed)
}

fn green(p: &Palette) -> Color32 {
    if p.dark { Color32::from_rgb(0x6C, 0xCB, 0x5F) } else { Color32::from_rgb(0x0F, 0x7B, 0x0F) }
}

fn red(p: &Palette) -> Color32 {
    if p.dark { Color32::from_rgb(0xFF, 0x99, 0xA4) } else { Color32::from_rgb(0xC4, 0x2B, 0x1C) }
}

fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn matches(d: &ap::Def, q: &str) -> bool {
    q.is_empty() || d.name.to_lowercase().contains(q) || d.what.to_lowercase().contains(q) || d.id.to_lowercase().contains(q) || ap::CATS[d.cat as usize].to_lowercase().contains(q)
}

pub fn tile_line(_app: &App) -> String {
    let (n, u) = ap::scan(|s| (s.apps.len(), s.apps.values().filter(|i| i.update.is_some()).count()));
    if let Some(j) = ap::jobs().iter().find(|j| matches!(j.state, JobState::Running(..))) {
        return format!("{} {}", j.op.doing(), ap::def(j.id).map(|d| d.name).unwrap_or(j.id));
    }
    match (n, u) {
        (0, _) => format!("{} apps to install", ap::CATALOG.len()),
        (n, 0) => format!("{n} installed"),
        (n, u) => format!("{n} installed, {u} update{}", if u == 1 { "" } else { "s" }),
    }
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let live = app.cli.shot.is_none() && !app.cli.demo;
    if live {
        ensure_scanned(app);
    }
    ap::load_icons();
    let (scanned, scanning, n_inst, n_upd, err) = ap::scan(|s| (s.done, s.busy, s.apps.len(), s.apps.values().filter(|i| i.update.is_some()).count(), s.error.clone()));
    let sub = if !scanned && scanning {
        "Checking what's installed\u{2026}".to_string()
    } else {
        format!("{} apps  \u{00B7}  {n_inst} installed{}", ap::CATALOG.len(), if n_upd > 0 { format!("  \u{00B7}  {n_upd} update{}", if n_upd == 1 { "" } else { "s" }) } else { String::new() })
    };
    let body = crate::app::page_title(ui, &p, content, "Apps", &sub);

    if live && crate::sys::extras::winget().is_none() {
        no_winget(ui, &p, body);
        return;
    }

    // ---- toolbar: search, filter, packs, refresh
    let y = body.top();
    let rf = Rect::from_min_size(pos2(body.right() - 32.0, y), vec2(32.0, 32.0));
    let pk = Rect::from_min_size(pos2(rf.left() - 8.0 - 104.0, y), vec2(104.0, 32.0));
    let sr = Rect::from_min_size(pos2(body.left(), y), vec2((pk.left() - body.left() - 340.0).clamp(180.0, 300.0), 32.0));
    w::text_box(ui, &p, sr, Id::new("apps-search"), &mut app.apps.search, "Search apps", Some(glyph::SEARCH));
    let upd_label = if n_upd > 0 { format!("Updates ({n_upd})") } else { FILTERS[2].to_string() };
    let labels = [FILTERS[0], FILTERS[1], upd_label.as_str()];
    let seg = Rect::from_min_size(pos2(sr.right() + 12.0, y), vec2(300.0_f32.min(pk.left() - sr.right() - 24.0), 32.0));
    if let Some(i) = cards::segmented(ui, &p, seg, Id::new("apps-filter"), &labels, app.apps.filter) {
        app.apps.filter = i;
    }
    if cards::icon_text_button(ui, &p, pk, Id::new("apps-packs"), "\u{E7B8}", "Packs", false) {
        let mut items = vec![w::menu_caption("Select a pack")];
        for (i, (name, ids)) in ap::PACKS.iter().enumerate() {
            items.push(MenuItem::act(w::sid(format!("apps:pack:{i}")), format!("{name}  ({})", ids.len()), glyph::ADD));
        }
        app.open_menu(ui.ctx(), pk.left_bottom() + vec2(0.0, 4.0), items);
    }
    let spin = scanning;
    if cards::tool_button(ui, &p, rf, Id::new("apps-refresh"), glyph::RESTART, if spin { "Checking\u{2026}" } else { "Check what's installed again" }) && !spin && live {
        ap::refresh();
    }
    menu_picks(app);

    // ---- footer
    ui.painter().text(
        pos2(body.left(), body.bottom() - 8.0),
        Align2::LEFT_CENTER,
        "Installs come from winget, Windows' package manager. Some installers ask for admin rights.",
        font(12.0),
        p.text3,
    );
    if let Some(e) = &err {
        ui.painter().text(pos2(body.right(), body.bottom() - 8.0), Align2::RIGHT_CENTER, e, font(12.0), red(&p));
    }

    // ---- category rail
    let top = y + 48.0;
    let bottom = body.bottom() - 26.0;
    let rail = Rect::from_min_max(pos2(body.left(), top), pos2(body.left() + RAIL_W, bottom));
    let installed: std::collections::HashMap<&'static str, ap::Installed> = ap::scan(|s| s.apps.clone());
    let q = app.apps.search.trim().to_lowercase();
    let filter = app.apps.filter;
    let pass = |d: &ap::Def| -> bool {
        matches(d, &q)
            && match filter {
                1 => installed.contains_key(d.id),
                2 => installed.get(d.id).is_some_and(|i| i.update.is_some()),
                _ => true,
            }
    };
    let mut ry = rail.top();
    for c in 0..=ap::CATS.len() {
        let n = ap::CATALOG.iter().filter(|d| (c == 0 || d.cat as usize == c - 1) && pass(d)).count();
        let r = Rect::from_min_size(pos2(rail.left(), ry), vec2(rail.width(), 34.0));
        ry += 36.0;
        let resp = ui.interact(r, Id::new("apps-cat").with(c), Sense::click());
        let on = app.apps.cat == c;
        if on {
            ui.painter().rect_filled(r, w::r(6), p.hover);
            ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 1.5, r.center().y), vec2(3.0, 16.0)), w::r(2), p.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, w::r(6), p.hover.gamma_multiply(0.6));
        }
        let g = if c == 0 { "\u{ECAA}" } else { ap::CAT_GLYPHS[c - 1] };
        ui.painter().text(pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, g, icon(14.0), if on { p.accent_text } else { p.text2 });
        ui.painter().text(pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, if c == 0 { "All apps" } else { ap::CATS[c - 1] }, if on { semi(13.0) } else { font(13.0) }, if n == 0 { p.text3 } else { p.text });
        ui.painter().text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, n.to_string(), font(12.0), p.text3);
        if resp.clicked() {
            app.apps.cat = c;
        }
    }

    // ---- grid
    let jobs = ap::jobs();
    let bar = !app.apps.sel.is_empty() || !jobs.is_empty();
    let gx = rail.right() + 20.0;
    // scroll_body draws 20 px past the bottom it's given: keep the footer line clear
    let grid = Rect::from_min_max(pos2(gx, top), pos2(body.right(), bottom - 20.0 - if bar { 62.0 } else { 0.0 }));
    let cat = app.apps.cat;
    let grouped = cat == 0 && q.is_empty();
    // sections: (category or none, apps)
    let mut sections: Vec<(Option<usize>, Vec<&'static ap::Def>)> = Vec::new();
    for d in ap::CATALOG.iter().filter(|d| (cat == 0 || d.cat as usize == cat - 1) && pass(d)) {
        let key = if grouped { Some(d.cat as usize) } else { None };
        match sections.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(d),
            None => sections.push((key, vec![d])),
        }
    }
    if sections.is_empty() {
        empty(ui, &p, grid, filter, !q.is_empty(), scanning && !scanned);
    } else {
        let cols = (((grid.width() + GAP) / (CARD_W + GAP)).floor() as usize).max(1);
        let cw = (grid.width() - GAP * (cols - 1) as f32) / cols as f32;
        let total: f32 = sections.iter().map(|(k, v)| if k.is_some() { HEAD_H } else { 0.0 } + v.len().div_ceil(cols) as f32 * (CARD_H + GAP)).sum();
        let selecting = !app.apps.sel.is_empty();
        let mut clicked: Option<&'static str> = None;
        let mut menu: Option<(&'static str, egui::Pos2)> = None;
        let sel = &app.apps.sel;
        let tex = &mut app.apps.tex;
        super::scroll_body(ui, grid, "apps-grid", total, |ui, r| {
            let vis = ui.clip_rect();
            let mut yy = r.top();
            for (k, v) in &sections {
                if let Some(c) = k {
                    ui.painter().text(pos2(r.left(), yy + HEAD_H / 2.0 + 2.0), Align2::LEFT_CENTER, ap::CATS[*c], semi(14.0), p.text);
                    yy += HEAD_H;
                }
                for (i, d) in v.iter().enumerate() {
                    let (cx, cy) = (i % cols, i / cols);
                    let cr = Rect::from_min_size(pos2(r.left() + cx as f32 * (cw + GAP), yy + cy as f32 * (CARD_H + GAP)), vec2(cw, CARD_H));
                    if !cr.intersects(vis) {
                        continue;
                    }
                    let job = jobs.iter().rev().find(|j| j.id == d.id);
                    match card(ui, &p, cr, d, installed.get(d.id), job, sel.contains(d.id), selecting, tex) {
                        Some(true) => clicked = Some(d.id),
                        Some(false) => menu = Some((d.id, ui.ctx().pointer_latest_pos().unwrap_or(cr.center()))),
                        None => {}
                    }
                }
                yy += v.len().div_ceil(cols) as f32 * (CARD_H + GAP);
            }
        });
        if let Some(id) = clicked {
            if !app.apps.sel.remove(id) {
                app.apps.sel.insert(id);
            }
        }
        if let Some((id, at)) = menu {
            let inst = installed.get(id);
            let mut items = vec![w::menu_caption(ap::def(id).map(|d| d.name).unwrap_or(id))];
            if inst.is_none() {
                items.push(MenuItem::act(w::sid(format!("apps:one:i:{id}")), "Install", glyph::DOWN));
            }
            if inst.is_some_and(|i| i.update.is_some()) {
                items.push(MenuItem::act(w::sid(format!("apps:one:u:{id}")), "Update", glyph::RESTART));
            }
            if inst.is_some() {
                items.push(MenuItem::act(w::sid(format!("apps:one:x:{id}")), "Uninstall", glyph::DELETE));
            }
            items.push(MenuItem::Sep);
            items.push(MenuItem::act(w::sid(format!("apps:copy:{id}")), "Copy winget id", glyph::COPY));
            app.open_menu(ui.ctx(), at, items);
        }
    }

    if bar {
        action_bar(app, ui, &p, Rect::from_min_max(pos2(gx, bottom - 60.0), pos2(body.right(), bottom)), &installed, &jobs);
    }
    confirm_dialog(app, ui, &p);
}

/// One app card. Some(true) = clicked (toggle selection), Some(false) = right-clicked.
#[allow(clippy::too_many_arguments)]
fn card(ui: &mut Ui, p: &Palette, r: Rect, d: &ap::Def, inst: Option<&ap::Installed>, job: Option<&ap::Job>, on: bool, selecting: bool, tex: &mut std::collections::HashMap<&'static str, (egui::TextureHandle, usize)>) -> Option<bool> {
    let resp = ui.interact(r, Id::new("app-card").with(d.id), Sense::click());
    let hov = resp.hovered();
    ui.painter().rect_filled(r, w::r(8), if on { p.accent.gamma_multiply(if p.dark { 0.10 } else { 0.07 }) } else { p.card });
    if hov {
        ui.painter().rect_filled(r.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.7));
    }
    ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, if on { p.accent.gamma_multiply(0.7) } else { p.card_border }), StrokeKind::Inside);

    let t = Rect::from_center_size(pos2(r.left() + 14.0 + 22.0, r.center().y), vec2(44.0, 44.0));
    if let Some(Some(ic)) = ap::icon(d.id) {
        app_icon(ui, p, t, d.id, &ic, tex);
    } else {
        letter_tile(ui, p, t, d);
    }

    // text
    let x = t.right() + 14.0;
    let right = r.right() - 40.0;

    // status chip after the name
    let (chip, chip_col): (Option<String>, Color32) = match job.map(|j| &j.state) {
        Some(JobState::Queued) => (Some("Queued".into()), p.text2),
        Some(JobState::Running(..)) => (None, p.accent),
        Some(JobState::Failed(_)) => (Some("Failed".into()), red(p)),
        _ => match inst {
            Some(i) if i.update.is_some() => (Some("Update".into()), p.accent_text),
            Some(_) => (Some("Installed".into()), green(p)),
            None => (None, p.text2),
        },
    };
    let chip_g = chip.map(|c| ui.painter().layout_no_wrap(c, font(11.0), chip_col));
    let room = right - x - chip_g.as_ref().map(|g| g.size().x + 22.0).unwrap_or(0.0);
    let name_w = ui.painter().layout_no_wrap(d.name.to_string(), semi(14.0), p.text).size().x.min(room);
    super::setup::elided(ui, pos2(x, r.top() + 26.0), d.name, semi(14.0), p.text, room);
    if let Some(g) = chip_g {
        let cx = x + name_w + 8.0;
        let cr = Rect::from_min_size(pos2(cx, r.top() + 26.0 - 9.0), vec2(g.size().x + 14.0, 18.0));
        ui.painter().rect_filled(cr, w::r(9), chip_col.gamma_multiply(if p.dark { 0.16 } else { 0.12 }));
        ui.painter().galley(pos2(cr.left() + 7.0, cr.center().y - g.size().y / 2.0), g, chip_col);
    }

    // second line: what it is, or what's happening
    let line_y = r.top() + 48.0;
    match job.map(|j| (&j.state, j.op)) {
        Some((JobState::Running(ph, f), op)) => {
            let txt = match f {
                Some(f) => format!("{}  {:.0}%", if ph == "Working" { op.doing() } else { ph.as_str() }, f * 100.0),
                None if ph == "Starting" => format!("{}\u{2026}", op.doing()),
                None => format!("{ph}\u{2026}"),
            };
            ui.painter().text(pos2(x, line_y), Align2::LEFT_CENTER, txt, font(12.0), p.accent_text);
            let br = Rect::from_min_size(pos2(x, r.bottom() - 13.0), vec2(r.right() - 14.0 - x, 3.0));
            match f {
                Some(f) => cards::progress(ui.painter(), p, br, *f, p.accent),
                None => {
                    // no percentage from winget: a sliding segment
                    let tt = ui.input(|i| i.time) as f32;
                    ui.painter().rect_filled(br, w::r(1), p.control_border_bottom);
                    let seg = br.width() * 0.28;
                    let sx = br.left() + ((tt * 0.8).fract() * (br.width() + seg)) - seg;
                    let s = Rect::from_min_max(pos2(sx.max(br.left()), br.top()), pos2((sx + seg).min(br.right()), br.bottom()));
                    if s.width() > 0.0 {
                        ui.painter().rect_filled(s, w::r(1), p.accent);
                    }
                }
            }
        }
        Some((JobState::Failed(why), _)) => {
            super::setup::elided(ui, pos2(x, line_y), why, font(12.0), red(p), right - x + 26.0);
            if hov {
                resp.clone().on_hover_text(why.as_str());
            }
        }
        _ => {
            let what = match inst {
                Some(i) if i.update.is_some() => format!("{}  \u{2192}  {}", i.version, i.update.as_deref().unwrap_or("")),
                _ => d.what.to_string(),
            };
            super::setup::elided(ui, pos2(x, line_y), &what, font(12.0), p.text2, right - x + 26.0);
        }
    }

    // checkbox (shows on hover, or for every card once something is selected)
    if on || hov || selecting {
        let b = Rect::from_center_size(pos2(r.right() - 22.0, r.top() + 22.0), vec2(20.0, 20.0));
        if on {
            ui.painter().rect_filled(b, w::r(4), p.accent);
            ui.painter().text(b.center(), Align2::CENTER_CENTER, glyph::CHECK, icon(12.0), p.on_accent);
        } else {
            ui.painter().rect_filled(b, w::r(4), p.control);
            ui.painter().rect_stroke(b, w::r(4), Stroke::new(1.0, if hov { p.text2 } else { p.text3 }), StrokeKind::Inside);
        }
    }
    if resp.secondary_clicked() {
        return Some(false);
    }
    resp.clicked().then_some(true)
}


/// The app's real icon in the 44 px slot. Dark see-through logos (Ubisoft, Unity, GitHub) sit on a light plate
/// in dark themes, white ones on a dark plate in light themes, so every icon keeps its outline.
pub(crate) fn app_icon(ui: &Ui, p: &Palette, t: Rect, id: &'static str, ic: &ap::Icon, tex: &mut std::collections::HashMap<&'static str, (egui::TextureHandle, usize)>) {
    let see_through = ic.cover < 0.85;
    let plate = if p.dark && see_through && ic.edge < 60.0 {
        Some(Color32::from_gray(0xE6))
    } else if !p.dark && see_through && ic.edge > 228.0 {
        Some(p.g(0x3A))
    } else {
        None
    };
    let k = t.width() / 44.0;
    let side = (if plate.is_some() { 30.0 } else { 40.0 } * k).round();
    if let Some(c) = plate {
        ui.painter().rect_filled(t.shrink(1.0), w::r((10.0 * k).round() as u8), c);
    }
    let ppp = ui.ctx().pixels_per_point();
    let n = (side * ppp).round().max(8.0) as usize;
    let (tw, th) = if ic.w >= ic.h { (n, (n * ic.h / ic.w.max(1)).max(1)) } else { ((n * ic.w / ic.h.max(1)).max(1), n) };
    let stale = tex.get(id).is_none_or(|(_, s)| *s != n);
    if stale {
        let px = ap::resample(ic.w, ic.h, &ic.px, tw, th);
        let h = ui.ctx().load_texture(format!("appicon-{id}"), egui::ColorImage::from_rgba_unmultiplied([tw, th], &px), egui::TextureOptions::NEAREST);
        tex.insert(id, (h, n));
    }
    let (h, _) = &tex[id];
    let dr = Rect::from_center_size(t.center(), vec2(tw as f32 / ppp, th as f32 / ppp));
    // snap to whole screen pixels so the 1:1 texture stays sharp
    let dr = Rect::from_min_size(pos2((dr.left() * ppp).round() / ppp, (dr.top() * ppp).round() / ppp), dr.size());
    ui.painter().image(h.id(), dr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    // full tiles that match the card (white ones in light themes, black ones in dark): a hairline keeps the edge
    if plate.is_none() && !see_through && ((!p.dark && ic.edge > 228.0) || (p.dark && ic.edge < 60.0)) {
        let col = if p.dark { Color32::from_white_alpha(46) } else { p.card_border };
        ui.painter().rect_stroke(dr, w::r((dr.width() * 0.22) as u8), Stroke::new(1.0, col), StrokeKind::Inside);
    }
}

/// Fallback when an app has no usable icon: brand colour + letters.
fn letter_tile(ui: &Ui, p: &Palette, t: Rect, d: &ap::Def) {
    let col = hex(d.color);
    let k = t.width() / 44.0;
    let rr = (10.0 * k).round() as u8;
    ui.painter().rect_filled(t, w::r(rr), col);
    ui.painter().rect_filled(Rect::from_min_max(t.min, pos2(t.right(), t.center().y)), egui::CornerRadius { nw: rr, ne: rr, sw: 0, se: 0 }, Color32::from_white_alpha(14));
    ui.painter().rect_stroke(t, w::r(rr), Stroke::new(1.0, Color32::from_white_alpha(if p.dark { 22 } else { 0 })), StrokeKind::Inside);
    let m = ap::mono(d);
    let lum = 0.2126 * col.r() as f32 + 0.7152 * col.g() as f32 + 0.0722 * col.b() as f32;
    let fg = if lum > 170.0 { Color32::from_rgb(0x1A, 0x1A, 0x1A) } else { Color32::WHITE };
    ui.painter().text(t.center(), Align2::CENTER_CENTER, &m, semi(match m.chars().count() { 1 => 19.0, 2 => 16.0, _ => 13.0 } * k), fg);
}

/// The app's icon, or its letter tile when there isn't one (any size; the Apps page uses 44 px).
pub(crate) fn tile(ui: &Ui, p: &Palette, t: Rect, d: &ap::Def, tex: &mut std::collections::HashMap<&'static str, (egui::TextureHandle, usize)>) {
    match ap::icon(d.id) {
        Some(Some(ic)) => app_icon(ui, p, t, d.id, &ic, tex),
        _ => letter_tile(ui, p, t, d),
    }
}

/// Ask winget what's installed, once per run (the Apps page and the App updates widget share it).
pub fn ensure_scanned(app: &mut App) {
    if !app.apps.asked && app.cli.shot.is_none() && !app.cli.demo {
        app.apps.asked = true;
        ap::refresh();
    }
}

fn action_bar(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, installed: &std::collections::HashMap<&'static str, ap::Installed>, jobs: &[ap::Job]) {
    // a raised strip
    ui.painter().rect_filled(r.translate(vec2(0.0, 2.0)), w::r(10), Color32::from_black_alpha(if p.dark { 60 } else { 18 }));
    ui.painter().rect_filled(r, w::r(10), if p.dark { p.g(0x2E) } else { Color32::WHITE });
    ui.painter().rect_stroke(r, w::r(10), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
    let cy = r.center().y;
    let name = |id: &str| ap::def(id).map(|d| d.name).unwrap_or("?");

    // left: what's running, or how the batch went, or the selection count
    let running = jobs.iter().find(|j| matches!(j.state, JobState::Running(..)));
    let queued = jobs.iter().filter(|j| j.state == JobState::Queued).count();
    let done = jobs.iter().filter(|j| j.state == JobState::Done).count();
    let failed = jobs.iter().filter(|j| matches!(j.state, JobState::Failed(_))).count();
    let lx = r.left() + 18.0;
    let mut left_end = lx;
    if let Some(j) = running {
        let (ph, f) = match &j.state {
            JobState::Running(ph, f) => (ph.clone(), *f),
            _ => (String::new(), None),
        };
        ui.painter().text(pos2(lx, cy - 9.0), Align2::LEFT_CENTER, format!("{} {}", j.op.doing(), name(j.id)), semi(13.0), p.text);
        let more = if queued > 0 { format!("  \u{00B7}  {queued} more waiting") } else { String::new() };
        let pct = f.map(|f| format!("  {:.0}%", f * 100.0)).unwrap_or_default();
        ui.painter().text(pos2(lx, cy + 10.0), Align2::LEFT_CENTER, format!("{ph}{pct}{more}"), font(12.0), p.text2);
        left_end = lx + 260.0;
    } else if !jobs.is_empty() && queued == 0 {
        let txt = match (done, failed) {
            (d, 0) => format!("Done: {d} app{} {}", if d == 1 { "" } else { "s" }, jobs[0].op.done()),
            (0, f) => format!("{f} didn't work"),
            (d, f) => format!("{d} done, {f} didn't work"),
        };
        ui.painter().text(pos2(lx, cy), Align2::LEFT_CENTER, glyph::CHECK, icon(14.0), if failed > 0 { red(p) } else { green(p) });
        let g = ui.painter().layout_no_wrap(txt, semi(13.0), p.text);
        let gw = g.size().x;
        ui.painter().galley(pos2(lx + 24.0, cy - g.size().y / 2.0), g, p.text);
        let cr = Rect::from_min_size(pos2(lx + 24.0 + gw + 12.0, cy - 16.0), vec2(72.0, 32.0));
        if cards::button_at(ui, p, cr, Id::new("apps-clear-done"), "Clear", false, true) {
            ap::clear_finished();
        }
        left_end = cr.right();
    } else if !app.apps.sel.is_empty() {
        let n = app.apps.sel.len();
        ui.painter().text(pos2(lx, cy), Align2::LEFT_CENTER, format!("{n} selected"), semi(13.0), p.text);
        left_end = lx + 90.0;
    }

    // right: actions for the selection
    let sel: Vec<&'static str> = app.apps.sel.iter().copied().collect();
    let to_install: Vec<_> = sel.iter().copied().filter(|id| !installed.contains_key(id)).collect();
    let to_update: Vec<_> = sel.iter().copied().filter(|id| installed.get(id).is_some_and(|i| i.update.is_some())).collect();
    let to_remove: Vec<_> = sel.iter().copied().filter(|id| installed.contains_key(id)).collect();
    let mut x = r.right() - 14.0;
    let mut btn = |ui: &mut Ui, label: String, accent: bool, id: &str| -> bool {
        let tw = ui.painter().layout_no_wrap(label.clone(), font(14.0), p.text).size().x;
        let bw = (tw + 32.0).max(88.0);
        let br = Rect::from_min_size(pos2(x - bw, cy - 16.0), vec2(bw, 32.0));
        x -= bw + 8.0;
        if br.left() < left_end {
            return false;
        }
        cards::button_at(ui, p, br, Id::new(id.to_string()), &label, accent, true)
    };
    if !sel.is_empty() {
        if !to_install.is_empty() && btn(ui, format!("Install {}", to_install.len()), true, "apps-do-install") {
            ap::enqueue(&to_install.iter().map(|id| (*id, Op::Install)).collect::<Vec<_>>());
            app.apps.sel.clear();
        }
        if !to_update.is_empty() && btn(ui, format!("Update {}", to_update.len()), to_install.is_empty(), "apps-do-update") {
            ap::enqueue(&to_update.iter().map(|id| (*id, Op::Update)).collect::<Vec<_>>());
            app.apps.sel.clear();
        }
        if !to_remove.is_empty() && btn(ui, format!("Uninstall {}", to_remove.len()), false, "apps-do-remove") {
            app.apps.confirm = Some(to_remove.clone());
        }
        if btn(ui, "Clear".into(), false, "apps-sel-clear") {
            app.apps.sel.clear();
        }
    } else if queued > 0 && btn(ui, "Cancel the rest".into(), false, "apps-cancel") {
        ap::cancel_queued();
        app.toast("The rest of the queue was cancelled. The one running finishes");
    }
}

fn confirm_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(ids) = app.apps.confirm.clone() else { return };
    let names: Vec<&str> = ids.iter().map(|id| ap::def(id).map(|d| d.name).unwrap_or(id)).collect();
    let title = if ids.len() == 1 { format!("Uninstall {}?", names[0]) } else { format!("Uninstall {} apps?", ids.len()) };
    let pick = w::dialog(ui.ctx(), p, &title, 420.0, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(372.0);
                if ids.len() > 1 {
                    ui.label(egui::RichText::new(names.join(", ")).font(font(14.0)).color(p.text));
                    ui.add_space(8.0);
                }
                ui.label(egui::RichText::new("Each app's own uninstaller runs. Most keep your files and settings; some ask for admin rights.").font(font(13.0)).color(p.text2));
            });
        });
        ui.add_space(20.0);
        w::dialog_buttons(ui, p, &[("Uninstall", true), ("Cancel", false)], true)
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match pick {
        Some(0) => {
            ap::enqueue(&ids.iter().map(|id| (*id, Op::Uninstall)).collect::<Vec<_>>());
            app.apps.sel.clear();
            app.apps.confirm = None;
        }
        Some(_) => app.apps.confirm = None,
        None if esc => app.apps.confirm = None,
        None => {}
    }
}

fn menu_picks(app: &mut App) {
    let Some(pick) = app.take_pick("apps:") else { return };
    if let Some(i) = pick.strip_prefix("apps:pack:").and_then(|s| s.parse::<usize>().ok()) {
        let inst = ap::scan(|s| s.apps.keys().copied().collect::<std::collections::HashSet<_>>());
        let (name, ids) = ap::PACKS[i];
        let mut added = 0;
        for id in ids {
            if let Some(d) = ap::def(id) {
                if !inst.contains(d.id) && app.apps.sel.insert(d.id) {
                    added += 1;
                }
            }
        }
        app.apps.filter = 0;
        app.toast(if added == 0 { format!("You already have everything in {name}") } else { format!("{name}: {added} app{} selected", if added == 1 { "" } else { "s" }) });
    } else if let Some(rest) = pick.strip_prefix("apps:one:") {
        let (op, id) = rest.split_at(2);
        if let Some(d) = ap::def(id) {
            match op {
                "i:" => ap::enqueue(&[(d.id, Op::Install)]),
                "u:" => ap::enqueue(&[(d.id, Op::Update)]),
                _ => app.apps.confirm = Some(vec![d.id]),
            }
        }
    } else if let Some(id) = pick.strip_prefix("apps:copy:") {
        app.copy(id);
    }
}

fn empty(ui: &Ui, p: &Palette, r: Rect, filter: usize, searching: bool, checking: bool) {
    let c = pos2(r.center().x, r.top() + (r.height() * 0.32).min(170.0));
    ui.painter().circle_filled(c, 34.0, p.g(if p.dark { 0x33 } else { 0xE6 }));
    ui.painter().text(c, Align2::CENTER_CENTER, "\u{ECAA}", icon(28.0), p.text2);
    let (t, s) = if checking {
        ("Checking what's installed", "This takes a couple of seconds.")
    } else if searching {
        ("No matches", "Try another name, or look under All.")
    } else if filter == 2 {
        ("Everything's up to date", "Apps with a newer version show up here.")
    } else {
        ("Nothing installed from this list", "Pick some apps under All and install them.")
    };
    ui.painter().text(c + vec2(0.0, 58.0), Align2::CENTER_CENTER, t, semi(16.0), p.text);
    ui.painter().text(c + vec2(0.0, 82.0), Align2::CENTER_CENTER, s, font(13.0), p.text2);
}

fn no_winget(ui: &mut Ui, p: &Palette, r: Rect) {
    let c = pos2(r.center().x, r.top() + 150.0);
    ui.painter().circle_filled(c, 34.0, p.g(if p.dark { 0x33 } else { 0xE6 }));
    ui.painter().text(c, Align2::CENTER_CENTER, glyph::WARNING, icon(26.0), p.text2);
    ui.painter().text(c + vec2(0.0, 58.0), Align2::CENTER_CENTER, "winget isn't on this PC", semi(16.0), p.text);
    ui.painter().text(c + vec2(0.0, 82.0), Align2::CENTER_CENTER, "Apps installs through Microsoft's App Installer. Get it from the Store, then come back.", font(13.0), p.text2);
    let br = Rect::from_center_size(c + vec2(0.0, 124.0), vec2(180.0, 32.0));
    if cards::button_at(ui, p, br, Id::new("apps-get-winget"), "Get App Installer", true, true) {
        crate::sys::shell::open("ms-windows-store://pdp/?productid=9NBLGGH4NNS1");
    }
}

/// Screenshots: a made-up PC. Tab 1 adds a selection and a running queue.
pub fn demo(app: &mut App, tab: usize) {
    ap::demo_seed(&[
        ("Valve.Steam", "2.10.91.91", None),
        ("Discord.Discord", "1.0.9188", Some("1.0.9203")),
        ("Google.Chrome", "143.0.7499.41", None),
        ("Microsoft.VisualStudioCode", "1.107.0", Some("1.107.1")),
        ("Git.Git", "2.52.0", None),
        ("Python.Python.3.13", "3.13.9", None),
        ("OBSProject.OBSStudio", "32.0.2", None),
        ("7zip.7zip", "25.01", None),
        ("VideoLAN.VLC", "3.0.21", None),
        ("Spotify.Spotify", "1.2.77", None),
        ("Microsoft.PowerToys", "0.96.1", Some("0.97.0")),
    ]);
    if tab == 1 {
        app.apps.sel = ["EpicGames.EpicGamesLauncher", "Blizzard.BattleNet", "GOG.Galaxy"].into_iter().collect();
        app.apps.cat = 3; // gaming
        ap::demo_jobs(vec![
            ap::Job { id: "ElectronicArts.EADesktop", op: Op::Install, state: JobState::Running("Downloading".into(), Some(0.46)) },
            ap::Job { id: "Ubisoft.Connect", op: Op::Install, state: JobState::Queued },
            ap::Job { id: "Parsec.Parsec", op: Op::Install, state: JobState::Queued },
        ]);
    }
}
