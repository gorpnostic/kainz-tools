//! First-run setup: a few full-window steps (name + look, what you use a PC for, which tools to show, calendar
//! connections, optional extras + Windows integration), then the app. Skippable at every step; Settings >
//! "Run setup again" reopens it with the current choices filled in. The connections and extras panels are
//! shared with Settings.

use super::cards::{self, paint_card, CARD_H};
use super::widgets as w;
use crate::app::{App, Page, ThemeMode};
use crate::sys::{calsync, extras};
use crate::theme::{font, glyph, icon, light, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use std::sync::Mutex;

const STEPS: [&str; 7] = ["Welcome", "About you", "What you do", "Tools", "Calendars", "Extras", "Done"];
const GOOD: Color32 = Color32::from_rgb(0x6C, 0xCB, 0x5F);
const WARN: Color32 = Color32::from_rgb(0xF2, 0xA3, 0x3A);

struct Preset {
    name: &'static str,
    what: &'static str,
    icon: Page,
    pages: &'static [Page],
}

const PRESETS: [Preset; 6] = [
    Preset { name: "Everyday", what: "Weather, calendar, timers, alarms, quick math", icon: Page::Weather, pages: &[Page::Weather, Page::Clock, Page::Calendar, Page::Timer, Page::Alarms, Page::Calc, Page::Clipboard, Page::Auth] },
    Preset { name: "School and study", what: "Calendar, graphing, timers, unit conversion", icon: Page::Graph, pages: &[Page::Calendar, Page::Timer, Page::Alarms, Page::Stopwatch, Page::Calc, Page::Graph, Page::Convert, Page::Clock] },
    Preset { name: "Gaming", what: "Input test, speed test, hardware and network", icon: Page::Input, pages: &[Page::Input, Page::Speed, Page::Hardware, Page::Network, Page::Stopwatch, Page::Timer, Page::Apps, Page::Auth] },
    Preset { name: "Creative work", what: "Colors, image and video conversion, compression", icon: Page::Color, pages: &[Page::Color, Page::Convert, Page::Compress, Page::Clipboard, Page::Find] },
    Preset { name: "Coding and IT", what: "File search, dev toolbox, network, disk", icon: Page::Toolbox, pages: &[Page::Find, Page::Toolbox, Page::Network, Page::Hardware, Page::Disk, Page::Clipboard, Page::Convert, Page::Apps, Page::Auth] },
    Preset { name: "PC care", what: "Disk space, hardware health, speed test", icon: Page::Disk, pages: &[Page::Disk, Page::Hardware, Page::Network, Page::Speed, Page::Find, Page::Apps] },
];

pub struct State {
    pub step: usize,
    name: String,
    presets: [bool; 6],
    /// one per Page::NAV entry (Home is always on)
    picks: Vec<bool>,
    /// the tool list came from presets (re-derive it if presets change) or was edited by hand
    picks_by_hand: bool,
    t0: f64,
    /// put the cursor in the name box once
    focus: bool,
}

impl State {
    pub fn new(app: &App, step: usize) -> State {
        let picks = Page::NAV.iter().map(|p| app.shown(*p)).collect();
        // a fresh install starts with every tool; re-running setup starts from what's shown now
        State { step: step.min(STEPS.len() - 1), name: app.s.user_name.clone(), presets: [false; 6], picks, picks_by_hand: app.s.setup_done, t0: -10.0, focus: true }
    }
    fn picked(&self, pg: Page) -> bool {
        Page::NAV.iter().position(|p| *p == pg).is_some_and(|i| self.picks[i])
    }
    fn count(&self) -> usize {
        Page::NAV.iter().zip(&self.picks).filter(|(p, on)| p.hideable() && **on).count()
    }
    /// Steps that apply: Calendars only when the Calendar is picked.
    fn skip(&self, step: usize) -> bool {
        step == 4 && !self.picked(Page::Calendar)
    }
}

/// Background work the wizard waits on (Google sign-in, installs).
pub fn busy() -> bool {
    calsync::signin_state().is_some() || extras::EXTRAS.iter().any(|x| extras::install_state(x.id) == Some(extras::Install::Running)) || calsync::status(calsync::GOOGLE).busy || calsync::status(calsync::CALCOM).busy
}

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let Some(mut st) = app.setup.take() else { return };
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(area, 0.0, p.window);
    let cw = (area.width() - 96.0).min(880.0);
    let col = Rect::from_min_max(pos2(area.center().x - cw / 2.0, area.top() + 28.0), pos2(area.center().x + cw / 2.0, area.bottom() - 24.0));

    // ---- progress: a segment per step that applies
    let steps: Vec<usize> = (0..STEPS.len()).filter(|s| !st.skip(*s)).collect();
    let pos = steps.iter().position(|s| *s == st.step).unwrap_or(0);
    let seg_w = (cw - (steps.len() as f32 - 1.0) * 6.0) / steps.len() as f32;
    for (i, s) in steps.iter().enumerate() {
        let r = Rect::from_min_size(pos2(col.left() + i as f32 * (seg_w + 6.0), col.top()), vec2(seg_w, 4.0));
        ui.painter().rect_filled(r, w::r(2), if i <= pos { p.accent } else { p.control_border });
        ui.painter().text(pos2(r.left(), r.bottom() + 14.0), Align2::LEFT_CENTER, STEPS[*s], if i == pos { semi(12.0) } else { font(12.0) }, if i == pos { p.text } else { p.text3 });
    }

    // ---- footer: Back | Skip setup ........ Next
    let foot = Rect::from_min_max(pos2(col.left(), col.bottom() - 40.0), col.max);
    let last = st.step == STEPS.len() - 1;
    let next_label = match st.step {
        0 => "Get started",
        s if s == STEPS.len() - 1 => "Open KainzTools",
        _ => "Next",
    };
    let nb = Rect::from_min_size(pos2(foot.right() - 160.0, foot.top()), vec2(160.0, 40.0));
    let next = cards::button_at(ui, &p, nb, Id::new("su-next"), next_label, true, !(st.step == 3 && st.count() == 0));
    let mut back = false;
    if pos > 0 && !last {
        let bb = Rect::from_min_size(pos2(nb.left() - 8.0 - 110.0, foot.top()), vec2(110.0, 40.0));
        back = cards::button_at(ui, &p, bb, Id::new("su-back"), "Back", false, true);
    }
    let mut skip = false;
    if !last {
        let sr = Rect::from_min_size(pos2(foot.left(), foot.top()), vec2(110.0, 40.0));
        let resp = ui.interact(sr, Id::new("su-skip"), Sense::click());
        ui.painter().text(pos2(sr.left() + 2.0, sr.center().y), Align2::LEFT_CENTER, if app.s.setup_done { "Close setup" } else { "Skip setup" }, font(14.0), if resp.hovered() { p.text } else { p.text2 });
        skip = resp.on_hover_text("Keep the defaults. Everything here is also in Settings").clicked();
    }

    // ---- the step itself, fading in
    let fade = (((app.now - st.t0) / 0.2) as f32).clamp(0.0, 1.0);
    if fade < 1.0 {
        ctx.request_repaint();
    }
    let e = 1.0 - (1.0 - fade).powi(3);
    let body = Rect::from_min_max(pos2(col.left(), col.top() + 52.0 + 8.0 * (1.0 - e)), pos2(col.right(), foot.top() - 16.0));
    let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
    bui.set_clip_rect(Rect::from_min_max(pos2(area.left(), body.top() - 10.0), pos2(area.right(), body.bottom())));
    bui.multiply_opacity(e);
    egui::ScrollArea::vertical().id_salt(("setup", st.step)).auto_shrink([false, false]).show(&mut bui, |ui| match st.step {
        0 => welcome(app, &mut st, ui, cw),
        1 => {
            heading(ui, &p, "About you", "All optional. Your age, body and routine set your calorie goal, workouts, alarms and units across the app. It stays on this PC, and it's on the Profile page later.");
            super::profile::setup_step(app, ui, cw);
        }
        2 => presets(app, &mut st, ui, cw),
        3 => tools(app, &mut st, ui, cw),
        4 => {
            heading(ui, &p, "Connect a calendar", "Show your Google Calendar or Cal.com bookings next to your own events. You bring your own keys; KainzTools only reads.");
            connections(app, ui, cw);
        }
        5 => {
            heading(ui, &p, "Extras", "A couple of tools work better with a free helper app. Install them now or any time from Settings.");
            let only: Vec<&str> = extras::EXTRAS.iter().filter(|x| (x.id == "ffmpeg" && st.picked(Page::Convert)) || (x.id == "everything" && st.picked(Page::Find))).map(|x| x.id).collect();
            extras_panel(app, ui, cw, Some(&only));
            ui.add_space(18.0);
            windows_panel(app, ui, cw);
        }
        _ => done(app, &st, ui, cw),
    });

    // ---- moving between steps
    let ctx_enter = ctx.input(|i| i.key_pressed(egui::Key::Enter)) && ctx.memory(|m| m.focused().is_none()) && st.step != 3;
    if next || (ctx_enter && st.step == 0) {
        if last {
            finish(app, st);
            return;
        }
        if st.step == 0 {
            app.s.user_name = st.name.trim().to_string();
        }
        if st.step == 2 && !st.picks_by_hand {
            // the presets decide the tool list; none picked = everything
            let any = st.presets.iter().any(|b| *b);
            st.picks = Page::NAV.iter().map(|pg| !pg.hideable() || !any || PRESETS.iter().zip(&st.presets).any(|(pr, on)| *on && pr.pages.contains(pg))).collect();
        }
        st.step = (st.step + 1..STEPS.len()).find(|s| !st.skip(*s)).unwrap_or(STEPS.len() - 1);
        st.t0 = app.now;
    } else if back {
        st.step = (0..st.step).rev().find(|s| !st.skip(*s)).unwrap_or(0);
        st.t0 = app.now;
    }
    if skip {
        app.s.setup_done = true;
        app.s.user_name = st.name.trim().to_string();
        return;
    }
    app.setup = Some(st);
}

