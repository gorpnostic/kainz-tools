//! Clipboard manager: everything copied (text, images, files) lands here; click an item to copy it back. Pin what
//! you want to keep. Only pinned items survive a restart unless "Keep history after restart" is on, and anything
//! an app marks private (password managers) is never captured (see `sys::clipwatch`).

use super::cards;
use super::widgets::{self as w, MenuItem};
use crate::app::App;
use crate::sys::clipwatch::{self, Captured, Clip};
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

const MAX_ITEMS: usize = 200;
const MAX_IMAGES: usize = 40;
/// images in memory, all together (a 1440p screenshot is ~15 MB)
const MAX_IMAGE_BYTES: usize = 320 << 20;
const MAX_TEXT: usize = 2 << 20;
const THUMB_W: usize = 320;
const THUMB_H: usize = 180;
const FILTERS: [&str; 5] = ["All", "Text", "Images", "Files", "Pinned"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// keep the whole history across restarts (off: only pinned items)
    pub keep: bool,
    pub paused: bool,
    pub filter: usize,
}

pub enum Body {
    Text(String),
    Files(Vec<String>),
    /// `rgba` is None for an image loaded from disk until it's copied back
    Image { w: usize, h: usize, hash: u64, rgba: Option<Arc<Vec<u8>>> },
}

pub struct Item {
    pub id: u64,
    pub body: Body,
    pub source: String,
    pub at_ms: i64,
    pub pinned: bool,
    thumb_px: Option<(usize, usize, Vec<u8>)>,
    thumb: Option<TextureHandle>,
}

#[derive(Default)]
pub struct State {
    pub items: Vec<Item>,
    next_id: u64,
    loaded: bool,
    pub search: String,
    dirty: bool,
    last_write: f64,
    /// the item a right-click menu is open for
    menu_for: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    id: u64,
    kind: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    w: usize,
    #[serde(default)]
    h: usize,
    #[serde(default)]
    hash: u64,
    #[serde(default)]
    source: String,
    at_ms: i64,
    pinned: bool,
}

fn dir() -> PathBuf {
    crate::sys::data_dir().join("clipboard")
}

fn hash(px: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    px.hash(&mut h);
    h.finish()
}

/// Box-filtered thumbnail that fits THUMB_W x THUMB_H.
fn thumbnail(w: usize, h: usize, px: &[u8]) -> (usize, usize, Vec<u8>) {
    let s = (THUMB_W as f32 / w as f32).min(THUMB_H as f32 / h as f32).min(1.0);
    let (tw, th) = (((w as f32 * s) as usize).max(1), ((h as f32 * s) as usize).max(1));
    let mut out = vec![0u8; tw * th * 4];
    for y in 0..th {
        let (y0, y1) = (y * h / th, ((y + 1) * h / th).max(y * h / th + 1).min(h));
        for x in 0..tw {
            let (x0, x1) = (x * w / tw, ((x + 1) * w / tw).max(x * w / tw + 1).min(w));
            let mut acc = [0u32; 4];
            // at most 8x8 samples per output pixel: plenty for a thumbnail
            let (sy, sx) = (((y1 - y0) / 8).max(1), ((x1 - x0) / 8).max(1));
            let mut n = 0;
            for yy in (y0..y1).step_by(sy) {
                for xx in (x0..x1).step_by(sx) {
                    let i = (yy * w + xx) * 4;
                    for k in 0..4 {
                        acc[k] += px[i + k] as u32;
                    }
                    n += 1;
                }
            }
            let o = (y * tw + x) * 4;
            for k in 0..4 {
                out[o + k] = (acc[k] / n.max(1)) as u8;
            }
        }
    }
    (tw, th, out)
}

fn same(a: &Body, b: &Body) -> bool {
    match (a, b) {
        (Body::Text(x), Body::Text(y)) => x == y,
        (Body::Files(x), Body::Files(y)) => x == y,
        (Body::Image { w, h, hash, .. }, Body::Image { w: w2, h: h2, hash: h3, .. }) => w == w2 && h == h2 && hash == h3,
        _ => false,
    }
}

