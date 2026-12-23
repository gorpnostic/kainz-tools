//! Calendar: a month view (Win11 style) with today, ISO week numbers, public holidays for your Windows region
//! (Nager.Date, one request per year, cached so it works offline after), your own events (optional time,
//! colour, yearly for birthdays), a day panel (days from today, day and week of the year), Shift+click a second
//! day for the days / weeks / workdays between, and a year view of 12 small months.
//! Wheel or PgUp/PgDn flips months, arrows move the day, T jumps to today, Esc clears a range.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::sys::net::{self, Slot};
use crate::theme::{font, glyph, light, semi, Palette};
use chrono::{Datelike, Duration, Local, NaiveDate};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub id: u64,
    /// year, month, day
    pub ymd: [i32; 3],
    pub title: String,
    /// "18:30" or empty for all day
    pub time: String,
    pub color: u8,
    /// every year on this day (birthdays, anniversaries)
    pub yearly: bool,
    /// 0 = made here; calsync::GOOGLE / CALCOM = synced, read-only
    pub source: u8,
    /// rings as an alarm this many minutes before (all-day events count from 9:00); None = no reminder
    pub remind: Option<i32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Holiday {
    pub ymd: [i32; 3],
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub events: Vec<Event>,
    pub next_id: u64,
    /// "US-2026" -> that year's public holidays
    pub holidays: Vec<(String, Vec<Holiday>)>,
    pub hide_holidays: bool,
    pub hide_weeks: bool,
    pub year_view: bool,
}

#[derive(Default)]
pub struct State {
    /// first day of the month on screen (None = this month)
    pub month: Option<NaiveDate>,
    pub sel: Option<NaiveDate>,
    /// Shift+click: the other end of a range
    pub range: Option<NaiveDate>,
    pub title: String,
    pub time: String,
    pub color: u8,
    pub yearly: bool,
    fetch: Option<Slot<(String, Vec<Holiday>)>>,
    /// years asked for this run (so a failed request isn't retried every frame)
    asked: Vec<String>,
    wheel: f32,
    pub offline: bool,
    /// events from connected calendars (Settings > Connections)
    pub synced: Vec<Event>,
    /// yours, from the profile
    pub birthday: Option<Event>,
    sync_gen: u64,
}

impl State {
    pub fn busy(&self) -> bool {
        self.fetch.is_some()
    }
}

pub const COLORS: [Color32; 6] = [
    Color32::from_rgb(0x4C, 0xA8, 0xFF),
    Color32::from_rgb(0x6C, 0xCB, 0x5F),
    Color32::from_rgb(0xF2, 0xA3, 0x3A),
    Color32::from_rgb(0xE8, 0x6A, 0xC5),
    Color32::from_rgb(0x9C, 0x7B, 0xF2),
    Color32::from_rgb(0x3F, 0xB8, 0xD8),
];
pub const HOLIDAY: Color32 = Color32::from_rgb(0xF0, 0x6A, 0x6A);
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

// ---------------------------------------------------------------- dates (pure, tested)

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn ymd(d: NaiveDate) -> [i32; 3] {
    [d.year(), d.month() as i32, d.day() as i32]
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// The first of the month `n` months away.
pub fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let m0 = d.year() * 12 + d.month0() as i32 + n;
    NaiveDate::from_ymd_opt(m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1, 1).unwrap_or(d)
}

fn days_in_month(d: NaiveDate) -> u32 {
    (add_months(d, 1) - Duration::days(1)).day()
}

/// The day the grid starts on: the week-start day on or before the 1st.
pub fn grid_start(month: NaiveDate, week_start: u32) -> NaiveDate {
    let f = first_of(month);
    let back = (f.weekday().num_days_from_monday() + 7 - week_start) % 7;
    f - Duration::days(back as i64)
}

/// "Today", "Tomorrow", "In 12 days", "3 days ago".
pub fn relative(d: NaiveDate, now: NaiveDate) -> String {
    match (d - now).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        n if n > 0 => format!("In {} days", group(n)),
        n => format!("{} days ago", group(-n)),
    }
}