fn finish(app: &mut App, st: State) {
    app.s.user_name = st.name.trim().to_string();
    for (pg, on) in Page::NAV.iter().zip(&st.picks) {
        if pg.hideable() {
            app.set_shown(*pg, *on);
        }
    }
    app.s.setup_done = true;
    app.set_page(Page::Home);
}

fn heading(ui: &mut Ui, p: &Palette, title: &str, sub: &str) {
    let wd = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(wd, 40.0), Sense::hover());
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, title, semi(26.0), p.text);
    wrapped(ui, sub, font(14.0), p.text2, wd.min(720.0));
    ui.add_space(22.0);
}

fn wrapped(ui: &mut Ui, text: &str, f: egui::FontId, col: Color32, wd: f32) {
    let g = ui.painter().layout(text.to_string(), f, col, wd);
    let (r, _) = ui.allocate_exact_size(vec2(wd, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, col);
}

fn caption(ui: &mut Ui, p: &Palette, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, text, semi(14.0), p.text);
}

// ---------------------------------------------------------------- steps

fn welcome(app: &mut App, st: &mut State, ui: &mut Ui, cw: f32) {
    let p = app.pal.clone();
    let (r, _) = ui.allocate_exact_size(vec2(cw, 76.0), Sense::hover());
    if let Some(t) = app.logo() {
        let ir = Rect::from_min_size(pos2(r.left(), r.top() + 6.0), vec2(56.0, 56.0));
        ui.painter().image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    ui.painter().text(pos2(r.left() + 76.0, r.top() + 22.0), Align2::LEFT_CENTER, "Welcome to KainzTools", light(30.0), p.text);
    ui.painter().text(pos2(r.left() + 78.0, r.top() + 54.0), Align2::LEFT_CENTER, "A toolbox for Windows. Setup takes about a minute, and you can change all of it later.", font(14.0), p.text2);
    ui.add_space(22.0);

    caption(ui, &p, "What should KainzTools call you?");
    let (nr, _) = ui.allocate_exact_size(vec2(360.0f32.min(cw), 36.0), Sense::hover());
    let resp = w::text_box(ui, &p, nr, Id::new("su-name"), &mut st.name, "Your name (optional)", None);
    if st.focus {
        resp.request_focus();
        st.focus = false;
    }
    ui.add_space(4.0);
    let (hr, _) = ui.allocate_exact_size(vec2(cw, 20.0), Sense::hover());
    ui.painter().text(pos2(hr.left() + 2.0, hr.center().y), Align2::LEFT_CENTER, "Used for the greeting on Home. Stays on this PC.", font(12.0), p.text3);
    ui.add_space(22.0);

    caption(ui, &p, "Pick a look");
    let n = ThemeMode::ALL.len();
    let gap = 10.0;
    let tw = ((cw - gap * (n as f32 - 1.0)) / n as f32).min(130.0);
    let th = tw * 0.62;
    let (area, _) = ui.allocate_exact_size(vec2(cw, th + 30.0), Sense::hover());
    let mut pick = None;
    for (i, t) in ThemeMode::ALL.iter().enumerate() {
        let shot = Rect::from_min_size(pos2(area.left() + i as f32 * (tw + gap), area.top()), vec2(tw, th));
        let resp = ui.interact(shot.expand2(vec2(0.0, 0.0)).union(Rect::from_min_size(shot.left_bottom(), vec2(tw, 26.0))), Id::new("su-theme").with(i), Sense::click());
        super::settings::preview(ui, &t.palette(), shot, *t == ThemeMode::System);
        let on = app.s.theme == *t;
        let edge = if on { Stroke::new(2.0, p.accent) } else if resp.hovered() { Stroke::new(1.0, p.text3) } else { Stroke::new(1.0, p.control_border) };
        ui.painter().rect_stroke(shot, w::r(6), edge, StrokeKind::Outside);
        ui.painter().text(pos2(shot.left() + 2.0, shot.bottom() + 14.0), Align2::LEFT_CENTER, if *t == ThemeMode::System { "System" } else { t.name() }, font(12.0), if on { p.text } else { p.text2 });
        if resp.clicked() {
            pick = Some(*t);
        }
    }
    if let Some(t) = pick {
        app.s.theme = t;
        app.theme_edit = None;
        let ctx = ui.ctx().clone();
        app.apply_theme(&ctx);
    }
    let (hr, _) = ui.allocate_exact_size(vec2(cw, 20.0), Sense::hover());
    ui.painter().text(pos2(hr.left() + 2.0, hr.center().y), Align2::LEFT_CENTER, "More themes, and your own, are in Settings.", font(12.0), p.text3);
}

fn presets(app: &mut App, st: &mut State, ui: &mut Ui, cw: f32) {
    let p = app.pal.clone();
    heading(ui, &p, "What do you use your PC for?", "Pick any that fit. KainzTools shows the tools for them; you choose the exact list next.");
    let cols = if cw > 640.0 { 3 } else { 2 };
    let gap = 12.0;
    let tw = (cw - gap * (cols as f32 - 1.0)) / cols as f32;
    let th = 112.0;
    let rows = PRESETS.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(cw, rows as f32 * (th + gap)), Sense::hover());
    for (i, pr) in PRESETS.iter().enumerate() {
        let r = Rect::from_min_size(pos2(area.left() + (i % cols) as f32 * (tw + gap), area.top() + (i / cols) as f32 * (th + gap)), vec2(tw, th));
        let resp = ui.interact(r, Id::new("su-pre").with(i), Sense::click());
        let on = st.presets[i];
        ui.painter().rect_filled(r, w::r(8), if resp.hovered() { p.control_hover } else { p.card });
        ui.painter().rect_stroke(r, w::r(8), if on { Stroke::new(2.0, p.accent) } else { Stroke::new(1.0, p.card_border) }, StrokeKind::Inside);
        cards::badge(ui.painter(), pos2(r.left() + 34.0, r.top() + 34.0), 18.0, pr.icon.glyph(), pr.icon.hue());
        ui.painter().text(pos2(r.left() + 18.0, r.top() + 72.0), Align2::LEFT_CENTER, pr.name, semi(15.0), p.text);
        elided(ui, pos2(r.left() + 18.0, r.top() + 93.0), pr.what, font(12.0), p.text2, tw - 30.0);
        check_mark(ui, &p, pos2(r.right() - 22.0, r.top() + 22.0), on, resp.hovered());
        if resp.clicked() {
            st.presets[i] = !on;
        }
    }
    let (hr, _) = ui.allocate_exact_size(vec2(cw, 24.0), Sense::hover());
    let any = st.presets.iter().any(|b| *b);
    ui.painter().text(pos2(hr.left() + 2.0, hr.center().y), Align2::LEFT_CENTER, if any { "" } else { "Pick none to keep every tool." }, font(12.0), p.text3);
}

