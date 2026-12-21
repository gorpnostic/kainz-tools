//! Find: every file on the PC, as you type. Two engines: KainzTools' own index (sys::fileindex, built in the
//! background, nothing to install) or voidtools Everything's when it's running (instant and always current).
//! One search box, Name | Path | Size | Date modified, sortable headers, the real Windows file-type icons, a
//! status bar. The list is virtual: pages of 200 rows load as you scroll.
//! With an empty box it shows what changed lately in Desktop/Documents/Downloads/Pictures/Videos/Music.

use super::widgets as w;
use crate::app::App;
use crate::sys::everything::{self as ev, Row, SortBy};
use crate::sys::fileindex as fx;
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::text::{LayoutJob, TextFormat};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const PAGE: u32 = 200;
/// past this the scroll range gets too long to be useful (and f32 pixel offsets get coarse)
const MAX_ROWS: u32 = 100_000;
const ROW_H: f32 = 30.0;
const HEAD_H: f32 = 34.0;

/// (chip label, Everything search macro)
pub const FILTERS: [(&str, &str); 8] = [("All", ""), ("Folders", "folder:"), ("Documents", "doc:"), ("Pictures", "pic:"), ("Audio", "audio:"), ("Video", "video:"), ("Archives", "zip:"), ("Apps", "exe:")];
const RECENT_DIRS: [&str; 6] = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub filter: usize,
    pub case: bool,
    pub word: bool,
    pub path: bool,
    pub regex: bool,
    pub sort: SortBy,
    pub desc: bool,
    /// 0 = Everything when it's running, else the built-in index; 1 = always built-in; 2 = always Everything
    pub engine: u8,
    /// drives the built-in index covers ("C:"); empty = every fixed drive
    pub drives: Vec<String>,
    /// leave node_modules, .git and similar out of the built-in index
    pub skip_dev: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { filter: 0, case: false, word: false, path: false, regex: false, sort: SortBy::Name, desc: false, engine: 0, drives: Vec::new(), skip_dev: true }
    }
}

pub const ENGINES: [&str; 3] = ["Automatic", "Built-in index", "Everything"];

impl Saved {
    pub fn index_opts(&self) -> fx::Opts {
        fx::Opts { drives: self.drives.clone(), skip_dev: self.skip_dev }
    }
}

struct Reply {
    gen: u64,
    page: u32,
    res: Result<ev::Page, String>,
    ms: f32,
}

pub struct State {
    pub query: String,
    /// newest search sent / search whose rows are on screen
    gen: u64,
    shown_gen: u64,
    key: String,
    total: u32,
    pages: HashMap<u32, Vec<Row>>,
    inflight: HashSet<(u64, u32)>,
    inbox: Arc<Mutex<Vec<Reply>>>,
    ms: f32,
    err: Option<String>,
    walking: bool,
    sel: Option<u32>,
    /// the empty-box view sorts on its own (newest first)
    rsort: (SortBy, bool),
    /// Everything is the engine in use (it's running, and the setting allows it)
    running: bool,
    /// Everything is running at all
    ev_up: bool,
    checked_at: f64,
    indexed: Arc<AtomicU32>,
    icons: HashMap<String, Option<TextureHandle>>,
    menu_row: Option<Row>,
    scroll_to: Option<f32>,
    view: (f32, f32),
    started_ev: f64,
}

impl Default for State {
    fn default() -> Self {
        State {
            query: String::new(),
            gen: 0,
            shown_gen: 0,
            key: String::new(),
            total: 0,
            pages: HashMap::new(),
            inflight: HashSet::new(),
            inbox: Default::default(),
            ms: 0.0,
            err: None,
            walking: false,
            sel: None,
            rsort: (SortBy::Modified, true),
            running: false,
            ev_up: false,
            checked_at: -10.0,
            indexed: Default::default(),
            icons: HashMap::new(),
            menu_row: None,
            scroll_to: None,
            view: (0.0, 0.0),
            started_ev: -100.0,
        }
    }
}

impl State {
    /// look at the engine setting (and whether Everything runs) again on the next frame
    pub fn recheck(&mut self) {
        self.checked_at = -10.0;
    }
    pub fn busy(&self) -> bool {
        !self.inflight.is_empty() || self.walking || self.gen != self.shown_gen
    }
    fn row(&self, i: u32) -> Option<&Row> {
        self.pages.get(&(i / PAGE)).and_then(|p| p.get((i % PAGE) as usize))
    }
    fn recent(&self) -> bool {
        self.query.trim().is_empty()
    }
    fn sort(&self, s: &Saved) -> (SortBy, bool) {
        if self.recent() {
            self.rsort
        } else {
            (s.sort, s.desc)
        }
    }
}

