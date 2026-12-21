//! Time: your clock big (analog + digital), a "plan a time" scrubber, and world clocks with the offset from you
//! (+9h, -5h 30m), their day vs yours, a 24-hour strip of their day, and day/night from the real sun position.
//! Timezones come from chrono-tz (the IANA database is compiled in, so DST is right offline). Cities come from
//! the same Open-Meteo search as Weather, and any city can be sent to Weather (and back).

use super::cards::{self, panel};
use super::weather::{self, Place};
use super::widgets as w;
use crate::app::App;
use crate::sys::net::{self, Slot};
use crate::theme::{font, glyph, icon, light, semi, Palette};
use chrono::{DateTime, Datelike, Local, Offset, TimeZone, Timelike, Utc};
use chrono_tz::{OffsetName, Tz};
use egui::{self, pos2, vec2, Align2, Color32, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub cities: Vec<Place>,
    /// None = follow the Windows region (US -> 12-hour)
    pub h12: Option<bool>,
}

#[derive(Default)]
pub struct State {
    pub query: String,
    search: Option<Slot<Vec<Place>>>,
    results: Option<Vec<Place>>,
    err: Option<String>,
    /// "plan a time": minutes added to now
    pub plan_min: i64,
}

impl State {
    pub fn busy(&self) -> bool {
        self.search.is_some()
    }
}

const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// One-click cities for the empty state: (name, region, lat, lon, zone)
const QUICK: [(&str, &str, f64, f64, &str); 8] = [
    ("London", "England, United Kingdom", 51.5072, -0.1276, "Europe/London"),
    ("New York", "New York, United States", 40.7128, -74.006, "America/New_York"),
    ("Los Angeles", "California, United States", 34.0522, -118.2437, "America/Los_Angeles"),
    ("Tokyo", "Tokyo, Japan", 35.6762, 139.6503, "Asia/Tokyo"),
    ("Sydney", "New South Wales, Australia", -33.8688, 151.2093, "Australia/Sydney"),
    ("Dubai", "Dubai, United Arab Emirates", 25.2048, 55.2708, "Asia/Dubai"),
    ("Mumbai", "Maharashtra, India", 19.076, 72.8777, "Asia/Kolkata"),
    ("São Paulo", "São Paulo, Brazil", -23.5505, -46.6333, "America/Sao_Paulo"),
];

pub fn quick_place(i: usize) -> Place {
    let (n, r, lat, lon, tz) = QUICK[i];
    Place { name: n.into(), region: r.into(), lat, lon, tz: tz.into(), ..Default::default() }
}

// ---------------------------------------------------------------- time helpers

pub fn h12(app: &App) -> bool {
    app.s.clock.h12.unwrap_or_else(weather::us_region)
}

/// The PC's own IANA zone ("Europe/Berlin"), looked up once.
pub fn local_zone() -> &'static str {
    static Z: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    Z.get_or_init(|| iana_time_zone::get_timezone().unwrap_or_default())
}

fn tz_of(name: &str) -> Option<Tz> {
    if name.is_empty() {
        None
    } else {
        name.parse().ok()
    }
}

fn local_offset(utc: DateTime<Utc>) -> i32 {
    utc.with_timezone(&Local).offset().local_minus_utc()
}

fn zone_offset(tz: Tz, utc: DateTime<Utc>) -> i32 {
    utc.with_timezone(&tz).offset().fix().local_minus_utc()
}

pub fn hm(h: u32, m: u32, h12: bool) -> String {
    if h12 {
        format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h:02}:{m:02}")
    }
}

/// "Tokyo time now" for other pages (Weather's all-places cards). None if the zone is unknown.
pub fn time_in(zone: &str, h12: bool) -> Option<String> {
    let tz = tz_of(zone)?;
    let t = Utc::now().with_timezone(&tz);
    Some(hm(t.hour(), t.minute(), h12))
}

/// Seconds the zone is ahead of this PC right now.
pub fn offset_from_here(zone: &str) -> Option<i32> {
    let tz = tz_of(zone)?;
    let now = Utc::now();
    Some(zone_offset(tz, now) - local_offset(now))
}

/// "+9h", "-5h 30m", "Same time"
pub fn fmt_offset(secs: i32) -> String {
    if secs == 0 {
        return "Same time".into();
    }
    let m = secs.abs() / 60;
    let sign = if secs > 0 { "+" } else { "\u{2212}" };
    if m % 60 == 0 {
        format!("{sign}{}h", m / 60)
    } else {
        format!("{sign}{}h {}m", m / 60, m % 60)
    }
}