fn check_mark(ui: &Ui, p: &Palette, c: egui::Pos2, on: bool, hot: bool) {
    if on {
        ui.painter().circle_filled(c, 10.0, p.accent);
        ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon(10.0), p.on_accent);
    } else {
        ui.painter().circle_stroke(c, 9.5, Stroke::new(1.0, if hot { p.text2 } else { p.control_border }));
    }
}

fn tools(app: &mut App, st: &mut State, ui: &mut Ui, cw: f32) {
    let p = app.pal.clone();
    heading(ui, &p, "Pick your tools", "These go in the sidebar, search and the Home dashboard. Hide or add tools any time in Settings > Tools.");
    let n = st.count();
    let total = Page::NAV.iter().filter(|p| p.hideable()).count();
    let (bar, _) = ui.allocate_exact_size(vec2(cw, 32.0), Sense::hover());
    ui.painter().text(pos2(bar.left(), bar.center().y), Align2::LEFT_CENTER, format!("{n} of {total} on"), font(13.0), p.text2);
    let all = Rect::from_min_size(pos2(bar.right() - 168.0, bar.top()), vec2(80.0, 30.0));
    let none = Rect::from_min_size(pos2(bar.right() - 80.0, bar.top()), vec2(80.0, 30.0));
    if cards::button_at(ui, &p, all, Id::new("su-all"), "All", false, true) {
        st.picks.iter_mut().for_each(|b| *b = true);
        st.picks_by_hand = true;
    }
    if cards::button_at(ui, &p, none, Id::new("su-none"), "None", false, true) {
        for (pg, b) in Page::NAV.iter().zip(st.picks.iter_mut()) {
            *b = !pg.hideable();
        }
        st.picks_by_hand = true;
    }
    ui.add_space(10.0);
    let changed = tool_grid(ui, &p, cw, "su-tool", &mut st.picks);
    if changed {
        st.picks_by_hand = true;
    }
}