/// Every frame: take what the watcher caught, keep the history trimmed, write the kept part to disk.
pub fn pump(app: &mut App) {
    let automated = app.cli.demo || app.cli.shot.is_some();
    if !app.clip.loaded {
        app.clip.loaded = true;
        if !automated {
            load(&mut app.clip);
        }
    }
    clipwatch::set_paused(app.s.clipboard.paused);
    for c in clipwatch::take() {
        add(&mut app.clip, c);
    }
    if app.clip.dirty && app.now - app.clip.last_write > 1.0 && !automated {
        app.clip.dirty = false;
        app.clip.last_write = app.now;
        persist(&app.clip, app.s.clipboard.keep);
    }
}

fn add(st: &mut State, c: Captured) {
    let body = match c.clip {
        Clip::Text(mut t) => {
            if t.trim().is_empty() {
                return;
            }
            if t.len() > MAX_TEXT {
                let mut k = MAX_TEXT;
                while !t.is_char_boundary(k) {
                    k -= 1;
                }
                t.truncate(k);
            }
            Body::Text(t)
        }
        Clip::Files(f) => Body::Files(f),
        Clip::Image { w, h, rgba } => Body::Image { w, h, hash: hash(&rgba), rgba: Some(Arc::new(rgba)) },
    };
    st.dirty = true;
    // copied again (or copied back from here): move it to the top
    if let Some(i) = st.items.iter().position(|it| same(&it.body, &body)) {
        let mut it = st.items.remove(i);
        it.at_ms = c.at_ms;
        if !c.source.is_empty() && !c.source.eq_ignore_ascii_case("KainzTools") {
            it.source = c.source;
        }
        st.items.insert(0, it);
        return;
    }
    let thumb_px = match &body {
        Body::Image { w, h, rgba: Some(px), .. } => Some(thumbnail(*w, *h, px)),
        _ => None,
    };
    st.next_id = st.next_id.max(1);
    let id = st.next_id;
    st.next_id += 1;
    st.items.insert(0, Item { id, body, source: c.source, at_ms: c.at_ms, pinned: false, thumb_px, thumb: None });
    trim(st);
}

/// Drop the oldest unpinned items past the limits (count, images, image memory).
fn trim(st: &mut State) {
    let (mut n, mut imgs, mut bytes) = (0usize, 0usize, 0usize);
    st.items.retain_mut(|it| {
        if it.pinned {
            return true;
        }
        n += 1;
        if let Body::Image { w, h, rgba, .. } = &mut it.body {
            imgs += 1;
            if rgba.is_some() {
                bytes += *w * *h * 4;
            }
            if imgs > MAX_IMAGES {
                return false;
            }
            if bytes > MAX_IMAGE_BYTES && imgs > 1 {
                return false;
            }
        }
        n <= MAX_ITEMS
    });
}

fn load(st: &mut State) {
    let Ok(s) = std::fs::read_to_string(dir().join("items.json")) else { return };
    let Ok(v) = serde_json::from_str::<Vec<Stored>>(&s) else { return };
    for s in v {
        let body = match s.kind.as_str() {
            "text" => Body::Text(s.text),
            "files" => Body::Files(s.files),
            "image" => Body::Image { w: s.w, h: s.h, hash: s.hash, rgba: None },
            _ => continue,
        };
        let thumb_px = if s.kind == "image" { std::fs::read(dir().join(format!("{}.thumb.png", s.id))).ok().and_then(|b| crate::png::read(&b)) } else { None };
        if s.kind == "image" && thumb_px.is_none() && !dir().join(format!("{}.png", s.id)).exists() {
            continue;
        }
        st.next_id = st.next_id.max(s.id + 1);
        st.items.push(Item { id: s.id, body, source: s.source, at_ms: s.at_ms, pinned: s.pinned, thumb_px, thumb: None });
    }
}

