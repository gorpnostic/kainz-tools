//! Disk analyzer: pick a drive or folder, every core reads it in the background (`sys::diskscan`) and the sizes
//! fill in live. Look at a folder as a list, a grid, a pie, a treemap, or by file type; click a folder to go in.

use super::cards::{self, panel};
use super::chart;
use super::widgets as w;
use crate::app::App;
use crate::sys::diskscan::{self, Drive, Scan};
use crate::sys::human_size;
use crate::theme::{font, glyph, icon, light, semi, Palette};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const MODES: [&str; 5] = ["List", "Grid", "Pie", "Treemap", "Types"];
const FOLDER: &str = "\u{E8B7}";
const FILE: &str = "\u{E7C3}";
const FILES: &str = "\u{E8A5}";
const DRIVE: &str = "\u{EDA2}";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub mode: usize,
}

#[derive(Default)]
pub struct State {
    scan: Option<Arc<Scan>>,
    cur: u32,
    drives: Vec<Drive>,
    drives_at: f64,
    hover: Option<usize>,
}

impl State {
    pub fn busy(&self) -> bool {
        self.scan.as_ref().is_some_and(|s| !s.done.load(Ordering::Relaxed))
    }
}

#[derive(Clone)]
enum Kind {
    Dir(u32),
    File,
    /// "N smaller files"
    Rest,
}

#[derive(Clone)]
struct Item {
    name: String,
    size: u64,
    files: u64,
    kind: Kind,
}

/// The current folder's contents, biggest first.
fn snapshot(scan: &Scan, cur: u32) -> (Vec<Item>, u64, u64, Vec<(u32, String)>) {
    let t = scan.tree.lock().unwrap();
    let d = &t.dirs[cur as usize];
    let mut v: Vec<Item> = d.children.iter().map(|&c| {
        let c2 = &t.dirs[c as usize];
        Item { name: c2.name.to_string(), size: c2.size, files: c2.files, kind: Kind::Dir(c) }
    }).collect();
    v.extend(d.big.iter().map(|(n, s)| Item { name: n.to_string(), size: *s, files: 1, kind: Kind::File }));
    if d.rest_n > 0 {
        v.push(Item { name: format!("{} smaller file{}", d.rest_n, if d.rest_n == 1 { "" } else { "s" }), size: d.rest_size, files: d.rest_n as u64, kind: Kind::Rest });
    }
    v.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    let chain = t.chain(cur).into_iter().map(|i| (i, t.dirs[i as usize].name.to_string())).collect();
    (v, d.size, d.files, chain)
}

fn path_of(scan: &Scan, cur: u32, it: &Item) -> String {
    let t = scan.tree.lock().unwrap();
    match it.kind {
        Kind::Dir(i) => t.path(i),
        _ => {
            let base = t.path(cur);
            if base.ends_with('\\') { format!("{base}{}", it.name) } else { format!("{base}\\{}", it.name) }
        }
    }
}

fn start(app: &mut App, ctx: &egui::Context, root: &str) {
    let c = ctx.clone();
    if let Some(old) = &app.disk.scan {
        old.cancel.store(true, Ordering::Relaxed);
    }
    app.disk.scan = Some(diskscan::start(root, Arc::new(move || c.request_repaint())));
    app.disk.cur = 0;
}

fn pct(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0.0 } else { part as f32 / whole as f32 * 100.0 }
}

fn count(n: u64) -> String {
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

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let ctx = ui.ctx().clone();
    if app.cli.demo && app.disk.scan.is_none() && app.cli.tab != Some(0) {
        app.disk.scan = Some(diskscan::demo());
        if let Some(t) = app.cli.tab {
            app.s.disk.mode = (t - 1).min(4);
        }
    }
    // a folder dropped on the page is scanned
    let dropped = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).find(|p| p.is_dir()));
    if let Some(d) = dropped {
        start(app, &ctx, &d.to_string_lossy());
    }
    match app.disk.scan.clone() {
        None => pick(app, ui, content, &p),
        Some(scan) => browse(app, ui, content, &p, &scan),
    }
}