/// A grid of every hideable tool with a check each; `picks` is one bool per Page::NAV entry. True when changed.
pub fn tool_grid(ui: &mut Ui, p: &Palette, cw: f32, id: &str, picks: &mut [bool]) -> bool {
    let list: Vec<(usize, Page)> = Page::NAV.iter().copied().enumerate().filter(|(_, pg)| pg.hideable()).collect();
    let cols = if cw > 760.0 { 3 } else { 2 };
    let gap = 8.0;
    let tw = (cw - gap * (cols as f32 - 1.0)) / cols as f32;
    let th = 58.0;
    let rows = list.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(cw, rows as f32 * (th + gap)), Sense::hover());
    let mut changed = false;
    for (k, (i, pg)) in list.iter().enumerate() {
        let r = Rect::from_min_size(pos2(area.left() + (k % cols) as f32 * (tw + gap), area.top() + (k / cols) as f32 * (th + gap)), vec2(tw, th));
        let resp = ui.interact(r, Id::new(id).with(k), Sense::click());
        let on = picks[*i];
        ui.painter().rect_filled(r, w::r(6), if resp.hovered() { p.control_hover } else { p.card });
        ui.painter().rect_stroke(r, w::r(6), if on { Stroke::new(1.0, p.accent.gamma_multiply(0.7)) } else { Stroke::new(1.0, p.card_border) }, StrokeKind::Inside);
        let hue = if on { pg.hue() } else { p.text3 };
        cards::badge(ui.painter(), pos2(r.left() + 28.0, r.center().y), 15.0, pg.glyph(), hue);
        let tw2 = r.right() - 44.0 - (r.left() + 54.0);
        elided(ui, pos2(r.left() + 54.0, r.center().y - 9.0), pg.title(), semi(14.0), if on { p.text } else { p.text2 }, tw2);
        elided(ui, pos2(r.left() + 54.0, r.center().y + 10.0), pg.blurb(), font(12.0), p.text3, tw2);
        check_mark(ui, p, pos2(r.right() - 24.0, r.center().y), on, resp.hovered());
        if resp.clicked() {
            picks[*i] = !on;
            changed = true;
        }
    }
    changed
}

