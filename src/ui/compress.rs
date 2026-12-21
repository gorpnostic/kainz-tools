//! Compressor: zip / unzip, shrink a video to a size (Discord's 10 MB and friends) with FFmpeg, and make images
//! smaller. Drop files anywhere on the window or browse.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::sys::jobs::{self, ImageOpts, Job, VideoOpts};
use crate::sys::human_size;
use crate::theme::{font, glyph, icon, semi};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub tab: usize,
    pub zip_level: usize,
    pub video_mb: f32,
    pub video_res: usize,
    pub video_gpu: bool,
    pub img_fmt: usize,
    pub img_quality: f32,
    pub img_max: usize,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { tab: 0, zip_level: 2, video_mb: 10.0, video_res: 0, video_gpu: true, img_fmt: 0, img_quality: 82.0, img_max: 0 }
    }
}

#[derive(Default)]
pub struct State {
    pub files: Vec<PathBuf>,
    /// sizes measured once when added (folders are walked)
    pub sizes: std::collections::HashMap<PathBuf, u64>,
    pub job: Option<Arc<Job>>,
}

impl State {
    pub fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(|j| !j.done.load(Ordering::Relaxed))
    }
}

const TABS: [&str; 3] = ["Zip", "Video", "Images"];
const LEVELS: [(&str, i64); 4] = [("Store", 0), ("Fast", 1), ("Normal", 6), ("Smallest", 9)];
const SIZES: [(&str, f32); 5] = [("8 MB", 8.0), ("10 MB  Discord", 10.0), ("25 MB", 25.0), ("50 MB", 50.0), ("100 MB", 100.0)];
const RES: [(&str, Option<u32>); 5] = [("Auto", None), ("1080p", Some(1080)), ("720p", Some(720)), ("480p", Some(480)), ("Original", Some(100_000))];
const FMTS: [&str; 3] = ["jpg", "webp", "png"];
const MAXES: [(&str, Option<u32>); 5] = [("Original", None), ("3840", Some(3840)), ("1920", Some(1920)), ("1280", Some(1280)), ("800", Some(800))];

