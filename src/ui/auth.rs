//! Authenticator: two-factor codes (TOTP / HOTP / Steam Guard) in a card grid, like Proton Authenticator.
//! Click a card to copy its code (kept out of clipboard history), right-click for edit / QR / delete. Accounts
//! come from a QR code on screen, a picture, the clipboard, a typed setup key, or another app's export.
//! The engine and storage are `sys::otp`.

use super::cards;
use super::widgets::{self as w, MenuItem};
use crate::app::App;
use crate::sys::apps as ap;
use crate::sys::otp::{self, Algo, Entry, Kind};
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const CARD_W: f32 = 300.0;
const CARD_H: f32 = 112.0;
const GAP: f32 = 10.0;
/// the page's own glyph (Segoe Fluent "Permissions": a key on a lock)
pub const GLYPH: &str = "\u{E8D7}";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// codes show as dots until you point at a card
    pub hide_codes: bool,
}

#[derive(Default)]
pub struct State {
    pub search: String,
    form: Option<Form>,
    delete: Option<Entry>,
    qr: Option<(Entry, Option<egui::TextureHandle>)>,
    export: bool,
    /// a screen scan in flight; the thread fills the slot
    scan: Option<Arc<Mutex<Option<Vec<String>>>>>,
    /// (id, step) -> code, so HMACs run once per step, not every frame
    codes: HashMap<(u64, u64, String), String>,
    copied: Option<(u64, f64)>,
    pub(crate) tex: HashMap<&'static str, (egui::TextureHandle, usize)>,
}

#[derive(Clone)]
struct Form {
    /// None = adding
    id: Option<u64>,
    issuer: String,
    name: String,
    secret: String,
    kind: Kind,
    algo: Algo,
    digits: u32,
    period: f32,
    counter: f32,
    added: i64,
}

impl Form {
    fn new() -> Form {
        Form { id: None, issuer: String::new(), name: String::new(), secret: String::new(), kind: Kind::Totp, algo: Algo::Sha1, digits: 6, period: 30.0, counter: 0.0, added: 0 }
    }
    fn from(e: &Entry) -> Form {
        Form { id: Some(e.id), issuer: e.issuer.clone(), name: e.name.clone(), secret: e.secret.clone(), kind: e.kind, algo: e.algo, digits: e.digits, period: e.period as f32, counter: e.counter as f32, added: e.added }
    }
    fn entry(&self) -> Entry {
        Entry {
            id: self.id.unwrap_or(0),
            issuer: self.issuer.trim().to_string(),
            name: self.name.trim().to_string(),
            secret: otp::clean_secret(&self.secret),
            kind: self.kind,
            algo: self.algo,
            digits: if self.kind == Kind::Steam { 5 } else { self.digits },
            period: self.period.round() as u32,
            counter: self.counter.max(0.0) as u64,
            added: self.added,
        }
    }
}

pub fn tile_line(_app: &App) -> String {
    match otp::entries().len() {
        0 => "Two-factor codes".into(),
        1 => "1 account".into(),
        n => format!("{n} accounts"),
    }
}

fn now_s() -> (i64, f64) {
    let ms = crate::sys::now_ms();
    (ms / 1000, ms as f64 / 1000.0)
}

/// "123 456", "1234 5678"; Steam codes stay as they are.
pub(crate) fn pretty(code: &str) -> String {
    let n = code.chars().count();
    if n < 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return code.to_string();
    }
    let cut = n / 2;
    format!("{} {}", &code[..cut], &code[cut..])
}

pub(crate) fn dots(e: &Entry) -> String {
    let n = if e.kind == Kind::Steam { 5 } else { e.digits as usize };
    pretty(&"\u{2022}".repeat(n).chars().map(|_| '0').collect::<String>()).replace('0', "\u{2022}")
}

fn red(p: &Palette) -> Color32 {
    if p.dark { Color32::from_rgb(0xFF, 0x99, 0xA4) } else { Color32::from_rgb(0xC4, 0x2B, 0x1C) }
}

fn amber(p: &Palette) -> Color32 {
    if p.dark { Color32::from_rgb(0xFC, 0xC2, 0x5C) } else { Color32::from_rgb(0x9D, 0x5D, 0x00) }
}

/// The code showing now (unix seconds `t`).
pub(crate) fn current_code(st: &mut State, e: &Entry, t: i64) -> String {
    code(st, e, e.step(t))
}

fn code(st: &mut State, e: &Entry, step: u64) -> String {
    if st.codes.len() > 512 {
        st.codes.clear();
    }
    st.codes.entry((e.id, step, e.secret.clone())).or_insert_with(|| e.code_at(step).unwrap_or_else(|| "------".into())).clone()
}

