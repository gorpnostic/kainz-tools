//! Ask AI: a prompt bar that floats over any page (Ctrl+J, or Ctrl+Alt+A from anywhere). What the AI changes shows up
//! as cards under its answer, each with Undo. The model picker follows Kainz Code's. The AI itself is `ai::engine`.

use super::cards;
use super::widgets as w;
use crate::ai::engine::{self, Engine, Ev, Model, Provider};
use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, mix, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

pub const MIC: &str = "\u{E720}";
const UP: &str = "\u{E74A}";

/// id, name, color, bars
pub const EFFORTS: [(&str, &str, Color32); 6] = [
    ("low", "Low", Color32::from_rgb(0x4C, 0x8D, 0xFF)),
    ("medium", "Medium", Color32::from_rgb(0x86, 0xEA, 0xD7)),
    ("high", "High", Color32::from_rgb(0x8F, 0xCF, 0x9C)),
    ("xhigh", "Extra high", Color32::from_rgb(0xFF, 0xB8, 0x6C)),
    ("max", "Max", Color32::from_rgb(0xEF, 0x7B, 0x7B)),
    ("ultra", "Ultra", Color32::from_rgb(0xB4, 0x86, 0xEA)),
];
const CLAY: Color32 = Color32::from_rgb(0xD9, 0x77, 0x57);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub provider: Provider,
    pub model: String,
    pub effort: String,
    pub favs: Vec<String>,
    /// Claude's models as the CLI last listed them, so the picker is full right away
    pub models: Vec<Model>,
    /// other AI apps may use the tools (`--mcp`)
    pub outside: bool,
}

impl Default for Saved {
    fn default() -> Self {
        // logging lunch doesn't need the biggest model; this one is quick and easy on the plan's limits
        Saved { provider: Provider::Claude, model: "sonnet".into(), effort: "low".into(), favs: Vec::new(), models: Vec::new(), outside: true }
    }
}

#[derive(Default)]
struct Msg {
    me: bool,
    text: String,
    /// ids in app.ai.acts
    acts: Vec<u64>,
    failed: bool,
}

#[derive(Default)]
struct Picker {
    query: String,
    /// 0 favorites, 1 Claude, 2 ChatGPT
    tab: usize,
    more: bool,
    focus: bool,
    /// drawn once already (the click that opened it isn't a click outside)
    seen: bool,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    input: String,
    msgs: Vec<Msg>,
    busy: bool,
    since: f64,
    focus: bool,
    picker: Option<Picker>,
    engine: Engine,
    codex: Vec<Model>,
    /// which CLIs are installed; looked up when the bar opens
    found: Option<[bool; 2]>,
    logos: Option<[egui::TextureHandle; 2]>,
    log_h: f32,
    mic: bool,
}

impl State {
    /// The running answer changed something.
    pub fn did(&mut self, act: u64) {
        if let Some(m) = self.msgs.last_mut().filter(|m| !m.me) {
            m.acts.push(act);
        }
    }
    pub fn busy(&self) -> bool {
        self.busy
    }
}

// ---------------------------------------------------------------- doing things

pub fn open(app: &mut App) {
    app.ask.open = true;
    app.ask.focus = true;
    app.ask.found = Some([engine::find(Provider::Claude).is_some(), engine::find(Provider::ChatGpt).is_some()]);
    app.ask.codex = engine::codex_models();
}

pub fn toggle(app: &mut App) {
    if app.ask.open {
        app.ask.open = false;
        app.ask.picker = None;
    } else {
        open(app);
    }
}

/// Opens the bar and asks (the search box, the Home widget).
pub fn ask(app: &mut App, ctx: &egui::Context, text: &str) {
    open(app);
    app.ask.input = text.trim().to_string();
    send(app, ctx);
}

fn fallback() -> Vec<Model> {
    let m = |id: &str, name: &str| Model { provider: Provider::Claude, id: id.into(), name: name.into(), efforts: ["low", "medium", "high"].map(String::from).to_vec(), more: false };
    vec![m("opus", "Claude Opus"), m("sonnet", "Claude Sonnet"), m("haiku", "Claude Haiku")]
}

fn models(app: &App) -> Vec<Model> {
    let mut v = if app.s.ask.models.is_empty() { fallback() } else { app.s.ask.models.clone() };
    v.extend(app.ask.codex.iter().cloned());
    v
}

/// The chosen model; one that's gone falls back to the first of its kind.
fn current(app: &App) -> Model {
    let all = models(app);
    let s = &app.s.ask;
    all.iter().find(|m| m.provider == s.provider && m.id == s.model).or_else(|| all.iter().find(|m| m.provider == s.provider)).or(all.first()).cloned().unwrap_or_default()
}

fn effort_of(app: &App, m: &Model) -> String {
    let e = &app.s.ask.effort;
    if m.efforts.is_empty() || m.efforts.contains(e) { if m.efforts.is_empty() { String::new() } else { e.clone() } } else { m.efforts[0].clone() }
}

fn new_chat(app: &mut App) {
    app.ask.engine.stop();
    app.ask.msgs.clear();
    app.ask.busy = false;
    app.ask.focus = true;
}

fn stop(app: &mut App) {
    app.ask.engine.stop();
    app.ask.busy = false;
    if let Some(m) = app.ask.msgs.last_mut().filter(|m| !m.me && m.text.is_empty()) {
        m.text = "Stopped.".into();
    }
}