fn utc_label(secs: i32) -> String {
    let m = secs.abs() / 60;
    let sign = if secs >= 0 { "+" } else { "\u{2212}" };
    if m % 60 == 0 {
        format!("UTC{sign}{}", m / 60)
    } else {
        format!("UTC{sign}{}:{:02}", m / 60, m % 60)
    }
}

/// Sun elevation in degrees (NOAA-style low-precision formula, good to a fraction of a degree).
pub fn sun_elevation(utc_ms: i64, lat: f64, lon: f64) -> f64 {
    let d = utc_ms as f64 / 86_400_000.0 - 10_957.5; // days since J2000.0
    let g = (357.529 + 0.985_600_28 * d).to_radians();
    let q = 280.459 + 0.985_647_36 * d;
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.000_000_36 * d).to_radians();
    let ra = (e.cos() * l.sin()).atan2(l.cos());
    let dec = (e.sin() * l.sin()).asin();
    let gmst = (18.697_374_558 + 24.065_709_824_419_08 * d).rem_euclid(24.0);
    let ha = (gmst * 15.0 + lon).to_radians() - ra;
    let la = lat.to_radians();
    (la.sin() * dec.sin() + la.cos() * dec.cos() * ha.cos()).asin().to_degrees()
}

/// Sunrise and sunset (UTC ms) of the place's calendar day containing `utc_ms`, by scanning the elevation.
fn sun_times(utc_ms: i64, lat: f64, lon: f64, offset_s: i32) -> (Option<i64>, Option<i64>) {
    let day0 = (utc_ms + offset_s as i64 * 1000).div_euclid(86_400_000) * 86_400_000 - offset_s as i64 * 1000;
    let (mut rise, mut set) = (None, None);
    let step = 5 * 60_000;
    let mut prev = sun_elevation(day0, lat, lon) > -0.833;
    for k in 1..=288 {
        let t = day0 + k * step;
        let up = sun_elevation(t, lat, lon) > -0.833;
        if up && !prev && rise.is_none() {
            rise = Some(t);
        }
        if !up && prev && set.is_none() {
            set = Some(t);
        }
        prev = up;
    }
    (rise, set)
}

pub fn add_city(app: &mut App, mut pl: Place) {
    pl.fc = None;
    if app.s.clock.cities.iter().any(|c| (c.lat - pl.lat).abs() < 0.01 && (c.lon - pl.lon).abs() < 0.01) {
        app.toast(format!("{} is already on Time", pl.name));
        return;
    }
    if tz_of(&pl.tz).is_none() {
        app.toast(format!("No time zone known for {}", pl.name));
        return;
    }
    app.toast(format!("Added {} to Time", pl.name));
    app.s.clock.cities.push(pl);
}

fn in_weather(app: &App, pl: &Place) -> Option<usize> {
    app.s.weather.places.iter().position(|p| (p.lat - pl.lat).abs() < 0.01 && (p.lon - pl.lon).abs() < 0.01)
}

pub fn pump(app: &mut App) {
    if let Some(r) = net::take(&mut app.clock.search) {
        match r {
            Ok(v) => app.clock.results = Some(v),
            Err(e) => app.clock.err = Some(e),
        }
    }
}

// ---------------------------------------------------------------- drawing