/// Write the kept items (pinned, or all with `keep`) to the clipboard folder, on a worker thread.
fn persist(st: &State, keep: bool) {
    let mut stored = Vec::new();
    let mut images = Vec::new();
    for it in st.items.iter().filter(|it| it.pinned || keep) {
        let (kind, text, files, w, h, hash) = match &it.body {
            Body::Text(t) => ("text", t.clone(), Vec::new(), 0, 0, 0),
            Body::Files(f) => ("files", String::new(), f.clone(), 0, 0, 0),
            Body::Image { w, h, hash, rgba } => {
                images.push((it.id, *w, *h, rgba.clone(), it.thumb_px.clone()));
                ("image", String::new(), Vec::new(), *w, *h, *hash)
            }
        };
        stored.push(Stored { id: it.id, kind: kind.into(), text, files, w, h, hash, source: it.source.clone(), at_ms: it.at_ms, pinned: it.pinned });
    }
    std::thread::spawn(move || {
        let d = dir();
        if stored.is_empty() && !d.exists() {
            return;
        }
        let _ = std::fs::create_dir_all(&d);
        for (id, w, h, px, thumb) in &images {
            let full = d.join(format!("{id}.png"));
            if !full.exists() {
                if let Some(px) = px {
                    crate::png::write_rgba(&full, *w, *h, px);
                }
            }
            let tp = d.join(format!("{id}.thumb.png"));
            if !tp.exists() {
                if let Some((tw, th, t)) = thumb {
                    crate::png::write_rgba(&tp, *tw, *th, t);
                }
            }
        }
        if let Ok(j) = serde_json::to_string(&stored) {
            let tmp = d.join("items.json.tmp");
            if std::fs::write(&tmp, j).is_ok() {
                let _ = std::fs::rename(&tmp, d.join("items.json"));
            }
        }
        // pictures of items no longer kept go
        let keep_ids: std::collections::HashSet<u64> = stored.iter().map(|s| s.id).collect();
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if let Some(id) = name.strip_suffix(".png").map(|s| s.trim_end_matches(".thumb")).and_then(|s| s.parse::<u64>().ok()) {
                    if !keep_ids.contains(&id) {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        }
    });
}

/// Put an item back on the clipboard.
pub fn copy_back(it: &Item) -> bool {
    match &it.body {
        Body::Text(t) => crate::sys::copy(t),
        Body::Files(f) => crate::sys::copy_files(f),
        Body::Image { w, h, rgba, .. } => {
            let px = rgba.clone().or_else(|| std::fs::read(dir().join(format!("{}.png", it.id))).ok().and_then(|b| crate::png::read(&b)).map(|(_, _, px)| Arc::new(px)));
            px.is_some_and(|px| crate::sys::copy_image(*w, *h, &px))
        }
    }
}

fn kind_matches(it: &Item, filter: usize) -> bool {
    match filter {
        1 => matches!(it.body, Body::Text(_)),
        2 => matches!(it.body, Body::Image { .. }),
        3 => matches!(it.body, Body::Files(_)),
        4 => it.pinned,
        _ => true,
    }
}

fn search_matches(it: &Item, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let hay = match &it.body {
        Body::Text(t) => t.to_lowercase(),
        Body::Files(f) => f.join("\n").to_lowercase(),
        Body::Image { .. } => "image picture screenshot".into(),
    };
    hay.contains(q) || it.source.to_lowercase().contains(q)
}

pub fn ago(now_ms: i64, at_ms: i64) -> String {
    let s = ((now_ms - at_ms) / 1000).max(0);
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => {
            let d = s / 86_400;
            format!("{d} day{} ago", if d == 1 { "" } else { "s" })
        }
    }
}