fn send(app: &mut App, ctx: &egui::Context) {
    let text = app.ask.input.trim().to_string();
    if text.is_empty() || app.ask.busy {
        return;
    }
    app.ask.input.clear();
    let mut past: Vec<String> = Vec::new();
    for m in &app.ask.msgs {
        if m.failed {
            continue;
        }
        past.push(format!("{}: {}", if m.me { "User" } else { "You" }, m.text));
        for a in app.ai.acts.iter().filter(|a| m.acts.contains(&a.id)) {
            past.push(format!("(you did: {}{})", a.text, if a.undone { ", then the user undid it" } else { "" }));
        }
    }
    let now = format!("{}; the {} page is open", chrono::Local::now().format("%A %Y-%m-%d %H:%M"), app.page.title());
    app.ask.msgs.push(Msg { me: true, text: text.clone(), ..Default::default() });
    app.ask.msgs.push(Msg::default());
    app.ask.busy = true;
    app.ask.since = app.now;
    // a made-up answer in demo runs, never a real call
    if app.cli.demo {
        return;
    }
    let m = current(app);
    let effort = effort_of(app, &m);
    if let Err(e) = app.ask.engine.send(&m, &effort, &past.join("\n"), &now, &text, ctx) {
        fail(app, e);
    }
}

fn fail(app: &mut App, e: String) {
    app.ask.busy = false;
    app.ask.engine.stop();
    match app.ask.msgs.last_mut().filter(|m| !m.me) {
        Some(m) if m.text.is_empty() && m.acts.is_empty() => (m.text, m.failed) = (e, true),
        _ => app.ask.msgs.push(Msg { text: e, failed: true, ..Default::default() }),
    }
}

/// Every frame: what the AI said.
pub fn pump(app: &mut App) {
    let busy = app.ask.busy;
    app.ask.engine.idle(busy);
    for e in app.ask.engine.drain() {
        match e {
            Ev::Models(v) => app.s.ask.models = v,
            _ if !app.ask.busy => {}
            Ev::Text(t) => {
                if let Some(m) = app.ask.msgs.last_mut() {
                    m.text.push_str(&t.replace("**", ""));
                }
            }
            Ev::Break => {
                if let Some(m) = app.ask.msgs.last_mut().filter(|m| !m.text.is_empty()) {
                    m.text = format!("{}\n", m.text.trim_end());
                }
            }
            Ev::Done => {
                app.ask.busy = false;
                if let Some(m) = app.ask.msgs.last_mut() {
                    m.text = m.text.trim().to_string();
                }
            }
            Ev::Fail(e) => fail(app, e),
        }
    }
}

/// How soon the next frame is needed for the bar's own sake (ms).
pub fn repaint_ms(app: &App) -> Option<u64> {
    if app.ask.open && app.ask.busy { Some(60) } else if app.ask.busy { Some(500) } else if app.ask.engine.alive() { Some(60_000) } else { None }
}

// ---------------------------------------------------------------- drawing

/// The four-pointed star that stands for AI here.
pub fn sparkle(painter: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let star = |c: Pos2, r: f32| {
        // four concave arms: fan from the middle, so it needs no concave fill
        const N: usize = 40;
        let mut m = egui::Mesh::default();
        m.colored_vertex(c, col);
        for i in 0..N {
            let a = i as f32 / N as f32 * std::f32::consts::TAU;
            let (x, y) = (a.cos().abs(), a.sin().abs());
            // superellipse with exponent 0.55
            let k = (x.powf(0.55) + y.powf(0.55)).powf(-1.0 / 0.55);
            let d = vec2(a.cos(), a.sin()) * k * r;
            m.colored_vertex(c + d, col);
            m.colored_vertex(c + d * (1.0 + 0.8 / (k * r).max(1.0)), Color32::TRANSPARENT);
        }
        for i in 0..N as u32 {
            let (a, b) = (1 + i * 2, 1 + (i + 1) % N as u32 * 2);
            m.add_triangle(0, a, b);
            m.add_triangle(a, a + 1, b);
            m.add_triangle(b, a + 1, b + 1);
        }
        painter.add(Shape::mesh(m));
    };
    star(c + vec2(-r * 0.12, r * 0.12), r * 0.95);
    star(c + vec2(r * 0.72, -r * 0.68), r * 0.42);
}

fn logo(app: &mut App, ctx: &egui::Context, p: Provider) -> egui::TextureId {
    let l = app.ask.logos.get_or_insert_with(|| {
        let load = |name: &str, bytes: &[u8]| {
            let mut rd = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("logo");
            let mut a = vec![0; 64 * 64];
            let _ = rd.next_frame(&mut a);
            let img = egui::ColorImage::new([64, 64], a.iter().map(|a| Color32::from_white_alpha(*a)).collect());
            ctx.load_texture(name, img, egui::TextureOptions::LINEAR.with_mipmap_mode(None))
        };
        [load("logo-claude", include_bytes!("../../assets/ai/claude.png")), load("logo-openai", include_bytes!("../../assets/ai/openai.png"))]
    });
    l[(p == Provider::ChatGpt) as usize].id()
}

fn draw_logo(app: &mut App, ui: &Ui, at: Pos2, size: f32, p: Provider, pal: &Palette) {
    let t = logo(app, ui.ctx(), p);
    let col = if p == Provider::Claude { CLAY } else { pal.text };
    ui.painter().image(t, Rect::from_center_size(at, vec2(size, size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), col);
}

/// An effort's color, dark enough to read on light themes.
fn tone(p: &Palette, c: Color32) -> Color32 {
    if p.dark { c } else { mix(c, Color32::BLACK, 0.42) }
}

fn bars(painter: &egui::Painter, p: &Palette, at: Pos2, level: usize, col: Color32) {
    for i in 0..4 {
        let h = 4.0 + i as f32 * 3.0;
        let r = Rect::from_min_max(pos2(at.x + i as f32 * 4.5, at.y - h), pos2(at.x + i as f32 * 4.5 + 3.0, at.y));
        painter.rect_filled(r, w::r(1), if i <= level { col } else { p.text3.gamma_multiply(0.45) });
    }
}

fn shadow(painter: &egui::Painter, r: Rect, radius: u8, dark: bool) {
    let s = egui::Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(if dark { 130 } else { 50 }) };
    painter.add(s.as_shape(r, w::r(radius)));
}