/// No scan yet: the drives, and "choose a folder".
fn pick(app: &mut App, ui: &mut Ui, content: Rect, p: &Palette) {
    let body = crate::app::page_title(ui, p, content, "Disk analyzer", "See what fills your drives");
    if app.disk.drives.is_empty() || app.now - app.disk.drives_at > 10.0 {
        app.disk.drives = if app.cli.demo {
            vec![
                Drive { root: "C:\\".into(), label: "Windows".into(), total: 1_000_204_886_016, free: 96_000_000_000, removable: false },
                Drive { root: "D:\\".into(), label: "Games".into(), total: 2_000_398_934_016, free: 1_210_000_000_000, removable: false },
                Drive { root: "E:\\".into(), label: "USB".into(), total: 64_000_000_000, free: 51_000_000_000, removable: true },
            ]
        } else {
            diskscan::drives()
        };
        app.disk.drives_at = app.now;
    }
    let drives = app.disk.drives.clone();
    let gap = 14.0;
    let cols = ((body.width() + gap) / (300.0 + gap)).floor().max(1.0) as usize;
    let cw = (body.width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = 128.0;
    ui.painter().text(pos2(body.left(), body.top() + 8.0), Align2::LEFT_CENTER, "Drives", semi(14.0), p.text);
    let y0 = body.top() + 28.0;
    let mut clicked = None;
    for (i, d) in drives.iter().enumerate() {
        let r = Rect::from_min_size(pos2(body.left() + (i % cols) as f32 * (cw + gap), y0 + (i / cols) as f32 * (ch + gap)), vec2(cw, ch));
        if drive_card(ui, p, r, d) {
            clicked = Some(d.root.clone());
        }
    }
    let n = drives.len() + 1;
    let fr = Rect::from_min_size(pos2(body.left() + ((n - 1) % cols) as f32 * (cw + gap), y0 + ((n - 1) / cols) as f32 * (ch + gap)), vec2(cw, ch));
    if cards::drop_zone(ui, p, fr, Id::new("disk-folder"), "Choose a folder", "or drop one here", glyph::FOLDER, false).clicked() {
        if let Some(f) = rfd::FileDialog::new().set_title("Scan a folder").pick_folder() {
            clicked = Some(f.to_string_lossy().to_string());
        }
    }
    let ty = fr.bottom() + 28.0;
    for (k, line) in [
        "Every core reads the drive at once, in the background at low priority, so it won't stutter a game.",
        "A full SSD takes a few seconds; a big hard drive can take a minute. Sizes fill in as it goes.",
    ]
    .iter()
    .enumerate()
    {
        ui.painter().text(pos2(body.left(), ty + k as f32 * 22.0), Align2::LEFT_CENTER, *line, font(13.0), p.text2);
    }
    if let Some(root) = clicked {
        let ctx = ui.ctx().clone();
        start(app, &ctx, &root);
    }
}

fn drive_card(ui: &mut Ui, p: &Palette, r: Rect, d: &Drive) -> bool {
    let resp = ui.interact(r, Id::new("drive").with(&d.root), Sense::click());
    let h = ui.ctx().animate_bool_with_time(Id::new("drive-h").with(&d.root), resp.hovered(), 0.15);
    panel(ui, p, r);
    if h > 0.0 {
        ui.painter().rect_filled(r.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.7 * h));
        ui.painter().rect_stroke(r, w::r(8), Stroke::new(1.0, p.disk.gamma_multiply(0.5 * h)), StrokeKind::Inside);
    }
    let used = d.total.saturating_sub(d.free);
    let frac = used as f32 / d.total.max(1) as f32;
    let low = d.free < d.total / 10;
    let col = if low { Color32::from_rgb(0xE8, 0x48, 0x55) } else { p.disk };
    cards::badge(ui.painter(), pos2(r.left() + 34.0, r.top() + 34.0), 18.0, DRIVE, col);
    let name = format!("{}  {}", d.root.trim_end_matches('\\'), if d.label.is_empty() { if d.removable { "USB drive" } else { "Local disk" } } else { &d.label });
    let clip = ui.painter().with_clip_rect(r.shrink(8.0));
    clip.text(pos2(r.left() + 64.0, r.top() + 27.0), Align2::LEFT_CENTER, name, semi(15.0), p.text);
    clip.text(pos2(r.left() + 64.0, r.top() + 45.0), Align2::LEFT_CENTER, if d.removable { "Removable" } else { "Fixed" }, font(12.0), p.text3);
    let bar = Rect::from_min_size(pos2(r.left() + 18.0, r.top() + 74.0), vec2(r.width() - 36.0, 8.0));
    cards::progress(ui.painter(), p, bar, frac, col);
    clip.text(pos2(r.left() + 18.0, r.bottom() - 24.0), Align2::LEFT_CENTER, format!("{} free of {}", human_size(d.free), human_size(d.total)), font(13.0), if low { col } else { p.text2 });
    ui.painter().text(pos2(r.right() - 18.0, r.bottom() - 24.0), Align2::RIGHT_CENTER, if h > 0.2 { "Scan" } else { "" }, semi(13.0), p.accent);
    resp.clicked()
}