fn row_h(it: &Item) -> f32 {
    if matches!(it.body, Body::Image { .. }) {
        112.0
    } else {
        68.0
    }
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let paused = app.s.clipboard.paused;
    let n = app.clip.items.len();
    let sub = if paused { "Paused, nothing new is saved".to_string() } else { format!("{n} item{}  \u{00B7}  click one to copy it again", if n == 1 { "" } else { "s" }) };
    let body = crate::app::page_title(ui, &p, content, "Clipboard", &sub);

    // ---- toolbar: search, filter, pause, more
    let y = body.top();
    let more = Rect::from_min_size(pos2(body.right() - 32.0, y), vec2(32.0, 32.0));
    let pr = Rect::from_min_size(pos2(more.left() - 8.0 - 108.0, y), vec2(108.0, 32.0));
    let avail = pr.left() - 24.0 - body.left();
    let sw = (avail * 0.42).clamp(150.0, 280.0);
    let sr = Rect::from_min_size(pos2(body.left(), y), vec2(sw, 32.0));
    w::text_box(ui, &p, sr, Id::new("clip-search"), &mut app.clip.search, "Search clipboard", Some(glyph::SEARCH));
    let seg = Rect::from_min_size(pos2(sr.right() + 12.0, y), vec2((avail - sw).min(380.0), 32.0));
    if let Some(i) = cards::segmented(ui, &p, seg, Id::new("clip-filter"), &FILTERS, app.s.clipboard.filter) {
        app.s.clipboard.filter = i;
    }
    if cards::icon_text_button(ui, &p, pr, Id::new("clip-pause"), if paused { glyph::PLAY } else { glyph::PAUSE }, if paused { "Resume" } else { "Pause" }, paused) {
        app.s.clipboard.paused = !paused;
        app.toast(if paused { "Saving copies again" } else { "Paused. Copies aren't saved until you resume" });
    }
    if cards::tool_button(ui, &p, more, Id::new("clip-more"), glyph::MORE, "More") {
        let items = vec![
            MenuItem::check("clip:keep", "Keep history after restart", app.s.clipboard.keep),
            MenuItem::Sep,
            MenuItem::act_if("clip:clear", "Clear all but pinned", glyph::DELETE, app.clip.items.iter().any(|i| !i.pinned)),
            MenuItem::act("clip:folder", "Open the clipboard folder", glyph::FOLDER),
        ];
        app.open_menu(ui.ctx(), more.left_bottom() + vec2(-200.0, 4.0), items);
    }
    match app.take_pick("clip:") {
        Some("clip:keep") => {
            app.s.clipboard.keep = !app.s.clipboard.keep;
            app.clip.dirty = true;
            app.toast(if app.s.clipboard.keep { "History is kept across restarts" } else { "Only pinned items are kept across restarts" });
        }
        Some("clip:clear") => {
            app.clip.items.retain(|i| i.pinned);
            app.clip.dirty = true;
        }
        Some("clip:folder") => {
            let _ = std::fs::create_dir_all(dir());
            crate::sys::shell::open(&dir().to_string_lossy());
        }
        _ => {}
    }
    item_menu_pick(app);

    // ---- the list
    let foot_h = 26.0;
    let list = Rect::from_min_max(pos2(body.left(), y + 48.0), pos2(body.right(), body.bottom() - foot_h));
    let q = app.clip.search.trim().to_lowercase();
    let filter = app.s.clipboard.filter;
    let shown: Vec<usize> = app.clip.items.iter().enumerate().filter(|(_, it)| kind_matches(it, filter) && search_matches(it, &q)).map(|(i, _)| i).collect();
    let foot = if app.s.clipboard.keep { "History is kept across restarts." } else { "Only pinned items are kept across restarts." };
    ui.painter().text(
        pos2(body.left(), body.bottom() - 8.0),
        Align2::LEFT_CENTER,
        format!("{foot}  Password managers and anything marked private are never saved."),
        font(12.0),
        p.text3,
    );
    if shown.is_empty() {
        empty(ui, &p, list, n == 0, paused);
        return;
    }
    let gap = 6.0;
    let total: f32 = shown.iter().map(|&i| row_h(&app.clip.items[i]) + gap).sum();
    let now = crate::sys::now_ms();
    let ctx = ui.ctx().clone();
    let mut act: Option<(u64, &'static str)> = None;
    super::scroll_body(ui, list, "clip-scroll", total, |ui, r| {
        let vis = ui.clip_rect();
        let mut yy = r.top();
        for &i in &shown {
            let it = &mut app.clip.items[i];
            let rr = Rect::from_min_size(pos2(r.left(), yy), vec2(r.width(), row_h(it)));
            yy += rr.height() + gap;
            if !rr.intersects(vis) {
                continue;
            }
            if let Some(a) = row(ui, &ctx, &p, rr, it, now) {
                act = Some((it.id, a));
            }
        }
    });
    if let Some((id, a)) = act {
        do_action(app, ui.ctx(), id, a);
    }
}

fn empty(ui: &Ui, p: &Palette, r: Rect, nothing: bool, paused: bool) {
    let c = pos2(r.center().x, r.top() + (r.height() * 0.35).min(180.0));
    ui.painter().circle_filled(c, 34.0, p.g(if p.dark { 0x33 } else { 0xE6 }));
    ui.painter().text(c, Align2::CENTER_CENTER, "\u{E77F}", icon(28.0), p.text2);
    let (t, s) = if !nothing {
        ("No matches", "Try another word or filter.")
    } else if paused {
        ("Paused", "Resume to start saving what you copy.")
    } else {
        ("Nothing copied yet", "Copy text, an image or files anywhere and it shows up here.")
    };
    ui.painter().text(c + vec2(0.0, 58.0), Align2::CENTER_CENTER, t, semi(16.0), p.text);
    ui.painter().text(c + vec2(0.0, 82.0), Align2::CENTER_CENTER, s, font(13.0), p.text2);
}

/// One history row. Returns an action: "copy", "pin", "delete", "menu".
fn row(ui: &mut Ui, ctx: &egui::Context, p: &Palette, r: Rect, it: &mut Item, now: i64) -> Option<&'static str> {
    let id = Id::new("clip-row").with(it.id);
    let resp = ui.interact(r, id, Sense::click());
    let hov = resp.hovered();
    ui.painter().rect_filled(r, w::r(8), p.card);
    if hov {
        ui.painter().rect_filled(r.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.7));
    }
    ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, if it.pinned { p.accent.gamma_multiply(0.45) } else { p.card_border }), StrokeKind::Inside);
    let mut out = None;
    if resp.clicked() {
        out = Some("copy");
    }
    if resp.secondary_clicked() {
        out = Some("menu");
    }
    // left: a glyph badge, or the picture
    let mut x = r.left() + 16.0;
    match &it.body {
        Body::Image { .. } => {
            if it.thumb.is_none() {
                if let Some((tw, th, px)) = &it.thumb_px {
                    it.thumb = Some(ctx.load_texture(format!("clip-{}", it.id), egui::ColorImage::from_rgba_unmultiplied([*tw, *th], px), egui::TextureOptions::LINEAR));
                }
            }
            let ih = r.height() - 20.0;
            if let Some(t) = &it.thumb {
                let [tw, th] = t.size();
                let iw = (ih * tw as f32 / th.max(1) as f32).clamp(40.0, 170.0);
                let ir = Rect::from_min_size(pos2(x, r.top() + 10.0), vec2(iw, ih));
                // checkerboard under transparent pixels
                ui.painter().rect_filled(ir, w::r(4), p.g(if p.dark { 0x2A } else { 0xEE }));
                ui.painter().image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                ui.painter().rect_stroke(ir, w::r(4), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
                x = ir.right() + 16.0;
            } else {
                x += 48.0;
            }
        }
        b => {
            let g = if matches!(b, Body::Files(_)) { "\u{E8A5}" } else { "\u{E8D2}" };
            let c = pos2(x + 16.0, r.center().y);
            ui.painter().circle_filled(c, 16.0, p.accent.gamma_multiply(if p.dark { 0.16 } else { 0.12 }));
            ui.painter().text(c, Align2::CENTER_CENTER, g, icon(14.0), p.accent);
            x += 48.0;
        }
    }
    let right = r.right() - if hov || it.pinned { 84.0 } else { 16.0 };
    let tw = (right - x).max(40.0);
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(x, r.top()), pos2(right, r.bottom())));
    let meta;
    match &it.body {
        Body::Text(t) => {
            let flat: String = t.chars().take(600).map(|c| if c == '\t' { ' ' } else { c }).collect::<String>().replace("\r\n", "\n");
            let flat = flat.trim_start_matches(['\n', ' ']).to_string();
            let mut job = egui::text::LayoutJob::simple(flat, font(13.0), p.text, tw);
            job.wrap.max_rows = 2;
            job.wrap.break_anywhere = true;
            let g = ui.painter().layout_job(job);
            clip.galley(pos2(x, r.top() + 12.0), g, p.text);
            let chars = t.chars().count();
            meta = format!("{chars} character{}", if chars == 1 { "" } else { "s" });
        }
        Body::Files(f) => {
            let title = if f.len() == 1 { std::path::Path::new(&f[0]).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { format!("{} files", f.len()) };
            clip.text(pos2(x, r.top() + 20.0), Align2::LEFT_CENTER, title, semi(13.0), p.text);
            let detail = if f.len() == 1 { f[0].clone() } else { f.iter().filter_map(|s| std::path::Path::new(s).file_name()).map(|s| s.to_string_lossy().to_string()).collect::<Vec<_>>().join(", ") };
            clip.text(pos2(x, r.top() + 38.0), Align2::LEFT_CENTER, detail, font(12.0), p.text2);
            meta = String::new();
        }
        Body::Image { w: iw, h: ih, .. } => {
            clip.text(pos2(x, r.top() + 24.0), Align2::LEFT_CENTER, "Image", semi(13.0), p.text);
            clip.text(pos2(x, r.top() + 44.0), Align2::LEFT_CENTER, format!("{iw} \u{00D7} {ih}"), font(12.0), p.text2);
            meta = String::new();
        }
    }
    let src = if it.source.is_empty() { String::new() } else { format!("{}  \u{00B7}  ", it.source) };
    let extra = if meta.is_empty() { String::new() } else { format!("  \u{00B7}  {meta}") };
    clip.text(pos2(x, r.bottom() - 14.0), Align2::LEFT_CENTER, format!("{src}{}{extra}", ago(now, it.at_ms)), font(11.0), p.text3);

    // right: pin + delete
    let pin = Rect::from_center_size(pos2(r.right() - 58.0, r.center().y), vec2(32.0, 32.0));
    let del = Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), vec2(32.0, 32.0));
    if hov || it.pinned || ui.rect_contains_pointer(pin) || ui.rect_contains_pointer(del) {
        let pr = ui.interact(pin, id.with("pin"), Sense::click());
        if pr.hovered() {
            ui.painter().rect_filled(pin, w::r(4), p.hover);
        }
        ui.painter().text(pin.center(), Align2::CENTER_CENTER, if it.pinned { "\u{E841}" } else { "\u{E718}" }, icon(14.0), if it.pinned { p.accent } else { p.text2 });
        if pr.on_hover_text(if it.pinned { "Unpin" } else { "Pin: keep it" }).clicked() {
            out = Some("pin");
        }
    }
    if hov || ui.rect_contains_pointer(del) || ui.rect_contains_pointer(pin) {
        let dr = ui.interact(del, id.with("del"), Sense::click());
        if dr.hovered() {
            ui.painter().rect_filled(del, w::r(4), p.hover);
        }
        ui.painter().text(del.center(), Align2::CENTER_CENTER, glyph::DELETE, icon(14.0), p.text2);
        if dr.on_hover_text("Delete").clicked() {
            out = Some("delete");
        }
    }
    out
}