/// The title bar's button.
pub fn button(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    let resp = ui.interact(r, Id::new("ask-ai"), Sense::click());
    let on = app.ask.open;
    let fill = if on { p.accent.gamma_multiply(0.18) } else if resp.hovered() { p.control_hover } else { p.control };
    ui.painter().rect_filled(r, w::r(6), fill);
    ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, if on { p.accent.gamma_multiply(0.6) } else { p.control_border }), StrokeKind::Inside);
    let wide = r.width() > 50.0;
    let c = if wide { pos2(r.left() + 17.0, r.center().y) } else { r.center() };
    sparkle(ui.painter(), c, 7.0, p.accent);
    if wide {
        ui.painter().text(pos2(r.left() + 31.0, r.center().y - 1.0), Align2::LEFT_CENTER, "Ask AI", font(13.0), p.text);
    }
    if app.ask.busy && !on {
        ui.painter().circle_filled(pos2(r.right() - 4.0, r.top() + 4.0), 4.0, p.accent);
    }
    if resp.on_hover_text("Tell an AI what you ate, did or need (Ctrl+J)").clicked() {
        toggle(app);
    }
}

const PAD: f32 = 14.0;
const EXAMPLES: [&str; 4] = ["I had two eggs and toast", "Ran 3 miles in 28 minutes", "Wake me at 7:30 on weekdays", "How am I doing this week?"];

pub fn show(app: &mut App, ctx: &egui::Context, content: Rect) {
    if !app.ask.open {
        return;
    }
    let p = app.pal.clone();
    // a head start: the process is up by the time you've typed (never in demo runs)
    if !app.cli.demo && !app.ask.busy && (!app.ask.input.is_empty() || app.ask.picker.is_some() && app.s.ask.models.is_empty()) {
        let m = current(app);
        let e = effort_of(app, &m);
        app.ask.engine.warm(&m, &e, ctx);
    }
    let wd = (content.width() - 32.0).min(660.0);
    let x = content.center().x - wd / 2.0;
    let bottom = content.bottom() - 16.0;
    let in_id = Id::new("ask-in");
    let ready = app.ask.found.is_none_or(|f| f[0] || f[1]);

    egui::Area::new(Id::new("ask")).order(egui::Order::Foreground).fade_in(false).fixed_pos(pos2(x, content.top())).show(ctx, |ui| {
        let inner = wd - 2.0 * PAD;
        let tg = ui.painter().layout(format!("{} ", app.ask.input), font(15.0), p.text, inner - 8.0);
        let text_h = tg.size().y.clamp(20.0, 130.0);
        let box_h = text_h + 64.0;
        let head_h = 40.0;
        let max_log = (content.height() - 32.0 - box_h - head_h - 20.0).min(460.0).max(60.0);
        let body_h = if app.ask.msgs.is_empty() { if ready { 78.0 } else { 118.0 } } else { app.ask.log_h.clamp(40.0, max_log) };
        let full = Rect::from_min_max(pos2(x, bottom - box_h - body_h - head_h - 18.0), pos2(x + wd, bottom));
        shadow(ui.painter(), full, 18, p.dark);
        ui.painter().rect_filled(full, w::r(18), p.flyout);
        ui.painter().rect_stroke(full, w::r(18), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
        // the page below must not get the wheel or the clicks
        ui.allocate_rect(full, Sense::click());

        // ---- head
        let hy = full.top() + 22.0;
        sparkle(ui.painter(), pos2(full.left() + 22.0, hy), 7.0, p.accent);
        ui.painter().text(pos2(full.left() + 37.0, hy - 1.0), Align2::LEFT_CENTER, "Ask AI", semi(14.0), p.text);
        let hb = |i: f32| Rect::from_center_size(pos2(full.right() - 24.0 - i * 32.0, hy), vec2(28.0, 28.0));
        if cards::tool_button(ui, &p, hb(0.0), Id::new("ask-x"), glyph::CLOSE, "Close (Esc). The chat stays") {
            toggle(app);
        }
        if !app.ask.msgs.is_empty() && cards::tool_button(ui, &p, hb(1.0), Id::new("ask-new"), glyph::EDIT, "New chat") {
            new_chat(app);
        }

        // ---- body
        let body = Rect::from_min_size(pos2(full.left() + PAD, full.top() + head_h), vec2(inner, body_h));
        if app.ask.msgs.is_empty() {
            welcome(app, ui, &p, body, ready);
        } else {
            log(app, ui, &p, body);
        }

        // ---- the prompt box
        let br = Rect::from_min_max(pos2(full.left() + PAD - 4.0, full.bottom() - box_h - 10.0), pos2(full.right() - PAD + 4.0, full.bottom() - 10.0));
        let focused = ctx.memory(|m| m.has_focus(in_id));
        ui.painter().rect_filled(br, w::r(14), if p.dark { mix(p.flyout, Color32::BLACK, 0.22) } else { Color32::WHITE });
        ui.painter().rect_stroke(br, w::r(14), Stroke::new(1.0, if focused { p.accent.gamma_multiply(0.55) } else { p.control_border }), StrokeKind::Inside);
        let tr = Rect::from_min_size(br.min + vec2(14.0, 13.0), vec2(br.width() - 28.0, text_h));
        // Enter sends; Shift+Enter is a new line
        let newline = egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter);
        let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(tr));
        tui.set_clip_rect(tr.expand2(vec2(2.0, 3.0)));
        egui::ScrollArea::vertical().id_salt("ask-in-s").stick_to_bottom(true).max_height(text_h).show(&mut tui, |ui| {
            let te = egui::TextEdit::multiline(&mut app.ask.input).id(in_id).frame(egui::Frame::NONE).font(font(15.0)).text_color(p.text).return_key(newline).desired_rows(1).desired_width(tr.width());
            ui.add(te.hint_text(egui::RichText::new("What did you eat, do, or need to remember?").color(p.text3).font(font(15.0))))
        });
        if std::mem::take(&mut app.ask.focus) {
            ctx.memory_mut(|m| m.request_focus(in_id));
        }
        let enter = focused && app.ask.picker.is_none() && ctx.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift);

        // send / stop
        let cy = br.bottom() - 23.0;
        let sr = Rect::from_center_size(pos2(br.right() - 24.0, cy), vec2(32.0, 32.0));
        let resp = ui.interact(sr, Id::new("ask-send"), Sense::click());
        let live = app.ask.busy || !app.ask.input.trim().is_empty();
        let col = if live { if resp.hovered() { mix(p.accent, p.text, 0.12) } else { p.accent } } else { p.control };
        ui.painter().circle_filled(sr.center(), 16.0, col);
        if !live {
            ui.painter().circle_stroke(sr.center(), 15.5, Stroke::new(1.0, p.control_border));
        }
        let ink = if live { p.on_accent } else { p.text3 };
        if app.ask.busy {
            ui.painter().rect_filled(Rect::from_center_size(sr.center(), vec2(10.0, 10.0)), w::r(2), ink);
        } else {
            ui.painter().text(sr.center(), Align2::CENTER_CENTER, UP, icon(14.0), ink);
        }
        let clicked = resp.on_hover_text(if app.ask.busy { "Stop" } else { "Send (Enter)" }).clicked();
        if app.ask.busy && clicked {
            stop(app);
        } else if clicked || enter {
            send(app, ctx);
            app.ask.focus = true;
        }

        // voice typing: Windows' own, it types into the focused box
        let mr = Rect::from_center_size(pos2(br.left() + 22.0, cy), vec2(30.0, 30.0));
        if cards::tool_button(ui, &p, mr, Id::new("ask-mic"), MIC, "Speak: Windows voice typing (Win+H)") {
            app.ask.focus = true;
            app.ask.mic = true;
        } else if std::mem::take(&mut app.ask.mic) && app.cli.shot.is_none() && !app.cli.demo {
            crate::sys::voice_typing();
        }

        pill(app, ui, &p, pos2(sr.left() - 10.0, cy));
    });
    picker(app, ctx, &p, content, pos2(x + wd - 10.0, bottom - 60.0));

    if ctx.input(|i| i.key_pressed(Key::Escape)) && app.menu.is_none() {
        if app.ask.picker.take().is_none() {
            app.ask.open = false;
            ctx.memory_mut(|m| m.surrender_focus(in_id));
        } else {
            app.ask.focus = true;
        }
    }
}