fn done(app: &mut App, st: &State, ui: &mut Ui, cw: f32) {
    let p = app.pal.clone();
    ui.add_space(30.0);
    let (r, _) = ui.allocate_exact_size(vec2(cw, 120.0), Sense::hover());
    let c = pos2(r.left() + 40.0, r.top() + 40.0);
    cards::glow(ui.painter(), r.expand(60.0), c, 90.0, GOOD, 0.12);
    ui.painter().circle_filled(c, 34.0, GOOD);
    ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon(26.0), Color32::from_rgb(0x10, 0x20, 0x10));
    let name = st.name.trim();
    let title = if name.is_empty() { "You're all set".to_string() } else { format!("You're all set, {name}") };
    ui.painter().text(pos2(r.left() + 100.0, r.top() + 26.0), Align2::LEFT_CENTER, title, light(30.0), p.text);
    ui.painter().text(pos2(r.left() + 102.0, r.top() + 60.0), Align2::LEFT_CENTER, format!("{} tools in the sidebar. Change them any time in Settings > Tools.", st.count()), font(14.0), p.text2);
    let tips = [("Ctrl+K", "search tools from anywhere in the app"), ("Ctrl+1 to 9", "jump straight to a tool"), ("Ctrl+Alt+T", "bring KainzTools back from any app"), ("Ctrl+M", "mini mode: timers on top of everything")];
    for (k, what) in tips {
        let (row, _) = ui.allocate_exact_size(vec2(cw.min(620.0), 40.0), Sense::hover());
        paint_card(ui, &p, row.shrink2(vec2(0.0, 3.0)), w::r(6));
        let kg = ui.painter().layout_no_wrap(k.to_string(), semi(12.0), p.text);
        let kr = Rect::from_min_size(pos2(row.left() + 12.0, row.center().y - 11.0), vec2(kg.size().x + 16.0, 22.0));
        ui.painter().rect_filled(kr, w::r(4), p.control);
        ui.painter().rect_stroke(kr, w::r(4), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        ui.painter().galley(pos2(kr.left() + 8.0, kr.center().y - kg.size().y / 2.0), kg, p.text);
        ui.painter().text(pos2(kr.right() + 12.0, row.center().y), Align2::LEFT_CENTER, what, font(13.0), p.text2);
    }
}

// ---------------------------------------------------------------- connections (setup + Settings)

#[derive(Default)]
struct Form {
    loaded: bool,
    g_open: bool,
    c_open: bool,
    g_id: String,
    g_secret: String,
    c_key: String,
}

fn form() -> &'static Mutex<Form> {
    static F: std::sync::OnceLock<Mutex<Form>> = std::sync::OnceLock::new();
    F.get_or_init(Default::default)
}