fn do_action(app: &mut App, ctx: &egui::Context, id: u64, a: &'static str) {
    let Some(i) = app.clip.items.iter().position(|it| it.id == id) else { return };
    match a {
        "copy" => {
            let ok = copy_back(&app.clip.items[i]);
            app.toast(if ok { "Copied" } else { "Couldn't copy that" });
        }
        "pin" => {
            let it = &mut app.clip.items[i];
            it.pinned = !it.pinned;
            app.clip.dirty = true;
        }
        "delete" => {
            app.clip.items.remove(i);
            app.clip.dirty = true;
        }
        "menu" => {
            let it = &app.clip.items[i];
            let mut items = vec![MenuItem::act("clipm:copy", "Copy", glyph::COPY), MenuItem::act("clipm:pin", if it.pinned { "Unpin" } else { "Pin" }, "\u{E718}")];
            if let Body::Files(f) = &it.body {
                if !f.is_empty() {
                    items.push(MenuItem::act("clipm:reveal", "Show in File Explorer", glyph::FOLDER));
                }
            }
            items.push(MenuItem::Sep);
            items.push(MenuItem::act("clipm:delete", "Delete", glyph::DELETE));
            app.clip.menu_for = Some(id);
            let at = ctx.pointer_latest_pos().unwrap_or_default();
            app.open_menu(ctx, at, items);
        }
        _ => {}
    }
}