fn welcome(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, ready: bool) {
    let ctx = ui.ctx().clone();
    if !ready {
        let mut job = egui::text::LayoutJob::simple("This uses the Claude or ChatGPT plan you already have, through their own app. Install Claude Code or Codex, sign in once, then come back here.".into(), font(14.0), p.text2, r.width() - 12.0);
        job.wrap.max_rows = 3;
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(r.left() + 6.0, r.top() + 6.0), g, p.text2);
        if cards::button_at(ui, p, Rect::from_min_size(pos2(r.left() + 6.0, r.bottom() - 46.0), vec2(130.0, 32.0)), Id::new("ask-get"), "Open Apps", true, true) {
            app.set_page(Page::Apps);
            app.ask.open = false;
        }
        return;
    }
    let (mut x, mut y) = (r.left() + 4.0, r.top() + 4.0);
    for (i, t) in EXAMPLES.iter().enumerate() {
        let g = ui.painter().layout_no_wrap(t.to_string(), font(13.0), p.text2);
        let bw = g.size().x + 24.0;
        if x + bw > r.right() && x > r.left() + 4.0 {
            (x, y) = (r.left() + 4.0, y + 36.0);
        }
        if y + 30.0 > r.bottom() {
            break;
        }
        let br = Rect::from_min_size(pos2(x, y), vec2(bw, 30.0));
        let resp = ui.interact(br, Id::new(("ask-ex", i)), Sense::click());
        ui.painter().rect_filled(br, w::r(15), if resp.hovered() { p.control_hover } else { p.control });
        ui.painter().rect_stroke(br, w::r(15), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        ui.painter().galley(pos2(br.left() + 12.0, br.center().y - g.size().y / 2.0), g, if resp.hovered() { p.text } else { p.text2 });
        if resp.clicked() {
            app.ask.input = t.to_string();
            app.ask.focus = true;
            w::select_all(&ctx, Id::new("ask-in"), t);
        }
        x += bw + 8.0;
    }
}