/// Analog face. Day faces are light, night faces dark; `secs` draws the second hand.
pub fn analog(pt: &egui::Painter, p: &Palette, c: Pos2, r: f32, h: u32, m: u32, s: f32, day: bool, secs: bool) {
    let (face, ink, tick) = if day {
        (if p.dark { Color32::from_rgb(0xEE, 0xF1, 0xF5) } else { Color32::WHITE }, Color32::from_rgb(0x1C, 0x20, 0x28), Color32::from_rgb(0x9A, 0xA3, 0xAF))
    } else {
        (Color32::from_rgb(0x1A, 0x21, 0x33), Color32::from_rgb(0xE8, 0xEC, 0xF4), Color32::from_rgb(0x5A, 0x66, 0x80))
    };
    pt.circle_filled(c, r + 1.5, if p.dark { Color32::from_black_alpha(90) } else { Color32::from_black_alpha(26) });
    pt.circle_filled(c, r, face);
    let big = r > 40.0;
    for k in 0..60 {
        let five = k % 5 == 0;
        if !five && !big {
            continue;
        }
        let a = k as f32 / 60.0 * std::f32::consts::TAU;
        let d = vec2(a.sin(), -a.cos());
        let (r0, wd) = if five { (r * if k % 15 == 0 { 0.80 } else { 0.84 }, if k % 15 == 0 { r * 0.035 } else { r * 0.025 }) } else { (r * 0.9, 1.0) };
        pt.line_segment([c + d * r0, c + d * r * 0.94], Stroke::new(wd.max(1.0), tick));
    }
    let hand = |frac: f32, len: f32, wd: f32, col: Color32| {
        let a = frac * std::f32::consts::TAU;
        let d = vec2(a.sin(), -a.cos());
        let end = c + d * len;
        pt.line_segment([c - d * len * 0.12, end], Stroke::new(wd, col));
        pt.circle_filled(end, wd / 2.0, col);
    };
    let mf = (m as f32 + s / 60.0) / 60.0;
    hand(((h % 12) as f32 + mf) / 12.0, r * 0.52, (r * 0.075).max(2.0), ink);
    hand(mf, r * 0.76, (r * 0.05).max(1.5), ink);
    if secs {
        let acc = Color32::from_rgb(0xFF, 0x7A, 0x45);
        hand(s / 60.0, r * 0.84, (r * 0.018).max(1.0), acc);
        pt.circle_filled(c, r * 0.05, acc);
    } else {
        pt.circle_filled(c, (r * 0.07).max(2.0), ink);
    }
}

/// Sky tint for a card from the sun's elevation: day, golden hour, twilight, night.
fn sky_tint(elev: f64) -> (Color32, f32, &'static str) {
    if elev > 6.0 {
        (Color32::from_rgb(0x4F, 0xB3, 0xF6), 0.16, "Daytime")
    } else if elev > -0.833 {
        (Color32::from_rgb(0xF2, 0xA3, 0x3A), 0.22, "Golden hour")
    } else if elev > -6.0 {
        (Color32::from_rgb(0xB0, 0x7B, 0xF2), 0.2, "Twilight")
    } else {
        (Color32::from_rgb(0x3A, 0x4E, 0xB8), 0.24, "Night")
    }
}