pub fn everything_exe() -> Option<std::path::PathBuf> {
    let mut c = Vec::new();
    for v in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(d) = std::env::var_os(v) {
            c.push(std::path::PathBuf::from(d).join("Everything").join("Everything.exe"));
        }
    }
    if let Some(d) = std::env::var_os("LOCALAPPDATA") {
        c.push(std::path::PathBuf::from(d).join("Programs").join("Everything").join("Everything.exe"));
    }
    c.into_iter().find(|p| p.exists())
}

/// The string Everything gets: the filter macro + the box, or the "recent" view.
fn search_text(st: &State, s: &Saved) -> String {
    let mac = FILTERS[s.filter.min(FILTERS.len() - 1)].1;
    if st.recent() {
        let up = std::env::var("USERPROFILE").unwrap_or_default();
        let dirs: Vec<String> = RECENT_DIRS.iter().map(|d| format!("\"{up}\\{d}\\\"")).collect();
        let kind = if mac.is_empty() || mac == "folder:" { "file:" } else { mac };
        format!("{kind} dm:last30days !\\desktop.ini <{}>", dirs.join("|"))
    } else {
        format!("{mac} {}", st.query.trim()).trim().to_string()
    }
}

/// The built-in index's version of the same search.
fn index_query(st: &State, s: &Saved) -> fx::Query {
    let mac = FILTERS[s.filter.min(FILTERS.len() - 1)].1;
    if st.recent() {
        let kind = if mac.is_empty() || mac == "folder:" { fx::kind_for("file:") } else { fx::kind_for(mac) };
        let mut q = fx::Query::parse("", kind, false, false, false);
        let up = std::env::var("USERPROFILE").unwrap_or_default();
        let month = (crate::sys::now_ms() as u64 / 1000 + 11_644_473_600).saturating_sub(30 * 86400) * 10_000_000;
        q.recent = Some((month, RECENT_DIRS.iter().map(|d| format!("{up}\\{d}")).collect()));
        q
    } else {
        fx::Query::parse(st.query.trim(), fx::kind_for(mac), s.case, s.word, s.path)
    }
}

fn flags(s: &Saved) -> u32 {
    (if s.case { ev::MATCH_CASE } else { 0 }) | (if s.word { ev::WHOLE_WORD } else { 0 }) | (if s.path { ev::MATCH_PATH } else { 0 }) | (if s.regex { ev::REGEX } else { 0 })
}

fn request(app: &mut App, ctx: &egui::Context, page: u32) {
    let st = &mut app.find;
    if !st.inflight.insert((st.gen, page)) {
        return;
    }
    let (gen, inbox, ctx) = (st.gen, st.inbox.clone(), ctx.clone());
    if !st.running {
        // the built-in index: the first page searches, later pages reuse its hits
        let (q, key) = (index_query(st, &app.s.find), st.key.clone());
        let (sort, desc) = st.sort(&app.s.find);
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let res = fx::query_page(&key, &q, sort, desc, page * PAGE, PAGE);
            inbox.lock().unwrap().push(Reply { gen, page, res, ms: t.elapsed().as_secs_f32() * 1000.0 });
            ctx.request_repaint();
        });
        return;
    }
    let (text, fl) = (search_text(st, &app.s.find), flags(&app.s.find));
    let (sort, desc) = st.sort(&app.s.find);
    std::thread::spawn(move || {
        let t = std::time::Instant::now();
        let res = ev::query(&text, fl, sort, desc, page * PAGE, PAGE);
        inbox.lock().unwrap().push(Reply { gen, page, res, ms: t.elapsed().as_secs_f32() * 1000.0 });
        ctx.request_repaint();
    });
}

fn sort_rows(rows: &mut [Row], sort: SortBy, desc: bool) {
    rows.sort_by(|a, b| {
        let o = match sort {
            SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortBy::Path => a.path.to_lowercase().cmp(&b.path.to_lowercase()),
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Modified => a.modified.cmp(&b.modified),
        };
        if desc {
            o.reverse()
        } else {
            o
        }
    });
}