fn ext(p: &std::path::Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
fn is_video(p: &std::path::Path) -> bool {
    matches!(ext(p).as_str(), "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v" | "flv" | "wmv" | "ts")
}
fn is_image(p: &std::path::Path) -> bool {
    matches!(ext(p).as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif")
}

fn add_files(app: &mut App, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    // pick the tab the files belong to
    if paths.iter().all(|p| is_video(p)) {
        app.s.compress.tab = 1;
    } else if paths.iter().all(|p| is_image(p)) {
        app.s.compress.tab = 2;
    } else {
        app.s.compress.tab = 0;
    }
    if app.compress.job.as_ref().is_some_and(|j| j.done.load(Ordering::Relaxed)) {
        app.compress.job = None;
        app.compress.files.clear();
    }
    for p in paths {
        if !app.compress.files.contains(&p) {
            let sz = size_of(&p);
            app.compress.sizes.insert(p.clone(), sz);
            app.compress.files.push(p);
        }
    }
}

fn size_of(p: &std::path::Path) -> u64 {
    if p.is_dir() {
        let mut t = 0;
        let mut stack = vec![p.to_path_buf()];
        let mut n = 0;
        while let Some(d) = stack.pop() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    n += 1;
                    if n > 20000 {
                        return t;
                    }
                    match e.metadata() {
                        Ok(m) if m.is_dir() => stack.push(e.path()),
                        Ok(m) => t += m.len(),
                        _ => {}
                    }
                }
            }
        }
        t
    } else {
        std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
    }
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let hue = Page::Compress.hue();
    // files dropped anywhere on the window
    let (dropped, hovering) = ui.input(|i| (i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect::<Vec<_>>(), !i.raw.hovered_files.is_empty()));
    add_files(app, dropped);

    let body = crate::app::page_title(ui, &p, content, "Compressor", "Drop files anywhere on this window");
    let seg = Rect::from_min_size(pos2(body.right() - 300.0, content.top() + 16.0), vec2(300.0, 32.0));
    let busy = app.compress.busy();
    if let Some(i) = cards::segmented(ui, &p, seg, Id::new("ctab"), &TABS, app.s.compress.tab) {
        if !busy {
            app.s.compress.tab = i;
        }
    }

    let opts_w = 330.0f32.min(body.width() * 0.42);
    let left = Rect::from_min_max(body.min, pos2(body.right() - opts_w - 20.0, body.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 20.0, body.top()), body.max);

    // ---- files
    let tab = app.s.compress.tab;
    let (dz_title, dz_sub, dz_glyph) = match tab {
        1 => ("Drop a video", "or click to browse. MP4, MKV, MOV, WebM...", glyph::VIDEO),
        2 => ("Drop images", "or click to browse. PNG, JPG, WebP, BMP...", glyph::IMAGE),
        _ => ("Drop files or folders", "or click to browse. Drop a .zip to extract it", glyph::ARCHIVE),
    };
    if app.compress.files.is_empty() {
        let dz = cards::drop_zone(ui, &p, left, Id::new("dz"), dz_title, dz_sub, dz_glyph, hovering);
        if dz.clicked() {
            let mut d = rfd::FileDialog::new();
            d = match tab {
                1 => d.add_filter("Video", &["mp4", "mkv", "mov", "webm", "avi", "m4v"]),
                2 => d.add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "tif", "gif"]),
                _ => d,
            };
            if let Some(v) = d.pick_files() {
                add_files(app, v);
            }
        }
    } else {
        panel(ui, &p, left);
        let n = app.compress.files.len();
        let total: u64 = app.compress.files.iter().map(|f| app.compress.sizes.get(f).copied().unwrap_or(0)).sum();
        cards::caption(ui, &p, left.min + vec2(18.0, 16.0), &format!("{n} item{}  \u{00B7}  {}", if n == 1 { "" } else { "s" }, human_size(total)));
        if !busy {
            let ab = Rect::from_min_size(pos2(left.right() - 150.0, left.top() + 8.0), vec2(70.0, 30.0));
            if cards::button_at(ui, &p, ab, Id::new("cadd"), "Add", false, true) {
                if let Some(v) = rfd::FileDialog::new().pick_files() {
                    add_files(app, v);
                }
            }
            let cb = Rect::from_min_size(pos2(left.right() - 74.0, left.top() + 8.0), vec2(62.0, 30.0));
            if cards::button_at(ui, &p, cb, Id::new("cclr"), "Clear", false, true) {
                app.compress.files.clear();
                app.compress.job = None;
            }
        }
        let area = Rect::from_min_max(pos2(left.left() + 6.0, left.top() + 48.0), pos2(left.right() - 6.0, left.bottom() - 6.0));
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        cui.set_clip_rect(area);
        let mut remove = None;
        egui::ScrollArea::vertical().id_salt("cfiles").auto_shrink([false, false]).show(&mut cui, |ui| {
            for (i, f) in app.compress.files.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(area.width(), 44.0), Sense::hover());
                if resp.hovered() {
                    ui.painter().rect_filled(r, w::r(4), p.hover);
                }
                let g = if f.is_dir() { glyph::FOLDER_PLAIN } else if is_video(f) { glyph::VIDEO } else if is_image(f) { glyph::IMAGE } else if ext(f) == "zip" { glyph::ARCHIVE } else { "\u{E8A5}" };
                ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::CENTER_CENTER, g, icon(16.0), p.text2);
                let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 120.0, r.bottom())));
                clip.text(pos2(r.left() + 42.0, r.center().y - 8.0), Align2::LEFT_CENTER, &name, font(14.0), p.text);
                let dir = f.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
                clip.text(pos2(r.left() + 42.0, r.center().y + 10.0), Align2::LEFT_CENTER, dir, font(11.0), p.text3);
                ui.painter().text(pos2(r.right() - 48.0, r.center().y), Align2::RIGHT_CENTER, human_size(app.compress.sizes.get(f).copied().unwrap_or(0)), font(12.0), p.text2);
                if !busy {
                    let x = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(28.0, 28.0));
                    if cards::tool_button(ui, &p, x, Id::new("crm").with(i), glyph::DISMISS, "Remove") {
                        remove = Some(i);
                    }
                }
            }
        });
        if let Some(i) = remove {
            app.compress.files.remove(i);
        }
        if hovering {
            ui.painter().rect_filled(left, w::r(8), p.accent.gamma_multiply(0.12));
            ui.painter().rect_stroke(left, w::r(8), egui::Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
        }
    }

    // ---- options + action
    panel(ui, &p, right);
    let mut y = right.top() + 16.0;
    let x = right.left() + 18.0;
    let ow = right.width() - 36.0;
    let mut opt = |ui: &mut Ui, label: &str, y: &mut f32| {
        ui.painter().text(pos2(x, *y + 8.0), Align2::LEFT_CENTER, label, semi(13.0), p.text2);
        *y += 24.0;
    };
    let files = app.compress.files.clone();
    let single_zip = files.len() == 1 && ext(&files[0]) == "zip";
    match tab {
        1 => {
            opt(ui, "Target size", &mut y);
            let mut cy = y;
            let mut cx = x;
            for (label, mb) in SIZES {
                let g = ui.painter().layout_no_wrap(label.to_string(), font(13.0), p.text);
                let cw = g.size().x + 24.0;
                if cx + cw > x + ow {
                    cx = x;
                    cy += 38.0;
                }
                let r = Rect::from_min_size(pos2(cx, cy), vec2(cw, 32.0));
                let on = (app.s.compress.video_mb - mb).abs() < 0.01;
                if cards::button_at(ui, &p, r, Id::new("vmb").with(label), "", on, !busy) {
                    app.s.compress.video_mb = mb;
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font(13.0), if on { p.on_accent } else { p.text });
                cx += cw + 8.0;
            }
            y = cy + 44.0;
            let sr = Rect::from_min_size(pos2(x, y), vec2(150.0, 32.0));
            w::stepper(ui, &p, sr, Id::new("vmbs"), &mut app.s.compress.video_mb, 1.0, 1.0, 4000.0, " MB");
            y += 48.0;
            opt(ui, "Resolution", &mut y);
            let labels: Vec<&str> = RES.iter().map(|r| r.0).collect();
            if let Some(i) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x, y), vec2(ow, 32.0)), Id::new("vres"), &labels, app.s.compress.video_res) {
                app.s.compress.video_res = i;
            }
            y += 48.0;
            opt(ui, "Encoder", &mut y);
            if let Some(i) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x, y), vec2(ow, 32.0)), Id::new("venc"), &["GPU (fast)", "CPU (best quality)"], (!app.s.compress.video_gpu) as usize) {
                app.s.compress.video_gpu = i == 0;
            }
            y += 40.0;
            let note = if app.s.compress.video_gpu { "NVENC on your graphics card, a few seconds a clip" } else { "Two-pass x264, slower, lands right on the size" };
            ui.painter().text(pos2(x, y + 6.0), Align2::LEFT_CENTER, note, font(12.0), p.text3);
            y += 26.0;
        }
        2 => {
            opt(ui, "Format", &mut y);
            if let Some(i) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x, y), vec2(ow, 32.0)), Id::new("ifmt"), &["JPG", "WebP", "PNG"], app.s.compress.img_fmt) {
                app.s.compress.img_fmt = i;
            }
            y += 48.0;
            if app.s.compress.img_fmt != 2 {
                opt(ui, "Quality", &mut y);
                w::stepper(ui, &p, Rect::from_min_size(pos2(x, y), vec2(150.0, 32.0)), Id::new("iq"), &mut app.s.compress.img_quality, 1.0, 10.0, 100.0, "%");
                y += 48.0;
            }
            opt(ui, "Longest side", &mut y);
            let labels: Vec<&str> = MAXES.iter().map(|r| r.0).collect();
            if let Some(i) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x, y), vec2(ow, 32.0)), Id::new("imax"), &labels, app.s.compress.img_max) {
                app.s.compress.img_max = i;
            }
            y += 48.0;
        }
        _ => {
            if single_zip {
                ui.painter().text(pos2(x, y + 8.0), Align2::LEFT_CENTER, "This is a zip", semi(13.0), p.text2);
                y += 28.0;
                ui.painter().text(pos2(x, y + 6.0), Align2::LEFT_CENTER, "Extract puts it in a folder next to it.", font(12.0), p.text3);
                y += 30.0;
            } else {
                opt(ui, "Compression", &mut y);
                let labels: Vec<&str> = LEVELS.iter().map(|r| r.0).collect();
                if let Some(i) = cards::segmented(ui, &p, Rect::from_min_size(pos2(x, y), vec2(ow, 32.0)), Id::new("zlvl"), &labels, app.s.compress.zip_level) {
                    app.s.compress.zip_level = i;
                }
                y += 40.0;
                let note = ["No compression, instant. Good for already-packed files", "Quick, a bit bigger", "The usual balance", "Slowest, a few % smaller"][app.s.compress.zip_level.min(3)];
                ui.painter().text(pos2(x, y + 6.0), Align2::LEFT_CENTER, note, font(12.0), p.text3);
                y += 34.0;
                if files.is_empty() {
                    for (k, line) in ["Folders keep their structure", "Drop a .zip on its own to extract it", "Video and Images tabs shrink media with FFmpeg"].iter().enumerate() {
                        ui.painter().text(pos2(x, y + 6.0 + k as f32 * 22.0), Align2::LEFT_CENTER, format!("\u{2022}  {line}"), font(12.0), p.text2);
                    }
                    y += 70.0;
                }
                if !files.is_empty() {
                    let out = jobs::zip_target(&files);
                    ui.painter().text(pos2(x, y + 6.0), Align2::LEFT_CENTER, "Saves as", semi(13.0), p.text2);
                    let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(x, y), pos2(x + ow, y + 60.0)));
                    clip.text(pos2(x, y + 30.0), Align2::LEFT_CENTER, out.file_name().unwrap_or_default().to_string_lossy(), font(13.0), p.text);
                    y += 52.0;
                }
            }
        }
    }

    // job progress / result
    let ar = Rect::from_min_max(pos2(x, (y + 8.0).max(right.bottom() - 190.0)), pos2(x + ow, right.bottom() - 16.0));
    let job = app.compress.job.clone();
    match &job {
        Some(j) if !j.done.load(Ordering::Relaxed) => {
            let st = j.status.lock().unwrap().clone();
            ui.painter().text(pos2(ar.left(), ar.top() + 10.0), Align2::LEFT_CENTER, format!("{}  {:.0}%", j.title, j.frac() * 100.0), semi(14.0), p.text);
            let clip = ui.painter().with_clip_rect(Rect::from_min_max(ar.min, pos2(ar.right(), ar.bottom())));
            clip.text(pos2(ar.left(), ar.top() + 34.0), Align2::LEFT_CENTER, st, font(12.0), p.text2);
            cards::progress(ui.painter(), &p, Rect::from_min_size(pos2(ar.left(), ar.top() + 54.0), vec2(ar.width(), 4.0)), j.frac(), hue);
            let cb = Rect::from_min_size(pos2(ar.left(), ar.bottom() - 34.0), vec2(ar.width(), 34.0));
            if cards::button_at(ui, &p, cb, Id::new("ccancel"), "Cancel", false, true) {
                j.cancel.store(true, Ordering::Relaxed);
            }
        }
        _ => {
            if let Some(j) = &job {
                let res = j.result.lock().unwrap();
                match res.as_ref() {
                    Some(Ok(o)) => {
                        let saved = if o.in_bytes > 0 && o.out_bytes > 0 && o.out_bytes < o.in_bytes { format!("  \u{2212}{:.0}%", 100.0 - o.out_bytes as f64 * 100.0 / o.in_bytes as f64) } else { String::new() };
                        ui.painter().circle_filled(pos2(ar.left() + 10.0, ar.top() + 12.0), 10.0, Color32::from_rgb(0x6C, 0xCB, 0x5F));
                        ui.painter().text(pos2(ar.left() + 10.0, ar.top() + 12.0), Align2::CENTER_CENTER, glyph::CHECK, icon(10.0), Color32::BLACK);
                        ui.painter().text(pos2(ar.left() + 28.0, ar.top() + 12.0), Align2::LEFT_CENTER, format!("{} \u{2192} {}{saved}", human_size(o.in_bytes), human_size(o.out_bytes)), semi(14.0), p.text);
                        ui.painter().text(pos2(ar.left() + 28.0, ar.top() + 34.0), Align2::LEFT_CENTER, &o.note, font(12.0), p.text2);
                        if let Some(out) = o.outputs.first().cloned() {
                            let sb = Rect::from_min_size(pos2(ar.left(), ar.top() + 56.0), vec2(ar.width(), 32.0));
                            if cards::icon_text_button(ui, &p, sb, Id::new("creveal"), glyph::OPEN_FOLDER, "Show in folder", false) {
                                crate::sys::reveal(&out);
                            }
                        }
                    }
                    Some(Err(e)) => {
                        let red = Color32::from_rgb(0xFF, 0x99, 0xA4);
                        ui.painter().text(pos2(ar.left(), ar.top() + 12.0), Align2::LEFT_CENTER, "Didn't work", semi(14.0), red);
                        let g = ui.painter().layout(e.clone(), font(12.0), p.text2, ar.width());
                        ui.painter().galley(pos2(ar.left(), ar.top() + 26.0), g, p.text2);
                    }
                    None => {}
                }
            }
            // the action button
            let (label, g) = match tab {
                1 => ("Shrink video", glyph::VIDEO),
                2 => ("Compress images", glyph::IMAGE),
                _ if single_zip => ("Extract", glyph::OPEN_FOLDER),
                _ => ("Create zip", glyph::ARCHIVE),
            };
            let usable: Vec<PathBuf> = match tab {
                1 => files.iter().filter(|f| is_video(f)).cloned().collect(),
                2 => files.iter().filter(|f| is_image(f)).cloned().collect(),
                _ => files.clone(),
            };
            let br = Rect::from_min_size(pos2(ar.left(), ar.bottom() - 36.0), vec2(ar.width(), 36.0));
            if usable.is_empty() {
                cards::button_at(ui, &p, br, Id::new("cgo"), label, true, false);
                if !files.is_empty() {
                    ui.painter().text(pos2(br.center().x, br.top() - 14.0), Align2::CENTER_CENTER, "None of these files fit this tab", font(12.0), p.text3);
                }
            } else if cards::icon_text_button(ui, &p, br, Id::new("cgo"), g, label, true) {
                start(app, tab, usable, single_zip);
            }
        }
    }
}