/// The Apps catalog's icon for a service, when we have one (Discord, Steam, GitHub, ...).
fn icon_id(issuer: &str) -> Option<&'static str> {
    let s = issuer.trim().to_lowercase();
    const ALIAS: &[(&str, &str)] = &[
        ("github", "GitHub.cli"),
        ("discord", "Discord.Discord"),
        ("steam", "Valve.Steam"),
        ("valve", "Valve.Steam"),
        ("epic", "EpicGames.EpicGamesLauncher"),
        ("epic games", "EpicGames.EpicGamesLauncher"),
        ("epicgames", "EpicGames.EpicGamesLauncher"),
        ("ea", "ElectronicArts.EADesktop"),
        ("electronic arts", "ElectronicArts.EADesktop"),
        ("ubisoft", "Ubisoft.Connect"),
        ("gog", "GOG.Galaxy"),
        ("gog.com", "GOG.Galaxy"),
        ("battle.net", "Blizzard.BattleNet"),
        ("blizzard", "Blizzard.BattleNet"),
        ("slack", "SlackTechnologies.Slack"),
        ("zoom", "Zoom.Zoom"),
        ("telegram", "Telegram.TelegramDesktop"),
        ("signal", "OpenWhisperSystems.Signal"),
        ("spotify", "Spotify.Spotify"),
        ("figma", "Figma.Figma"),
        ("notion", "Notion.Notion"),
        ("dropbox", "Dropbox.Dropbox"),
        ("bitwarden", "Bitwarden.Bitwarden"),
        ("1password", "AgileBits.1Password"),
        ("proton", "Proton.ProtonVPN"),
        ("proton ag", "Proton.ProtonVPN"),
        ("proton mail", "Proton.ProtonVPN"),
        ("protonmail", "Proton.ProtonVPN"),
        ("proton vpn", "Proton.ProtonVPN"),
        ("obsidian", "Obsidian.Obsidian"),
    ];
    if let Some((_, id)) = ALIAS.iter().find(|(k, _)| *k == s) {
        return Some(id);
    }
    ap::CATALOG.iter().find(|d| d.name.to_lowercase() == s).map(|d| d.id)
}

fn tile_color(s: &str) -> Color32 {
    const COLS: [u32; 10] = [0x5B6CF0, 0x2E9E6B, 0xD9534F, 0xE58A2B, 0x8E5BD6, 0x1F8FBF, 0xC2477A, 0x4A9E3A, 0x6B7A8F, 0xB0862B];
    let h = s.to_lowercase().bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let c = COLS[(h % COLS.len() as u32) as usize];
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn letter_tile(ui: &Ui, p: &Palette, t: Rect, e: &Entry) {
    let col = tile_color(e.title());
    let rr = (t.width() * 0.27).round() as u8;
    ui.painter().rect_filled(t, w::r(rr), col);
    ui.painter().rect_filled(Rect::from_min_max(t.min, pos2(t.right(), t.center().y)), egui::CornerRadius { nw: rr, ne: rr, sw: 0, se: 0 }, Color32::from_white_alpha(14));
    ui.painter().rect_stroke(t, w::r(rr), Stroke::new(1.0, Color32::from_white_alpha(if p.dark { 22 } else { 0 })), StrokeKind::Inside);
    let l: String = e.title().chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "#".into());
    ui.painter().text(t.center(), Align2::CENTER_CENTER, l, semi(t.height() * 0.5), Color32::WHITE);
}

/// The service's icon (from the Apps catalog) or a coloured letter, at any size.
pub(crate) fn account_icon(ui: &Ui, p: &Palette, t: Rect, e: &Entry, tex: &mut HashMap<&'static str, (egui::TextureHandle, usize)>) {
    match icon_id(e.title()).and_then(|id| ap::icon(id).flatten().map(|i| (id, i))) {
        Some((id, i)) => super::apps::app_icon(ui, p, t, id, &i, tex),
        None => letter_tile(ui, p, t, e),
    }
}