/// Google Calendar + Cal.com cards: status, connect forms, sync / disconnect.
pub fn connections(app: &mut App, ui: &mut Ui, wd: f32) {
    let p = app.pal.clone();
    let mut f = form().lock().unwrap();
    if !f.loaded {
        let k = calsync::keys();
        f.g_id = k.google_id;
        f.g_secret = k.google_secret;
        f.loaded = true;
    }
    let demo = app.cli.demo || app.cli.shot.is_some();

    // ---- Google
    let g = calsync::status(calsync::GOOGLE);
    let signin = calsync::signin_state();
    let open = f.g_open && !g.connected;
    let h = if open { CARD_H + 258.0 } else { CARD_H };
    let (r, _) = ui.allocate_exact_size(vec2(wd, h), Sense::hover());
    paint_card(ui, &p, r, w::r(6));
    let head = Rect::from_min_size(r.min, vec2(wd, CARD_H));
    let (sub, sub_col) = conn_line(&g, signin.as_deref(), &p);
    card_head(ui, &p, head, Page::Calendar.glyph(), Color32::from_rgb(0x4C, 0xA8, 0xFF), "Google Calendar", &sub, sub_col);
    let mut x = head.right() - 20.0;
    if g.connected {
        if right_button(ui, &p, head, &mut x, "g-dis", "Disconnect", false) {
            calsync::disconnect(calsync::GOOGLE);
        }
        if right_button(ui, &p, head, &mut x, "g-sync", if g.busy { "Syncing\u{2026}" } else { "Sync now" }, false) && !g.busy {
            calsync::sync(calsync::GOOGLE);
        }
    } else if signin.is_some() {
        if right_button(ui, &p, head, &mut x, "g-cancel", "Cancel", false) {
            calsync::cancel_signin();
        }
    } else if right_button(ui, &p, head, &mut x, "g-open", if open { "Hide" } else { "Set up" }, !open) {
        f.g_open = !f.g_open;
    }
    if open {
        let mut y = head.bottom();
        ui.painter().line_segment([pos2(r.left() + 1.0, y), pos2(r.right() - 1.0, y)], Stroke::new(1.0, p.divider));
        y += 16.0;
        let x0 = r.left() + 66.0;
        let steps = [
            "1.  In Google Cloud Console, make a project and enable the Google Calendar API.",
            "2.  OAuth consent screen: External. Add your Google account as a test user, or publish the app.",
            "3.  Credentials > Create credentials > OAuth client ID > Desktop app. Paste its ID and secret here.",
        ];
        for s in steps {
            ui.painter().with_clip_rect(r.shrink(4.0)).text(pos2(x0, y + 8.0), Align2::LEFT_CENTER, s, font(13.0), p.text2);
            y += 22.0;
        }
        let lr = Rect::from_min_size(pos2(x0 - 4.0, y + 2.0), vec2(250.0, 24.0));
        if link(ui, &p, lr, "g-link", "Open Google Cloud Console") && !demo {
            crate::sys::shell::open("https://console.cloud.google.com/apis/credentials");
        }
        y += 46.0;
        let fw = (r.right() - 24.0 - x0).min(560.0);
        label(ui, &p, pos2(x0, y), "Client ID");
        let id_r = Rect::from_min_size(pos2(x0 + 110.0, y - 16.0), vec2(fw - 110.0, 32.0));
        w::text_box(ui, &p, id_r, Id::new("g-id"), &mut f.g_id, "1234-abc.apps.googleusercontent.com", None);
        y += 42.0;
        label(ui, &p, pos2(x0, y), "Client secret");
        let sec_r = Rect::from_min_size(pos2(x0 + 110.0, y - 16.0), vec2(fw - 110.0, 32.0));
        w::secret_box(ui, &p, sec_r, Id::new("g-sec"), &mut f.g_secret, "GOCSPX-\u{2026}");
        y += 34.0;
        let ok = !f.g_id.trim().is_empty() && !f.g_secret.trim().is_empty();
        let br = Rect::from_min_size(pos2(x0 + 110.0, y), vec2(180.0, 34.0));
        if cards::button_at(ui, &p, br, Id::new("g-go"), "Sign in with Google", true, ok) && !demo {
            calsync::connect_google(&f.g_id, &f.g_secret);
        }
        ui.painter().text(pos2(br.right() + 14.0, br.center().y), Align2::LEFT_CENTER, "Opens your browser. Read-only access.", font(12.0), p.text3);
        // the text boxes moved the layout cursor; continue below the card
        ui.advance_cursor_after_rect(r);
    }
    ui.add_space(8.0);

    // ---- Cal.com
    let c = calsync::status(calsync::CALCOM);
    let open = f.c_open && !c.connected;
    let h = if open { CARD_H + 140.0 } else { CARD_H };
    let (r, _) = ui.allocate_exact_size(vec2(wd, h), Sense::hover());
    paint_card(ui, &p, r, w::r(6));
    let head = Rect::from_min_size(r.min, vec2(wd, CARD_H));
    let (sub, sub_col) = conn_line(&c, None, &p);
    card_head(ui, &p, head, Page::Calendar.glyph(), Color32::from_rgb(0x9C, 0x7B, 0xF2), "Cal.com", &sub, sub_col);
    let mut x = head.right() - 20.0;
    if c.connected {
        if right_button(ui, &p, head, &mut x, "c-dis", "Disconnect", false) {
            calsync::disconnect(calsync::CALCOM);
        }
        if right_button(ui, &p, head, &mut x, "c-sync", if c.busy { "Syncing\u{2026}" } else { "Sync now" }, false) && !c.busy {
            calsync::sync(calsync::CALCOM);
        }
    } else if right_button(ui, &p, head, &mut x, "c-open", if open { "Hide" } else { "Set up" }, !open) {
        f.c_open = !f.c_open;
    }
    if open {
        let mut y = head.bottom();
        ui.painter().line_segment([pos2(r.left() + 1.0, y), pos2(r.right() - 1.0, y)], Stroke::new(1.0, p.divider));
        y += 16.0;
        let x0 = r.left() + 66.0;
        ui.painter().text(pos2(x0, y + 8.0), Align2::LEFT_CENTER, "In Cal.com: Settings > Developer > API keys > New. Paste the key here.", font(13.0), p.text2);
        y += 26.0;
        let lr = Rect::from_min_size(pos2(x0 - 4.0, y), vec2(220.0, 24.0));
        if link(ui, &p, lr, "c-link", "Open Cal.com API keys") && !demo {
            crate::sys::shell::open("https://app.cal.com/settings/developer/api-keys");
        }
        y += 44.0;
        let fw = (r.right() - 24.0 - x0).min(560.0);
        label(ui, &p, pos2(x0, y), "API key");
        let kr = Rect::from_min_size(pos2(x0 + 110.0, y - 16.0), vec2(fw - 110.0 - 120.0, 32.0));
        w::secret_box(ui, &p, kr, Id::new("c-key"), &mut f.c_key, "cal_live_\u{2026}");
        let br = Rect::from_min_size(pos2(kr.right() + 8.0, y - 17.0), vec2(112.0, 34.0));
        if cards::button_at(ui, &p, br, Id::new("c-go"), "Connect", true, !f.c_key.trim().is_empty()) && !demo {
            calsync::connect_cal(&f.c_key);
            f.c_key.clear();
        }
        ui.advance_cursor_after_rect(r);
    }
    ui.add_space(10.0);
    let (nr, _) = ui.allocate_exact_size(vec2(wd, 22.0), Sense::hover());
    ui.painter().text(pos2(nr.left() + 2.0, nr.center().y), Align2::LEFT_CENTER, glyph::SHIELD, icon(12.0), p.text3);
    ui.painter().text(pos2(nr.left() + 22.0, nr.center().y), Align2::LEFT_CENTER, "Keys are stored encrypted for your Windows account and only ever sent to Google or Cal.com.", font(12.0), p.text3);
}