fn group(n: i64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Days from a to b inclusive of neither end's double count: (days, Mon-Fri days in [a, b), of those on holidays).
pub fn between(a: NaiveDate, b: NaiveDate, holiday: impl Fn(NaiveDate) -> bool) -> (i64, i64, i64) {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let days = (b - a).num_days();
    let (mut work, mut off) = (0, 0);
    let mut d = a;
    while d < b {
        if d.weekday().num_days_from_monday() < 5 {
            if holiday(d) {
                off += 1;
            } else {
                work += 1;
            }
        }
        d += Duration::days(1);
    }
    (days, work, off)
}

impl Event {
    pub fn on(&self, d: NaiveDate) -> bool {
        let [y, m, dd] = self.ymd;
        if self.yearly {
            d.year() >= y && d.month() as i32 == m && (d.day() as i32 == dd || (m == 2 && dd == 29 && d.day() == 28 && days_in_month(d) == 28))
        } else {
            [d.year(), d.month() as i32, d.day() as i32] == self.ymd
        }
    }
    fn label(&self) -> String {
        if self.time.is_empty() {
            self.title.clone()
        } else {
            format!("{}  {}", self.time, self.title)
        }
    }
}

/// "9" "930" "9:30" "21.5" -> "09:30"; anything else stays as typed.
pub fn tidy_time(t: &str) -> String {
    let t = t.trim();
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    let (h, m) = match (t.split_once([':', '.']), digits.len()) {
        (Some((h, m)), _) => (h.trim().parse::<u32>().ok(), m.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().ok()),
        (None, 1 | 2) => (digits.parse().ok(), Some(0)),
        (None, 3 | 4) => (digits[..digits.len() - 2].parse().ok(), digits[digits.len() - 2..].parse().ok()),
        _ => (None, None),
    };
    let pm = t.to_lowercase().contains('p');
    match (h, m) {
        (Some(h), Some(m)) if h < 24 && m < 60 => {
            let h = if pm && h < 12 { h + 12 } else { h };
            format!("{h:02}:{m:02}")
        }
        _ => t.to_string(),
    }
}

// ---------------------------------------------------------------- Windows region

/// 0 = weeks start Monday ... 6 = Sunday (Windows' iFirstDayOfWeek, from the region settings).
pub fn week_start() -> u32 {
    static W: OnceLock<u32> = OnceLock::new();
    *W.get_or_init(|| {
        use crate::sys::reg::*;
        let v = reg_open(HKCU, r"Control Panel\International").and_then(|k| {
            let s = reg_string(k, "iFirstDayOfWeek");
            reg_close(k);
            s
        });
        v.and_then(|s| s.trim().parse().ok()).filter(|n: &u32| *n < 7).unwrap_or(0)
    })
}

/// Two-letter country of the Windows region ("US"), for the holidays.
pub fn country() -> String {
    static C: OnceLock<String> = OnceLock::new();
    C.get_or_init(|| {
        use crate::sys::reg::*;
        reg_open(HKCU, r"Control Panel\International\Geo")
            .and_then(|k| {
                let s = reg_string(k, "Name");
                reg_close(k);
                s
            })
            .filter(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic()))
            .unwrap_or_else(|| "US".into())
            .to_uppercase()
    })
    .clone()
}

fn fetch_year(cc: String, year: i32) -> Result<(String, Vec<Holiday>), String> {
    // only the country code and year go out
    let body = net::get(&format!("https://date.nager.at/api/v3/PublicHolidays/{year}/{cc}"))?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|_| "Holiday list didn't parse".to_string())?;
    let mut out = Vec::new();
    for h in v.as_array().ok_or("No holidays for this region")? {
        // nationwide ones only (regional days would crowd the grid)
        if h["global"].as_bool() == Some(false) {
            continue;
        }
        let (Some(date), Some(name)) = (h["date"].as_str(), h["name"].as_str()) else { continue };
        if let Ok(d) = NaiveDate::parse_from_str(date, "%Y-%m-%d") {
            if !out.iter().any(|x: &Holiday| x.ymd == ymd(d) && x.name == name) {
                out.push(Holiday { ymd: ymd(d), name: name.to_string() });
            }
        }
    }
    Ok((format!("{cc}-{year}"), out))
}

/// Ask for any year on screen we don't have yet (one request at a time).
fn want_years(app: &mut App, years: &[i32]) {
    if let Some(r) = net::take(&mut app.calendar.fetch) {
        match r {
            Ok((key, list)) => {
                app.s.calendar.holidays.retain(|(k, _)| *k != key);
                app.s.calendar.holidays.push((key, list));
                app.calendar.offline = false;
            }
            Err(_) => app.calendar.offline = true,
        }
    }
    if app.s.calendar.hide_holidays || app.calendar.fetch.is_some() || app.cli.demo {
        return;
    }
    let cc = country();
    for y in years {
        let key = format!("{cc}-{y}");
        if app.s.calendar.holidays.iter().any(|(k, _)| *k == key) || app.calendar.asked.contains(&key) {
            continue;
        }
        app.calendar.asked.push(key);
        let (cc, y) = (cc.clone(), *y);
        app.calendar.fetch = Some(net::spawn(move || fetch_year(cc, y)));
        break;
    }
}

pub fn holidays_on(app: &App, d: NaiveDate) -> Vec<&str> {
    if app.s.calendar.hide_holidays {
        return Vec::new();
    }
    let key = ymd(d);
    app.s.calendar.holidays.iter().flat_map(|(_, v)| v.iter()).filter(|h| h.ymd == key).map(|h| h.name.as_str()).collect()
}

/// Every frame: sync connected calendars when due, pick up new synced events.
pub fn pump(app: &mut App) {
    use crate::sys::calsync;
    if app.cli.demo || app.cli.shot.is_some() {
        return;
    }
    calsync::tick();
    let g = calsync::GEN.load(std::sync::atomic::Ordering::Relaxed);
    if g != app.calendar.sync_gen {
        app.calendar.sync_gen = g;
        app.calendar.synced = calsync::events().into_iter().enumerate().map(|(i, e)| Event { id: u64::MAX - i as u64, ymd: e.ymd, title: e.title, time: e.time, color: if e.source == calsync::GOOGLE { 0 } else { 4 }, yearly: false, source: e.source, remind: None }).collect();
    }
}

/// `Event::source` of your own birthday
const FROM_PROFILE: u8 = 200;

pub fn own_birthday(ymd: [i32; 3]) -> Event {
    Event { id: 1 << 62, ymd, title: "Your birthday".into(), color: 3, yearly: true, source: FROM_PROFILE, ..Default::default() }
}

pub fn source_name(s: u8) -> &'static str {
    match s {
        crate::sys::calsync::GOOGLE => "Google Calendar",
        crate::sys::calsync::CALCOM => "Cal.com",
        FROM_PROFILE => "from your profile",
        _ => "",
    }
}

pub fn events_on(app: &App, d: NaiveDate) -> Vec<&Event> {
    let mut v: Vec<&Event> = app.s.calendar.events.iter().chain(app.calendar.synced.iter()).chain(app.calendar.birthday.iter()).filter(|e| e.on(d)).collect();
    v.sort_by(|a, b| (a.time.is_empty(), &a.time).cmp(&(b.time.is_empty(), &b.time)));
    v
}