fn item_menu_pick(app: &mut App) {
    let Some(pick) = app.take_pick("clipm:") else { return };
    let Some(id) = app.clip.menu_for.take() else { return };
    let ctx_free = |app: &mut App, a| {
        let Some(i) = app.clip.items.iter().position(|it| it.id == id) else { return };
        match a {
            "copy" => {
                let ok = copy_back(&app.clip.items[i]);
                app.toast(if ok { "Copied" } else { "Couldn't copy that" });
            }
            "pin" => {
                app.clip.items[i].pinned = !app.clip.items[i].pinned;
                app.clip.dirty = true;
            }
            "delete" => {
                app.clip.items.remove(i);
                app.clip.dirty = true;
            }
            "reveal" => {
                if let Body::Files(f) = &app.clip.items[i].body {
                    crate::sys::reveal(std::path::Path::new(&f[0]));
                }
            }
            _ => {}
        }
    };
    ctx_free(app, pick.trim_start_matches("clipm:"));
}

/// Home tile line.
pub fn tile_line(app: &App) -> String {
    let n = app.clip.items.len();
    if app.s.clipboard.paused {
        return "Paused".into();
    }
    match app.clip.items.first().map(|it| &it.body) {
        Some(Body::Text(t)) => format!("{n} saved  \u{00B7}  \u{201C}{}\u{201D}", t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect::<String>()),
        Some(Body::Image { w, h, .. }) => format!("{n} saved  \u{00B7}  image {w} \u{00D7} {h}"),
        Some(Body::Files(f)) => format!("{n} saved  \u{00B7}  {} file{}", f.len(), if f.len() == 1 { "" } else { "s" }),
        None => "Copy anything, it shows up here".into(),
    }
}