/// Every frame on the page: Everything up/down, new search when anything changed, take finished pages.
fn pump(app: &mut App, ctx: &egui::Context) {
    if app.now - app.find.checked_at > 2.0 {
        app.find.checked_at = app.now;
        let was = app.find.running;
        app.find.ev_up = ev::running();
        app.find.running = match app.s.find.engine {
            1 => false,
            2 => true,
            _ => app.find.ev_up,
        };
        if !app.find.running {
            fx::ensure(&app.s.find.index_opts());
        }
        if app.find.running && (!was || app.find.indexed.load(Ordering::Relaxed) == 0) {
            let n = app.find.indexed.clone();
            std::thread::spawn(move || {
                if let Ok(p) = ev::query("", 0, SortBy::Name, false, 0, 1) {
                    n.store(p.total, Ordering::Relaxed);
                }
            });
        }
    }
    let st = &app.find;
    let (sort, desc) = st.sort(&app.s.find);
    // a new built-in index going live re-runs the search; while there's none, nothing is asked
    let ix_gen = if st.running { 0 } else { fx::GEN.load(Ordering::Relaxed) };
    let key = format!("{}|{}|{:?}|{}|{}|{ix_gen}", search_text(st, &app.s.find), flags(&app.s.find), sort, desc, st.running);
    if key != app.find.key {
        app.find.key = key;
        app.find.gen += 1;
        if !app.find.running && ix_gen == 0 {
            app.find.shown_gen = app.find.gen;
            app.find.pages.clear();
            app.find.total = 0;
            app.find.walking = false;
        } else {
            request(app, ctx, 0);
        }
    }
    if !app.find.running && fx::status().scanning {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    let replies: Vec<Reply> = std::mem::take(&mut *app.find.inbox.lock().unwrap());
    let st = &mut app.find;
    for r in replies {
        st.inflight.remove(&(r.gen, r.page));
        if r.gen != st.gen {
            continue;
        }
        st.walking = false;
        match r.res {
            Ok(p) => {
                if st.shown_gen != r.gen {
                    st.shown_gen = r.gen;
                    st.pages.clear();
                    st.sel = None;
                    st.scroll_to = Some(0.0);
                }
                st.err = None;
                st.total = p.total;
                if r.page == 0 {
                    st.ms = r.ms;
                }
                st.pages.insert(r.page, p.rows);
            }
            Err(e) => {
                st.shown_gen = r.gen;
                st.pages.clear();
                st.total = 0;
                st.err = Some(e);
            }
        }
    }
}

// ---------------------------------------------------------------- formatting

fn date(ft: u64, h12: bool) -> String {
    use chrono::{Datelike, Local, TimeZone};
    if ft == 0 {
        return String::new();
    }
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    let Some(l) = Local.timestamp_opt(secs, 0).single() else { return String::new() };
    let now = Local::now();
    let t = if h12 { l.format("%-I:%M %p").to_string() } else { l.format("%H:%M").to_string() };
    let days = (now.date_naive() - l.date_naive()).num_days();
    if days == 0 {
        format!("Today, {t}")
    } else if days == 1 {
        format!("Yesterday, {t}")
    } else if l.year() == now.year() {
        format!("{}, {t}", l.format("%b %-d"))
    } else {
        l.format("%b %-d, %Y").to_string()
    }
}

/// Words from the box worth highlighting in names (not macros, wildcards or regex).
fn words(q: &str, regex: bool) -> Vec<String> {
    if regex {
        return Vec::new();
    }
    q.split_whitespace().filter(|t| !t.contains(':') && !t.contains('*') && !t.contains('?') && !t.starts_with('!') && !t.contains('|')).map(|t| t.trim_matches('"').to_lowercase()).filter(|t| !t.is_empty()).collect()
}

fn name_job(name: &str, hl: &[String], p: &Palette, accent: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let low = name.to_lowercase();
    let plain = TextFormat { font_id: font(13.0), color: p.text, ..Default::default() };
    let hit = TextFormat { font_id: semi(13.0), color: accent, ..Default::default() };
    if low.len() != name.len() || hl.is_empty() {
        job.append(name, 0.0, plain);
        return job;
    }
    let mut mark = vec![false; name.len()];
    for w in hl {
        let mut from = 0;
        while let Some(i) = low[from..].find(w.as_str()) {
            let s = from + i;
            mark[s..s + w.len()].iter_mut().for_each(|m| *m = true);
            from = s + w.len().max(1);
        }
    }
    let mut i = 0;
    while i < name.len() {
        let on = mark[i];
        let mut j = i;
        while j < name.len() && mark[j] == on {
            j += 1;
        }
        while !name.is_char_boundary(j) {
            j += 1;
        }
        job.append(&name[i..j], 0.0, if on { hit.clone() } else { plain.clone() });
        i = j;
    }
    job
}

/// Paint `text` into `r` (left-aligned); a long path keeps its end ("...\folder\sub").
fn clipped(ui: &Ui, r: Rect, text: &str, col: Color32, keep_end: bool) {
    let painter = ui.painter().with_clip_rect(r);
    let g = painter.layout_no_wrap(text.to_string(), font(13.0), col);
    if g.size().x <= r.width() || !keep_end {
        painter.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, col);
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    let frac = r.width() / g.size().x;
    let keep = ((chars.len() as f32 * frac) as usize).saturating_sub(2).max(1);
    let s: String = std::iter::once('\u{2026}').chain(chars[chars.len() - keep..].iter().copied()).collect();
    let g = painter.layout_no_wrap(s, font(13.0), col);
    painter.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, col);
}

