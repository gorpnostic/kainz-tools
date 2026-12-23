//! Toolbox: small everyday tools on one page. Password generator, file hashes (with paste-to-verify), UUIDs,
//! Base64, Unix timestamps, text case + counts, QR codes (copy as an image), dice / random picks.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::sys::jobs::{self, Job};
use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub pw_len: f32,
    pub pw_upper: bool,
    pub pw_digits: bool,
    pub pw_symbols: bool,
    pub b64_decode: bool,
    pub qr_text: String,
    pub rand_min: f32,
    pub rand_max: f32,
    pub rand_list: String,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { pw_len: 20.0, pw_upper: true, pw_digits: true, pw_symbols: true, b64_decode: false, qr_text: String::new(), rand_min: 1.0, rand_max: 100.0, rand_list: String::new() }
    }
}

#[derive(Default)]
pub struct State {
    pub password: String,
    pub uuid: String,
    pub hash_job: Option<Arc<Job>>,
    pub expect: String,
    pub b64_in: String,
    pub ts_in: String,
    pub text: String,
    /// (text it was made from, modules, width)
    qr: Option<(String, Vec<bool>, usize)>,
    pub rand_out: String,
    rand_label: String,
    rand_at: f64,
}

impl State {
    pub fn busy(&self) -> bool {
        self.hash_job.as_ref().is_some_and(|j| !j.done.load(Ordering::Relaxed))
    }
}

fn gen_password(s: &Saved) -> String {
    let mut sets: Vec<&str> = vec!["abcdefghijkmnopqrstuvwxyz"];
    if s.pw_upper {
        sets.push("ABCDEFGHJKLMNPQRSTUVWXYZ");
    }
    if s.pw_digits {
        sets.push("23456789");
    }
    if s.pw_symbols {
        sets.push("!@#$%^&*-_=+?");
    }
    let all: Vec<char> = sets.concat().chars().collect();
    let n = s.pw_len as usize;
    loop {
        let pw: String = (0..n).map(|_| all[crate::sys::random_below(all.len() as u32) as usize]).collect();
        // at least one of each chosen kind
        if sets.iter().all(|set| pw.chars().any(|c| set.contains(c))) || n < sets.len() {
            return pw;
        }
    }
}

fn entropy_bits(s: &Saved) -> f32 {
    let mut pool = 25.0;
    if s.pw_upper {
        pool += 24.0;
    }
    if s.pw_digits {
        pool += 8.0;
    }
    if s.pw_symbols {
        pool += 13.0;
    }
    s.pw_len * (pool as f32).log2()
}

fn uuid_v4() -> String {
    let mut b = crate::sys::random_bytes(16);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').map(|b| match b {
        b'-' => b'+',
        b'_' => b'/',
        x => x,
    }).collect();
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0;
    for b in clean {
        let v = B64.iter().position(|x| *x == b)? as u32;
        buf = buf << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// Days since 1970-01-01 -> (y, m, d) (Howard Hinnant's civil_from_days).
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn fmt_date(unix_s: i64, offset_min: i64) -> String {
    let t = unix_s + offset_min * 60;
    let (y, m, d) = civil(t.div_euclid(86400));
    let sod = t.rem_euclid(86400);
    format!("{d} {} {y}, {:02}:{:02}:{:02}", MONTHS[(m - 1) as usize], sod / 3600, (sod / 60) % 60, sod % 60)
}

/// "2026-12-20", "2026-12-20 18:30", "2026-12-20T18:30:05" (local time) -> unix seconds
fn parse_date(s: &str, offset_min: i64) -> Option<i64> {
    let n: Vec<i64> = s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
    if n.len() < 3 || n[0] < 1000 {
        return None;
    }
    let days = days_from_civil(n[0], n[1].clamp(1, 12), n[2].clamp(1, 31));
    let secs = n.get(3).unwrap_or(&0) * 3600 + n.get(4).unwrap_or(&0) * 60 + n.get(5).unwrap_or(&0);
    Some(days * 86400 + secs - offset_min * 60)
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    if app.toolbox.password.is_empty() {
        app.toolbox.password = gen_password(&app.s.toolbox);
    }
    if app.toolbox.uuid.is_empty() {
        app.toolbox.uuid = uuid_v4();
    }
    let body = crate::app::page_title(ui, &p, content, "Toolbox", "");
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(body.expand2(vec2(0.0, 0.0))));
    cui.set_clip_rect(Rect::from_min_max(body.min - vec2(2.0, 2.0), pos2(body.right() + 14.0, content.bottom())));
    egui::ScrollArea::vertical().id_salt("toolbox").auto_shrink([false, false]).show(&mut cui, |ui| {
        let wdt = body.width() - 4.0;
        let two = wdt > 820.0;
        let cw = if two { (wdt - 20.0) / 2.0 } else { wdt };
        let banner_h = 96.0;
        let rx_h = super::rx::HEIGHT + 20.0;
        let (area, _) = ui.allocate_exact_size(vec2(wdt, banner_h + 20.0 + rx_h + if two { 4.0 * 270.0 - 20.0 } else { 8.0 * 270.0 - 20.0 }), Sense::hover());
        ruler_banner(app, ui, Rect::from_min_size(area.min, vec2(wdt, banner_h)));
        super::rx::card(app, ui, Rect::from_min_size(pos2(area.left(), area.top() + banner_h + 20.0), vec2(wdt, super::rx::HEIGHT)));
        let top = area.top() + banner_h + 20.0 + rx_h;
        let mut slots = Vec::new();
        for i in 0..8 {
            let (c, r) = if two { (i % 2, i / 2) } else { (0, i) };
            slots.push(Rect::from_min_size(pos2(area.left() + c as f32 * (cw + 20.0), top + r as f32 * 270.0), vec2(cw, 250.0)));
        }
        password(app, ui, slots[0]);
        hash(app, ui, slots[1]);
        uuid(app, ui, slots[2]);
        base64(app, ui, slots[3]);
        timestamp(app, ui, slots[4]);
        text(app, ui, slots[5]);
        qr(app, ui, slots[6]);
        random(app, ui, slots[7]);
    });
    let _ = (Page::Toolbox, semi(1.0));
}