fn browse(app: &mut App, ui: &mut Ui, content: Rect, p: &Palette, scan: &Arc<Scan>) {
    let ctx = ui.ctx().clone();
    let done = scan.done.load(Ordering::Relaxed);
    let (items, size, files, chain) = snapshot(scan, app.disk.cur);
    let sub = if done {
        format!("{} files, {} folders in {:.1} s", count(scan.files.load(Ordering::Relaxed)), count(scan.folders.load(Ordering::Relaxed)), scan.elapsed_ms() as f32 / 1000.0)
    } else {
        format!("Scanning...  {} files  \u{00B7}  {}  \u{00B7}  {:.1} s", count(scan.files.load(Ordering::Relaxed)), human_size(scan.bytes.load(Ordering::Relaxed)), scan.elapsed_ms() as f32 / 1000.0)
    };
    let body = crate::app::page_title(ui, p, content, "Disk analyzer", &sub);
    if !done {
        // a slim running bar under the title
        let t = (app.now * 0.8).fract() as f32;
        let track = Rect::from_min_size(pos2(body.left(), body.top() - 12.0), vec2(body.width(), 2.0));
        let x = track.left() + track.width() * (t * 1.3 - 0.3);
        let seg = Rect::from_min_max(pos2(x.max(track.left()), track.top()), pos2((x + track.width() * 0.3).min(track.right()), track.bottom()));
        if seg.width() > 0.0 {
            ui.painter().rect_filled(seg, 1.0, p.accent);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }

    // ---- row 1: up, breadcrumb | modes
    let y = body.top();
    let up = Rect::from_min_size(pos2(body.left(), y), vec2(32.0, 32.0));
    let can_up = chain.len() > 1;
    if cards::tool_button(ui, p, up, Id::new("disk-up"), "\u{E74A}", "Up a folder") && can_up {
        app.disk.cur = chain[chain.len() - 2].0;
    }
    let back_pressed = ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1) || (i.key_pressed(egui::Key::Backspace) && !ctx.egui_wants_keyboard_input()));
    if back_pressed && can_up {
        app.disk.cur = chain[chain.len() - 2].0;
    }
    let seg_w = 380.0f32.min(body.width() * 0.45);
    let seg = Rect::from_min_size(pos2(body.right() - seg_w, y), vec2(seg_w, 32.0));
    if let Some(m) = cards::segmented(ui, p, seg, Id::new("disk-mode"), &MODES, app.s.disk.mode) {
        app.s.disk.mode = m;
        app.disk.hover = None;
    }
    if let Some(c) = breadcrumb(ui, p, Rect::from_min_max(pos2(up.right() + 8.0, y), pos2(seg.left() - 12.0, y + 32.0)), &chain) {
        app.disk.cur = c;
    }

    // ---- row 2: this folder's size, actions
    let y2 = y + 48.0;
    let here = chain.last().map(|c| c.1.clone()).unwrap_or_default();
    let root_size = scan.tree.lock().unwrap().dirs[0].size;
    ui.painter().text(pos2(body.left(), y2 + 16.0), Align2::LEFT_CENTER, human_size(size), light(28.0), p.text);
    let sw = ui.painter().layout_no_wrap(human_size(size), light(28.0), p.text).size().x;
    let share = if app.disk.cur == 0 { format!("{} files in {}", count(files), here) } else { format!("{} files  \u{00B7}  {:.1}% of {}", count(files), pct(size, root_size), chain[0].1) };
    ui.painter().text(pos2(body.left() + sw + 14.0, y2 + 19.0), Align2::LEFT_CENTER, share, font(13.0), p.text2);
    let bx = body.right();
    let close = Rect::from_min_size(pos2(bx - 32.0, y2), vec2(32.0, 32.0));
    if cards::tool_button(ui, p, close, Id::new("disk-close"), glyph::CLOSE, "Back to drives") {
        if let Some(s) = &app.disk.scan {
            s.cancel.store(true, Ordering::Relaxed);
        }
        app.disk.scan = None;
        return;
    }
    let open = Rect::from_min_size(pos2(close.left() - 36.0, y2), vec2(32.0, 32.0));
    if cards::tool_button(ui, p, open, Id::new("disk-open"), glyph::FOLDER, "Open in File Explorer") {
        let path = scan.tree.lock().unwrap().path(app.disk.cur);
        crate::sys::shell::open(&path);
    }
    let again = Rect::from_min_size(pos2(open.left() - 36.0, y2), vec2(32.0, 32.0));
    if done {
        if cards::tool_button(ui, p, again, Id::new("disk-rescan"), glyph::RESTART, "Scan again") && !app.cli.demo {
            let root = scan.root.clone();
            start(app, &ctx, &root);
        }
    } else if cards::tool_button(ui, p, again, Id::new("disk-stop"), glyph::STOP, "Stop scanning") {
        scan.cancel.store(true, Ordering::Relaxed);
    }

    // ---- the view
    let foot = 24.0;
    let area = Rect::from_min_max(pos2(body.left(), y2 + 52.0), pos2(body.right(), body.bottom() - foot));
    let note = if app.s.disk.mode == 4 { "File types across the whole scan.  " } else { "" };
    ui.painter().text(
        pos2(body.left(), body.bottom() - 6.0),
        Align2::LEFT_CENTER,
        format!("{note}Hard-linked files count once per link (like Explorer). Online-only OneDrive files count as 0."),
        font(12.0),
        p.text3,
    );
    let mut go: Option<u32> = None;
    let mut reveal: Option<usize> = None;
    match app.s.disk.mode {
        0 => list(ui, p, area, &items, size, &mut go, &mut reveal),
        1 => grid(ui, p, area, &items, size, &mut go),
        2 => pie(app, ui, p, area, &items, size, &mut go),
        3 => treemap(app, ui, p, area, &items, size, &mut go),
        _ => types(ui, p, area, scan),
    }
    if items.is_empty() && app.s.disk.mode != 4 {
        let msg = if done { "Nothing in here" } else { "Reading..." };
        ui.painter().text(area.center(), Align2::CENTER_CENTER, msg, font(14.0), p.text2);
    }
    if let Some(i) = reveal {
        let path = path_of(scan, app.disk.cur, &items[i]);
        crate::sys::reveal(std::path::Path::new(&path));
    }
    if let Some(c) = go {
        app.disk.cur = c;
        app.disk.hover = None;
    }
}