fn icon_key(r: &Row) -> String {
    if r.folder {
        return "/".into();
    }
    match r.name.rsplit_once('.') {
        Some((_, e)) if !e.is_empty() && e.len() <= 12 => e.to_lowercase(),
        _ => String::new(),
    }
}

fn type_glyph(r: &Row) -> &'static str {
    if r.folder {
        return glyph::FOLDER_PLAIN;
    }
    match icon_key(r).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => glyph::IMAGE,
        "mp4" | "mkv" | "mov" | "webm" | "avi" => glyph::VIDEO,
        "zip" | "7z" | "rar" | "tar" | "gz" => glyph::ARCHIVE,
        "rs" | "js" | "ts" | "py" | "cpp" | "h" | "c" | "json" | "toml" => glyph::CODE,
        _ => "\u{E7C3}",
    }
}

// ---------------------------------------------------------------- page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let ctx = ui.ctx().clone();
    pump(app, &ctx);
    let p = app.pal.clone();
    let hue = crate::app::Page::Find.hue();
    let n = app.find.indexed.load(Ordering::Relaxed);
    let ixs = fx::status();
    let sub = if app.find.running {
        if n > 0 {
            format!("Everything \u{00B7} {} files and folders", group(n))
        } else {
            "Everything".to_string()
        }
    } else if ixs.scanning && !ixs.ready {
        format!("Building the file index \u{00B7} {} found so far", group(ixs.seen.min(u32::MAX as u64) as u32))
    } else if ixs.scanning {
        format!("Built-in index \u{00B7} {} files and folders \u{00B7} refreshing", group(ixs.count as u32))
    } else if ixs.ready {
        format!("Built-in index \u{00B7} {} files and folders \u{00B7} updated {}", group(ixs.count as u32), super::speed::ago(ixs.built))
    } else {
        "Built-in index \u{00B7} loading".to_string()
    };
    let body = crate::app::page_title(ui, &p, content, "Find", &sub);

    // ---- search box + match toggles
    let tw = 40.0;
    let sr = Rect::from_min_size(body.min, vec2(body.width() - 4.0 * (tw + 4.0) - 4.0, 40.0));
    let sid = Id::new("find-q");
    let resp = w::text_box(ui, &p, sr, sid, &mut app.find.query, "Search every file on this PC", Some(glyph::SEARCH));
    if app.frames_on_page_is_first() {
        resp.request_focus();
    }
    if !app.find.query.is_empty() {
        let xr = Rect::from_center_size(pos2(sr.right() - 20.0, sr.center().y), vec2(28.0, 28.0));
        if super::cards::tool_button(ui, &p, xr, Id::new("find-x"), glyph::CLOSE, "Clear (Esc)") {
            app.find.query.clear();
            resp.request_focus();
        }
    }
    if resp.has_focus() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.find.query.clear();
    }
    let ev_on = app.find.running;
    let s = &mut app.s.find;
    let toggles: [(&mut bool, &str, &str); 4] = [(&mut s.case, "Aa", "Match case"), (&mut s.word, "ab", "Whole words"), (&mut s.path, "\\", "Match path (search the folder names too)"), (&mut s.regex, ".*", if ev_on { "Regular expression" } else { "Regular expressions need Everything" })];
    for (i, (on, label, tip)) in toggles.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(sr.right() + 4.0 + i as f32 * (tw + 4.0), sr.top()), vec2(tw, 40.0));
        let off = i == 3 && !ev_on;
        let resp = ui.interact(r, Id::new("find-t").with(i), if off { Sense::hover() } else { Sense::click() });
        let (fill, border, fg) = if off {
            (p.control, p.control_border, p.text3)
        } else if *on {
            (p.accent.gamma_multiply(if p.dark { 0.22 } else { 0.14 }), p.accent.gamma_multiply(0.8), p.accent)
        } else if resp.hovered() {
            (p.control_hover, p.control_border, p.text)
        } else {
            (p.control, p.control_border, p.text2)
        };
        ui.painter().rect_filled(r, w::r(4), fill);
        ui.painter().rect_stroke(r, w::r(4), Stroke::new(1.0, border), StrokeKind::Inside);
        let f = if i == 1 { semi(14.0) } else { font(15.0) };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, f, fg);
        if i == 1 {
            // "whole word" = ab with a bar under it
            ui.painter().rect_filled(Rect::from_center_size(r.center() + vec2(0.0, 10.0), vec2(18.0, 1.5)), 0.0, fg);
        }
        if resp.on_hover_text(tip).clicked() {
            *on = !*on;
        }
    }

    // ---- filter chips + result count
    let cy = body.top() + 64.0;
    let mut x = body.left();
    for (i, (label, _)) in FILTERS.iter().enumerate() {
        let on = app.s.find.filter == i;
        let g = ui.painter().layout_no_wrap(label.to_string(), if on { semi(13.0) } else { font(13.0) }, p.text);
        let r = Rect::from_min_size(pos2(x, cy - 15.0), vec2(g.size().x + 26.0, 30.0));
        if r.right() > body.right() - 200.0 && i > 0 {
            break;
        }
        let resp = ui.interact(r, Id::new("find-f").with(i), Sense::click());
        let (fill, fg) = if on { (p.accent, p.on_accent) } else if resp.hovered() { (p.control_hover, p.text) } else { (p.control, p.text) };
        ui.painter().rect_filled(r, w::r(15), fill);
        if !on {
            ui.painter().rect_stroke(r, w::r(15), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        }
        ui.painter().galley(pos2(r.left() + 13.0, r.center().y - g.size().y / 2.0), g, fg);
        if resp.clicked() {
            app.s.find.filter = i;
        }
        x = r.right() + 6.0;
    }
    let st = &app.find;
    let count = if st.err.is_some() {
        String::new()
    } else if st.recent() && st.shown_gen == st.gen && st.total > 0 {
        format!("{} recent", group(st.total))
    } else if st.recent() {
        String::new()
    } else if st.total == 1 {
        "1 result".into()
    } else {
        format!("{} results", group(st.total))
    };
    let timing = if st.busy() { "searching\u{2026}".to_string() } else if st.total > 0 { format!("{:.0} ms", st.ms.max(1.0)) } else { String::new() };
    ui.painter().text(pos2(body.right(), cy), Align2::RIGHT_CENTER, format!("{count}{}{timing}", if count.is_empty() || timing.is_empty() { "" } else { "  \u{00B7}  " }), font(13.0), p.text2);

    // ---- the table
    let table = Rect::from_min_max(pos2(body.left(), cy + 28.0), pos2(body.right(), body.bottom() - 26.0));
    super::cards::panel(ui, &p, table);
    let mut inner = table.shrink(1.0);
    if app.find.running && !app.find.ev_up {
        let bar = Rect::from_min_size(inner.min + vec2(8.0, 8.0), vec2(inner.width() - 16.0, 48.0));
        off_bar(app, ui, bar);
        inner.min.y = bar.bottom() + 6.0;
    }
    let wd = inner.width();
    let date_w = 150.0;
    let size_w = 90.0;
    let show_path = wd > 640.0;
    let name_w = if show_path { ((wd - date_w - size_w) * 0.42).max(220.0) } else { wd - date_w - size_w };
    let cols = [(inner.left(), name_w, "Name", SortBy::Name), (inner.left() + name_w, wd - date_w - size_w - name_w, "Path", SortBy::Path), (inner.right() - date_w - size_w, size_w, "Size", SortBy::Size), (inner.right() - date_w, date_w, "Date modified", SortBy::Modified)];
    let head = Rect::from_min_size(inner.min, vec2(wd, HEAD_H));
    let (sort, desc) = app.find.sort(&app.s.find);
    for (i, (cx, cw, label, key)) in cols.iter().enumerate() {
        if i == 1 && !show_path {
            continue;
        }
        let hr = Rect::from_min_size(pos2(*cx, head.top()), vec2(*cw, HEAD_H));
        let resp = ui.interact(hr, Id::new("find-h").with(i), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(hr.shrink2(vec2(2.0, 3.0)), w::r(4), p.hover);
        }
        let right = i == 2;
        let tx = if right { hr.right() - 14.0 } else { hr.left() + if i == 0 { 14.0 } else { 10.0 } };
        let on = sort == *key;
        let g = ui.painter().layout_no_wrap(label.to_string(), if on { semi(12.0) } else { font(12.0) }, p.text2);
        let gx = if right { tx - g.size().x } else { tx };
        let gw = g.size().x;
        ui.painter().galley(pos2(gx, hr.center().y - g.size().y / 2.0), g, p.text2);
        if on {
            let ax = if right { gx - 10.0 } else { gx + gw + 10.0 };
            ui.painter().text(pos2(ax, hr.center().y), Align2::CENTER_CENTER, if desc { glyph::CHEVRON_DOWN_SMALL } else { glyph::CHEVRON_UP_SMALL }, icon(9.0), p.text2);
        }
        if i > 0 {
            ui.painter().rect_filled(Rect::from_min_size(pos2(hr.left(), hr.top() + 9.0), vec2(1.0, HEAD_H - 18.0)), 0.0, p.divider);
        }
        if resp.clicked() {
            // name and path start A-Z, size and date start biggest/newest
            let new = if on { (*key, !desc) } else { (*key, matches!(key, SortBy::Size | SortBy::Modified)) };
            if app.find.recent() {
                app.find.rsort = new;
            } else {
                (app.s.find.sort, app.s.find.desc) = new;
            }
        }
    }
    ui.painter().rect_filled(Rect::from_min_size(pos2(inner.left(), head.bottom()), vec2(wd, 1.0)), 0.0, p.divider);
    let list = Rect::from_min_max(pos2(inner.left(), head.bottom() + 1.0), inner.max - vec2(0.0, 4.0));

    let st = &app.find;
    let rows = st.total.min(MAX_ROWS);
    if rows == 0 {
        empty(app, ui, list);
    } else {
        keys(app, &ctx, &resp, list.height(), rows);
        table_rows(app, ui, list, &cols, show_path, rows, hue);
    }

    // ---- status bar
    let sb = Rect::from_min_max(pos2(body.left(), table.bottom()), pos2(body.right(), body.bottom()));
    let st = &app.find;
    let left = match st.sel.and_then(|i| st.row(i)) {
        Some(r) => r.full(),
        None if st.total > MAX_ROWS => format!("Showing the first {} of {}. Add a word to narrow it down", group(MAX_ROWS), group(st.total)),
        None => "Double-click opens  \u{00B7}  right-click for more  \u{00B7}  \u{2191}\u{2193} + Enter".to_string(),
    };
    clipped(ui, Rect::from_min_max(pos2(sb.left() + 4.0, sb.top() + 4.0), pos2(sb.right() - 4.0, sb.bottom())), &left, p.text3, true);

    // ---- right-click menu picks
    if let Some(id) = app.take_pick("fnd:") {
        if let Some(r) = app.find.menu_row.take() {
            act(app, &r, id);
        }
    }
}