/// Full-width card that launches the screen ruler, with a little ruler drawn on the right.
fn ruler_banner(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    let hue = Page::Toolbox.hue();
    let resp = ui.interact(r, Id::new("ruler-card"), Sense::click());
    panel(ui, &p, r);
    if resp.hovered() {
        ui.painter().rect_filled(r.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.5));
    }
    cards::glow(ui.painter(), r.shrink(1.0), pos2(r.left() + 40.0, r.center().y), r.height() * 2.2, hue, if p.dark { 0.10 } else { 0.08 });
    cards::badge(ui.painter(), pos2(r.left() + 40.0, r.center().y), 22.0, "\u{ED5E}", hue);
    ui.painter().text(pos2(r.left() + 76.0, r.center().y - 12.0), Align2::LEFT_CENTER, "Screen ruler", semi(16.0), p.text);
    let sub = ui.painter().text(pos2(r.left() + 76.0, r.center().y + 12.0), Align2::LEFT_CENTER, "Gaps, boxes and angles, anywhere on screen", font(13.0), p.text2);
    // the ruler drawing: ticks every 8 px, longer every 4th, a measured span on top
    let bw = 132.0;
    let br = Rect::from_min_size(pos2(r.right() - 20.0 - bw, r.center().y - 16.0), vec2(bw, 32.0));
    let show_art = r.width() > 760.0;
    let btn = Rect::from_min_size(pos2(if show_art { br.left() - 260.0 } else { r.right() - 20.0 - bw }, r.center().y - 16.0), vec2(bw, 32.0));
    if show_art {
        let art = Rect::from_min_max(pos2(btn.right() + 24.0, r.top() + 22.0), pos2(r.right() - 24.0, r.bottom() - 22.0));
        ui.painter().rect_filled(art, w::r(4), hue.gamma_multiply(if p.dark { 0.16 } else { 0.20 }));
        ui.painter().rect_stroke(art, w::r(4), egui::Stroke::new(1.0, hue.gamma_multiply(0.5)), egui::StrokeKind::Inside);
        let mut x = art.left() + 8.0;
        let mut i = 0;
        while x < art.right() - 4.0 {
            let len = if i % 4 == 0 { 14.0 } else { 7.0 };
            ui.painter().line_segment([pos2(x, art.bottom() - 1.0), pos2(x, art.bottom() - 1.0 - len)], egui::Stroke::new(1.0, hue.gamma_multiply(0.85)));
            x += 8.0;
            i += 1;
        }
        let (a, b) = (art.left() + 24.0, art.left() + 24.0 + 8.0 * 18.0);
        let y = art.top() + 12.0;
        ui.painter().line_segment([pos2(a, y), pos2(b, y)], egui::Stroke::new(1.5, p.text));
        ui.painter().line_segment([pos2(a, y - 5.0), pos2(a, y + 5.0)], egui::Stroke::new(1.5, p.text));
        ui.painter().line_segment([pos2(b, y - 5.0), pos2(b, y + 5.0)], egui::Stroke::new(1.5, p.text));
        ui.painter().text(pos2(b + 10.0, y), Align2::LEFT_CENTER, "144 px", semi(12.0), p.text);
    }
    let pb = btn.translate(vec2(-(bw + 10.0), 0.0));
    let two = pb.left() > sub.right() + 16.0;
    let hint = "Ctrl+Alt+R from anywhere";
    let hx = if two { (pb.left() + btn.right()) / 2.0 } else { btn.center().x };
    ui.painter().text(pos2(hx, btn.bottom() + 14.0), Align2::CENTER_CENTER, hint, font(11.0), p.text3);
    let go = cards::icon_text_button(ui, &p, btn.translate(vec2(0.0, -6.0)), Id::new("ruler-go"), "\u{ED5E}", "Measure", true);
    let pb = pb.translate(vec2(0.0, -6.0));
    let angle = two && cards::icon_text_button(ui, &p, pb, Id::new("ruler-angle"), "\u{EB3C}", "Protractor", false);
    if angle {
        app.protractor();
    } else if go || (resp.clicked() && !(two && ui.rect_contains_pointer(pb))) {
        app.ruler();
    }
}