fn matches(e: &Entry, q: &str) -> bool {
    q.is_empty() || e.issuer.to_lowercase().contains(q) || e.name.to_lowercase().contains(q)
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let live = app.cli.shot.is_none() && !app.cli.demo;
    ap::load_icons();
    let list = otp::entries();
    let sub = match list.len() {
        0 => String::new(),
        1 => "1 account".into(),
        n => format!("{n} accounts"),
    };
    let body = crate::app::page_title(ui, &p, content, "Authenticator", &sub);
    poll_scan(app);
    menu_picks(app, ui);
    take_drops(app, ui);
    // Ctrl+V anywhere on the page (outside a text box): add from the clipboard
    if live && app.auth.form.is_none() && !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)) || matches!(e, egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.command))) {
        paste(app);
    }

    // ---- toolbar: search on the left; hide, more and Add on the right
    let y = body.top();
    let add = Rect::from_min_size(pos2(body.right() - 96.0, y), vec2(96.0, 32.0));
    let more = Rect::from_min_size(pos2(add.left() - 8.0 - 32.0, y), vec2(32.0, 32.0));
    let eye = Rect::from_min_size(pos2(more.left() - 4.0 - 32.0, y), vec2(32.0, 32.0));
    let sr = Rect::from_min_size(pos2(body.left(), y), vec2((eye.left() - body.left() - 16.0).min(320.0), 32.0));
    if !list.is_empty() {
        w::text_box(ui, &p, sr, Id::new("auth-search"), &mut app.auth.search, "Search accounts", Some(glyph::SEARCH));
    }
    let hide = app.s.auth.hide_codes;
    if !list.is_empty() && cards::tool_button(ui, &p, eye, Id::new("auth-eye"), if hide { "\u{E890}" } else { "\u{ED1A}" }, if hide { "Show codes" } else { "Hide codes until you point at them" }) {
        app.s.auth.hide_codes = !hide;
    }
    if cards::tool_button(ui, &p, more, Id::new("auth-more"), glyph::MORE, "Import and export") {
        let items = vec![
            MenuItem::act("auth:import", "Import from another app\u{2026}", glyph::IMPORT),
            MenuItem::act_if("auth:export", "Export all accounts\u{2026}", "\u{EDE1}", !list.is_empty()),
        ];
        app.open_menu(ui.ctx(), more.left_bottom() + vec2(-160.0, 4.0), items);
    }
    if cards::icon_text_button(ui, &p, add, Id::new("auth-add"), glyph::ADD, "Add", true) {
        app.open_menu(ui.ctx(), add.left_bottom() + vec2(-150.0, 4.0), add_items());
    }

    // ---- footer
    let scanning = app.auth.scan.is_some();
    let foot = if scanning { "Looking for a QR code on your screens\u{2026}" } else { "Encrypted for your Windows account and kept on this PC. Copied codes stay out of clipboard history." };
    ui.painter().text(pos2(body.left(), body.bottom() - 8.0), Align2::LEFT_CENTER, foot, font(12.0), p.text3);

    let mut top = y + 48.0;
    if otp::unreadable() {
        let r = Rect::from_min_size(pos2(body.left(), top), vec2(body.width(), 52.0));
        ui.painter().rect_filled(r, w::r(8), amber(&p).gamma_multiply(0.14));
        ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, amber(&p).gamma_multiply(0.5)), StrokeKind::Inside);
        ui.painter().text(pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, glyph::WARNING, icon(16.0), amber(&p));
        ui.painter().text(pos2(r.left() + 44.0, r.top() + 17.0), Align2::LEFT_CENTER, "Saved accounts can't be opened here", semi(13.0), p.text);
        ui.painter().text(pos2(r.left() + 44.0, r.top() + 35.0), Align2::LEFT_CENTER, "They were encrypted by another Windows account or PC. The file is kept; adding an account moves it aside.", font(12.0), p.text2);
        top += 64.0;
    }

    let grid = Rect::from_min_max(pos2(body.left(), top), pos2(body.right(), body.bottom() - 26.0 - 20.0));
    if list.is_empty() {
        empty(app, ui, &p, grid, live);
    } else {
        let q = app.auth.search.trim().to_lowercase();
        let shown: Vec<&Entry> = list.iter().filter(|e| matches(e, &q)).collect();
        if shown.is_empty() {
            let c = pos2(grid.center().x, grid.top() + 120.0);
            ui.painter().text(c, Align2::CENTER_CENTER, "No matches", semi(16.0), p.text);
            ui.painter().text(c + vec2(0.0, 24.0), Align2::CENTER_CENTER, "Search looks at the service and account names.", font(13.0), p.text2);
        } else {
            let cols = (((grid.width() + GAP) / (CARD_W + GAP)).floor() as usize).max(1);
            let cw = (grid.width() - GAP * (cols - 1) as f32) / cols as f32;
            let total = shown.len().div_ceil(cols) as f32 * (CARD_H + GAP);
            let (t, tf) = now_s();
            let now = app.now;
            let mut clicked: Option<Entry> = None;
            let mut menu: Option<(Entry, egui::Pos2)> = None;
            let mut next: Option<u64> = None;
            let st = &mut app.auth;
            super::scroll_body(ui, grid, "auth-grid", total, |ui, r| {
                let vis = ui.clip_rect();
                for (i, e) in shown.iter().enumerate() {
                    let cr = Rect::from_min_size(pos2(r.left() + (i % cols) as f32 * (cw + GAP), r.top() + (i / cols) as f32 * (CARD_H + GAP)), vec2(cw, CARD_H));
                    if !cr.intersects(vis) {
                        continue;
                    }
                    match card(ui, &p, cr, e, st, t, tf, now, hide) {
                        Some(0) => clicked = Some((*e).clone()),
                        Some(1) => menu = Some(((*e).clone(), ui.ctx().pointer_latest_pos().unwrap_or(cr.center()))),
                        Some(2) => next = Some(e.id),
                        _ => {}
                    }
                }
            });
            if let Some(e) = clicked {
                copy_code(app, &e, 0);
            }
            if let Some(id) = next {
                if let Err(e) = otp::next_counter(id) {
                    app.toast(e);
                }
            }
            if let Some((e, at)) = menu {
                let id = e.id;
                let s = |k: &str| w::sid(format!("auth:{k}:{id}"));
                let mut items = vec![w::menu_caption(e.title()), MenuItem::act(s("copy"), "Copy code", glyph::COPY)];
                if e.kind != Kind::Hotp {
                    items.push(MenuItem::act(s("copynext"), "Copy the next code", glyph::COPY));
                }
                items.push(MenuItem::Sep);
                items.push(MenuItem::act(s("edit"), "Edit", glyph::EDIT));
                items.push(MenuItem::act(s("qr"), "Show QR code", "\u{ED14}"));
                items.push(MenuItem::act_if(s("up"), "Move up", glyph::CHEVRON_UP, list.first().map(|f| f.id) != Some(id) && q.is_empty()));
                items.push(MenuItem::act_if(s("down"), "Move down", glyph::CHEVRON_DOWN, list.last().map(|f| f.id) != Some(id) && q.is_empty()));
                items.push(MenuItem::Sep);
                items.push(MenuItem::act(s("del"), "Delete", glyph::DELETE));
                app.open_menu(ui.ctx(), at, items);
            }
        }
    }

    form_dialog(app, ui, &p);
    delete_dialog(app, ui, &p);
    qr_dialog(app, ui, &p);
    export_dialog(app, ui, &p);
}