fn act(app: &mut App, r: &Row, id: &str) {
    match id {
        "fnd:open" => {
            if !crate::sys::shell::open(&r.full()) {
                app.toast("Couldn't open it");
            }
        }
        "fnd:reveal" => crate::sys::reveal(std::path::Path::new(&r.full())),
        "fnd:path" => app.copy(&r.full()),
        "fnd:name" => app.copy(&r.name),
        "fnd:dir" => app.copy(&r.path),
        _ => {}
    }
}

/// Up/Down/PageUp/PageDown/Home/End move the selection (also while typing), Enter opens, Ctrl+Shift+C copies.
fn keys(app: &mut App, ctx: &egui::Context, search: &egui::Response, view_h: f32, rows: u32) {
    let typing_elsewhere = ctx.memory(|m| m.focused().is_some_and(|f| f != search.id));
    if typing_elsewhere || app.menu.is_some() {
        return;
    }
    let st = &mut app.find;
    let page = ((view_h / ROW_H) as i64 - 1).max(1);
    let (mut d, mut enter, mut copy) = (0i64, false, false);
    let mut jump = None;
    ctx.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
            d = 1;
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
            d = -1;
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown) {
            d = page;
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp) {
            d = -page;
        }
        if i.modifiers.ctrl && i.key_pressed(egui::Key::Home) {
            jump = Some(0);
        }
        if i.modifiers.ctrl && i.key_pressed(egui::Key::End) {
            jump = Some(rows as i64 - 1);
        }
        enter = i.key_pressed(egui::Key::Enter);
        copy = i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::C);
    });
    let target = jump.or(if d != 0 { Some(st.sel.map_or(if d > 0 { 0 } else { rows as i64 - 1 }, |s| s as i64 + d)) } else { None });
    if let Some(t) = target {
        let t = t.clamp(0, rows as i64 - 1) as u32;
        st.sel = Some(t);
        let (off, vh) = st.view;
        let y = t as f32 * ROW_H;
        if y < off {
            st.scroll_to = Some(y);
        } else if y + ROW_H > off + vh {
            st.scroll_to = Some(y + ROW_H - vh);
        }
    }
    let row = st.sel.or(if enter { Some(0) } else { None }).and_then(|i| st.row(i)).cloned();
    if let Some(r) = row {
        if enter {
            act(app, &r, "fnd:open");
        }
        if copy {
            act(app, &r, "fnd:path");
        }
    }
}