fn head(ui: &Ui, p: &Palette, r: Rect, g: &str, title: &str, sub: &str) {
    panel(ui, p, r);
    cards::badge(ui.painter(), pos2(r.left() + 30.0, r.top() + 30.0), 16.0, g, Page::Toolbox.hue());
    ui.painter().text(pos2(r.left() + 56.0, r.top() + 22.0), Align2::LEFT_CENTER, title, semi(14.0), p.text);
    ui.painter().text(pos2(r.left() + 56.0, r.top() + 40.0), Align2::LEFT_CENTER, sub, font(12.0), p.text2);
}

/// Mono-ish value box with copy; returns true when copy clicked.
fn output(ui: &mut Ui, p: &Palette, r: Rect, id: Id, text: &str, size: f32) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    ui.painter().rect_filled(r, w::r(6), if p.dark { p.g(0x1F) } else { p.g(0xF5) });
    ui.painter().rect_stroke(r, w::r(6), egui::Stroke::new(1.0, if resp.hovered() { p.text3 } else { p.control_border }), egui::StrokeKind::Inside);
    let clip = ui.painter().with_clip_rect(r.shrink2(vec2(12.0, 0.0)));
    clip.text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, text, egui::FontId::monospace(size), p.text);
    ui.painter().text(pos2(r.right() - 18.0, r.center().y), Align2::CENTER_CENTER, glyph::COPY, icon(14.0), if resp.hovered() { p.text } else { p.text3 });
    resp.clicked()
}

fn password(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, glyph::KEY, "Password", "Random from Windows' crypto RNG");
    let pw = app.toolbox.password.clone();
    if output(ui, &p, Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 64.0), vec2(r.width() - 32.0, 44.0)), Id::new("pwout"), &pw, 15.0) {
        app.copy(&pw);
    }
    let bits = entropy_bits(&app.s.toolbox);
    let (label, col) = if bits < 50.0 { ("Weak", Color32::from_rgb(0xFF, 0x99, 0xA4)) } else if bits < 80.0 { ("Okay", Color32::from_rgb(0xF2, 0xA3, 0x3A)) } else if bits < 110.0 { ("Strong", Color32::from_rgb(0x6C, 0xCB, 0x5F)) } else { ("Overkill", Color32::from_rgb(0x4C, 0xC2, 0xFF)) };
    let bar = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 120.0), vec2(r.width() - 170.0, 4.0));
    cards::progress(ui.painter(), &p, bar, bits / 128.0, col);
    ui.painter().text(pos2(r.right() - 16.0, bar.center().y), Align2::RIGHT_CENTER, format!("{label}  \u{00B7}  {bits:.0} bits"), font(12.0), p.text2);
    let s = &mut app.s.toolbox;
    let before = (s.pw_len, s.pw_upper, s.pw_digits, s.pw_symbols);
    w::stepper(ui, &p, Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 140.0), vec2(130.0, 32.0)), Id::new("pwlen"), &mut s.pw_len, 1.0, 6.0, 128.0, " chars");
    let mut x = r.left() + 160.0;
    for (on, label) in [(&mut s.pw_upper, "A-Z"), (&mut s.pw_digits, "0-9"), (&mut s.pw_symbols, "!@#")] {
        let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, r.top() + 140.0), vec2(80.0, 32.0))));
        w::checkbox(&mut cu, &p, on, label);
        x += 78.0;
    }
    let changed = before != (s.pw_len, s.pw_upper, s.pw_digits, s.pw_symbols);
    let gb = Rect::from_min_size(pos2(r.left() + 16.0, r.bottom() - 48.0), vec2(140.0, 32.0));
    if cards::icon_text_button(ui, &p, gb, Id::new("pwgen"), glyph::RESTART, "New one", true) || changed {
        app.toolbox.password = gen_password(&app.s.toolbox);
    }
}