/// Clickable path; long paths drop their middle. Returns the folder clicked.
fn breadcrumb(ui: &mut Ui, p: &Palette, r: Rect, chain: &[(u32, String)]) -> Option<u32> {
    let mut parts: Vec<(Option<u32>, String)> = chain.iter().map(|(i, n)| (Some(*i), n.trim_end_matches('\\').to_string())).collect();
    let width = |parts: &[(Option<u32>, String)]| parts.iter().map(|(_, n)| ui.painter().layout_no_wrap(n.clone(), font(14.0), p.text).size().x + 30.0).sum::<f32>();
    while parts.len() > 2 && width(&parts) > r.width() {
        if parts[1].0.is_some() {
            parts.insert(1, (None, "...".into()));
        }
        parts.remove(2);
    }
    let mut x = r.left();
    let mut out = None;
    let last = parts.len().saturating_sub(1);
    let clip = ui.painter().with_clip_rect(r);
    for (k, (idx, name)) in parts.iter().enumerate() {
        let g = ui.painter().layout_no_wrap(name.clone(), if k == last { semi(14.0) } else { font(14.0) }, p.text);
        let hr = Rect::from_min_size(pos2(x, r.top() + 2.0), vec2(g.size().x + 12.0, 28.0));
        if let Some(i) = idx {
            if k != last {
                let resp = ui.interact(hr.intersect(r), Id::new("crumb").with(i), Sense::click());
                if resp.hovered() {
                    clip.rect_filled(hr, w::r(4), p.hover);
                }
                if resp.clicked() {
                    out = Some(*i);
                }
            }
        }
        clip.galley(pos2(x + 6.0, r.center().y - g.size().y / 2.0), g, if k == last { p.text } else { p.text2 });
        x = hr.right();
        if k != last {
            clip.text(pos2(x + 6.0, r.center().y), Align2::CENTER_CENTER, glyph::CHEVRON_RIGHT_SMALL, icon(9.0), p.text3);
            x += 12.0;
        }
    }
    out
}

fn item_color(p: &Palette, i: usize, it: &Item) -> Color32 {
    match it.kind {
        Kind::Rest => p.g(if p.dark { 0x6A } else { 0xA8 }),
        _ => chart::cat(i, p.dark),
    }
}