fn table_rows(app: &mut App, ui: &mut Ui, list: Rect, cols: &[(f32, f32, &str, SortBy); 4], show_path: bool, rows: u32, _hue: Color32) {
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    let h12 = super::clock::h12(app);
    let hl = words(&app.find.query, app.s.find.regex);
    let large = ctx.pixels_per_point() >= 1.4;
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(list));
    cui.set_clip_rect(list);
    let mut sa = egui::ScrollArea::vertical().id_salt("find-list").auto_shrink([false, false]);
    if let Some(y) = app.find.scroll_to.take() {
        sa = sa.vertical_scroll_offset(y);
    }
    let mut want = Vec::new();
    let mut new_icons = 0;
    let mut menu_at = None;
    let out = sa.show_rows(&mut cui, ROW_H, rows as usize, |ui, range| {
        for i in range {
            let i = i as u32;
            let (r, resp) = ui.allocate_exact_size(vec2(list.width(), ROW_H), Sense::click());
            let Some(row) = app.find.row(i).cloned() else {
                want.push(i / PAGE);
                ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 40.0, r.center().y - 5.0), vec2(160.0 + (i % 7) as f32 * 22.0, 10.0)), w::r(5), p.hover);
                continue;
            };
            let sel = app.find.sel == Some(i);
            if sel || resp.hovered() {
                let rr = r.shrink2(vec2(4.0, 1.0));
                ui.painter().rect_filled(rr, w::r(4), if sel { p.hover.gamma_multiply(1.6) } else { p.hover });
                if sel {
                    ui.painter().rect_filled(Rect::from_center_size(pos2(rr.left() + 1.5, rr.center().y), vec2(3.0, 14.0)), w::r(2), p.accent);
                }
            }
            // icon: the real shell icon for the type, loaded a few per frame
            let key = icon_key(&row);
            if !app.find.icons.contains_key(&key) && new_icons < 12 {
                new_icons += 1;
                let tex = crate::sys::shell::type_icon(&row.name, row.folder, large).map(|(n, px)| ctx.load_texture(format!("fi-{key}"), egui::ColorImage::from_rgba_unmultiplied([n, n], &px), egui::TextureOptions::LINEAR));
                app.find.icons.insert(key.clone(), tex);
            }
            let ic = Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(16.0, 16.0));
            match app.find.icons.get(&key) {
                Some(Some(t)) => {
                    ui.painter().image(t.id(), ic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                _ => {
                    ui.painter().text(ic.center(), Align2::CENTER_CENTER, type_glyph(&row), icon(14.0), if row.folder { Color32::from_rgb(0xF2, 0xC1, 0x4E) } else { p.text2 });
                }
            }
            let (nx, nw) = (cols[0].0 + 38.0, cols[0].1 - 46.0);
            let mut job = name_job(&row.name, &hl, &p, p.accent_text);
            job.wrap = egui::text::TextWrapping { max_width: nw, max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') };
            let g = ui.painter().layout_job(job);
            let nr = Rect::from_min_size(pos2(nx, r.top()), vec2(nw, ROW_H));
            ui.painter().with_clip_rect(nr.intersect(list)).galley(pos2(nx, r.center().y - g.size().y / 2.0), g, p.text);
            if show_path {
                let pr = Rect::from_min_size(pos2(cols[1].0 + 10.0, r.top()), vec2(cols[1].1 - 18.0, ROW_H));
                clipped(ui, pr.intersect(list), &row.path, p.text2, true);
            }
            if !row.folder && row.size >= 0 {
                ui.painter().with_clip_rect(list).text(pos2(cols[2].0 + cols[2].1 - 14.0, r.center().y), Align2::RIGHT_CENTER, crate::sys::human_size(row.size as u64), font(13.0), p.text2);
            }
            ui.painter().with_clip_rect(list).text(pos2(cols[3].0 + 12.0, r.center().y), Align2::LEFT_CENTER, date(row.modified, h12), font(13.0), p.text2);
            if resp.clicked() || resp.secondary_clicked() {
                app.find.sel = Some(i);
            }
            if resp.double_clicked() {
                act(app, &row, "fnd:open");
            }
            if resp.secondary_clicked() {
                menu_at = Some((resp.interact_pointer_pos().unwrap_or(r.center()), row.clone()));
            }
            // drag a row out = a text path (Explorer's file drag needs OLE; this is enough for most apps)
        }
    });
    app.find.view = (out.state.offset().y, out.inner_rect.height());
    want.sort_unstable();
    want.dedup();
    for pg in want {
        request(app, &ctx, pg);
    }
    if new_icons > 0 {
        ctx.request_repaint();
    }
    if let Some((pos, row)) = menu_at {
        let items = vec![
            w::MenuItem::act("fnd:open", "Open", glyph::OPEN_FOLDER),
            w::MenuItem::act("fnd:reveal", "Show in folder", glyph::FOLDER),
            w::MenuItem::Sep,
            w::MenuItem::act("fnd:path", "Copy full path", glyph::COPY),
            w::MenuItem::act("fnd:name", "Copy name", glyph::COPY),
            w::MenuItem::act("fnd:dir", "Copy folder path", glyph::COPY),
        ];
        app.find.menu_row = Some(row);
        app.open_menu(&ctx, pos, items);
    }
}