fn hash(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, glyph::LOCK, "File hash", "MD5, SHA-1, SHA-256, SHA-512. Paste a hash to check it");
    let job = app.toolbox.hash_job.clone();
    let area = Rect::from_min_max(pos2(r.left() + 16.0, r.top() + 60.0), pos2(r.right() - 16.0, r.bottom() - 14.0));
    match &job {
        None => {
            let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
            let dz = cards::drop_zone(ui, &p, area, Id::new("hdz"), "Choose a file", "click to browse", glyph::LOCK, hovering && ui.rect_contains_pointer(area));
            if dz.clicked() {
                if let Some(f) = rfd::FileDialog::new().pick_file() {
                    app.toolbox.hash_job = Some(jobs::spawn("Hashing", move |j| jobs::hash(f, j)));
                }
            }
            if let Some(f) = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
                if ui.rect_contains_pointer(area) {
                    app.toolbox.hash_job = Some(jobs::spawn("Hashing", move |j| jobs::hash(f, j)));
                }
            }
        }
        Some(j) if !j.done.load(Ordering::Relaxed) => {
            ui.painter().text(pos2(area.left(), area.top() + 20.0), Align2::LEFT_CENTER, format!("Hashing {}  {:.0}%", j.status.lock().unwrap(), j.frac() * 100.0), font(13.0), p.text);
            cards::progress(ui.painter(), &p, Rect::from_min_size(pos2(area.left(), area.top() + 40.0), vec2(area.width(), 4.0)), j.frac(), Page::Toolbox.hue());
        }
        Some(j) => {
            let res = j.result.lock().unwrap();
            match res.as_ref() {
                Some(Ok(o)) => {
                    let hs = o.hashes.clone().unwrap_or_default();
                    let name = o.note.clone();
                    let size = crate::sys::human_size(o.in_bytes);
                    drop(res);
                    let clip = ui.painter().with_clip_rect(Rect::from_min_max(area.min, pos2(area.right() - 80.0, area.bottom())));
                    clip.text(pos2(area.left(), area.top() + 4.0), Align2::LEFT_CENTER, format!("{name}  \u{00B7}  {size}"), font(12.0), p.text2);
                    let xb = Rect::from_min_size(pos2(area.right() - 70.0, area.top() - 10.0), vec2(70.0, 28.0));
                    if cards::button_at(ui, &p, xb, Id::new("hnew"), "Another", false, true) {
                        app.toolbox.hash_job = None;
                        app.toolbox.expect.clear();
                        return;
                    }
                    let expect = app.toolbox.expect.trim().to_lowercase();
                    let mut copy = None;
                    for (i, h) in hs.iter().enumerate() {
                        let rr = Rect::from_min_size(pos2(area.left() - 8.0, area.top() + 22.0 + i as f32 * 30.0), vec2(area.width() + 16.0, 28.0));
                        let hit = !expect.is_empty() && *h == expect;
                        if hit {
                            ui.painter().rect_filled(rr, w::r(4), Color32::from_rgb(0x6C, 0xCB, 0x5F).gamma_multiply(0.18));
                        }
                        if cards::value_row(ui, &p, rr, Id::new("hrow").with(i), crate::sys::HASHES[i], h) {
                            copy = Some(h.clone());
                        }
                    }
                    if let Some(c) = copy {
                        app.copy(&c);
                    }
                    let er = Rect::from_min_size(pos2(area.left(), area.bottom() - 32.0), vec2(area.width(), 32.0));
                    w::text_box(ui, &p, er, Id::new("hexp"), &mut app.toolbox.expect, "Paste the expected hash to compare", None);
                    if !expect.is_empty() {
                        let ok = hs.iter().any(|h| *h == expect);
                        let (t, c) = if ok { ("Match", Color32::from_rgb(0x6C, 0xCB, 0x5F)) } else { ("No match", Color32::from_rgb(0xFF, 0x99, 0xA4)) };
                        ui.painter().text(pos2(er.right() - 12.0, er.center().y), Align2::RIGHT_CENTER, t, semi(13.0), c);
                    }
                }
                Some(Err(e)) => {
                    let e = e.clone();
                    drop(res);
                    ui.painter().text(pos2(area.left(), area.top() + 14.0), Align2::LEFT_CENTER, e, font(13.0), Color32::from_rgb(0xFF, 0x99, 0xA4));
                    let xb = Rect::from_min_size(pos2(area.left(), area.top() + 40.0), vec2(100.0, 30.0));
                    if cards::button_at(ui, &p, xb, Id::new("hretry"), "Try another", false, true) {
                        app.toolbox.hash_job = None;
                    }
                }
                None => {}
            }
        }
    }
}