fn glyph_of(it: &Item) -> &'static str {
    match it.kind {
        Kind::Dir(_) => FOLDER,
        Kind::File => FILE,
        Kind::Rest => FILES,
    }
}

fn list(ui: &mut Ui, p: &Palette, area: Rect, items: &[Item], total: u64, go: &mut Option<u32>, reveal: &mut Option<usize>) {
    let rh = 40.0;
    let biggest = items.first().map(|i| i.size).unwrap_or(1).max(1);
    super::scroll_body(ui, area, "disk-list", items.len() as f32 * rh, |ui, r| {
        let vis = ui.clip_rect();
        for (i, it) in items.iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left(), r.top() + i as f32 * rh), vec2(r.width(), rh - 2.0));
            if !row.intersects(vis) {
                continue;
            }
            let resp = ui.interact(row, Id::new("disk-row").with(i), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(row, w::r(4), p.hover);
            }
            let col = item_color(p, i, it);
            ui.painter().text(pos2(row.left() + 18.0, row.center().y), Align2::CENTER_CENTER, glyph_of(it), icon(15.0), col);
            let name_w = (row.width() * 0.38).max(160.0);
            let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.left() + 40.0 + name_w, row.bottom())));
            clip.text(pos2(row.left() + 40.0, row.center().y), Align2::LEFT_CENTER, &it.name, if matches!(it.kind, Kind::Dir(_)) { semi(13.0) } else { font(13.0) }, if matches!(it.kind, Kind::Rest) { p.text2 } else { p.text });
            // share bar
            let bx = row.left() + 52.0 + name_w;
            let bw = (row.right() - 250.0 - bx).max(40.0);
            let bar = Rect::from_min_size(pos2(bx, row.center().y - 4.0), vec2(bw, 8.0));
            ui.painter().rect_filled(bar, 4.0, p.g(if p.dark { 0x36 } else { 0xE6 }));
            let f = (it.size as f32 / biggest as f32).clamp(0.0, 1.0);
            if f > 0.0 {
                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2((bw * f).max(4.0), 8.0)), 4.0, col);
            }
            ui.painter().text(pos2(bar.right() + 72.0, row.center().y), Align2::RIGHT_CENTER, human_size(it.size), semi(13.0), p.text);
            ui.painter().text(pos2(bar.right() + 124.0, row.center().y), Align2::RIGHT_CENTER, format!("{:.1}%", pct(it.size, total)), font(12.0), p.text2);
            let extra = match it.kind {
                Kind::Dir(_) => format!("{} files", count(it.files)),
                _ => String::new(),
            };
            ui.painter().with_clip_rect(row).text(pos2(bar.right() + 138.0, row.center().y), Align2::LEFT_CENTER, extra, font(12.0), p.text3);
            if !matches!(it.kind, Kind::Rest) && resp.hovered() {
                let rb = Rect::from_center_size(pos2(row.right() - 20.0, row.center().y), vec2(30.0, 30.0));
                if cards::tool_button(ui, p, rb, Id::new("disk-reveal").with(i), glyph::FOLDER, "Show in File Explorer") {
                    *reveal = Some(i);
                }
            }
            if resp.clicked() {
                if let Kind::Dir(d) = it.kind {
                    *go = Some(d);
                }
            }
        }
    });
}

fn grid(ui: &mut Ui, p: &Palette, area: Rect, items: &[Item], total: u64, go: &mut Option<u32>) {
    let gap = 12.0;
    let cols = ((area.width() + gap) / (190.0 + gap)).floor().max(1.0) as usize;
    let tw = (area.width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let th = 132.0;
    let rows = items.len().div_ceil(cols);
    super::scroll_body(ui, area, "disk-grid", rows as f32 * (th + gap), |ui, r| {
        let vis = ui.clip_rect();
        for (i, it) in items.iter().enumerate() {
            let t = Rect::from_min_size(pos2(r.left() + (i % cols) as f32 * (tw + gap), r.top() + (i / cols) as f32 * (th + gap)), vec2(tw, th));
            if !t.intersects(vis) {
                continue;
            }
            let resp = ui.interact(t, Id::new("disk-tile").with(i), Sense::click());
            let col = item_color(p, i, it);
            panel(ui, p, t);
            if resp.hovered() {
                ui.painter().rect_filled(t.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.7));
                ui.painter().rect_stroke(t, w::r(8), Stroke::new(1.0, col.gamma_multiply(0.6)), StrokeKind::Inside);
            }
            cards::glow(ui.painter(), t.shrink(1.0), pos2(t.right() - 16.0, t.top() + 16.0), t.width().min(140.0), col, 0.12);
            cards::badge(ui.painter(), pos2(t.left() + 30.0, t.top() + 30.0), 15.0, glyph_of(it), col);
            ui.painter().text(pos2(t.right() - 14.0, t.top() + 30.0), Align2::RIGHT_CENTER, format!("{:.1}%", pct(it.size, total)), font(12.0), p.text2);
            let clip = ui.painter().with_clip_rect(t.shrink(8.0));
            clip.text(pos2(t.left() + 16.0, t.top() + 66.0), Align2::LEFT_CENTER, &it.name, semi(13.0), p.text);
            clip.text(pos2(t.left() + 16.0, t.top() + 92.0), Align2::LEFT_CENTER, human_size(it.size), light(20.0), p.text);
            let bar = Rect::from_min_size(pos2(t.left() + 16.0, t.bottom() - 18.0), vec2(t.width() - 32.0, 4.0));
            cards::progress(ui.painter(), p, bar, pct(it.size, total) / 100.0, col);
            if resp.clicked() {
                if let Kind::Dir(d) = it.kind {
                    *go = Some(d);
                }
            }
        }
    });
}