/// Next few things from today: (date, label, colour).
pub fn upcoming(app: &App, n: usize, days: i64) -> Vec<(NaiveDate, String, Color32)> {
    let now = today();
    let mut out = Vec::new();
    for i in 0..days {
        let d = now + Duration::days(i);
        for e in events_on(app, d) {
            out.push((d, e.title.clone(), COLORS[e.color as usize % COLORS.len()]));
        }
        for h in holidays_on(app, d) {
            out.push((d, h.to_string(), HOLIDAY));
        }
        if out.len() >= n {
            break;
        }
    }
    out.truncate(n);
    out
}

/// One line for the Home tile.
pub fn tile_line(app: &App) -> String {
    let now = today();
    match upcoming(app, 1, 60).first() {
        Some((d, what, _)) => format!("{what}  \u{00B7}  {}", relative(*d, now).to_lowercase()),
        None => format!("{}, {} {}", &DAYS[now.weekday().num_days_from_monday() as usize][..3], MONTHS[now.month0() as usize], now.day()),
    }
}

// ---------------------------------------------------------------- page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let now = today();
    let sub = format!("Today is {}, {} {}  \u{00B7}  week {}", DAYS[now.weekday().num_days_from_monday() as usize], MONTHS[now.month0() as usize], now.day(), now.iso_week().week());
    let body = crate::app::page_title(ui, &p, content, "Calendar", &sub);
    let month = app.calendar.month.unwrap_or_else(|| first_of(now));
    let sel = app.calendar.sel.unwrap_or(now);
    let year_view = app.s.calendar.year_view;
    let ws = week_start();

    // keyboard (nothing focused)
    if ui.ctx().memory(|m| m.focused().is_none()) && app.menu.is_none() {
        let (mut day, mut mon) = (0i64, 0i32);
        ui.input(|i| {
            for (k, dd, mm) in [(egui::Key::ArrowLeft, -1, 0), (egui::Key::ArrowRight, 1, 0), (egui::Key::ArrowUp, -7, 0), (egui::Key::ArrowDown, 7, 0), (egui::Key::PageUp, 0, -1), (egui::Key::PageDown, 0, 1)] {
                if i.key_pressed(k) {
                    day += dd;
                    mon += mm;
                }
            }
            if i.key_pressed(egui::Key::T) {
                app.calendar.sel = Some(now);
                app.calendar.month = Some(first_of(now));
                app.calendar.range = None;
            }
            if i.key_pressed(egui::Key::Escape) {
                app.calendar.range = None;
            }
        });
        if day != 0 {
            let d = sel + Duration::days(day);
            app.calendar.sel = Some(d);
            app.calendar.month = Some(first_of(d));
        }
        if mon != 0 {
            app.calendar.month = Some(add_months(month, if year_view { mon * 12 } else { mon }));
        }
    }
    let month = app.calendar.month.unwrap_or_else(|| first_of(now));

    // ---- header: Month Year, < > Today, Month | Year
    let hr = Rect::from_min_size(body.min, vec2(body.width(), 36.0));
    let title = if year_view { month.year().to_string() } else { format!("{} {}", MONTHS[month.month0() as usize], month.year()) };
    ui.painter().text(pos2(hr.left() + 2.0, hr.center().y), Align2::LEFT_CENTER, &title, semi(22.0), p.text);
    let seg = Rect::from_min_size(pos2(hr.right() - 150.0, hr.top() + 3.0), vec2(150.0, 30.0));
    if let Some(i) = cards::segmented(ui, &p, seg, Id::new("calview"), &["Month", "Year"], year_view as usize) {
        app.s.calendar.year_view = i == 1;
    }
    let step = if year_view { 12 } else { 1 };
    let nb = Rect::from_min_size(pos2(seg.left() - 12.0 - 34.0, hr.top() + 3.0), vec2(34.0, 30.0));
    let pb = nb.translate(vec2(-38.0, 0.0));
    let tb = Rect::from_min_size(pos2(pb.left() - 8.0 - 72.0, hr.top() + 3.0), vec2(72.0, 30.0));
    if cards::tool_button(ui, &p, pb, Id::new("calprev"), "\u{E76B}", if year_view { "Last year" } else { "Last month (PgUp)" }) {
        app.calendar.month = Some(add_months(month, -step));
    }
    if cards::tool_button(ui, &p, nb, Id::new("calnext"), glyph::CHEVRON_RIGHT, if year_view { "Next year" } else { "Next month (PgDn)" }) {
        app.calendar.month = Some(add_months(month, step));
    }
    if cards::button_at(ui, &p, tb, Id::new("caltoday"), "Today", false, true) {
        app.calendar.month = Some(first_of(now));
        app.calendar.sel = Some(now);
        app.calendar.range = None;
    }
    let month = app.calendar.month.unwrap_or_else(|| first_of(now));

    // ---- grid + day panel
    let side_w = if body.width() > 820.0 { (body.width() * 0.3).clamp(280.0, 340.0) } else { 0.0 };
    let top = hr.bottom() + 14.0;
    let grid = Rect::from_min_max(pos2(body.left(), top), pos2(body.right() - side_w - if side_w > 0.0 { 16.0 } else { 0.0 }, body.bottom()));
    let years: Vec<i32> = if year_view { vec![month.year()] } else { vec![month.year(), grid_start(month, ws).year(), (grid_start(month, ws) + Duration::days(41)).year()] };
    want_years(app, &years);
    if year_view {
        year_grid(app, ui, &p, grid, month.year(), now);
    } else {
        month_grid(app, ui, &p, grid, month, now, ws);
    }
    if side_w > 0.0 {
        let sr = Rect::from_min_max(pos2(body.right() - side_w, top), body.max);
        day_panel(app, ui, &p, sr, now);
    }
    let _ = Page::Calendar;
}