fn uuid(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, glyph::TAG, "UUID", "Version 4, random");
    let u = app.toolbox.uuid.clone();
    if output(ui, &p, Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 64.0), vec2(r.width() - 32.0, 44.0)), Id::new("uout"), &u, 15.0) {
        app.copy(&u);
    }
    let up = u.to_uppercase();
    let plain = u.replace('-', "");
    let guid = format!("{{{}}}", up);
    let mut y = r.top() + 122.0;
    for (i, (label, v)) in [("Upper", up), ("No dashes", plain), ("GUID", guid)].iter().enumerate() {
        let rr = Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(r.width() - 16.0, 28.0));
        if cards::value_row(ui, &p, rr, Id::new("uvar").with(i), label, v) {
            app.copy(v);
        }
        y += 30.0;
    }
    let gb = Rect::from_min_size(pos2(r.right() - 156.0, r.top() + 14.0), vec2(140.0, 32.0));
    if cards::icon_text_button(ui, &p, gb, Id::new("ugen"), glyph::RESTART, "New one", false) {
        app.toolbox.uuid = uuid_v4();
    }
}

fn base64(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, glyph::CODE, "Base64", "Text in, Base64 out (or back)");
    let seg = Rect::from_min_size(pos2(r.right() - 196.0, r.top() + 14.0), vec2(180.0, 30.0));
    if let Some(i) = cards::segmented(ui, &p, seg, Id::new("b64m"), &["Encode", "Decode"], app.s.toolbox.b64_decode as usize) {
        app.s.toolbox.b64_decode = i == 1;
    }
    let ir = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 64.0), vec2(r.width() - 32.0, 32.0));
    w::text_box(ui, &p, ir, Id::new("b64in"), &mut app.toolbox.b64_in, if app.s.toolbox.b64_decode { "Paste Base64" } else { "Type or paste text" }, None);
    let out = if app.s.toolbox.b64_decode {
        match b64_decode(&app.toolbox.b64_in) {
            Some(b) => String::from_utf8(b.clone()).unwrap_or_else(|_| format!("{} bytes of binary", b.len())),
            None => "Not valid Base64".into(),
        }
    } else {
        b64_encode(app.toolbox.b64_in.as_bytes())
    };
    let or = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 108.0), vec2(r.width() - 32.0, 44.0));
    if output(ui, &p, or, Id::new("b64out"), if app.toolbox.b64_in.is_empty() { "" } else { &out }, 13.0) && !app.toolbox.b64_in.is_empty() {
        app.copy(&out);
    }
    // URL-safe variant
    if !app.s.toolbox.b64_decode && !app.toolbox.b64_in.is_empty() {
        let url = out.replace('+', "-").replace('/', "_").trim_end_matches('=').to_string();
        let rr = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 164.0), vec2(r.width() - 16.0, 28.0));
        if cards::value_row(ui, &p, rr, Id::new("b64url"), "URL-safe", &url) {
            app.copy(&url);
        }
    }
}