fn start(app: &mut App, tab: usize, files: Vec<PathBuf>, single_zip: bool) {
    let s = app.s.compress.clone();
    app.compress.job = Some(match tab {
        1 => {
            let o = VideoOpts { target_mb: s.video_mb, height: RES[s.video_res.min(4)].1, gpu: s.video_gpu };
            jobs::spawn("Shrinking", move |j| {
                let mut last = Err("nothing to do".to_string());
                let mut tot = jobs::Outcome::default();
                for f in files {
                    last = jobs::video(f, o, j);
                    match &last {
                        Ok(r) => {
                            tot.in_bytes += r.in_bytes;
                            tot.out_bytes += r.out_bytes;
                            tot.outputs.extend(r.outputs.clone());
                            tot.note = r.note.clone();
                        }
                        Err(_) => return last,
                    }
                }
                last.map(|_| tot)
            })
        }
        2 => {
            let o = ImageOpts { format: FMTS[s.img_fmt.min(2)], quality: s.img_quality as u32, max_side: MAXES[s.img_max.min(4)].1 };
            jobs::spawn("Compressing", move |j| jobs::images(files, o, j))
        }
        _ if single_zip => {
            let f = files[0].clone();
            jobs::spawn("Extracting", move |j| jobs::unzip(f, j))
        }
        _ => {
            let out = jobs::zip_target(&files);
            let level = LEVELS[s.zip_level.min(3)].1;
            jobs::spawn("Zipping", move |j| jobs::zip(files, level, out, j))
        }
    });
}