fn month_grid(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, month: NaiveDate, now: NaiveDate, ws: u32) {
    panel(ui, p, r);
    let hue = Page::Calendar.hue();
    // wheel flips months
    if ui.rect_contains_pointer(r) {
        app.calendar.wheel += ui.input(|i| i.smooth_scroll_delta.y);
        if app.calendar.wheel.abs() > 60.0 {
            let n = if app.calendar.wheel > 0.0 { -1 } else { 1 };
            app.calendar.month = Some(add_months(month, n));
            app.calendar.wheel = 0.0;
        }
    }
    let weeks = !app.s.calendar.hide_weeks;
    let wk_w = if weeks { 34.0 } else { 0.0 };
    let inner = r.shrink(8.0);
    let head_h = 30.0;
    let cw = (inner.width() - wk_w) / 7.0;
    let ch = (inner.height() - head_h) / 6.0;
    for c in 0..7 {
        let wd = (ws + c) % 7;
        let x = inner.left() + wk_w + c as f32 * cw;
        let name = &DAYS[wd as usize][..3];
        ui.painter().text(pos2(x + 10.0, inner.top() + head_h / 2.0), Align2::LEFT_CENTER, name, semi(12.0), if wd >= 5 { p.text3 } else { p.text2 });
    }
    if weeks {
        ui.painter().text(pos2(inner.left() + wk_w / 2.0, inner.top() + head_h / 2.0), Align2::CENTER_CENTER, "Wk", font(11.0), p.text3);
    }
    let start = grid_start(month, ws);
    let sel = app.calendar.sel.unwrap_or(now);
    let range = app.calendar.range.map(|e| if e < sel { (e, sel) } else { (sel, e) });
    let mut clicked = None;
    for i in 0..42 {
        let d = start + Duration::days(i);
        let (row, col) = (i / 7, i % 7);
        let cell = Rect::from_min_size(pos2(inner.left() + wk_w + col as f32 * cw, inner.top() + head_h + row as f32 * ch), vec2(cw, ch)).shrink(2.0);
        if col == 0 && weeks {
            // the ISO week of the row's Thursday, whichever day the row starts on
            let thu = d + Duration::days(((3 + 7 - ws) % 7) as i64);
            ui.painter().text(pos2(inner.left() + wk_w / 2.0, cell.top() + 16.0), Align2::CENTER_CENTER, thu.iso_week().week().to_string(), font(11.0), p.text3);
        }
        let inside = d.month() == month.month();
        let resp = ui.interact(cell, Id::new("calday").with(i), Sense::click());
        let weekend = d.weekday().num_days_from_monday() >= 5;
        if let Some((a, b)) = range {
            if d >= a && d <= b {
                ui.painter().rect_filled(cell, w::r(6), hue.gamma_multiply(if p.dark { 0.09 } else { 0.08 }));
            }
        }
        if resp.hovered() {
            ui.painter().rect_filled(cell, w::r(6), p.hover);
        }
        if d == sel {
            ui.painter().rect_stroke(cell, w::r(6), Stroke::new(1.5, hue), StrokeKind::Inside);
        } else if Some(d) == app.calendar.range {
            ui.painter().rect_stroke(cell, w::r(6), Stroke::new(1.0, hue.gamma_multiply(0.6)), StrokeKind::Inside);
        }
        let num_c = pos2(cell.left() + 17.0, cell.top() + 16.0);
        if d == now {
            ui.painter().circle_filled(num_c, 12.5, hue);
        }
        let ncol = if d == now { Color32::WHITE } else if !inside { p.text3 } else if weekend { p.text2 } else { p.text };
        ui.painter().text(num_c, Align2::CENTER_CENTER, d.day().to_string(), semi(13.5), ncol);
        // holidays + events as lines under the number
        let clip = ui.painter().with_clip_rect(cell.shrink(3.0));
        let mut y = cell.top() + 36.0;
        let lines: Vec<(String, Color32, bool)> = holidays_on(app, d).into_iter().map(|h| (h.to_string(), HOLIDAY, true)).chain(events_on(app, d).into_iter().map(|e| (e.label(), COLORS[e.color as usize % COLORS.len()], false))).collect();
        let fits = ((cell.bottom() - y - 2.0) / 18.0).floor().max(0.0) as usize;
        if fits <= 1 && lines.len() > fits {
            // short cells: a dot per item instead of text
            for (k, (_, c, _)) in lines.iter().take(5).enumerate() {
                clip.circle_filled(pos2(cell.left() + 10.0 + k as f32 * 9.0, (cell.bottom() - 9.0).min(y + 6.0)), 3.0, c.gamma_multiply(if inside { 1.0 } else { 0.5 }));
            }
        }
        for (k, (t, c, hol)) in lines.iter().enumerate() {
            if fits <= 1 && lines.len() > fits {
                break;
            }
            if k + 1 == fits && lines.len() > fits {
                clip.text(pos2(cell.left() + 8.0, y + 8.0), Align2::LEFT_CENTER, format!("+{} more", lines.len() - k), font(11.0), p.text3);
                break;
            }
            if k >= fits {
                break;
            }
            let lr = Rect::from_min_size(pos2(cell.left() + 4.0, y), vec2(cell.width() - 8.0, 16.0));
            let alpha = if inside { 1.0 } else { 0.5 };
            if *hol {
                clip.text(pos2(lr.left() + 4.0, lr.center().y), Align2::LEFT_CENTER, t, font(11.0), c.gamma_multiply(alpha));
            } else {
                clip.rect_filled(lr, w::r(3), c.gamma_multiply(if p.dark { 0.22 } else { 0.18 } * alpha));
                clip.rect_filled(Rect::from_min_size(lr.min, vec2(3.0, lr.height())), w::r(2), c.gamma_multiply(alpha));
                clip.text(pos2(lr.left() + 8.0, lr.center().y), Align2::LEFT_CENTER, t, font(11.0), if inside { p.text } else { p.text3 });
            }
            y += 18.0;
        }
        if resp.clicked() {
            clicked = Some((d, ui.input(|i| i.modifiers.shift)));
        }
        if resp.double_clicked() {
            ui.memory_mut(|m| m.request_focus(Id::new("calnew")));
        }
    }
    if let Some((d, shift)) = clicked {
        if shift {
            app.calendar.range = Some(d);
        } else {
            app.calendar.sel = Some(d);
            app.calendar.range = None;
        }
        if d.month() != month.month() {
            app.calendar.month = Some(first_of(d));
        }
    }
}