/// Top 11 + "Other" for the pie and the treemap.
fn slices(items: &[Item], n: usize) -> Vec<(usize, Item)> {
    let mut v: Vec<(usize, Item)> = items.iter().take(n).cloned().enumerate().collect();
    if items.len() > n {
        let rest: u64 = items[n..].iter().map(|i| i.size).sum();
        let files: u64 = items[n..].iter().map(|i| i.files).sum();
        v.push((usize::MAX, Item { name: format!("{} more", items.len() - n), size: rest, files, kind: Kind::Rest }));
    }
    v.retain(|(_, it)| it.size > 0);
    v
}

fn pie(app: &mut App, ui: &mut Ui, p: &Palette, area: Rect, items: &[Item], total: u64, go: &mut Option<u32>) {
    let sl = slices(items, 11);
    let sum: u64 = sl.iter().map(|s| s.1.size).sum::<u64>().max(1);
    let d = area.height().min(area.width() * 0.48).min(460.0);
    let c = pos2(area.left() + d / 2.0 + 10.0, area.top() + d / 2.0 + 6.0);
    let (ri, ro) = (d * 0.29, d * 0.48);
    let fracs: Vec<f32> = sl.iter().map(|s| s.1.size as f32 / sum as f32).collect();
    let pointer = ui.ctx().pointer_hover_pos();
    let mut hover = pointer.and_then(|at| chart::donut_hit(c, ri, ro + 8.0, &fracs, at));
    // legend
    let lx = c.x + d / 2.0 + 36.0;
    let lw = (area.right() - lx).max(160.0);
    let lh = 34.0;
    let ly0 = area.top() + ((d - sl.len() as f32 * lh) / 2.0).max(0.0);
    for (k, (i, it)) in sl.iter().enumerate() {
        let row = Rect::from_min_size(pos2(lx, ly0 + k as f32 * lh), vec2(lw, lh - 2.0));
        let resp = ui.interact(row, Id::new("pie-leg").with(k), Sense::click());
        if resp.hovered() {
            hover = Some(k);
        }
        if hover == Some(k) {
            ui.painter().rect_filled(row, w::r(4), p.hover);
        }
        let col = if *i == usize::MAX { item_color(p, 0, it) } else { item_color(p, *i, it) };
        ui.painter().rect_filled(Rect::from_center_size(pos2(row.left() + 14.0, row.center().y), vec2(12.0, 12.0)), w::r(3), col);
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - 150.0, row.bottom())));
        clip.text(pos2(row.left() + 30.0, row.center().y), Align2::LEFT_CENTER, &it.name, font(13.0), p.text);
        ui.painter().text(pos2(row.right() - 64.0, row.center().y), Align2::RIGHT_CENTER, human_size(it.size), semi(13.0), p.text);
        ui.painter().text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, format!("{:.1}%", pct(it.size, total)), font(12.0), p.text2);
        if resp.clicked() {
            if let Kind::Dir(dd) = it.kind {
                *go = Some(dd);
            }
        }
    }
    // the donut, from 12 o'clock clockwise
    let mut a = -std::f32::consts::FRAC_PI_2;
    for (k, (i, it)) in sl.iter().enumerate() {
        let span = fracs[k] * std::f32::consts::TAU;
        let col = if *i == usize::MAX { item_color(p, 0, it) } else { item_color(p, *i, it) };
        let pop = if hover == Some(k) { 8.0 } else { 0.0 };
        let gap = if sl.len() > 1 { 0.012 } else { 0.0 };
        chart::ring_segment(ui.painter(), c, ri, ro + pop, a + gap / 2.0, a + span - gap / 2.0, if hover.is_some() && hover != Some(k) { col.gamma_multiply(0.55) } else { col });
        a += span;
    }
    let hub = ui.interact(Rect::from_center_size(c, vec2(ro * 2.0, ro * 2.0)), Id::new("pie-hub"), Sense::click());
    if hub.clicked() {
        if let Some(k) = hover {
            if let Kind::Dir(dd) = sl[k].1.kind {
                *go = Some(dd);
            }
        }
    }
    if hover.is_some_and(|k| matches!(sl[k].1.kind, Kind::Dir(_))) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (t1, t2) = match hover {
        Some(k) => (human_size(sl[k].1.size), sl[k].1.name.clone()),
        None => (human_size(total), "in this folder".into()),
    };
    ui.painter().text(c - vec2(0.0, 10.0), Align2::CENTER_CENTER, t1, light(26.0), p.text);
    let g = ui.painter().layout_no_wrap(t2, font(12.0), p.text2);
    let gw = g.size().x.min(ri * 1.7);
    ui.painter().with_clip_rect(Rect::from_center_size(c + vec2(0.0, 18.0), vec2(gw, 20.0))).galley(pos2(c.x - gw / 2.0, c.y + 18.0 - g.size().y / 2.0), g, p.text2);
    app.disk.hover = hover;
}