/// Screenshot runs: a believable history.
pub fn demo(st: &mut State) {
    let now = crate::sys::now_ms();
    let (w, h) = (640usize, 360usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let t = x as f32 / w as f32;
            let s = y as f32 / h as f32;
            px[i] = (40.0 + 180.0 * t) as u8;
            px[i + 1] = (60.0 + 90.0 * (1.0 - s)) as u8;
            px[i + 2] = (200.0 - 80.0 * t * s) as u8;
            px[i + 3] = 255;
            // a "window" in the middle
            if (180..460).contains(&x) && (90..270).contains(&y) {
                px[i] = 0xF3;
                px[i + 1] = 0xF3;
                px[i + 2] = 0xF5;
                if (180..460).contains(&x) && (90..112).contains(&y) {
                    px[i] = 0x2B;
                    px[i + 1] = 0x2D;
                    px[i + 2] = 0x31;
                }
            }
        }
    }
    let entries: Vec<(Clip, &str, i64)> = vec![
        (Clip::Text("cargo build --release && .\\target\\release\\KainzTools.exe --page clipboard".into()), "WindowsTerminal", 25),
        (Clip::Image { w, h, rgba: px }, "SnippingTool", 180),
        (Clip::Text("Meet at 7 by the north entrance, bring the HDMI cable and the spare controller".into()), "Discord", 600),
        (Clip::Files(vec!["C:\\Users\\Kainz\\Videos\\clips\\apex-3k-ranked.mp4".into(), "C:\\Users\\Kainz\\Videos\\clips\\apex-3k-ranked.png".into()]), "explorer", 1500),
        (Clip::Text("#60CDFF".into()), "KainzTools", 3600),
        (Clip::Text("fn lerp(a: f32, b: f32, t: f32) -> f32 {\n    a + (b - a) * t\n}".into()), "Code", 7200),
        (Clip::Text("https://github.com/emilk/egui/releases".into()), "chrome", 90_000),
    ];
    for (clip, src, ago_s) in entries.into_iter().rev() {
        add(st, Captured { clip, source: src.into(), at_ms: now - ago_s * 1000 });
    }
    if let Some(it) = st.items.iter_mut().find(|it| matches!(&it.body, Body::Text(t) if t.starts_with("Meet"))) {
        it.pinned = true;
    }
    if let Some(it) = st.items.iter_mut().find(|it| matches!(&it.body, Body::Text(t) if t.starts_with('#'))) {
        it.pinned = true;
    }
    st.loaded = true;
    st.dirty = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedupe_and_limits() {
        let mut st = State::default();
        let t = |s: &str, src: &str| Captured { clip: Clip::Text(s.into()), source: src.into(), at_ms: 0 };
        add(&mut st, t("a", "x"));
        add(&mut st, t("b", "x"));
        add(&mut st, t("a", "KainzTools"));
        assert_eq!(st.items.len(), 2);
        assert!(matches!(&st.items[0].body, Body::Text(s) if s == "a"));
        assert_eq!(st.items[0].source, "x", "copying back from here keeps the original app");
        st.items[1].pinned = true;
        for i in 0..300 {
            add(&mut st, t(&i.to_string(), "y"));
        }
        assert_eq!(st.items.iter().filter(|i| !i.pinned).count(), MAX_ITEMS);
        assert!(st.items.iter().any(|i| i.pinned), "pinned items survive the trim");
        let (tw, th, px) = thumbnail(1000, 500, &vec![200u8; 1000 * 500 * 4]);
        assert_eq!((tw, th), (320, 160));
        assert_eq!(px[0], 200);
    }
}