// ---------------------------------------------------------------- page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    pump(app);
    let h12 = h12(app);
    let real = Utc::now();
    let utc = real + chrono::Duration::minutes(app.clock.plan_min);
    let planned = app.clock.plan_min != 0;
    let loc = utc.with_timezone(&Local);
    let loff = local_offset(utc);
    let zone = local_zone();
    let sub = match &app.clock.err {
        Some(e) => e.clone(),
        None if app.clock.search.is_some() => "Searching...".into(),
        None => format!("{} \u{00B7} {}", if zone.is_empty() { "Local time" } else { zone }, utc_label(loff)),
    };
    let body = crate::app::page_title(ui, &p, content, "Time", &sub);

    // ---- top right: add a city, 12/24
    let ur = Rect::from_min_size(pos2(body.right() - 108.0, content.top() + 15.0), vec2(108.0, 32.0));
    if let Some(i) = cards::segmented(ui, &p, ur, Id::new("clk-12"), &["24h", "12h"], h12 as usize) {
        app.s.clock.h12 = Some(i == 1);
    }
    let sr = Rect::from_min_size(pos2(ur.left() - 8.0 - 250.0, ur.top()), vec2(250.0, 32.0));
    let resp = w::text_box(ui, &p, sr, Id::new("clk-search"), &mut app.clock.query, "Add a city", Some(glyph::SEARCH));
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !app.clock.query.trim().is_empty() {
        let q = app.clock.query.trim().to_string();
        app.clock.err = None;
        app.clock.search = Some(net::spawn(move || weather::search(q)));
    }
    if resp.changed() {
        app.clock.results = None;
    }
    let searching = app.clock.search.is_some();
    if let Some(list) = app.clock.results.clone().or(if searching { Some(Vec::new()) } else { None }) {
        let (pick, close) = weather::place_flyout(ui, &p, sr, &list, searching, "clk");
        if let Some(pl) = pick {
            add_city(app, pl);
            app.clock.results = None;
            app.clock.query.clear();
        }
        if close {
            app.clock.results = None;
        }
    }

    // ---- hero: analog + digital + facts
    let hero = Rect::from_min_size(body.min, vec2(body.width(), 212.0));
    panel(ui, &p, hero);
    let sec = loc.second() as f32;
    let here_day = (7..19).contains(&loc.hour());
    let ac = pos2(hero.left() + 30.0 + 80.0, hero.center().y);
    let hg = Rect::from_min_max(hero.min, pos2((ac.x + 200.0).min(hero.right()), hero.bottom()));
    cards::glow(ui.painter(), hg, ac, 190.0, if here_day { Color32::from_rgb(0x4F, 0xB3, 0xF6) } else { Color32::from_rgb(0x3A, 0x4E, 0xB8) }, 0.14);
    analog(ui.painter(), &p, ac, 80.0, loc.hour(), loc.minute(), sec, here_day, !planned);
    let dx = ac.x + 80.0 + 40.0;
    let (hh, mm) = (loc.hour(), loc.minute());
    let big = if h12 { format!("{}:{mm:02}", if hh % 12 == 0 { 12 } else { hh % 12 }) } else { format!("{hh:02}:{mm:02}") };
    let g = ui.painter().layout_no_wrap(big, light(78.0), p.text);
    let gw = g.size().x;
    let ty = hero.top() + 30.0;
    ui.painter().galley(pos2(dx, ty), g, p.text);
    let tail = if planned { String::new() } else { format!("{:02}", loc.second()) };
    ui.painter().text(pos2(dx + gw + 8.0, ty + 26.0), Align2::LEFT_CENTER, tail, light(30.0), p.text2);
    if h12 {
        ui.painter().text(pos2(dx + gw + 8.0, ty + 64.0), Align2::LEFT_CENTER, if hh < 12 { "AM" } else { "PM" }, semi(16.0), p.text2);
    }
    let date = format!("{}, {} {}", WEEKDAYS[loc.weekday().num_days_from_monday() as usize], loc.day(), MONTHS[loc.month0() as usize]);
    ui.painter().text(pos2(dx + 4.0, hero.top() + 140.0), Align2::LEFT_CENTER, date, semi(18.0), p.text);
    if planned {
        let lab = format!("Planned \u{00B7} {} from now", fmt_offset((app.clock.plan_min * 60) as i32).replace("Same time", "0h"));
        w::chip(ui.painter(), &p, pos2(dx + 4.0, hero.top() + 166.0), &lab, hue().gamma_multiply(0.22), hue());
    } else {
        ui.painter().text(pos2(dx + 4.0, hero.top() + 168.0), Align2::LEFT_CENTER, format!("Week {} \u{00B7} day {} of {}", loc.iso_week().week(), loc.ordinal(), if loc.date_naive().leap_year() { 366 } else { 365 }), font(13.0), p.text3);
    }
    // facts column on wide windows
    if hero.width() > 760.0 {
        let fx = hero.right() - 220.0;
        ui.painter().rect_filled(Rect::from_min_size(pos2(fx - 24.0, hero.top() + 24.0), vec2(1.0, hero.height() - 48.0)), 0.0, p.divider);
        let u = utc;
        let rows: [(&str, String); 3] = [
            ("UTC", hm(u.hour(), u.minute(), h12)),
            ("Unix", format!("{}", u.timestamp())),
            ("Zone", Local.timestamp_opt(u.timestamp(), 0).single().map(|t| t.format("%Z").to_string()).filter(|z| !z.starts_with('+') && !z.starts_with('-')).unwrap_or_else(|| utc_label(loff))),
        ];
        for (k, (l, v)) in rows.iter().enumerate() {
            let y = hero.top() + 52.0 + k as f32 * 54.0;
            ui.painter().text(pos2(fx, y - 10.0), Align2::LEFT_CENTER, *l, font(12.0), p.text3);
            ui.painter().text(pos2(fx, y + 10.0), Align2::LEFT_CENTER, v, semi(17.0), p.text);
        }
    }

    // ---- plan a time
    let pr = Rect::from_min_size(pos2(body.left(), hero.bottom() + 16.0), vec2(body.width(), 68.0));
    plan_bar(app, ui, &p, pr, real, h12);

    // ---- world clocks
    let area = Rect::from_min_max(pos2(body.left(), pr.bottom() + 16.0), body.max);
    let cities = app.s.clock.cities.clone();
    if cities.is_empty() {
        empty(app, ui, &p, area);
        return;
    }
    let gap = 16.0;
    let cols = if area.width() > 860.0 { 3 } else if area.width() > 540.0 { 2 } else { 1 };
    let cw = (area.width() - 4.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = 156.0;
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    cui.set_clip_rect(Rect::from_min_max(area.min - vec2(2.0, 2.0), pos2(area.right() + 14.0, content.bottom())));
    egui::ScrollArea::vertical().id_salt("clk-cities").auto_shrink([false, false]).show(&mut cui, |ui| {
        let rows = cities.len().div_ceil(cols);
        let (grid, _) = ui.allocate_exact_size(vec2(area.width() - 4.0, rows as f32 * (ch + gap)), Sense::hover());
        for (i, pl) in cities.iter().enumerate() {
            let r = Rect::from_min_size(pos2(grid.left() + (i % cols) as f32 * (cw + gap), grid.top() + (i / cols) as f32 * (ch + gap)), vec2(cw, ch));
            city_card(app, ui, &p, r, i, pl, utc, loff, h12);
        }
    });
    if let Some(id) = app.take_pick("clk:") {
        let mut it = id.split(':').skip(1);
        let (what, i) = (it.next().unwrap_or(""), it.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(usize::MAX));
        let n = app.s.clock.cities.len();
        if i < n {
            match what {
                "wx" => {
                    let pl = app.s.clock.cities[i].clone();
                    match in_weather(app, &pl) {
                        Some(k) => app.s.weather.sel = k,
                        None => weather::add_place(app, pl),
                    }
                    app.set_page(crate::app::Page::Weather);
                }
                "left" if i > 0 => app.s.clock.cities.swap(i, i - 1),
                "right" if i + 1 < n => app.s.clock.cities.swap(i, i + 1),
                "rm" => {
                    app.s.clock.cities.remove(i);
                }
                _ => {}
            }
        }
    }
}