fn treemap(app: &mut App, ui: &mut Ui, p: &Palette, area: Rect, items: &[Item], total: u64, go: &mut Option<u32>) {
    let sl = slices(items, 60);
    let sizes: Vec<f64> = sl.iter().map(|s| s.1.size as f64).collect();
    let rects = chart::treemap(&sizes, area);
    let pointer = ui.ctx().pointer_hover_pos().filter(|at| area.contains(*at));
    let mut hover = None;
    for (k, ((i, it), rr)) in sl.iter().zip(rects.iter()).enumerate() {
        let r = rr.shrink(1.0);
        if r.width() < 1.0 || r.height() < 1.0 {
            continue;
        }
        let col = if *i == usize::MAX { item_color(p, 0, it) } else { item_color(p, *i, it) };
        let hov = pointer.is_some_and(|at| rr.contains(at));
        if hov {
            hover = Some(k);
        }
        let base = if p.dark { col.gamma_multiply(0.78) } else { col };
        ui.painter().rect_filled(r, w::r(4), if hov { col } else { base });
        if hov {
            ui.painter().rect_stroke(r, w::r(4), Stroke::new(2.0, p.text), StrokeKind::Inside);
        }
        if r.width() > 64.0 && r.height() > 36.0 {
            let ink = if crate::theme::lum(col) > 0.45 { Color32::from_rgb(0x14, 0x16, 0x1A) } else { Color32::WHITE };
            let clip = ui.painter().with_clip_rect(r.shrink(6.0));
            clip.text(pos2(r.left() + 10.0, r.top() + 16.0), Align2::LEFT_CENTER, &it.name, semi(13.0), ink);
            clip.text(pos2(r.left() + 10.0, r.top() + 34.0), Align2::LEFT_CENTER, human_size(it.size), font(12.0), ink.gamma_multiply(0.8));
            if r.height() > 90.0 && r.width() > 110.0 {
                clip.text(pos2(r.left() + 10.0, r.bottom() - 16.0), Align2::LEFT_CENTER, format!("{:.1}%", pct(it.size, total)), light(20.0), ink.gamma_multiply(0.85));
            }
        }
    }
    let resp = ui.interact(area, Id::new("treemap"), Sense::click());
    if let Some(k) = hover {
        let it = &sl[k].1;
        if matches!(it.kind, Kind::Dir(_)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.on_hover_text(format!("{}\n{}  \u{00B7}  {:.1}%{}", it.name, human_size(it.size), pct(it.size, total), if matches!(it.kind, Kind::Dir(_)) { "\nClick to open" } else { "" }));
        if ui.ctx().input(|i| i.pointer.primary_clicked()) {
            if let Kind::Dir(d) = it.kind {
                *go = Some(d);
            }
        }
    }
    app.disk.hover = hover;
}

fn kind_of_ext(e: &str) -> &'static str {
    match e {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "flv" => "Video",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tga" | "dds" | "psd" | "tif" | "tiff" | "heic" | "exr" | "hdr" | "ico" => "Image",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "bnk" | "wem" => "Audio",
        "zip" | "7z" | "rar" | "gz" | "tar" | "xz" | "zst" | "cab" | "iso" | "img" | "vhd" | "vhdx" => "Archive / disk image",
        "pak" | "vpk" | "rpak" | "starpak" | "mbnk" | "bsa" | "ba2" | "upk" | "uasset" | "ucas" | "utoc" | "assets" | "bundle" | "forge" => "Game data",
        "exe" | "dll" | "sys" | "msi" | "msix" | "appx" | "so" | "lib" | "pdb" => "Programs",
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "c" | "cpp" | "h" | "hpp" | "cs" | "java" | "go" | "lua" | "json" | "toml" | "yaml" | "yml" | "html" | "css" | "rlib" | "rmeta" | "o" | "obj" => "Code / build",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv" | "odt" => "Documents",
        "sqlite" | "db" | "ldb" | "log" | "etl" | "dat" | "bin" | "tmp" | "cache" | "blob" => "Data / cache",
        "" => "No extension",
        _ => "",
    }
}