fn add_items() -> Vec<MenuItem> {
    vec![
        MenuItem::act("auth:scan", "Scan a QR code on screen", "\u{ED14}"),
        MenuItem::act("auth:image", "Open a QR code picture\u{2026}", "\u{EB9F}"),
        MenuItem::act("auth:paste", "Paste a link or QR picture", "\u{E77F}"),
        MenuItem::act("auth:manual", "Enter a setup key", "\u{E765}"),
        MenuItem::Sep,
        MenuItem::act("auth:import", "Import from another app\u{2026}", glyph::IMPORT),
    ]
}

/// One account card. Some(0) = clicked (copy), Some(1) = right-clicked, Some(2) = HOTP "next code".
#[allow(clippy::too_many_arguments)]
fn card(ui: &mut Ui, p: &Palette, r: Rect, e: &Entry, st: &mut State, t: i64, tf: f64, now: f64, hide: bool) -> Option<u8> {
    let resp = ui.interact(r, Id::new("auth-card").with(e.id), Sense::click());
    let hov = resp.hovered();
    ui.painter().rect_filled(r, w::r(8), p.card);
    if hov {
        ui.painter().rect_filled(r.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.7));
    }
    ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);

    // icon + names
    let ic = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 16.0), vec2(36.0, 36.0));
    account_icon(ui, p, ic, e, &mut st.tex);
    let x = ic.right() + 12.0;
    let room = r.right() - 64.0 - x;
    super::setup::elided(ui, pos2(x, r.top() + 25.0), e.title(), semi(14.0), p.text, room);
    let acct = if e.issuer.is_empty() { "" } else { e.name.as_str() };
    if !acct.is_empty() {
        super::setup::elided(ui, pos2(x, r.top() + 44.0), acct, font(12.0), p.text2, room);
    }

    // countdown ring (time based) or "next" button (counter based)
    let rc = pos2(r.right() - 32.0, r.top() + 34.0);
    let mut out = None;
    if e.kind == Kind::Hotp {
        let br = Rect::from_center_size(rc, vec2(32.0, 32.0));
        if cards::tool_button(ui, p, br, Id::new("auth-next").with(e.id), glyph::RESTART, "Use the next code") {
            out = Some(2);
        }
    } else {
        let per = e.period() as f64;
        let left = per - tf.rem_euclid(per);
        let frac = (left / per) as f32;
        let col = if left <= 5.0 { red(p) } else if left <= 10.0 { amber(p) } else { p.accent };
        cards::ring(ui.painter(), rc, 13.0, 3.0, frac, p.g(if p.dark { 0x3A } else { 0xE0 }), col);
        ui.painter().text(rc, Align2::CENTER_CENTER, format!("{}", left.ceil() as i64), semi(11.0), if left <= 5.0 { col } else { p.text2 });
    }

    // the code, big; the next one small on the right
    let step = e.step(t);
    let cur = code(st, e, step);
    let reveal = !hide || hov;
    let urgent = e.kind != Kind::Hotp && (e.period() as f64 - tf.rem_euclid(e.period() as f64)) <= 5.0;
    let ccol = if urgent && reveal { red(p) } else { p.text };
    let ctext = if reveal { pretty(&cur) } else { dots(e) };
    ui.painter().text(pos2(r.left() + 16.0, r.bottom() - 26.0), Align2::LEFT_CENTER, ctext, semi(26.0), ccol);
    let just = st.copied.is_some_and(|(id, at)| id == e.id && now - at < 1.4);
    if just {
        let g = ui.painter().layout_no_wrap("Copied".into(), semi(11.0), p.accent_text);
        let cr = Rect::from_min_size(pos2(r.right() - 16.0 - g.size().x - 16.0, r.bottom() - 26.0 - 10.0), vec2(g.size().x + 16.0, 20.0));
        ui.painter().rect_filled(cr, w::r(10), p.accent.gamma_multiply(0.16));
        ui.painter().galley(pos2(cr.left() + 8.0, cr.center().y - g.size().y / 2.0), g, p.accent_text);
    } else if e.kind == Kind::Hotp {
        ui.painter().text(pos2(r.right() - 16.0, r.bottom() - 26.0), Align2::RIGHT_CENTER, format!("#{}", e.counter), font(12.0), p.text3);
    } else if reveal {
        let nx = code(st, e, step + 1);
        let ng = ui.painter().layout_no_wrap(pretty(&nx), semi(13.0), p.text2);
        let nw = ng.size().x;
        ui.painter().galley(pos2(r.right() - 16.0 - nw, r.bottom() - 26.0 - ng.size().y / 2.0), ng, p.text2);
        ui.painter().text(pos2(r.right() - 16.0 - nw - 6.0, r.bottom() - 26.0 + 1.0), Align2::RIGHT_CENTER, "Next", font(11.0), p.text3);
    }

    if hov && !just {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() && out.is_none() {
        out = Some(0);
    }
    if resp.secondary_clicked() {
        out = Some(1);
    }
    out
}