fn hue() -> Color32 {
    crate::app::Page::Clock.hue()
}

/// Scrub +/-12 h in 15-minute steps; every clock on the page follows.
fn plan_bar(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, real: DateTime<Utc>, h12: bool) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 16.0, r.top() + 22.0), Align2::LEFT_CENTER, "Plan a time", semi(13.0), p.text2);
    let track = Rect::from_min_max(pos2(r.left() + 130.0, r.center().y - 3.0), pos2(r.right() - 130.0, r.center().y + 3.0));
    let span = 24.0 * 60.0;
    let x_of = |min: f32| track.left() + (min + 720.0) / span * track.width();
    // hour ticks with local hour labels every 3 h
    let now_l = real.with_timezone(&Local);
    let now_min = now_l.minute() as f32;
    for k in -12..=12 {
        let x = x_of(k as f32 * 60.0 - now_min);
        if x < track.left() || x > track.right() {
            continue;
        }
        let hour = (now_l.hour() as i32 + k).rem_euclid(24) as u32;
        let major = hour % 3 == 0;
        ui.painter().line_segment([pos2(x, track.top() - if major { 7.0 } else { 4.0 }), pos2(x, track.top() - 2.0)], Stroke::new(1.0, p.text3.gamma_multiply(if major { 1.0 } else { 0.6 })));
        if major {
            let lab = if h12 { format!("{}{}", if hour % 12 == 0 { 12 } else { hour % 12 }, if hour < 12 { "a" } else { "p" }) } else { format!("{hour:02}") };
            ui.painter().text(pos2(x, track.bottom() + 12.0), Align2::CENTER_CENTER, lab, font(11.0), p.text3);
        }
    }
    cards::progress(ui.painter(), p, track, 0.0, p.accent);
    let x0 = x_of(0.0);
    let xv = x_of(app.clock.plan_min as f32);
    let fill = Rect::from_min_max(pos2(x0.min(xv), track.top()), pos2(x0.max(xv), track.bottom()));
    ui.painter().rect_filled(fill, w::r(3), p.accent);
    ui.painter().circle_filled(pos2(x0, track.center().y), 3.0, p.text2);
    let resp = ui.interact(track.expand2(vec2(10.0, 16.0)), Id::new("clk-plan"), Sense::click_and_drag());
    if let (true, Some(pp)) = (resp.dragged() || resp.is_pointer_button_down_on(), resp.interact_pointer_pos()) {
        let min = ((pp.x - track.left()) / track.width() * span - 720.0).clamp(-720.0, 720.0);
        app.clock.plan_min = ((min / 15.0).round() * 15.0) as i64;
    }
    if resp.double_clicked() {
        app.clock.plan_min = 0;
    }
    let th = pos2(xv, track.center().y);
    ui.painter().circle_filled(th, 10.0, p.control_border);
    ui.painter().circle_filled(th, 9.0, if p.dark { p.g(0x45) } else { Color32::WHITE });
    ui.painter().circle_filled(th, if resp.hovered() || resp.dragged() { 6.0 } else { 5.0 }, p.accent);
    // value + reset on the right
    let v = if app.clock.plan_min == 0 { "Now".to_string() } else { fmt_offset((app.clock.plan_min * 60) as i32) };
    ui.painter().text(pos2(r.right() - 112.0, r.center().y), Align2::LEFT_CENTER, v, semi(15.0), if app.clock.plan_min == 0 { p.text2 } else { p.text });
    if app.clock.plan_min != 0 {
        let rb = Rect::from_min_size(pos2(r.right() - 52.0, r.center().y - 16.0), vec2(36.0, 32.0));
        if cards::tool_button(ui, p, rb, Id::new("clk-now"), glyph::RESET, "Back to now (or double-click the bar)") {
            app.clock.plan_min = 0;
        }
    }
    ui.painter().text(pos2(r.left() + 16.0, r.top() + 44.0), Align2::LEFT_CENTER, "\u{00B1}12 h, 15 min steps", font(11.0), p.text3);
}