fn year_grid(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, year: i32, now: NaiveDate) {
    panel(ui, p, r);
    let hue = Page::Calendar.hue();
    let ws = week_start();
    let cols = if r.width() > 900.0 { 4 } else { 3 };
    let rows = 12 / cols;
    let inner = r.shrink(14.0);
    let (mw, mh) = (inner.width() / cols as f32, inner.height() / rows as f32);
    let sel = app.calendar.sel.unwrap_or(now);
    let mut pick = None;
    for m in 0..12 {
        let Some(first) = NaiveDate::from_ymd_opt(year, m + 1, 1) else { continue };
        let cell = Rect::from_min_size(pos2(inner.left() + (m as usize % cols) as f32 * mw, inner.top() + (m as usize / cols) as f32 * mh), vec2(mw, mh)).shrink2(vec2(10.0, 6.0));
        let this = now.year() == year && now.month() == m + 1;
        let head = Rect::from_min_size(cell.min, vec2(cell.width(), 22.0));
        let hresp = ui.interact(head, Id::new("ymon").with(m), Sense::click());
        ui.painter().text(pos2(cell.left() + 4.0, head.center().y), Align2::LEFT_CENTER, MONTHS[m as usize], semi(13.0), if this { hue } else if hresp.hovered() { p.text } else { p.text2 });
        if hresp.clicked() {
            app.calendar.month = Some(first);
            app.s.calendar.year_view = false;
        }
        let dw = cell.width() / 7.0;
        let dh = ((cell.height() - 26.0) / 7.0).min(dw);
        for c in 0..7 {
            let wd = (ws + c) % 7;
            ui.painter().text(pos2(cell.left() + (c as f32 + 0.5) * dw, cell.top() + 26.0 + dh * 0.5), Align2::CENTER_CENTER, &DAYS[wd as usize][..1], font(10.0), p.text3);
        }
        let start = grid_start(first, ws);
        for i in 0..42 {
            let d = start + Duration::days(i);
            if d.month() != m + 1 {
                continue;
            }
            let c = pos2(cell.left() + ((i % 7) as f32 + 0.5) * dw, cell.top() + 26.0 + ((i / 7) as f32 + 1.5) * dh);
            let hit = Rect::from_center_size(c, vec2(dw, dh));
            let resp = ui.interact(hit, Id::new("yday").with(m).with(i), Sense::click());
            let rad = (dh * 0.42).min(11.0);
            if d == now {
                ui.painter().circle_filled(c, rad, hue);
            } else if d == sel {
                ui.painter().circle_stroke(c, rad, Stroke::new(1.2, hue));
            } else if resp.hovered() {
                ui.painter().circle_filled(c, rad, p.hover);
            }
            let wkend = d.weekday().num_days_from_monday() >= 5;
            let col = if d == now { Color32::WHITE } else if wkend { p.text2 } else { p.text };
            ui.painter().text(c, Align2::CENTER_CENTER, d.day().to_string(), font(11.0), col);
            let hol = !holidays_on(app, d).is_empty();
            let ev = events_on(app, d).first().map(|e| COLORS[e.color as usize % COLORS.len()]);
            if hol || ev.is_some() {
                let dot = ev.unwrap_or(HOLIDAY);
                // a short bar under the number (a dot sat on the digits at this size)
                let y = (c.y + dh * 0.5 - 1.5).max(c.y + 7.0);
                ui.painter().line_segment([pos2(c.x - 3.5, y), pos2(c.x + 3.5, y)], Stroke::new(2.0, if hol && ev.is_none() { HOLIDAY } else { dot }));
            }
            if resp.clicked() {
                pick = Some(d);
            }
        }
    }
    if let Some(d) = pick {
        app.calendar.sel = Some(d);
        app.calendar.range = None;
        app.calendar.month = Some(first_of(d));
        app.s.calendar.year_view = false;
    }
}