fn log(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) {
    let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(r));
    lui.set_clip_rect(r.intersect(ui.clip_rect()));
    let mut undo = None;
    let mut go = None;
    let n = app.ask.msgs.len();
    let out = egui::ScrollArea::vertical().id_salt("ask-log").stick_to_bottom(true).auto_shrink([false, true]).max_height(r.height()).show(&mut lui, |ui| {
        let wd = r.width();
        for (i, m) in app.ask.msgs.iter().enumerate() {
            ui.add_space(if i == 0 { 2.0 } else { 10.0 });
            if m.me {
                let g = ui.painter().layout(m.text.clone(), font(14.0), p.text, wd * 0.78 - 24.0);
                let (row, _) = ui.allocate_exact_size(vec2(wd, g.size().y + 16.0), Sense::hover());
                let b = Rect::from_min_max(pos2(row.right() - g.size().x - 24.0 - 6.0, row.top()), pos2(row.right() - 6.0, row.bottom()));
                ui.painter().rect_filled(b, w::r(13), p.accent.gamma_multiply(if p.dark { 0.20 } else { 0.16 }));
                ui.painter().galley(b.min + vec2(12.0, 8.0), g, p.text);
                continue;
            }
            if !m.text.is_empty() {
                let col = if m.failed { p.text2 } else { p.text };
                let left = if m.failed { 24.0 } else { 0.0 };
                let g = ui.painter().layout(m.text.trim_end().to_string(), font(14.5), col, wd - 24.0 - left);
                let (row, _) = ui.allocate_exact_size(vec2(wd, g.size().y + 2.0), Sense::hover());
                if m.failed {
                    ui.painter().text(pos2(row.left() + 14.0, row.top() + 10.0), Align2::CENTER_CENTER, glyph::WARNING, icon(14.0), tone(p, EFFORTS[3].2));
                }
                ui.painter().galley(row.min + vec2(6.0 + left, 0.0), g, col);
            }
            for a in app.ai.acts.iter().filter(|a| m.acts.contains(&a.id)) {
                ui.add_space(6.0);
                let (row, _) = ui.allocate_exact_size(vec2(wd, 38.0), Sense::hover());
                let c = Rect::from_min_max(pos2(row.left() + 6.0, row.top()), pos2(row.right() - 6.0, row.bottom()));
                let resp = ui.interact(c, Id::new(("ask-act", a.id)), Sense::click());
                ui.painter().rect_filled(c, w::r(10), if resp.hovered() { p.control_hover } else { p.control });
                let k = if a.undone { 0.45 } else { 1.0 };
                let hue = a.page.hue();
                ui.painter().circle_filled(pos2(c.left() + 20.0, c.center().y), 12.0, hue.gamma_multiply(0.22 * k));
                ui.painter().text(pos2(c.left() + 20.0, c.center().y), Align2::CENTER_CENTER, a.page.glyph(), icon(12.0), hue.gamma_multiply(k));
                let room = c.width() - 40.0 - 84.0;
                let t = w::elide(ui.painter(), &a.text, font(13.5), room);
                ui.painter().text(pos2(c.left() + 40.0, c.center().y - 1.0), Align2::LEFT_CENTER, t, font(13.5), p.text.gamma_multiply(k));
                let ur = Rect::from_min_max(pos2(c.right() - 72.0, c.top() + 5.0), pos2(c.right() - 6.0, c.bottom() - 5.0));
                if a.undone {
                    ui.painter().text(ur.center(), Align2::CENTER_CENTER, "Undone", font(12.0), p.text3);
                } else if a.can_undo() {
                    let u = ui.interact(ur, Id::new(("ask-undo", a.id)), Sense::click());
                    if u.hovered() {
                        ui.painter().rect_filled(ur, w::r(7), p.hover);
                    }
                    ui.painter().text(ur.center(), Align2::CENTER_CENTER, "Undo", font(13.0), if u.hovered() { p.text } else { p.accent });
                    if u.clicked() {
                        undo = Some(a.id);
                    }
                }
                if resp.on_hover_text(format!("Open {}", a.page.title())).clicked() {
                    go = Some(a.page);
                }
            }
            if i + 1 == n && app.ask.busy {
                let (row, _) = ui.allocate_exact_size(vec2(wd, 26.0), Sense::hover());
                let t = app.now;
                for d in 0..3 {
                    let k = ((t * 4.5 - d as f64 * 0.7).sin() * 0.5 + 0.5) as f32;
                    ui.painter().circle_filled(pos2(row.left() + 12.0 + d as f32 * 10.0, row.center().y), 2.6, p.accent.gamma_multiply(0.3 + 0.7 * k));
                }
                let secs = (t - app.ask.since) as i64;
                if secs >= 4 {
                    ui.painter().text(pos2(row.left() + 44.0, row.center().y - 1.0), Align2::LEFT_CENTER, format!("{secs} s"), font(12.0), p.text3);
                }
            }
        }
        ui.add_space(6.0);
    });
    if (app.ask.log_h - out.content_size.y).abs() > 0.5 {
        app.ask.log_h = out.content_size.y;
        ui.ctx().request_repaint();
    }
    if let Some(id) = undo {
        if let Err(e) = crate::ai::undo(app, ui.ctx(), id) {
            app.toast(e);
        }
    }
    if let Some(pg) = go {
        app.set_page(pg);
    }
}