pub(crate) fn copy_code(app: &mut App, e: &Entry, ahead: u64) {
    let (t, _) = now_s();
    let c = code(&mut app.auth, e, e.step(t) + ahead);
    let live = app.cli.shot.is_none() && !app.cli.demo;
    if live && !crate::sys::copy_private(&c) {
        app.toast("Couldn't reach the clipboard");
        return;
    }
    app.auth.copied = Some((e.id, app.now));
    app.toast(format!("Copied the {} code{}", e.title(), if ahead > 0 { " that comes next" } else { "" }));
}

fn menu_picks(app: &mut App, ui: &Ui) {
    let Some(pick) = app.take_pick("auth:") else { return };
    let live = app.cli.shot.is_none() && !app.cli.demo;
    match pick {
        "auth:scan" => start_scan(app, ui),
        "auth:image" | "auth:import" => {
            if !live {
                return;
            }
            let f = rfd::FileDialog::new()
                .set_title(if pick == "auth:image" { "Open a QR code picture" } else { "Import accounts" })
                .add_filter("QR pictures and exports", &["png", "jpg", "jpeg", "bmp", "gif", "webp", "txt", "json", "csv", "2fas", "aegis"])
                .pick_file();
            if let Some(f) = f {
                import_file(app, &f);
            }
        }
        "auth:paste" => paste(app),
        "auth:manual" => app.auth.form = Some(Form::new()),
        "auth:export" => app.auth.export = true,
        _ => {
            let Some((what, id)) = pick.strip_prefix("auth:").and_then(|s| s.split_once(':')) else { return };
            let Some(e) = id.parse::<u64>().ok().and_then(|id| otp::entries().into_iter().find(|e| e.id == id)) else { return };
            match what {
                "copy" => copy_code(app, &e, 0),
                "copynext" => copy_code(app, &e, 1),
                "edit" => app.auth.form = Some(Form::from(&e)),
                "qr" => app.auth.qr = Some((e, None)),
                "up" | "down" => {
                    if let Err(err) = otp::shift(e.id, if what == "up" { -1 } else { 1 }) {
                        app.toast(err);
                    }
                }
                "del" => app.auth.delete = Some(e),
                _ => {}
            }
        }
    }
}

/// Add what was found and say how it went.
fn add_found(app: &mut App, found: Result<Vec<Entry>, String>) {
    match found.and_then(otp::add) {
        Ok((0, d)) if d > 0 => app.toast(if d == 1 { "That account is already here".to_string() } else { format!("All {d} accounts are already here") }),
        Ok((a, d)) => {
            let names: Vec<String> = otp::entries().iter().rev().take(a).map(|e| e.title().to_string()).collect();
            let what = if a == 1 { format!("Added {}", names.first().cloned().unwrap_or_default()) } else { format!("Added {a} accounts") };
            app.toast(if d > 0 { format!("{what} ({d} already here)") } else { what });
        }
        Err(e) => app.toast(e),
    }
}

fn start_scan(app: &mut App, ui: &Ui) {
    if app.auth.scan.is_some() {
        return;
    }
    if app.cli.shot.is_some() || app.cli.demo {
        return;
    }
    let slot = Arc::new(Mutex::new(None));
    app.auth.scan = Some(slot.clone());
    let ctx = ui.ctx().clone();
    std::thread::Builder::new()
        .name("qr-scan".into())
        .spawn(move || {
            let found = otp::scan_screen();
            *slot.lock().unwrap() = Some(found);
            ctx.request_repaint();
        })
        .ok();
    ui.ctx().request_repaint();
}

fn poll_scan(app: &mut App) {
    let Some(slot) = app.auth.scan.clone() else { return };
    let Some(found) = slot.lock().unwrap().take() else { return };
    app.auth.scan = None;
    if found.is_empty() {
        app.toast("No QR code on screen. Open the site's QR code where it's fully visible, then scan again");
        return;
    }
    let text = found.join("\n");
    add_found(app, otp::parse_any(&text).map_err(|_| "Found a QR code, but it isn't a two-factor setup code".to_string()));
}