fn day_panel(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, now: NaiveDate) {
    panel(ui, p, r);
    let hue = Page::Calendar.hue();
    let sel = app.calendar.sel.unwrap_or(now);
    let x = r.left() + 20.0;
    let mut y = r.top() + 18.0;
    // big date
    let g = ui.painter().layout_no_wrap(sel.day().to_string(), light(52.0), p.text);
    let gw = g.size().x;
    ui.painter().galley(pos2(x - 2.0, y - 6.0), g, p.text);
    ui.painter().text(pos2(x + gw + 14.0, y + 14.0), Align2::LEFT_CENTER, DAYS[sel.weekday().num_days_from_monday() as usize], semi(15.0), p.text);
    ui.painter().text(pos2(x + gw + 14.0, y + 34.0), Align2::LEFT_CENTER, format!("{} {}", MONTHS[sel.month0() as usize], sel.year()), font(13.0), p.text2);
    y += 66.0;
    let len = if sel.leap_year() { 366 } else { 365 };
    ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, relative(sel, now), semi(13.0), if sel == now { hue } else { p.text });
    ui.painter().text(pos2(r.right() - 20.0, y), Align2::RIGHT_CENTER, format!("Day {} of {len}  \u{00B7}  Week {}", sel.ordinal(), sel.iso_week().week()), font(12.0), p.text3);
    y += 22.0;

    // range
    if let Some(e) = app.calendar.range {
        let hol = |d: NaiveDate| !holidays_on(app, d).is_empty();
        let (days, work, off) = between(sel, e, hol);
        let (a, b) = if sel <= e { (sel, e) } else { (e, sel) };
        let br = Rect::from_min_size(pos2(x - 6.0, y), vec2(r.width() - 28.0, 74.0));
        ui.painter().rect_filled(br, w::r(6), hue.gamma_multiply(if p.dark { 0.12 } else { 0.10 }));
        ui.painter().text(pos2(br.left() + 12.0, br.top() + 16.0), Align2::LEFT_CENTER, format!("{} {} \u{2192} {} {}", &MONTHS[a.month0() as usize][..3], a.day(), &MONTHS[b.month0() as usize][..3], b.day()), font(12.0), p.text2);
        ui.painter().text(pos2(br.left() + 12.0, br.top() + 40.0), Align2::LEFT_CENTER, format!("{} day{}", group(days), if days == 1 { "" } else { "s" }), semi(18.0), p.text);
        let extra = if off > 0 { format!("  ({off} holiday{})", if off == 1 { "" } else { "s" }) } else { String::new() };
        ui.painter().text(pos2(br.left() + 12.0, br.top() + 61.0), Align2::LEFT_CENTER, format!("{} wk {} d  \u{00B7}  {} workdays{extra}", days / 7, days % 7, work), font(12.0), p.text2);
        let cb = Rect::from_min_size(pos2(br.right() - 36.0, br.top() + 6.0), vec2(30.0, 28.0));
        if cards::tool_button(ui, p, cb, Id::new("calrange"), glyph::DISMISS, "Clear (Esc)") {
            app.calendar.range = None;
        }
        y = br.bottom() + 12.0;
    } else {
        ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, "Shift+click another day to count the days between", font(11.0), p.text3);
        y += 18.0;
    }

    // holidays + events that day
    y += 6.0;
    let hols: Vec<String> = holidays_on(app, sel).into_iter().map(|s| s.to_string()).collect();
    for h in &hols {
        ui.painter().circle_filled(pos2(x + 4.0, y + 9.0), 4.0, HOLIDAY);
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(x, y), pos2(r.right() - 16.0, y + 20.0)));
        clip.text(pos2(x + 16.0, y + 9.0), Align2::LEFT_CENTER, h, font(13.0), p.text);
        y += 24.0;
    }
    let evs: Vec<(u64, String, String, Color32, bool, u8, Option<String>)> = events_on(app, sel)
        .into_iter()
        .map(|e| (e.id, e.title.clone(), e.time.clone(), COLORS[e.color as usize % COLORS.len()], e.yearly, e.source, e.remind.map(|m| super::alarms::remind_label(e, m))))
        .collect();
    let mut remove = None;
    let mut bell = None;
    for (id, t, time, c, yearly, source, remind) in &evs {
        let row = Rect::from_min_size(pos2(x - 6.0, y), vec2(r.width() - 28.0, 40.0));
        let resp = ui.interact(row, Id::new("calev").with(id), Sense::hover());
        ui.painter().rect_filled(row, w::r(6), if resp.hovered() { p.hover } else { c.gamma_multiply(if p.dark { 0.14 } else { 0.12 }) });
        ui.painter().rect_filled(Rect::from_min_size(row.min + vec2(0.0, 6.0), vec2(3.0, 28.0)), w::r(2), *c);
        let clip = ui.painter().with_clip_rect(row.shrink2(vec2(10.0, 0.0)));
        clip.text(pos2(row.left() + 14.0, row.top() + 13.0), Align2::LEFT_CENTER, t, semi(13.0), p.text);
        let mut when = match (time.is_empty(), *yearly) {
            (true, false) => "All day".to_string(),
            (true, true) => "All day, every year".to_string(),
            (false, false) => time.clone(),
            (false, true) => format!("{time}, every year"),
        };
        if *source != 0 {
            when = format!("{when}  \u{00B7}  {}", source_name(*source));
        }
        if let Some(rm) = remind {
            when = format!("{when}  \u{00B7}  rings {}", rm.to_lowercase());
        }
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(row.min, pos2(row.right() - if *source == 0 { 40.0 } else { 10.0 }, row.bottom())));
        clip.text(pos2(row.left() + 14.0, row.top() + 29.0), Align2::LEFT_CENTER, when, font(11.0), p.text2);
        if *source == 0 {
            // the bell: always there (lit when the event rings), so reminders are easy to find
            let bb = Rect::from_min_size(pos2(row.right() - 34.0, row.top() + 6.0), vec2(28.0, 28.0));
            let bresp = w::icon_button(ui, p, bb, Id::new("calevbell").with(id), glyph::BELL, 13.0);
            if remind.is_some() {
                ui.painter().text(bb.center(), Align2::CENTER_CENTER, glyph::BELL, crate::theme::icon(13.0), super::alarms::hue_pub());
            }
            if bresp.clicked() {
                bell = Some((*id, bb.left_bottom() + vec2(0.0, 4.0), time.is_empty(), remind.is_some()));
            }
            bresp.on_hover_text(if remind.is_some() { "Change the reminder" } else { "Ring as an alarm" });
            if resp.hovered() {
                let db = Rect::from_min_size(pos2(row.right() - 64.0, row.top() + 6.0), vec2(28.0, 28.0));
                if cards::tool_button(ui, p, db, Id::new("calevdel").with(id), glyph::DELETE, "Delete") {
                    remove = Some(*id);
                }
            }
        }
        y += 46.0;
    }
    if let Some(id) = remove {
        app.s.calendar.events.retain(|e| e.id != id);
    }
    if let Some((id, pos, all_day, has)) = bell {
        let mut items = vec![w::menu_caption("Ring as an alarm")];
        for (m, timed, allday) in super::alarms::REMIND {
            items.push(w::MenuItem::act(w::sid(format!("calrem:{id}:{m}")), if all_day { allday } else { timed }, ""));
        }
        if has {
            items.push(w::MenuItem::Sep);
            items.push(w::MenuItem::act(w::sid(format!("calrem:{id}:off")), "No reminder", glyph::DISMISS));
        }
        app.open_menu(ui.ctx(), pos, items);
    }
    if let Some(pick) = app.take_pick("calrem:") {
        let mut it = pick["calrem:".len()..].split(':');
        let id: u64 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let m: Option<i32> = it.next().and_then(|s| s.parse().ok());
        if let Some(e) = app.s.calendar.events.iter_mut().find(|e| e.id == id) {
            e.remind = m;
            let msg = match m {
                Some(m) => {
                    let label = super::alarms::remind_label(e, m);
                    let e2 = e.clone();
                    match super::alarms::event_fire(&e2, crate::sys::now_ms()) {
                        Some(f) => format!("Rings {} ({})", label.to_lowercase(), super::alarms::until(f, crate::sys::now_ms())),
                        None => "That's already passed, so it won't ring".to_string(),
                    }
                }
                None => "Reminder off".to_string(),
            };
            app.toast(msg);
        }
    }
    if hols.is_empty() && evs.is_empty() {
        ui.painter().text(pos2(x, y + 8.0), Align2::LEFT_CENTER, "Nothing planned", font(13.0), p.text3);
        y += 26.0;
    }

    // add an event
    y += 8.0;
    let tw = r.width() - 40.0;
    let title_r = Rect::from_min_size(pos2(x, y), vec2(tw - 72.0 - 40.0, 32.0));
    let time_r = Rect::from_min_size(pos2(title_r.right() + 6.0, y), vec2(66.0, 32.0));
    let ab = Rect::from_min_size(pos2(time_r.right() + 6.0, y), vec2(34.0, 32.0));
    let on = format!("Add to {} {}", &MONTHS[sel.month0() as usize][..3], sel.day());
    let tr = w::text_box(ui, p, title_r, Id::new("calnew"), &mut app.calendar.title, &on, None);
    let mr = w::text_box(ui, p, time_r, Id::new("calnewtime"), &mut app.calendar.time, "Time", None);
    let enter = (tr.lost_focus() || mr.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
    y += 40.0;
    let mut cx = x + 8.0;
    for (i, c) in COLORS.iter().enumerate() {
        let cr = Rect::from_center_size(pos2(cx, y + 14.0), vec2(22.0, 22.0));
        let resp = ui.interact(cr, Id::new("calcol").with(i), Sense::click());
        ui.painter().circle_filled(cr.center(), if resp.hovered() { 8.0 } else { 7.0 }, *c);
        if app.calendar.color as usize == i {
            ui.painter().circle_stroke(cr.center(), 10.5, Stroke::new(1.5, p.text));
        }
        if resp.clicked() {
            app.calendar.color = i as u8;
        }
        cx += 26.0;
    }
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(cx + 4.0, y), vec2(110.0, 28.0))));
    w::checkbox(&mut cu, p, &mut app.calendar.yearly, "Yearly");
    let ok = !app.calendar.title.trim().is_empty();
    let add = {
        let resp = ui.interact(ab, Id::new("caladd"), Sense::click());
        w::paint_button(ui, p, ab, &resp, "", ok, ok);
        ui.painter().text(ab.center(), Align2::CENTER_CENTER, glyph::ADD, crate::theme::icon(14.0), if ok { p.on_accent } else { p.text3 });
        resp.on_hover_text("Add (Enter)").clicked()
    };
    if (add || enter) && ok {
        let id = app.s.calendar.next_id.max(1);
        app.s.calendar.next_id = id + 1;
        let time = if app.calendar.time.trim().is_empty() { String::new() } else { tidy_time(&app.calendar.time) };
        app.s.calendar.events.push(Event { id, ymd: ymd(sel), title: app.calendar.title.trim().to_string(), time, color: app.calendar.color, yearly: app.calendar.yearly, source: 0, remind: None });
        app.calendar.title.clear();
        app.calendar.time.clear();
        app.calendar.yearly = false;
    }
    y += 44.0;

    // coming up
    if r.bottom() - y > 70.0 {
        ui.painter().line_segment([pos2(x, y), pos2(r.right() - 20.0, y)], Stroke::new(1.0, p.divider));
        y += 14.0;
        cards::caption(ui, p, pos2(x, y), "Coming up");
        y += 26.0;
        let n = ((r.bottom() - y - 8.0) / 26.0).floor().max(0.0) as usize;
        let list = upcoming(app, n.min(8), 400);
        if list.is_empty() {
            let msg = if app.calendar.offline && app.s.calendar.holidays.is_empty() { "Holidays need a connection once" } else { "Nothing in the next year" };
            ui.painter().text(pos2(x, y + 6.0), Align2::LEFT_CENTER, msg, font(12.0), p.text3);
        }
        for (d, what, c) in list {
            let row = Rect::from_min_size(pos2(x - 6.0, y - 4.0), vec2(r.width() - 28.0, 24.0));
            let resp = ui.interact(row, Id::new("calup").with(d).with(&what), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(row, w::r(4), p.hover);
            }
            ui.painter().circle_filled(pos2(x + 4.0, y + 8.0), 3.5, c);
            let rel = relative(d, now);
            let rg = ui.painter().layout_no_wrap(rel, font(12.0), p.text3);
            let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(x, y - 4.0), pos2(row.right() - rg.size().x - 16.0, y + 20.0)));
            clip.text(pos2(x + 16.0, y + 8.0), Align2::LEFT_CENTER, &what, font(13.0), p.text);
            ui.painter().galley(pos2(row.right() - 8.0 - rg.size().x, y + 8.0 - rg.size().y / 2.0), rg, p.text3);
            if resp.clicked() {
                app.calendar.sel = Some(d);
                app.calendar.month = Some(first_of(d));
                app.calendar.range = None;
                app.s.calendar.year_view = false;
            }
            y += 26.0;
        }
    }
}