fn empty(app: &mut App, ui: &mut Ui, list: Rect) {
    let p = app.pal.clone();
    let st = &app.find;
    let c = pos2(list.center().x, list.top() + (list.height() * 0.38).clamp(90.0, 220.0));
    let ixs = fx::status();
    let (g, title, sub) = if let Some(e) = &st.err {
        (glyph::WARNING, if st.running { "Everything didn't answer".to_string() } else { "Search failed".to_string() }, e.clone())
    } else if !st.running && !ixs.ready {
        let found = if ixs.scanning { format!("{} files and folders so far. ", group(ixs.seen.min(u32::MAX as u64) as u32)) } else { String::new() };
        (glyph::SEARCH, "Building the file index\u{2026}".to_string(), format!("{found}This happens once; after that searches are instant"))
    } else if st.busy() {
        (glyph::SEARCH, "Searching\u{2026}".to_string(), String::new())
    } else if st.recent() {
        (glyph::HISTORY, "Nothing new this month".to_string(), "Files you change in Desktop, Documents, Downloads, Pictures, Videos and Music show up here".into())
    } else {
        (glyph::SEARCH, format!("No matches for \u{201C}{}\u{201D}", st.query.trim()), "Try fewer words, or turn off Match case and Whole words".into())
    };
    super::cards::badge(ui.painter(), c, 26.0, g, crate::app::Page::Find.hue());
    ui.painter().text(pos2(c.x, c.y + 50.0), Align2::CENTER_CENTER, title, semi(16.0), p.text);
    ui.painter().text(pos2(c.x, c.y + 74.0), Align2::CENTER_CENTER, sub, font(13.0), p.text2);
}