fn paste(app: &mut App) {
    use crate::sys::clipwatch::Clip;
    match crate::sys::clipwatch::read_now() {
        Some(Clip::Text(t)) => add_found(app, otp::parse_any(&t).map_err(|_| "The clipboard has no otpauth:// link or setup QR code".to_string())),
        Some(Clip::Image { w, h, rgba }) => qr_image(app, w, h, &rgba),
        Some(Clip::Files(f)) => {
            if let Some(p) = f.first() {
                import_file(app, std::path::Path::new(p));
            }
        }
        None => app.toast("The clipboard is empty"),
    }
}

fn qr_image(app: &mut App, w: usize, h: usize, rgba: &[u8]) {
    let found = otp::qr_from_rgba(w, h, rgba);
    if found.is_empty() {
        app.toast("No QR code in that picture");
        return;
    }
    add_found(app, otp::parse_any(&found.join("\n")).map_err(|_| "That QR code isn't a two-factor setup code".to_string()));
}

fn import_file(app: &mut App, f: &std::path::Path) {
    let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff"].contains(&ext.as_str()) {
        match crate::sys::image::decode(f, 4096) {
            Ok((w, h, px)) => qr_image(app, w, h, &px),
            Err(e) => app.toast(format!("Couldn't open the picture: {e}")),
        }
        return;
    }
    if std::fs::metadata(f).map(|m| m.len()).unwrap_or(0) > 20 << 20 {
        app.toast("That file is too big to be an authenticator export");
        return;
    }
    match std::fs::read(f) {
        Ok(b) => add_found(app, otp::parse_any(&String::from_utf8_lossy(&b))),
        Err(e) => app.toast(format!("Couldn't read the file: {e}")),
    }
}

fn take_drops(app: &mut App, ui: &Ui) {
    if app.cli.shot.is_some() || app.cli.demo {
        return;
    }
    let files: Vec<std::path::PathBuf> = ui.ctx().input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect();
    for f in files {
        import_file(app, &f);
    }
}

fn empty(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, live: bool) {
    let c = pos2(r.center().x, r.top() + (r.height() * 0.26).min(130.0));
    ui.painter().circle_filled(c, 40.0, p.accent.gamma_multiply(if p.dark { 0.16 } else { 0.10 }));
    ui.painter().text(c, Align2::CENTER_CENTER, GLYPH, icon(32.0), p.accent_text);
    ui.painter().text(c + vec2(0.0, 66.0), Align2::CENTER_CENTER, "Add your first account", semi(18.0), p.text);
    ui.painter().text(c + vec2(0.0, 92.0), Align2::CENTER_CENTER, "Turn on two-factor sign-in on a site, then scan the QR code it shows or type its setup key.", font(13.0), p.text2);
    let bw = 200.0;
    let y = c.y + 130.0;
    let b1 = Rect::from_min_size(pos2(c.x - bw * 1.5 - 8.0, y), vec2(bw, 34.0));
    let b2 = b1.translate(vec2(bw + 8.0, 0.0));
    let b3 = b2.translate(vec2(bw + 8.0, 0.0));
    if cards::icon_text_button(ui, p, b1, Id::new("auth-e-scan"), "\u{ED14}", "Scan QR on screen", true) && live {
        start_scan(app, ui);
    }
    if cards::icon_text_button(ui, p, b2, Id::new("auth-e-key"), "\u{E765}", "Enter a setup key", false) {
        app.auth.form = Some(Form::new());
    }
    if cards::icon_text_button(ui, p, b3, Id::new("auth-e-imp"), glyph::IMPORT, "Import from an app", false) && live {
        app.menu_pick = Some("auth:import");
    }
    // where people usually come from
    let tip = Rect::from_center_size(pos2(c.x, y + 100.0), vec2((bw * 3.0 + 16.0).min(r.width()), 80.0));
    cards::paint_card(ui, p, tip, w::r(8));
    ui.painter().text(pos2(tip.left() + 20.0, tip.top() + 22.0), Align2::LEFT_CENTER, "Moving from another app?", semi(13.0), p.text);
    for (i, line) in ["Import an export from Proton Authenticator, Aegis, 2FAS or Bitwarden (without a password),", "or scan the transfer QR code from Google Authenticator."].iter().enumerate() {
        ui.painter().text(pos2(tip.left() + 20.0, tip.top() + 42.0 + i as f32 * 17.0), Align2::LEFT_CENTER, *line, font(12.0), p.text2);
    }
}

// ---------------------------------------------------------------- dialogs

fn label(ui: &mut Ui, p: &Palette, x: f32, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    ui.painter().text(pos2(x, r.center().y + 2.0), Align2::LEFT_CENTER, text, font(13.0), p.text2);
}