/// --demo: a few events and this region's usual holidays, no network.
pub fn demo(app: &mut App) {
    let now = today();
    let at = |n: i64| ymd(now + Duration::days(n));
    let ev = |id, ymd, t: &str, time: &str, color, yearly| Event { id, ymd, title: t.into(), time: time.into(), color, yearly, source: 0, remind: None };
    app.s.calendar.events = vec![
        ev(1, at(0), "Ship KainzTools", "", 0, false),
        ev(2, at(0), "Apex with the boys", "21:00", 4, false),
        ev(3, at(2), "Dentist", "09:30", 2, false),
        ev(4, at(5), "Mom's birthday", "", 3, true),
        ev(5, at(9), "Gym", "17:00", 1, false),
        ev(6, at(-3), "Mix the new track", "", 5, false),
        ev(7, at(12), "Moxel update", "", 0, false),
    ];
    app.s.calendar.next_id = 8;
    let y = now.year();
    let h = |m: i32, d: i32, n: &str| Holiday { ymd: [y, m, d], name: n.into() };
    let h2 = |m: i32, d: i32, n: &str| Holiday { ymd: [y + 1, m, d], name: n.into() };
    app.s.calendar.holidays = vec![(format!("US-{y}"), vec![h(1, 1, "New Year's Day"), h(7, 4, "Independence Day"), h(11, 26, "Thanksgiving Day"), h(12, 25, "Christmas Day")]), (format!("US-{}", y + 1), vec![h2(1, 1, "New Year's Day"), h2(1, 19, "Martin Luther King, Jr. Day")])];
    app.calendar.range = Some(now + Duration::days(9));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    #[test]
    fn calendar_dates() {
        assert_eq!(add_months(d(2026, 12, 21), 1), d(2027, 1, 1));
        assert_eq!(add_months(d(2026, 1, 31), -1), d(2025, 12, 1));
        assert_eq!(days_in_month(d(2028, 2, 3)), 29);
        // Dec 2026 starts on a Tuesday: a Monday grid starts Nov 30, a Sunday grid Nov 29
        assert_eq!(grid_start(d(2026, 12, 1), 0), d(2026, 11, 30));
        assert_eq!(grid_start(d(2026, 12, 1), 6), d(2026, 11, 29));
        // a month starting on the week start isn't pushed back a week
        assert_eq!(grid_start(d(2026, 6, 1), 0), d(2026, 6, 1));
        assert_eq!(relative(d(2026, 12, 25), d(2026, 12, 21)), "In 4 days");
        assert_eq!(relative(d(2026, 12, 20), d(2026, 12, 21)), "Yesterday");
        // Mon Dec 21 -> Mon Jan 4: 14 days, 10 weekdays, Christmas Day off
        let (days, work, off) = between(d(2026, 12, 21), d(2027, 1, 4), |x| x == d(2026, 12, 25));
        assert_eq!((days, work, off), (14, 9, 1));
        assert_eq!(between(d(2027, 1, 4), d(2026, 12, 21), |_| false).0, 14);
        assert_eq!(tidy_time("9"), "09:00");
        assert_eq!(tidy_time("930"), "09:30");
        assert_eq!(tidy_time("9:30pm"), "21:30");
        assert_eq!(tidy_time("lunch"), "lunch");
        let bday = Event { ymd: [2000, 2, 29], yearly: true, ..Default::default() };
        assert!(bday.on(d(2027, 2, 28)) && bday.on(d(2028, 2, 29)) && !bday.on(d(2028, 2, 28)) && !bday.on(d(1999, 2, 28)));
    }

    /// live: cargo test --release -- --ignored holidays --nocapture
    #[test]
    #[ignore]
    fn holidays_live() {
        let (key, list) = fetch_year("US".into(), 2026).expect("fetch");
        println!("{key}: {} holidays, region here = {}, week starts = {}", list.len(), country(), week_start());
        for h in &list {
            println!("  {:?} {}", h.ymd, h.name);
        }
        assert!(list.iter().any(|h| h.ymd == [2026, 12, 25]));
    }
}