fn conn_line(c: &calsync::Conn, signin: Option<&str>, p: &Palette) -> (String, Color32) {
    if let Some(s) = signin {
        return (s.to_string(), p.accent);
    }
    if let Some(e) = &c.error {
        return (e.clone(), WARN);
    }
    if c.busy {
        return ("Syncing\u{2026}".into(), p.text2);
    }
    if c.connected {
        let when = if c.synced > 0 { super::speed::ago(c.synced).to_lowercase() } else { "not yet".into() };
        return (format!("Connected \u{00B7} {} events \u{00B7} synced {when}", c.count), GOOD);
    }
    ("Not connected".into(), p.text2)
}

fn card_head(ui: &Ui, p: &Palette, r: Rect, g: &str, hue: Color32, title: &str, sub: &str, sub_col: Color32) {
    cards::badge(ui.painter(), pos2(r.left() + 32.0, r.center().y), 15.0, g, hue);
    let tw = r.width() - 66.0 - 250.0;
    elided(ui, pos2(r.left() + 66.0, r.center().y - 9.0), title, font(14.0), p.text, tw);
    elided(ui, pos2(r.left() + 66.0, r.center().y + 10.0), sub, font(12.0), sub_col, tw);
}

/// One line of text, cut with an ellipsis at `max_w`; `at` is its left-center.
pub fn elided(ui: &Ui, at: egui::Pos2, text: &str, f: egui::FontId, col: Color32, max_w: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), f, col);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') };
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(at.x, at.y - g.size().y / 2.0), g, col);
}

/// Buttons laid out right to left along a card's header.
fn right_button(ui: &mut Ui, p: &Palette, head: Rect, x: &mut f32, id: &str, text: &str, accent: bool) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(14.0), p.text);
    let bw = (g.size().x + 28.0).max(96.0);
    let br = Rect::from_min_size(pos2(*x - bw, head.center().y - 16.0), vec2(bw, 32.0));
    *x = br.left() - 8.0;
    cards::button_at(ui, p, br, Id::new(id), text, accent, true)
}

fn label(ui: &Ui, p: &Palette, at: egui::Pos2, text: &str) {
    ui.painter().text(at, Align2::LEFT_CENTER, text, font(13.0), p.text);
}