fn types(ui: &mut Ui, p: &Palette, area: Rect, scan: &Scan) {
    let (mut v, whole) = {
        let t = scan.tree.lock().unwrap();
        (t.exts.iter().map(|(e, (b, n))| (e.to_string(), *b, *n)).collect::<Vec<_>>(), t.dirs[0].size)
    };
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(80);
    let biggest = v.first().map(|x| x.1).unwrap_or(1).max(1);
    let rh = 38.0;
    super::scroll_body(ui, area, "disk-types", v.len() as f32 * rh, |ui, r| {
        let vis = ui.clip_rect();
        for (i, (e, bytes, n)) in v.iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left(), r.top() + i as f32 * rh), vec2(r.width(), rh - 2.0));
            if !row.intersects(vis) {
                continue;
            }
            if ui.rect_contains_pointer(row) {
                ui.painter().rect_filled(row, w::r(4), p.hover);
            }
            let col = chart::cat(i, p.dark);
            let chip = Rect::from_min_size(pos2(row.left() + 8.0, row.center().y - 11.0), vec2(64.0, 22.0));
            ui.painter().rect_filled(chip, w::r(4), col.gamma_multiply(if p.dark { 0.22 } else { 0.16 }));
            let label = if e.is_empty() { "-".to_string() } else { format!(".{e}") };
            ui.painter().with_clip_rect(chip).text(chip.center(), Align2::CENTER_CENTER, label, semi(12.0), col);
            ui.painter().text(pos2(chip.right() + 12.0, row.center().y), Align2::LEFT_CENTER, kind_of_ext(e), font(12.0), p.text2);
            let bx = row.left() + 260.0;
            let bw = (row.right() - 260.0 - bx).max(40.0);
            let bar = Rect::from_min_size(pos2(bx, row.center().y - 4.0), vec2(bw, 8.0));
            ui.painter().rect_filled(bar, 4.0, p.g(if p.dark { 0x36 } else { 0xE6 }));
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2((bw * *bytes as f32 / biggest as f32).max(4.0), 8.0)), 4.0, col);
            ui.painter().text(pos2(bar.right() + 80.0, row.center().y), Align2::RIGHT_CENTER, human_size(*bytes), semi(13.0), p.text);
            ui.painter().text(pos2(bar.right() + 136.0, row.center().y), Align2::RIGHT_CENTER, format!("{:.1}%", pct(*bytes, whole)), font(12.0), p.text2);
            ui.painter().text(pos2(row.right() - 8.0, row.center().y), Align2::RIGHT_CENTER, format!("{} files", count(*n)), font(12.0), p.text3);
        }
    });
}

/// Home tile line.
pub fn tile_line(app: &App) -> String {
    match &app.disk.scan {
        Some(s) if !s.done.load(Ordering::Relaxed) => format!("Scanning {}  {}", s.root.trim_end_matches('\\'), human_size(s.bytes.load(Ordering::Relaxed))),
        Some(s) => format!("{}  {}", s.root.trim_end_matches('\\'), human_size(s.bytes.load(Ordering::Relaxed))),
        None => "List, grid, pie, treemap".into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn thousands() {
        assert_eq!(super::count(1_400_731), "1,400,731");
        assert_eq!(super::count(12), "12");
    }
}