/// InfoBar when the engine is set to Everything but it isn't running: start it, or explain.
fn off_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    let warn = Color32::from_rgb(0xF2, 0xA3, 0x3A);
    ui.painter().rect_filled(r, w::r(6), warn.gamma_multiply(if p.dark { 0.12 } else { 0.10 }));
    ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, warn.gamma_multiply(0.35)), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(r.left() + 22.0, r.center().y), 10.0, warn);
    ui.painter().text(pos2(r.left() + 22.0, r.center().y), Align2::CENTER_CENTER, "!", semi(13.0), Color32::BLACK);
    let exe = everything_exe();
    let starting = app.now - app.find.started_ev < 20.0;
    let text = if starting {
        "Starting Everything. It loads its index in a few seconds"
    } else if exe.is_some() {
        "Find is set to use Everything, and it isn't running"
    } else {
        "Find is set to use Everything, and it isn't installed. Settings > Find switches to the built-in index"
    };
    ui.painter().with_clip_rect(r).text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, text, font(13.0), p.text);
    if let (Some(exe), false) = (exe, starting) {
        let br = Rect::from_min_size(pos2(r.right() - 152.0, r.center().y - 16.0), vec2(140.0, 32.0));
        if super::cards::button_at(ui, &p, br, Id::new("find-start"), "Start Everything", true, true) {
            match std::process::Command::new(exe).arg("-startup").spawn() {
                Ok(_) => {
                    app.find.started_ev = app.now;
                    app.find.checked_at = -10.0;
                }
                Err(_) => app.toast("Couldn't start Everything"),
            }
        }
    }
}

pub fn group(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_helpers() {
        assert_eq!(group(4969539), "4,969,539");
        assert_eq!(group(12), "12");
        assert_eq!(words("notepad ext:exe *.txt \"hello\" !foo", false), vec!["notepad".to_string(), "hello".to_string()]);
        let r = Row { name: "Report.Final.PDF".into(), ..Default::default() };
        assert_eq!(icon_key(&r), "pdf");
        let mut rows = vec![Row { name: "b".into(), size: 5, ..Default::default() }, Row { name: "A".into(), size: 9, ..Default::default() }];
        sort_rows(&mut rows, SortBy::Name, false);
        assert_eq!(rows[0].name, "A");
        sort_rows(&mut rows, SortBy::Size, false);
        assert_eq!(rows[0].size, 5);
    }
}