#[allow(clippy::too_many_arguments)]
fn city_card(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, i: usize, pl: &Place, utc: DateTime<Utc>, loff: i32, h12: bool) {
    let resp = ui.interact(r, Id::new("clk-card").with(i), Sense::click());
    panel(ui, p, r);
    let Some(tz) = tz_of(&pl.tz) else {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{}: unknown time zone", pl.name), font(13.0), p.text3);
        return;
    };
    let t = utc.with_timezone(&tz);
    let off = zone_offset(tz, utc);
    let diff = off - loff;
    let elev = sun_elevation(utc.timestamp_millis(), pl.lat, pl.lon);
    let (tint, a, phase) = sky_tint(elev);
    let face = pos2(r.left() + 22.0 + 30.0, r.top() + 22.0 + 30.0);
    // the glow only covers the left part of the card; blending the whole card cost ~0.5 ms per card
    let gr = Rect::from_min_max(r.min, pos2(r.left() + r.width() * 0.62, r.bottom()));
    cards::glow(ui.painter(), gr, face, r.width() * 0.55, tint, a);
    if resp.hovered() {
        ui.painter().rect_filled(r.shrink(1.0), w::r(8), p.hover.gamma_multiply(0.5));
    }
    analog(ui.painter(), p, face, 30.0, t.hour(), t.minute(), 0.0, elev > -0.833, false);

    // name + region
    let tx = face.x + 30.0 + 16.0;
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(tx, r.top()), pos2(r.right() - 84.0, r.bottom())));
    clip.text(pos2(tx, face.y - 10.0), Align2::LEFT_CENTER, &pl.name, semi(16.0), p.text);
    clip.text(pos2(tx, face.y + 11.0), Align2::LEFT_CENTER, &pl.region, font(12.0), p.text3);

    // offset chip + day relation, top right
    let ld = utc.with_timezone(&Local).date_naive();
    let dd = (t.date_naive() - ld).num_days();
    let rel = match dd {
        0 => "Today",
        1 => "Tomorrow",
        -1 => "Yesterday",
        _ if dd > 0 => "Later",
        _ => "Earlier",
    };
    let off_s = fmt_offset(diff);
    let og = ui.painter().layout_no_wrap(off_s.clone(), semi(13.0), p.text);
    let cr = Rect::from_min_size(pos2(r.right() - 16.0 - og.size().x - 20.0, r.top() + 16.0), vec2(og.size().x + 20.0, 26.0));
    let chip_col = if diff > 0 { Color32::from_rgb(0x6C, 0xCB, 0x5F) } else if diff < 0 { Color32::from_rgb(0xF2, 0xA3, 0x3A) } else { p.text3 };
    ui.painter().rect_filled(cr, w::r(13), chip_col.gamma_multiply(if p.dark { 0.2 } else { 0.16 }));
    let chip_ink = if p.dark { chip_col } else { chip_col.gamma_multiply(0.75) };
    ui.painter().galley(pos2(cr.left() + 10.0, cr.center().y - og.size().y / 2.0), og, chip_ink);
    ui.painter().text(pos2(r.right() - 16.0, cr.bottom() + 14.0), Align2::RIGHT_CENTER, rel, font(12.0), if dd == 0 { p.text3 } else { p.text2 });

    // the time
    let (hh, mm) = (t.hour(), t.minute());
    let big = if h12 { format!("{}:{mm:02}", if hh % 12 == 0 { 12 } else { hh % 12 }) } else { format!("{hh:02}:{mm:02}") };
    let ty = r.top() + 106.0;
    let g = ui.painter().layout_no_wrap(big, semi(30.0), p.text);
    let gw = g.size().x;
    ui.painter().galley(pos2(r.left() + 22.0, ty - g.size().y / 2.0), g, p.text);
    let mut x = r.left() + 22.0 + gw + 8.0;
    if h12 {
        ui.painter().text(pos2(x, ty + 4.0), Align2::LEFT_CENTER, if hh < 12 { "AM" } else { "PM" }, semi(13.0), p.text2);
        x += 28.0;
    }
    let abbr = t.offset().abbreviation().unwrap_or("").to_string();
    let abbr = if abbr.is_empty() || abbr.starts_with('+') || abbr.starts_with('-') { utc_label(off) } else { abbr };
    ui.painter().text(pos2(x, ty + 4.0), Align2::LEFT_CENTER, &abbr, font(12.0), p.text3);

    // weather mini (if this city is also on Weather)
    if let Some(fc) = in_weather(app, pl).and_then(|k| app.s.weather.places[k].fc.as_ref()) {
        let f = weather::fahrenheit(app);
        let tt = weather::temp(fc.current.temp, f);
        let tg = ui.painter().layout_no_wrap(tt, semi(16.0), p.text);
        let rx = r.right() - 16.0 - tg.size().x;
        weather::draw_icon(ui.painter(), pos2(rx - 16.0, ty), 22.0, fc.current.code, fc.current.is_day, weather::cloud_color(p));
        ui.painter().galley(pos2(rx, ty - tg.size().y / 2.0), tg, p.text);
    }

    // their day as a 24-hour strip, lined up with your hours (cell k = your hour k)
    let sy = r.bottom() - 22.0;
    let strip = Rect::from_min_max(pos2(r.left() + 22.0, sy - 4.0), pos2(r.right() - 58.0, sy + 4.0));
    let cw = strip.width() / 24.0;
    let lt = utc.with_timezone(&Local);
    for k in 0..24 {
        let their = (k as f32 + diff as f32 / 3600.0).rem_euclid(24.0);
        let col = if (9.0..17.0).contains(&their) {
            hue()
        } else if (7.0..9.0).contains(&their) || (17.0..22.0).contains(&their) {
            hue().gamma_multiply(0.45)
        } else {
            p.control_border_bottom
        };
        let cr = Rect::from_min_size(pos2(strip.left() + k as f32 * cw + 0.5, strip.top()), vec2(cw - 1.0, strip.height()));
        ui.painter().rect_filled(cr, 0.0, col);
    }
    ui.painter().rect_stroke(strip.expand(2.0), w::r(5), Stroke::new(3.0, p.card), StrokeKind::Inside);
    let nx = strip.left() + (lt.hour() as f32 + lt.minute() as f32 / 60.0) / 24.0 * strip.width();
    ui.painter().rect_filled(Rect::from_center_size(pos2(nx, strip.center().y), vec2(2.0, 16.0)), w::r(1), p.text);
    let sresp = ui.interact(strip.expand2(vec2(0.0, 6.0)), Id::new("clk-strip").with(i), Sense::hover());
    if let Some(hp) = sresp.hover_pos() {
        let k = (((hp.x - strip.left()) / cw).floor() as i32).clamp(0, 23) as u32;
        let tm = ((k as i64 * 60 + diff as i64 / 60).rem_euclid(1440)) as u32;
        sresp.on_hover_text(format!("Your {}  =  {} in {}\nBright: 9 to 5 there. Dim: mornings and evenings.", hm(k, 0, h12), hm(tm / 60, tm % 60, h12), pl.name));
    }

    // more menu
    let mb = Rect::from_min_size(pos2(r.right() - 48.0, sy - 16.0), vec2(36.0, 32.0));
    let more = cards::tool_button(ui, p, mb, Id::new("clk-more").with(i), glyph::MORE, "");
    if more || resp.secondary_clicked() {
        let wx = in_weather(app, pl).is_some();
        let mut items = vec![w::MenuItem::act(w::sid(format!("clk:wx:{i}")), if wx { "Open in Weather" } else { "Add to Weather" }, "\u{E753}")];
        if i > 0 {
            items.push(w::MenuItem::act(w::sid(format!("clk:left:{i}")), "Move earlier", glyph::BACK));
        }
        if i + 1 < app.s.clock.cities.len() {
            items.push(w::MenuItem::act(w::sid(format!("clk:right:{i}")), "Move later", glyph::CHEVRON_RIGHT));
        }
        items.push(w::MenuItem::Sep);
        items.push(w::MenuItem::act(w::sid(format!("clk:rm:{i}")), "Remove", glyph::DELETE));
        let at = if more { mb.left_bottom() } else { ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center()) };
        app.open_menu(ui.ctx(), at, items);
    }
    // sunrise / sunset in the tooltip (only worked out while hovered)
    if !resp.hovered() {
        return;
    }
    let (rise, set) = sun_times(utc.timestamp_millis(), pl.lat, pl.lon, off);
    let fmt = |ms: Option<i64>| ms.and_then(|m| Utc.timestamp_millis_opt(m).single()).map(|d| d.with_timezone(&tz)).map(|d| hm(d.hour(), d.minute(), h12)).unwrap_or_else(|| "\u{2014}".into());
    let date = format!("{}, {} {}", WEEKDAYS[t.weekday().num_days_from_monday() as usize], t.day(), MONTHS[t.month0() as usize]);
    resp.on_hover_text(format!("{date} \u{00B7} {phase}\nSunrise {}  \u{00B7}  Sunset {}\n{}  ({})", fmt(rise), fmt(set), pl.tz, utc_label(off)));
}