/// "[logo] Opus 5.6  Medium v", right-aligned at `right`.
fn pill(app: &mut App, ui: &mut Ui, p: &Palette, right: Pos2) {
    let m = current(app);
    let e = effort_of(app, &m);
    let eff = EFFORTS.iter().find(|x| x.0 == e);
    let name = m.name.trim_start_matches("Claude ").to_string();
    let ng = ui.painter().layout_no_wrap(name, font(13.0), p.text);
    let eg = eff.map(|x| ui.painter().layout_no_wrap(x.1.to_string(), semi(12.0), tone(p, x.2)));
    let ew = eg.as_ref().map_or(0.0, |g| g.size().x + 8.0);
    let pw = 30.0 + ng.size().x + ew + 26.0;
    let r = Rect::from_min_max(pos2(right.x - pw, right.y - 15.0), pos2(right.x, right.y + 15.0));
    let resp = ui.interact(r, Id::new("ask-pill"), Sense::click());
    let on = app.ask.picker.is_some();
    if on || resp.hovered() {
        ui.painter().rect_filled(r, w::r(9), p.control_hover);
    }
    draw_logo(app, ui, pos2(r.left() + 16.0, r.center().y), 14.0, m.provider, p);
    let nx = ng.size().x;
    ui.painter().galley(pos2(r.left() + 30.0, r.center().y - ng.size().y / 2.0), ng, p.text);
    if let Some(g) = eg {
        ui.painter().galley(pos2(r.left() + 38.0 + nx, r.center().y - g.size().y / 2.0), g, p.text);
    }
    ui.painter().text(pos2(r.right() - 13.0, r.center().y), Align2::CENTER_CENTER, glyph::CHEVRON_DOWN, icon(9.0), p.text3);
    if resp.on_hover_text("Model and how hard it thinks").clicked() {
        app.ask.picker = if on { None } else { Some(Picker { tab: 1 + (m.provider == Provider::ChatGpt) as usize, focus: true, ..Default::default() }) };
    }
}

fn fav_key(m: &Model) -> String {
    format!("{}:{}", m.provider.name(), m.id)
}