fn form_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut f) = app.auth.form.clone() else { return };
    let title = if f.id.is_some() { "Edit account" } else { "Add an account" };
    let e = f.entry();
    let problem = otp::check(&e).err();
    let typed = !f.secret.trim().is_empty();
    let pick = w::dialog(ui.ctx(), p, title, 480.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 432.0;
        let row = |ui: &mut Ui, h: f32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            Rect::from_min_size(pos2(x0, r.top()), vec2(fw, h))
        };
        label(ui, p, x0, "Service");
        let r = row(ui, 32.0);
        w::text_box(ui, p, r, Id::new("auth-f-issuer"), &mut f.issuer, "GitHub, Discord, your bank\u{2026}", None);
        ui.add_space(10.0);
        label(ui, p, x0, "Account");
        let r = row(ui, 32.0);
        w::text_box(ui, p, r, Id::new("auth-f-name"), &mut f.name, "you@example.com", None);
        ui.add_space(10.0);
        label(ui, p, x0, "Setup key");
        let r = row(ui, 32.0);
        w::text_box(ui, p, r, Id::new("auth-f-secret"), &mut f.secret, "The letters and numbers the site shows under its QR code", None);
        let r = row(ui, 22.0);
        if let (true, Some(msg)) = (typed, &problem) {
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, msg, font(12.0), red(p));
        }
        ui.add_space(6.0);

        // the rarely changed bits, compact
        let r = row(ui, 32.0);
        let kinds = ["Time-based", "Counter", "Steam"];
        let ki = match f.kind {
            Kind::Totp => 0,
            Kind::Hotp => 1,
            Kind::Steam => 2,
        };
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Type", font(13.0), p.text2);
        let seg = Rect::from_min_size(pos2(r.left() + 96.0, r.top()), vec2(r.width() - 96.0, 32.0));
        if let Some(i) = cards::segmented(ui, p, seg, Id::new("auth-f-kind"), &kinds, ki) {
            f.kind = [Kind::Totp, Kind::Hotp, Kind::Steam][i];
        }
        ui.add_space(8.0);
        if f.kind != Kind::Steam {
            let r = row(ui, 32.0);
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Digits", font(13.0), p.text2);
            let seg = Rect::from_min_size(pos2(r.left() + 96.0, r.top()), vec2(120.0, 32.0));
            if let Some(i) = cards::segmented(ui, p, seg, Id::new("auth-f-digits"), &["6", "8"], if f.digits == 8 { 1 } else { 0 }) {
                f.digits = if i == 1 { 8 } else { 6 };
            }
            let (lab, v, step, min, max, unit) = if f.kind == Kind::Hotp { ("Counter", &mut f.counter, 1.0, 0.0, 1e9, "") } else { ("Every", &mut f.period, 15.0, 15.0, 120.0, "s") };
            ui.painter().text(pos2(r.left() + 240.0, r.center().y), Align2::LEFT_CENTER, lab, font(13.0), p.text2);
            w::stepper(ui, p, Rect::from_min_size(pos2(r.right() - 130.0, r.top()), vec2(130.0, 32.0)), Id::new("auth-f-num"), v, step, min, max, unit);
            ui.add_space(8.0);
            let r = row(ui, 32.0);
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Algorithm", font(13.0), p.text2);
            let seg = Rect::from_min_size(pos2(r.left() + 96.0, r.top()), vec2(r.width() - 96.0, 32.0));
            let ai = Algo::ALL.iter().position(|a| *a == f.algo).unwrap_or(0);
            if let Some(i) = cards::segmented(ui, p, seg, Id::new("auth-f-algo"), &["SHA-1", "SHA-256", "SHA-512"], ai) {
                f.algo = Algo::ALL[i];
            }
        }
        let r = row(ui, 34.0);
        ui.painter().text(pos2(r.left(), r.center().y + 4.0), Align2::LEFT_CENTER, "Most sites use Time-based, 6 digits, every 30 s and SHA-1.", font(12.0), p.text3);
        ui.add_space(12.0);
        w::dialog_buttons(ui, p, &[(if f.id.is_some() { "Save" } else { "Add" }, true), ("Cancel", false)], problem.is_none())
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && problem.is_none();
    match pick {
        Some(0) => save_form(app, &f),
        None if enter => save_form(app, &f),
        Some(_) => app.auth.form = None,
        None if esc => app.auth.form = None,
        None => app.auth.form = Some(f),
    }
}

fn save_form(app: &mut App, f: &Form) {
    let e = f.entry();
    let r = if f.id.is_some() { otp::update(e.clone()).map(|_| (1, 0)) } else { otp::add(vec![e.clone()]) };
    match r {
        Ok((0, _)) => app.toast("That account is already here"),
        Ok(_) => app.toast(if f.id.is_some() { format!("Saved {}", e.title()) } else { format!("Added {}", e.title()) }),
        Err(err) => {
            app.toast(err);
            return;
        }
    }
    app.auth.form = None;
}