fn empty(app: &mut App, ui: &mut Ui, p: &Palette, area: Rect) {
    let r = Rect::from_min_size(area.min, vec2(area.width(), 190.0f32.min(area.height())));
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 24.0, r.top() + 32.0), Align2::LEFT_CENTER, "Add the places you care about", semi(16.0), p.text);
    ui.painter().text(pos2(r.left() + 24.0, r.top() + 56.0), Align2::LEFT_CENTER, "Search any city at the top right, or pick one:", font(13.0), p.text2);
    let mut x = r.left() + 24.0;
    let mut y = r.top() + 82.0;
    let mut add = None;
    for (k, q) in QUICK.iter().enumerate() {
        let g = ui.painter().layout_no_wrap(q.0.to_string(), font(13.0), p.text);
        let cwid = g.size().x + 40.0;
        if x + cwid > r.right() - 24.0 {
            x = r.left() + 24.0;
            y += 40.0;
            if y + 32.0 > r.bottom() - 8.0 {
                break;
            }
        }
        let cr = Rect::from_min_size(pos2(x, y), vec2(cwid, 32.0));
        let resp = ui.interact(cr, Id::new("clk-q").with(k), Sense::click());
        ui.painter().rect_filled(cr, w::r(16), if resp.hovered() { p.hover } else { p.control });
        ui.painter().rect_stroke(cr, w::r(16), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        ui.painter().text(pos2(cr.left() + 16.0, cr.center().y), Align2::CENTER_CENTER, glyph::ADD, icon(10.0), p.text2);
        ui.painter().galley(pos2(cr.left() + 28.0, cr.center().y - g.size().y / 2.0), g, p.text);
        if resp.clicked() {
            add = Some(k);
        }
        x = cr.right() + 8.0;
    }
    if let Some(k) = add {
        add_city(app, quick_place(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_and_sun() {
        assert_eq!(fmt_offset(9 * 3600), "+9h");
        assert_eq!(fmt_offset(-(5 * 3600 + 1800)), "\u{2212}5h 30m");
        assert_eq!(fmt_offset(0), "Same time");
        assert_eq!(utc_label(19800), "UTC+5:30");
        // New York is UTC-5 in January and UTC-4 in July (DST from the compiled-in tz database)
        let ny: Tz = "America/New_York".parse().unwrap();
        assert_eq!(zone_offset(ny, Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap()), -5 * 3600);
        assert_eq!(zone_offset(ny, Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap()), -4 * 3600);
        // London, 21 June 2026: sun high at noon UTC, well below the horizon at midnight
        let noon = Utc.with_ymd_and_hms(2026, 6, 21, 12, 0, 0).unwrap().timestamp_millis();
        assert!((sun_elevation(noon, 51.5, -0.13) - 61.9).abs() < 1.0);
        assert!(sun_elevation(noon - 12 * 3_600_000, 51.5, -0.13) < -10.0);
        // sunrise in London on the solstice is ~04:43 BST (03:43 UTC)
        let (rise, set) = sun_times(noon, 51.5072, -0.1276, 3600);
        let r = Utc.timestamp_millis_opt(rise.unwrap()).unwrap();
        assert!(r.hour() == 3 && (35..55).contains(&r.minute()), "{r}");
        assert!(set.is_some());
    }
}