fn picker(app: &mut App, ctx: &egui::Context, p: &Palette, content: Rect, corner: Pos2) {
    let Some(mut pk) = app.ask.picker.take() else { return };
    let cur = current(app);
    let eff = effort_of(app, &cur);
    let all = models(app);
    let q = pk.query.trim().to_lowercase();
    let favs = app.s.ask.favs.clone();
    let of_tab: Vec<&Model> = all
        .iter()
        .filter(|m| if !q.is_empty() { m.name.to_lowercase().contains(&q) } else { match pk.tab { 0 => favs.contains(&fav_key(m)), 1 => m.provider == Provider::Claude, _ => m.provider == Provider::ChatGpt } })
        .collect();
    let hidden = if q.is_empty() && !pk.more && pk.tab != 0 { of_tab.iter().filter(|m| m.more).count() } else { 0 };
    let rows: Vec<&Model> = of_tab.iter().copied().filter(|m| hidden == 0 || !m.more).collect();

    const ROW: f32 = 36.0;
    let wd = (content.width() - 32.0).min(620.0);
    // as tall as the tab needs; searching doesn't resize it
    let n = match (q.is_empty(), pk.tab) {
        (true, _) => rows.len() + (hidden > 0) as usize,
        (_, 0) => 0,
        (_, t) => all.iter().filter(|m| (m.provider == Provider::ChatGpt) == (t == 2) && !m.more).count(),
    };
    let h = (64.0 + ROW * n as f32).max(70.0 + 36.0 * cur.efforts.len() as f32).clamp(190.0, 400.0).min(corner.y - content.top() - 8.0);
    let r = Rect::from_min_size(pos2((corner.x - wd).max(content.left() + 16.0), corner.y - h), vec2(wd, h));
    let side = 196.0;
    let mut close = false;
    let mut pick: Option<Model> = None;
    let res = egui::Area::new(Id::new("ask-picker")).order(egui::Order::Tooltip).fade_in(false).fixed_pos(r.min).show(ctx, |ui| {
        shadow(ui.painter(), r, 14, p.dark);
        ui.painter().rect_filled(r, w::r(14), p.flyout);
        ui.allocate_rect(r, Sense::click());
        // ---- rail: favorites, Claude, ChatGPT
        let rail = Rect::from_min_size(r.min, vec2(50.0, r.height()));
        ui.painter().rect_filled(rail, egui::CornerRadius { nw: 14, sw: 14, ne: 0, se: 0 }, mix(p.flyout, Color32::BLACK, if p.dark { 0.18 } else { 0.04 }));
        for i in 0..3 {
            let b = Rect::from_center_size(pos2(rail.center().x, rail.top() + 29.0 + i as f32 * 42.0), vec2(36.0, 36.0));
            let resp = ui.interact(b, Id::new(("ask-rail", i)), Sense::click());
            let on = q.is_empty() && pk.tab == i;
            if on || resp.hovered() {
                ui.painter().rect_filled(b, w::r(10), if on { p.control_hover } else { p.hover });
            }
            if on {
                ui.painter().rect_filled(Rect::from_min_size(pos2(rail.left(), b.center().y - 8.0), vec2(3.0, 16.0)), w::r(2), p.accent);
            }
            match i {
                0 => {
                    ui.painter().text(b.center(), Align2::CENTER_CENTER, glyph::STAR_FILL, icon(15.0), if on { p.text } else { p.text2 });
                }
                1 => draw_logo(app, ui, b.center(), 18.0, Provider::Claude, p),
                _ => draw_logo(app, ui, b.center(), 18.0, Provider::ChatGpt, p),
            }
            if resp.on_hover_text(["Favorites", "Claude", "ChatGPT"][i]).clicked() {
                pk.tab = i;
                pk.more = false;
                pk.query.clear();
            }
        }
        // ---- models
        let list = Rect::from_min_max(pos2(rail.right() + 8.0, r.top() + 8.0), pos2(r.right() - side, r.bottom() - 8.0));
        ui.painter().text(pos2(list.left() + 14.0, list.top() + 16.0), Align2::CENTER_CENTER, glyph::SEARCH, icon(13.0), p.text3);
        let sid = Id::new("ask-pick-q");
        let te = egui::TextEdit::singleline(&mut pk.query).id(sid).frame(egui::Frame::NONE).font(font(14.0)).text_color(p.text).vertical_align(egui::Align::Center).desired_width(list.width() - 40.0);
        ui.put(Rect::from_min_size(pos2(list.left() + 30.0, list.top()), vec2(list.width() - 40.0, 32.0)), te.hint_text(egui::RichText::new("Search models...").color(p.text3).font(font(14.0))));
        if std::mem::take(&mut pk.focus) {
            ctx.memory_mut(|m| m.request_focus(sid));
        }
        let lr = Rect::from_min_max(pos2(list.left(), list.top() + 40.0), list.max);
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(lr));
        lui.set_clip_rect(lr);
        egui::ScrollArea::vertical().id_salt("ask-models").auto_shrink([false, false]).show(&mut lui, |ui| {
            for (i, m) in rows.iter().enumerate() {
                let (row, resp) = ui.allocate_exact_size(vec2(lr.width() - 6.0, ROW), Sense::click());
                let on = m.provider == cur.provider && m.id == cur.id;
                if on || resp.hovered() {
                    ui.painter().rect_filled(row.shrink2(vec2(0.0, 1.0)), w::r(8), if on { p.control_hover } else { p.hover });
                }
                draw_logo(app, ui, pos2(row.left() + 17.0, row.center().y), 15.0, m.provider, p);
                let g = ui.painter().layout_no_wrap(w::elide(ui.painter(), &m.name, semi(13.5), row.width() - 120.0), semi(13.5), p.text);
                let gx = g.size().x;
                ui.painter().galley(pos2(row.left() + 34.0, row.center().y - g.size().y / 2.0 - 0.5), g, p.text);
                if on {
                    ui.painter().text(pos2(row.left() + 34.0 + gx + 16.0, row.center().y), Align2::CENTER_CENTER, glyph::CHECK, icon(11.0), p.accent);
                }
                if i < 9 {
                    ui.painter().text(pos2(row.right() - 10.0, row.center().y - 0.5), Align2::RIGHT_CENTER, format!("Ctrl+{}", i + 1), font(11.0), p.text3);
                }
                let key = fav_key(m);
                let fav = favs.contains(&key);
                let hot = ui.rect_contains_pointer(row);
                if fav || hot {
                    let sr = Rect::from_center_size(pos2(row.right() - 62.0, row.center().y), vec2(24.0, 24.0));
                    let s = ui.interact(sr, Id::new(("ask-fav", &key)), Sense::click());
                    ui.painter().text(sr.center(), Align2::CENTER_CENTER, if fav { glyph::STAR_FILL } else { glyph::STAR }, icon(12.0), if fav { tone(p, EFFORTS[3].2) } else { p.text3 });
                    if s.clicked() {
                        app.s.ask.favs.retain(|f| *f != key);
                        if !fav {
                            app.s.ask.favs.push(key);
                        }
                    }
                }
                let num = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].get(i).copied();
                if resp.clicked() || num.is_some_and(|k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, k))) {
                    pick = Some((*m).clone());
                }
            }
            if hidden > 0 {
                let (row, resp) = ui.allocate_exact_size(vec2(lr.width() - 6.0, 32.0), Sense::click());
                ui.painter().text(pos2(row.left() + 10.0, row.center().y), Align2::LEFT_CENTER, format!("Show {hidden} more"), font(13.0), if resp.hovered() { p.text } else { p.text2 });
                if resp.clicked() {
                    pk.more = true;
                }
            }
            if rows.is_empty() {
                let t = match pk.tab {
                    _ if !q.is_empty() => "No model matches",
                    0 => "Star a model to keep it here",
                    2 => "Install Codex and sign in to use ChatGPT",
                    _ => "Install Claude Code and sign in",
                };
                let (row, _) = ui.allocate_exact_size(vec2(lr.width(), 60.0), Sense::hover());
                ui.painter().text(pos2(row.left() + 10.0, row.center().y), Align2::LEFT_CENTER, t, font(13.0), p.text2);
            }
        });
        // ---- reasoning
        let rr = Rect::from_min_max(pos2(r.right() - side, r.top()), r.max);
        ui.painter().rect_filled(Rect::from_min_size(rr.min + vec2(0.0, 14.0), vec2(1.0, rr.height() - 28.0)), 0.0, p.divider);
        let x0 = rr.left() + 16.0;
        ui.painter().text(pos2(x0, r.top() + 24.0), Align2::LEFT_CENTER, "Reasoning", semi(13.5), p.text);
        ui.painter().text(pos2(x0, r.top() + 43.0), Align2::LEFT_CENTER, if cur.efforts.is_empty() { "This model has one speed" } else { "Low is plenty for logging" }, font(12.0), p.text2);
        let mut y = r.top() + 60.0;
        for (i, (id, name, col)) in EFFORTS.iter().enumerate().filter(|(_, e)| cur.efforts.iter().any(|x| x == e.0)) {
            let row = Rect::from_min_size(pos2(rr.left() + 8.0, y), vec2(side - 16.0, 34.0));
            let resp = ui.interact(row, Id::new(("ask-eff", *id)), Sense::click());
            let on = *id == eff;
            let c = tone(p, *col);
            if on {
                ui.painter().rect_filled(row, w::r(8), c.gamma_multiply(0.16));
            } else if resp.hovered() {
                ui.painter().rect_filled(row, w::r(8), p.hover);
            }
            bars(ui.painter(), p, pos2(row.left() + 9.0, row.center().y + 6.0), i, c);
            ui.painter().text(pos2(row.left() + 38.0, row.center().y - 0.5), Align2::LEFT_CENTER, *name, if on { semi(13.5) } else { font(13.5) }, if on { c } else { p.text });
            if on {
                ui.painter().text(pos2(row.right() - 14.0, row.center().y), Align2::CENTER_CENTER, glyph::CHECK, icon(11.0), c);
            }
            if resp.clicked() {
                app.s.ask.effort = id.to_string();
            }
            y += 36.0;
        }
        ui.painter().rect_stroke(r, w::r(14), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
    });
    if let Some(m) = pick {
        app.s.ask.provider = m.provider;
        app.s.ask.model = m.id;
    }
    // a click anywhere else closes it
    if pk.seen && ctx.input(|i| i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|at| !res.response.rect.contains(at))) {
        close = true;
        app.ask.focus = true;
    }
    pk.seen = true;
    if !close && app.ask.open {
        app.ask.picker = Some(pk);
    }
}