fn timestamp(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, glyph::CALENDAR, "Unix time", "Now, or convert a timestamp / date");
    let now = crate::sys::now_ms() / 1000;
    let off = super::timer::local_offset_min();
    let nr = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 60.0), vec2(r.width() - 16.0, 30.0));
    if cards::value_row(ui, &p, nr, Id::new("tsnow"), "Now", &format!("{now}    {}", fmt_date(now, off))) {
        app.copy(&now.to_string());
    }
    let ir = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 104.0), vec2(r.width() - 32.0, 32.0));
    w::text_box(ui, &p, ir, Id::new("tsin"), &mut app.toolbox.ts_in, "1797791400  or  2026-12-20 18:30", None);
    let t = app.toolbox.ts_in.trim().to_string();
    if t.is_empty() {
        return;
    }
    let mut rows: Vec<(&str, String)> = Vec::new();
    if t.parse::<i64>().is_ok() {
        if let Ok(mut v) = t.parse::<i64>() {
            let ms = v.abs() > 100_000_000_000;
            if ms {
                v /= 1000;
            }
            rows.push(("Local", fmt_date(v, off)));
            rows.push(("UTC", fmt_date(v, 0)));
            let ago = now - v;
            let rel = if ago.abs() < 60 { format!("{} s", ago.abs()) } else if ago.abs() < 3600 { format!("{} min", ago.abs() / 60) } else if ago.abs() < 86400 * 2 { format!("{} h", ago.abs() / 3600) } else { format!("{} days", ago.abs() / 86400) };
            rows.push(("Relative", if ago >= 0 { format!("{rel} ago") } else { format!("in {rel}") }));
        }
    } else if let Some(v) = parse_date(&t, off) {
        rows.push(("Unix", v.to_string()));
        rows.push(("Unix ms", (v * 1000).to_string()));
        rows.push(("UTC", fmt_date(v, 0)));
    } else {
        rows.push(("", "Type a number or a date like 2026-12-20 18:30".into()));
    }
    let mut copy = None;
    for (i, (label, v)) in rows.iter().enumerate() {
        let rr = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 146.0 + i as f32 * 30.0), vec2(r.width() - 16.0, 28.0));
        if cards::value_row(ui, &p, rr, Id::new("tsr").with(i), label, v) {
            copy = Some(v.clone());
        }
    }
    if let Some(c) = copy {
        app.copy(&c);
    }
}

fn text(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, "\u{E8D2}", "Text", "Counts and case. Click a case to copy it");
    let ir = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 64.0), vec2(r.width() - 32.0, 32.0));
    w::text_box(ui, &p, ir, Id::new("txtin"), &mut app.toolbox.text, "Type or paste text", None);
    let t = app.toolbox.text.clone();
    let words = t.split_whitespace().count();
    let stats = format!("{} characters  \u{00B7}  {} without spaces  \u{00B7}  {words} words", t.chars().count(), t.chars().filter(|c| !c.is_whitespace()).count());
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 112.0), Align2::LEFT_CENTER, stats, font(12.0), p.text2);
    let words_v: Vec<String> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    let cap = |w: &String| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    let cases: Vec<(&str, String)> = vec![
        ("UPPER", t.to_uppercase()),
        ("lower", t.to_lowercase()),
        ("Title", t.split(' ').map(|w| cap(&w.to_lowercase())).collect::<Vec<_>>().join(" ")),
        ("camel", words_v.iter().enumerate().map(|(i, w)| if i == 0 { w.clone() } else { cap(w) }).collect()),
        ("snake", words_v.join("_")),
        ("kebab", words_v.join("-")),
    ];
    let mut x = r.left() + 16.0;
    let mut y = r.top() + 132.0;
    let mut copy = None;
    for (label, v) in &cases {
        let g = ui.painter().layout_no_wrap(label.to_string(), font(13.0), p.text);
        let cw = g.size().x + 26.0;
        if x + cw > r.right() - 16.0 {
            x = r.left() + 16.0;
            y += 38.0;
        }
        let br = Rect::from_min_size(pos2(x, y), vec2(cw, 30.0));
        if cards::button_at(ui, &p, br, Id::new("case").with(*label), label, false, !t.is_empty()) {
            copy = Some(v.clone());
        }
        x += cw + 8.0;
    }
    if let Some(c) = copy {
        app.copy(&c);
    }
}

/// QR modules (dark = true), cached on the text.
fn qr_modules(app: &mut App) -> Option<(Vec<bool>, usize)> {
    let t = app.s.toolbox.qr_text.clone();
    if t.is_empty() {
        return None;
    }
    if app.toolbox.qr.as_ref().map(|q| &q.0) != Some(&t) {
        let code = qrcode::QrCode::with_error_correction_level(t.as_bytes(), qrcode::EcLevel::M).ok();
        app.toolbox.qr = Some(match code {
            Some(c) => (t.clone(), c.to_colors().iter().map(|m| *m == qrcode::Color::Dark).collect(), c.width()),
            None => (t.clone(), Vec::new(), 0),
        });
    }
    let q = app.toolbox.qr.as_ref()?;
    if q.2 == 0 {
        None
    } else {
        Some((q.1.clone(), q.2))
    }
}