fn delete_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(e) = app.auth.delete.clone() else { return };
    let pick = w::dialog(ui.ctx(), p, &format!("Delete {}?", e.title()), 440.0, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(392.0);
                ui.label(
                    egui::RichText::new("You won't get codes for this account here any more. Before you delete it, turn two-factor off on the site or make sure you have its backup codes.")
                        .font(font(13.0))
                        .color(p.text2),
                );
            });
        });
        ui.add_space(20.0);
        w::dialog_buttons(ui, p, &[("Delete", true), ("Cancel", false)], true)
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match pick {
        Some(0) => {
            match otp::remove(e.id) {
                Ok(()) => app.toast(format!("Deleted {}", e.title())),
                Err(err) => app.toast(err),
            }
            app.auth.delete = None;
        }
        Some(_) => app.auth.delete = None,
        None if esc => app.auth.delete = None,
        None => {}
    }
}

fn qr_texture(ctx: &egui::Context, text: &str) -> Option<egui::TextureHandle> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let n = code.width();
    let colors = code.to_colors();
    let (scale, quiet) = (6usize, 3usize);
    let side = (n + quiet * 2) * scale;
    let mut px = vec![255u8; side * side * 4];
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                for yy in 0..scale {
                    let row = ((y + quiet) * scale + yy) * side;
                    for xx in 0..scale {
                        let i = (row + (x + quiet) * scale + xx) * 4;
                        px[i..i + 3].copy_from_slice(&[0x11, 0x11, 0x11]);
                    }
                }
            }
        }
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([side, side], &px);
    Some(ctx.load_texture("auth-qr", img, egui::TextureOptions::NEAREST))
}

fn qr_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some((e, tex)) = app.auth.qr.take() else { return };
    let tex = tex.or_else(|| qr_texture(ui.ctx(), &e.uri()));
    let pick = w::dialog(ui.ctx(), p, &format!("{} QR code", e.title()), 420.0, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 252.0), Sense::hover());
        let q = Rect::from_center_size(pos2(r.center().x, r.top() + 122.0), vec2(240.0, 240.0));
        ui.painter().rect_filled(q, w::r(8), Color32::WHITE);
        if let Some(t) = &tex {
            ui.painter().image(t.id(), q.shrink(6.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(372.0);
                ui.label(egui::RichText::new("Scan it with another authenticator app to move this account there. Anyone who sees it can make your codes, so close it when you're done.").font(font(13.0)).color(p.text2));
            });
        });
        ui.add_space(20.0);
        w::dialog_buttons(ui, p, &[("Copy link", false), ("Done", true)], true)
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match pick {
        Some(0) => {
            if app.cli.shot.is_none() && !app.cli.demo {
                crate::sys::copy_private(&e.uri());
            }
            app.toast("Copied the setup link");
            app.auth.qr = Some((e, tex));
        }
        Some(_) => {}
        None if esc => {}
        None => app.auth.qr = Some((e, tex)),
    }
}

fn export_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    if !app.auth.export {
        return;
    }
    let n = otp::entries().len();
    let pick = w::dialog(ui.ctx(), p, &format!("Export {n} account{}?", if n == 1 { "" } else { "s" }), 460.0, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(412.0);
                ui.label(egui::RichText::new("This saves a text file of otpauth:// links that Proton Authenticator, Aegis, 2FAS, Bitwarden and KainzTools can import.").font(font(13.0)).color(p.text2));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("It isn't encrypted: anyone with the file can make your codes. Keep it somewhere safe and delete it when you're done.").font(semi(13.0)).color(p.text));
            });
        });
        ui.add_space(20.0);
        w::dialog_buttons(ui, p, &[("Export\u{2026}", true), ("Cancel", false)], n > 0)
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match pick {
        Some(0) => {
            app.auth.export = false;
            if app.cli.shot.is_some() || app.cli.demo {
                return;
            }
            let Some(f) = rfd::FileDialog::new().set_file_name("kainztools-2fa-export.txt").add_filter("Text", &["txt"]).save_file() else { return };
            let text: String = otp::entries().iter().map(|e| e.uri() + "\r\n").collect();
            match std::fs::write(&f, text) {
                Ok(()) => app.toast(format!("Exported {n} accounts")),
                Err(e) => app.toast(format!("Couldn't save: {e}")),
            }
        }
        Some(_) => app.auth.export = false,
        None if esc => app.auth.export = false,
        None => {}
    }
}

/// Screenshots: made-up accounts. Tab 1 opens the add dialog, 2 shows the empty page, 3 hides codes and shows a QR.
pub fn demo(app: &mut App, tab: usize) {
    if tab == 2 {
        otp::demo_empty();
        return;
    }
    otp::demo_seed();
    if tab == 3 {
        app.s.auth.hide_codes = true;
        app.auth.qr = otp::entries().into_iter().next().map(|e| (e, None));
    }
    if tab == 1 {
        let mut f = Form::new();
        f.issuer = "Example".into();
        f.name = "you@example.com".into();
        f.secret = "JBSW Y3DP EHPK 3PXP".into();
        app.auth.form = Some(f);
    }
}