fn link(ui: &mut Ui, p: &Palette, r: Rect, id: &str, text: &str) -> bool {
    let resp = ui.interact(r, Id::new(id), Sense::click());
    let col = if resp.hovered() { p.text } else { p.accent };
    let g = ui.painter().layout_no_wrap(text.to_string(), font(13.0), col);
    let w = g.size().x;
    ui.painter().galley(pos2(r.left() + 4.0, r.center().y - g.size().y / 2.0), g, col);
    ui.painter().text(pos2(r.left() + 10.0 + w, r.center().y), Align2::LEFT_CENTER, "\u{E8A7}", icon(10.0), col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

// ---------------------------------------------------------------- extras (setup + Settings)

/// FFmpeg / Everything: installed or not, Install (winget) and Website. `only`: just these ids (setup).
pub fn extras_panel(app: &mut App, ui: &mut Ui, wd: f32, only: Option<&[&str]>) {
    let p = app.pal.clone();
    let demo = app.cli.demo || app.cli.shot.is_some();
    let list: Vec<&extras::Extra> = extras::EXTRAS.iter().filter(|x| only.is_none_or(|o| o.contains(&x.id))).collect();
    if list.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(wd, CARD_H), Sense::hover());
        paint_card(ui, &p, r, w::r(6));
        card_head(ui, &p, r, glyph::CHECK, GOOD, "Nothing extra needed", "The tools you picked work out of the box", p.text2);
        return;
    }
    let wg = extras::winget().is_some();
    for x in list {
        let (r, _) = ui.allocate_exact_size(vec2(wd, CARD_H), Sense::hover());
        paint_card(ui, &p, r, w::r(6));
        let have = extras::installed(x.id);
        let state = extras::install_state(x.id);
        let (sub, col) = match (&state, have) {
            (Some(extras::Install::Running), _) => ("Installing with winget\u{2026} this can take a minute".to_string(), p.accent),
            (_, true) => (format!("Installed \u{00B7} {}", x.what.split(". ").next().unwrap_or("")), GOOD),
            (Some(extras::Install::Failed(e)), _) => (e.clone(), WARN),
            _ => (x.what.to_string(), p.text2),
        };
        let pg = if x.id == "ffmpeg" { Page::Convert } else { Page::Find };
        card_head(ui, &p, r, pg.glyph(), pg.hue(), x.name, &sub, col);
        let mut bx = r.right() - 20.0;
        if have {
            ui.painter().text(pos2(bx - 4.0, r.center().y), Align2::RIGHT_CENTER, glyph::CHECK, icon(14.0), GOOD);
            continue;
        }
        if right_button(ui, &p, r, &mut bx, &format!("x-web-{}", x.id), "Website", false) && !demo {
            crate::sys::shell::open(x.site);
        }
        if state != Some(extras::Install::Running) && wg {
            if right_button(ui, &p, r, &mut bx, &format!("x-inst-{}", x.id), "Install", true) && !demo {
                extras::install(x.id);
            }
        }
    }
    if !wg {
        let (nr, _) = ui.allocate_exact_size(vec2(wd, 24.0), Sense::hover());
        ui.painter().text(pos2(nr.left() + 2.0, nr.center().y), Align2::LEFT_CENTER, "winget isn't on this PC (it comes with App Installer from the Microsoft Store), so use the websites.", font(12.0), p.text3);
    }
}

/// Start with Windows + Start menu shortcut toggles; they apply right away.
pub fn windows_panel(app: &mut App, ui: &mut Ui, wd: f32) {
    let p = app.pal.clone();
    let demo = app.cli.demo || app.cli.shot.is_some();
    let sub = if app.s.tray { "Starts in the tray when you sign in, so hotkeys and timers are ready" } else { "Opens minimized when you sign in, so hotkeys and timers are ready" };
    let r = cards::card(ui, &p, wd, glyph::POWER, "Start with Windows", sub, w::r(4));
    let mut on = extras::starts_with_windows();
    if cards::toggle_right(ui, &p, r, "x-run", &mut on) && !demo && !extras::set_start_with_windows(on) {
        app.toast("Couldn't change the startup setting");
    }
    ui.add_space(4.0);
    let r = cards::card(ui, &p, wd, glyph::HOME, "Start menu shortcut", "Find KainzTools in Start like any other app", w::r(4));
    let mut on = extras::has_shortcut();
    if cards::toggle_right(ui, &p, r, "x-lnk", &mut on) && !demo && !extras::set_shortcut(on) {
        app.toast("Couldn't change the Start menu shortcut");
    }
    ui.add_space(4.0);
    let r = cards::card(ui, &p, wd, glyph::TRAY, "Tray icon", "Next to the clock: click to open, right-click for the color picker, ruler and Quit", w::r(4));
    if cards::toggle_right(ui, &p, r, "x-tray", &mut app.s.tray) && !demo {
        crate::sys::tray::set_enabled(app.s.tray);
    }
    if app.s.tray {
        ui.add_space(4.0);
        let r = cards::card(ui, &p, wd, glyph::CLOSE_TRAY, "Close to the tray", "The X button hides the window and keeps hotkeys and timers running", w::r(4));
        cards::toggle_right(ui, &p, r, "x-ctray", &mut app.s.close_to_tray);
    }
}