/// RGBA at `scale` px per module with a 4-module quiet zone.
fn qr_rgba(m: &[bool], n: usize, scale: usize) -> (usize, Vec<u8>) {
    let side = (n + 8) * scale;
    let mut px = vec![255u8; side * side * 4];
    for y in 0..n {
        for x in 0..n {
            if m[y * n + x] {
                for yy in 0..scale {
                    for xx in 0..scale {
                        let i = (((y + 4) * scale + yy) * side + (x + 4) * scale + xx) * 4;
                        px[i..i + 3].copy_from_slice(&[0x11, 0x11, 0x11]);
                    }
                }
            }
        }
    }
    (side, px)
}

fn qr(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, "\u{ED14}", "QR code", "Text or a link, scan it with your phone");
    let ir = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 64.0), vec2(r.width() - 32.0, 32.0));
    w::text_box(ui, &p, ir, Id::new("qrin"), &mut app.s.toolbox.qr_text, "https://... or any text", None);
    let side = (r.bottom() - 16.0 - (r.top() + 108.0)).min(r.width() * 0.45);
    let qr_r = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 108.0), vec2(side, side));
    ui.painter().rect_filled(qr_r, w::r(6), Color32::WHITE);
    let mods = qr_modules(app);
    let bx = qr_r.right() + 16.0;
    match &mods {
        Some((m, n)) => {
            let cell = ((side - 16.0) / *n as f32).floor().max(1.0);
            let o = qr_r.center() - vec2(cell * *n as f32, cell * *n as f32) / 2.0;
            let dark = p.g(0x11);
            for y in 0..*n {
                // merge runs of dark modules into one rect per run
                let mut x = 0;
                while x < *n {
                    if m[y * n + x] {
                        let x0 = x;
                        while x < *n && m[y * n + x] {
                            x += 1;
                        }
                        ui.painter().rect_filled(Rect::from_min_size(o + vec2(x0 as f32 * cell, y as f32 * cell), vec2((x - x0) as f32 * cell, cell)), 0.0, dark);
                    } else {
                        x += 1;
                    }
                }
            }
            ui.painter().text(pos2(bx, qr_r.top() + 10.0), Align2::LEFT_CENTER, format!("{n}\u{00D7}{n} modules"), font(12.0), p.text2);
            ui.painter().text(pos2(bx, qr_r.top() + 30.0), Align2::LEFT_CENTER, format!("{} bytes", app.s.toolbox.qr_text.len()), font(12.0), p.text3);
            let bw = (r.right() - 16.0 - bx).min(170.0);
            let (mv, nv) = (m.clone(), *n);
            if cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(bx, qr_r.bottom() - 76.0), vec2(bw, 32.0)), Id::new("qrcopy"), glyph::COPY, "Copy image", true) {
                let (s, px) = qr_rgba(&mv, nv, 10);
                if crate::sys::copy_image(s, s, &px) {
                    app.toast("QR code copied as an image");
                }
            }
            if cards::icon_text_button(ui, &p, Rect::from_min_size(pos2(bx, qr_r.bottom() - 36.0), vec2(bw, 32.0)), Id::new("qrsave"), glyph::DOWNLOAD, "Save PNG", false) {
                if let Some(f) = rfd::FileDialog::new().set_file_name("qr.png").add_filter("PNG", &["png"]).save_file() {
                    let (s, px) = qr_rgba(&mv, nv, 12);
                    crate::png::write(&f.to_string_lossy(), s, s, &px);
                    app.toast(format!("Saved {}", f.file_name().unwrap_or_default().to_string_lossy()));
                }
            }
        }
        None => {
            let msg = if app.s.toolbox.qr_text.is_empty() { "Type something above" } else { "Too long for a QR code" };
            ui.painter().text(qr_r.center(), Align2::CENTER_CENTER, "\u{ED14}", icon(40.0), p.g(0xC8));
            ui.painter().text(pos2(bx, qr_r.top() + 10.0), Align2::LEFT_CENTER, msg, font(12.0), p.text3);
        }
    }
}