// ---------------------------------------------------------------- Settings, demo

/// What to paste in a terminal to give Claude Code these tools everywhere.
fn claude_command() -> String {
    let exe = std::env::current_exe().map(|e| e.display().to_string()).unwrap_or_default();
    format!("claude mcp add -s user kainztools -- \"{exe}\" --mcp")
}

pub fn settings(app: &mut App, ui: &mut Ui, wd: f32) {
    let p = app.pal.clone();
    let found = *app.ask.found.get_or_insert_with(|| [engine::find(Provider::Claude).is_some(), engine::find(Provider::ChatGpt).is_some()]);
    let sub = match found {
        [true, true] => "Ctrl+J, or Ctrl+Alt+A from anywhere. Uses your Claude Code or Codex sign-in",
        [true, false] => "Ctrl+J, or Ctrl+Alt+A from anywhere. Uses your Claude Code sign-in",
        [false, true] => "Ctrl+J, or Ctrl+Alt+A from anywhere. Uses your Codex (ChatGPT) sign-in",
        _ => "Needs Claude Code or Codex, signed in. Both are on the Apps page",
    };
    let r = cards::card(ui, &p, wd, glyph::EDIT, "Ask AI", sub, w::r(4));
    if cards::button_right(ui, &p, r, "ask-open", "Open", false) {
        open(app);
    }
    ui.add_space(4.0);
    let r = cards::card(ui, &p, wd, glyph::CODE, "Use it from other AI apps", "Claude Code, Codex and others can log and change things here. Everything can be undone", w::r(4));
    cards::toggle_right(ui, &p, r, "ask-outside", &mut app.s.ask.outside);
    if app.s.ask.outside {
        ui.add_space(4.0);
        let r = cards::card(ui, &p, wd, glyph::COPY, "Add it to Claude Code", "Paste this in a terminal once, then just tell Claude Code what you did", w::r(4));
        if cards::button_right(ui, &p, r, "ask-copy", "Copy command", false) {
            app.copy(&claude_command());
        }
    }
}

/// `--ask N` for screenshots: 1 empty, 2 a chat, 3 the picker, 4 an error, 5 waiting, 6 nothing installed.
pub fn demo(app: &mut App, ctx: &egui::Context, n: usize) {
    use serde_json::json;
    open(app);
    app.ask.found = Some([n != 6; 2]);
    let m = |provider, id: &str, name: &str, more| Model { provider, id: id.into(), name: name.into(), efforts: ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec(), more };
    if app.cli.demo {
        app.s.ask.models = [("opus", "Claude Opus 5.6", false), ("fable", "Claude Fable 5.2", false), ("sonnet", "Claude Sonnet 5.6", false), ("haiku", "Claude Haiku 5.5", false), ("claude-opus-5-5", "Claude Opus 5.5", true)].map(|(i, n, o)| m(Provider::Claude, i, n, o)).to_vec();
        app.ask.codex = [("a", "GPT 6.3 Astra"), ("b", "GPT 6.2 Sol")].map(|(i, n)| m(Provider::ChatGpt, i, n, false)).to_vec();
        app.s.ask.favs = vec!["Claude:sonnet".into()];
    }
    let say = |app: &mut App, me: bool, t: &str| app.ask.msgs.push(Msg { me, text: t.into(), ..Default::default() });
    match n {
        2 | 3 => {
            say(app, true, "had 2 eggs and toast for breakfast, then ran 3 miles in 28 min");
            say(app, false, "Nice start! Breakfast is in at about 235 calories, and the run burned roughly 340.");
            for (t, a) in [
                ("log_food", json!({ "items": [{ "name": "Eggs", "kcal": 72, "protein": 6.3, "carbs": 0.4, "fat": 4.8, "qty": 2, "meal": "breakfast" }, { "name": "Toast", "kcal": 91, "protein": 3, "carbs": 17, "fat": 1, "meal": "breakfast" }] })),
                ("log_workout", json!({ "cardio": { "kind": "Run", "minutes": 28, "distance": 3 }, "unit": "lb" })),
            ] {
                if let Ok((_, Some(id))) = crate::ai::call(app, ctx, crate::ai::IN_APP, t, &a) {
                    app.ask.did(id);
                }
            }
            say(app, true, "wake me at 7:30 on weekdays");
            say(app, false, "Done, 7:30 every weekday starting tomorrow.");
            if let Ok((_, Some(id))) = crate::ai::call(app, ctx, crate::ai::IN_APP, "set_alarm", &json!({ "when": "7:30 am every weekday", "name": "Wake up" })) {
                app.ask.did(id);
            }
            if n == 3 {
                app.ask.picker = Some(Picker { tab: 1, ..Default::default() });
            }
        }
        4 => {
            say(app, true, "log a banana");
            app.ask.msgs.push(Msg { text: "Claude isn't signed in. Open a terminal, run \"claude\" and sign in".into(), failed: true, ..Default::default() });
        }
        5 => {
            say(app, true, "log a banana");
            say(app, false, "");
            app.ask.busy = true;
        }
        _ => {}
    }
}