fn random(app: &mut App, ui: &mut Ui, r: Rect) {
    let p = app.pal.clone();
    head(ui, &p, r, "\u{E8B1}", "Random", "Dice, coin flips, a number, or pick from a list");
    let s = &mut app.s.toolbox;
    let y = r.top() + 64.0;
    w::stepper(ui, &p, Rect::from_min_size(pos2(r.left() + 16.0, y), vec2(130.0, 32.0)), Id::new("rmin"), &mut s.rand_min, 1.0, -1_000_000.0, 1_000_000.0, "");
    ui.painter().text(pos2(r.left() + 162.0, y + 16.0), Align2::CENTER_CENTER, "to", font(13.0), p.text2);
    w::stepper(ui, &p, Rect::from_min_size(pos2(r.left() + 178.0, y), vec2(130.0, 32.0)), Id::new("rmax"), &mut s.rand_max, 1.0, -1_000_000.0, 1_000_000.0, "");
    let lr = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 108.0), vec2(r.width() - 32.0, 32.0));
    w::text_box(ui, &p, lr, Id::new("rlist"), &mut s.rand_list, "Or pick from a list: pizza, sushi, tacos", None);

    // result, with a short "rolling" shuffle so it feels like a roll
    let now = app.now;
    let age = (now - app.toolbox.rand_at) as f32;
    let rolling = age < 0.35 && app.toolbox.rand_at > 0.0 && !app.toolbox.rand_out.is_empty();
    let shown = if rolling {
        ui.ctx().request_repaint();
        let items: Vec<&str> = app.s.toolbox.rand_list.split([',', '\n', ';']).map(str::trim).filter(|x| !x.is_empty()).collect();
        match app.toolbox.rand_label.as_str() {
            l if l.starts_with("one of") && !items.is_empty() => items[crate::sys::random_below(items.len() as u32) as usize].to_string(),
            "coin flip" => (if crate::sys::random_below(2) == 0 { "Heads" } else { "Tails" }).to_string(),
            "d6" => (1 + crate::sys::random_below(6)).to_string(),
            "d20" => (1 + crate::sys::random_below(20)).to_string(),
            _ => (crate::sys::random_below(100)).to_string(),
        }
    } else {
        app.toolbox.rand_out.clone()
    };
    let res_c = pos2(r.center().x, r.top() + 176.0);
    if shown.is_empty() {
        ui.painter().text(res_c, Align2::CENTER_CENTER, "Roll something", font(14.0), p.text3);
    } else {
        let size = if shown.chars().count() > 14 { 22.0 } else { 34.0 };
        let clip = ui.painter().with_clip_rect(r.shrink(8.0));
        clip.text(res_c - vec2(0.0, 4.0), Align2::CENTER_CENTER, &shown, crate::theme::light(size), if rolling { p.text3 } else { p.text });
        clip.text(res_c + vec2(0.0, 22.0), Align2::CENTER_CENTER, &app.toolbox.rand_label, font(11.0), p.text3);
    }

    let labels = ["Roll", "Coin", "d6", "d20"];
    let bw = (r.width() - 32.0 - 3.0 * 8.0) / 4.0;
    let mut hit = None;
    for (i, l) in labels.iter().enumerate() {
        let br = Rect::from_min_size(pos2(r.left() + 16.0 + i as f32 * (bw + 8.0), r.bottom() - 48.0), vec2(bw, 32.0));
        if cards::button_at(ui, &p, br, Id::new("rnd").with(i), l, i == 0, true) {
            hit = Some(i);
        }
    }
    if let Some(i) = hit {
        let s = &app.s.toolbox;
        let roll = |lo: i64, hi: i64| lo + crate::sys::random_below((hi - lo + 1).clamp(1, u32::MAX as i64) as u32) as i64;
        let items: Vec<String> = s.rand_list.split([',', '\n', ';']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let (out, label) = match i {
            0 if !items.is_empty() => (items[roll(0, items.len() as i64 - 1) as usize].clone(), format!("one of {}", items.len())),
            0 => {
                let (lo, hi) = (s.rand_min.min(s.rand_max) as i64, s.rand_min.max(s.rand_max) as i64);
                (roll(lo, hi).to_string(), format!("{lo} to {hi}"))
            }
            1 => ((if roll(0, 1) == 0 { "Heads" } else { "Tails" }).to_string(), "coin flip".into()),
            2 => (roll(1, 6).to_string(), "d6".into()),
            _ => (roll(1, 20).to_string(), "d20".into()),
        };
        app.toolbox.rand_out = out;
        app.toolbox.rand_label = label;
        app.toolbox.rand_at = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn b64_round_trip() {
        for s in ["", "f", "fo", "foo", "foob", "fooba", "foobar", "KainzTools \u{2713}"] {
            assert_eq!(b64_decode(&b64_encode(s.as_bytes())).unwrap(), s.as_bytes());
        }
        assert_eq!(b64_encode(b"foobar"), "Zm9vYmFy");
    }
    #[test]
    fn dates() {
        assert_eq!(fmt_date(0, 0), "1 Jan 1970, 00:00:00");
        assert_eq!(parse_date("2026-12-20 18:30", 0), Some(1_797_791_400));
        assert_eq!(fmt_date(1_797_791_400, 0), "20 Dec 2026, 18:30:00");
    }
}
