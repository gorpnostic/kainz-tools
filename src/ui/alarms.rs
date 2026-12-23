//! Alarms: once, on chosen weekdays, on a date, monthly or yearly, each with its own sound and snooze. Calendar
//! events can carry a reminder too (a birthday that rings in the morning); those ring through here as well.
//! The alarm thread (sys::alarm) plays the sound on time even while the window is minimised; this file decides
//! what rings when, keeps the "ringing" list, and draws the page, the editor and the banner that shows on every
//! page while something rings.

use super::calendar::{self, Event};
use super::cards::{self, panel};
use super::widgets::{self as w, MenuItem};
use crate::app::{App, Page};
use crate::sys::alarm::Ring;
use crate::sys::sounds;
use crate::theme::{font, glyph, icon, light, semi, Palette};
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

pub const GLYPH: &str = glyph::BELL;
const DAYS1: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
const DAYS3: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS3: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: u8 = 0b0011111;
const WEEKEND: u8 = 0b1100000;
const EVERY_DAY: u8 = 0b1111111;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Once,
    Days,
    Date,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
    pub id: u64,
    pub name: String,
    pub hour: u32,
    pub minute: u32,
    pub on: bool,
    pub repeat: Repeat,
    /// Days: bit 0 = Monday .. bit 6 = Sunday
    pub days: u8,
    /// Date / Monthly (the day) / Yearly (month + day): year, month, day
    pub date: [i32; 3],
    /// sound id; empty = the default from Settings
    pub sound: String,
    /// minutes
    pub snooze: u32,
    /// when it rings next (unix ms), 0 = not scheduled
    pub next: i64,
}

impl Default for Alarm {
    fn default() -> Self {
        let t = calendar::today();
        Alarm { id: 0, name: String::new(), hour: 7, minute: 0, on: true, repeat: Repeat::Days, days: WEEKDAYS, date: [t.year(), t.month() as i32, t.day() as i32], sound: String::new(), snooze: 10, next: 0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub list: Vec<Alarm>,
    pub next_id: u64,
    /// the sound for timers, alarms and reminders that don't pick their own
    pub sound: String,
    /// minutes an alarm rings before it gives up
    pub ring_for: u32,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { list: Vec::new(), next_id: 1, sound: String::new(), ring_for: 5 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Alarm(u64),
    Event(u64),
}

/// Something ringing right now (or snoozed until `at`).
#[derive(Clone, Debug)]
pub struct Ringing {
    /// the alarm thread's key for this ring
    pub key: String,
    pub source: Source,
    /// "7:00" or the event title
    pub title: String,
    pub sub: String,
    pub at: i64,
    pub sound: String,
    pub snooze: u32,
}

#[derive(Clone)]
pub struct Form {
    pub id: Option<u64>,
    pub a: Alarm,
    /// what's typed in the time box
    text: String,
    /// the list of times under the time box: its anchor, and whether it has scrolled to the time yet
    list: Option<(Rect, bool)>,
    /// focus the time box on the next frame
    focus: bool,
    /// first of the month the date picker shows
    month: NaiveDate,
}

#[derive(Default)]
pub struct State {
    pub form: Option<Form>,
    delete: Option<u64>,
    pub ringing: Vec<Ringing>,
    snoozed: Vec<Ringing>,
    /// unix ms of the first tick (what came due before it was missed, not rung)
    started: i64,
    last_tick: i64,
}

// ---------------------------------------------------------------- when things ring

pub fn local_ms(d: NaiveDate, h: u32, m: u32) -> Option<i64> {
    let nd = d.and_hms_opt(h, m, 0)?;
    // a time skipped by a DST change rings an hour later rather than never
    Local.from_local_datetime(&nd).earliest().or_else(|| Local.from_local_datetime(&(nd + Duration::hours(1))).earliest()).map(|t| t.timestamp_millis())
}

fn day_of(ms: i64) -> NaiveDate {
    Local.timestamp_millis_opt(ms).single().map(|t| t.date_naive()).unwrap_or_else(calendar::today)
}

fn last_day(y: i32, m: u32) -> u32 {
    let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or_default();
    (calendar::add_months(first, 1) - Duration::days(1)).day()
}

fn matches(a: &Alarm, d: NaiveDate) -> bool {
    match a.repeat {
        Repeat::Once => true,
        Repeat::Days => a.days & (1 << d.weekday().num_days_from_monday()) != 0,
        Repeat::Date => [d.year(), d.month() as i32, d.day() as i32] == a.date,
        // the 31st rings on the last day of shorter months
        Repeat::Monthly => {
            let want = (a.date[2].max(1) as u32).min(last_day(d.year(), d.month()));
            d.day() == want
        }
        // Feb 29 rings on Feb 28 in other years
        Repeat::Yearly => {
            let want = (a.date[2].max(1) as u32).min(last_day(d.year(), a.date[1].clamp(1, 12) as u32));
            d.month() == a.date[1] as u32 && d.day() == want
        }
    }
}

/// The first time after `after` (unix ms) this alarm rings, if it ever does.
pub fn next_after(a: &Alarm, after: i64) -> Option<i64> {
    if a.repeat == Repeat::Days && a.days == 0 {
        return None;
    }
    if a.repeat == Repeat::Date {
        let d = NaiveDate::from_ymd_opt(a.date[0], a.date[1] as u32, a.date[2] as u32)?;
        return local_ms(d, a.hour, a.minute).filter(|t| *t > after);
    }
    let start = day_of(after);
    (0..=400).map(|k| start + Duration::days(k)).filter(|d| matches(a, *d)).filter_map(|d| local_ms(d, a.hour, a.minute)).find(|t| *t > after)
}

/// What the repeat setting reads as ("Weekdays", "Mon, Wed", "Dec 25, 2026", "Every year on Mar 14").
pub fn describe(a: &Alarm) -> String {
    match a.repeat {
        Repeat::Once => "Once".into(),
        Repeat::Days => match a.days {
            EVERY_DAY => "Every day".into(),
            WEEKDAYS => "Weekdays".into(),
            WEEKEND => "Weekends".into(),
            0 => "No days picked".into(),
            d => (0..7).filter(|i| d & (1 << i) != 0).map(|i| DAYS3[i]).collect::<Vec<_>>().join(", "),
        },
        Repeat::Date => format!("{} {}, {}", MONTHS3[(a.date[1] - 1).clamp(0, 11) as usize], a.date[2], a.date[0]),
        Repeat::Monthly => format!("Every month on the {}", ordinal(a.date[2])),
        Repeat::Yearly => format!("Every year on {} {}", MONTHS3[(a.date[1] - 1).clamp(0, 11) as usize], a.date[2]),
    }
}

fn ordinal(n: i32) -> String {
    let suf = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suf}")
}

/// Times follow the Time page's 12h / 24h switch; set every frame by `tick`.
static H12: AtomicBool = AtomicBool::new(false);

pub fn h12() -> bool {
    H12.load(Ordering::Relaxed)
}

/// "7:00" / "18:30", or "7:00 AM" / "6:30 PM" on the 12-hour clock.
pub fn hm(h: u32, m: u32) -> String {
    let (t, suf) = hm_parts(h, m);
    if suf.is_empty() { t } else { format!("{t} {suf}") }
}

/// The digits and the AM / PM apart, for big times with a small suffix.
pub fn hm_parts(h: u32, m: u32) -> (String, &'static str) {
    if h12() {
        (format!("{}:{m:02}", if h % 12 == 0 { 12 } else { h % 12 }), if h < 12 { "AM" } else { "PM" })
    } else {
        (format!("{h}:{m:02}"), "")
    }
}

/// A big light time ("10:32") with a small "PM" after it; `pos` is its left-center. Returns the right edge.
pub fn big_time(painter: &egui::Painter, pos: egui::Pos2, h: u32, m: u32, size: f32, col: Color32) -> f32 {
    let (t, suf) = hm_parts(h, m);
    let tr = painter.text(pos, Align2::LEFT_CENTER, t, light(size), col);
    if suf.is_empty() {
        return tr.right();
    }
    let s = (size * 0.36).max(10.0);
    painter.text(pos2(tr.right() + size * 0.12, pos.y + size * 0.5 - s * 0.95), Align2::LEFT_CENTER, suf, semi(s), col).right()
}

/// The time and repeat as one phrase: "10:32 PM every day", "6:00 PM every weekday", "9:00 on Dec 25, 2026".
pub fn sentence(a: &Alarm) -> String {
    let when = match a.repeat {
        Repeat::Once => "once".to_string(),
        Repeat::Days => match a.days {
            EVERY_DAY => "every day".into(),
            WEEKDAYS => "every weekday".into(),
            WEEKEND => "on weekends".into(),
            0 => "on no days".into(),
            d => format!("every {}", (0..7).filter(|i| d & (1 << i) != 0).map(|i| DAYS3[i]).collect::<Vec<_>>().join(", ")),
        },
        Repeat::Date => format!("on {}", describe(a)),
        _ => describe(a).to_lowercase_first(),
    };
    format!("{} {when}", hm(a.hour, a.minute))
}

/// What was understood from the time box.
#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    pub time: Option<(u32, u32)>,
    pub repeat: Option<Repeat>,
    pub days: u8,
    /// month (0 = keep), day
    pub date: Option<(u32, u32)>,
}

const DAY_NAMES: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
const MONTH_NAMES: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

fn weekday_of(t: &str) -> Option<u8> {
    let t = if t.len() > 3 { t.strip_suffix('s').unwrap_or(t) } else { t };
    if t.len() < 2 {
        return None;
    }
    DAY_NAMES.iter().position(|d| d.starts_with(t)).map(|i| i as u8)
}

fn month_of(t: &str) -> Option<u32> {
    if t.len() < 3 {
        return None;
    }
    MONTH_NAMES.iter().position(|m| m.starts_with(t.trim_end_matches('.'))).map(|i| i as u32 + 1)
}

/// "25" or "25th" -> 25; the bool says it had an ordinal ending.
fn day_num(t: &str) -> Option<(u32, bool)> {
    let body = ["st", "nd", "rd", "th"].iter().find_map(|s| t.strip_suffix(s));
    let n: u32 = body.unwrap_or(t).parse().ok()?;
    (1..=31).contains(&n).then_some((n, body.is_some()))
}

/// One time: "10:32pm", "10.32", "1032", "6", "630p", "noon", with "am"/"pm" possibly in the next token (the bool
/// says the next token was used). `pm` decides a bare 1-12 on the 12-hour clock.
fn time_tok(t: &str, next: Option<&str>, h12: bool, pm: bool) -> Option<(u32, u32, bool)> {
    match t {
        "noon" => return Some((12, 0, false)),
        "midnight" => return Some((0, 0, false)),
        _ => {}
    }
    let k = t.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(t.len());
    let (body, suf) = t.split_at(k);
    let half = |s: &str| match s {
        "am" | "a" => Some(Some(false)),
        "pm" | "p" => Some(Some(true)),
        _ => None,
    };
    let mut ampm = if suf.is_empty() { None } else { half(suf)? };
    let mut used = false;
    if ampm.is_none() {
        if let Some(h) = next.and_then(half) {
            ampm = h;
            used = true;
        }
    }
    if body.is_empty() || !body.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '.') {
        return None;
    }
    let (h, m): (u32, u32) = match body.split_once([':', '.']) {
        Some((a, b)) if b.len() == 2 && !a.is_empty() => (a.parse().ok()?, b.parse().ok()?),
        Some(_) => return None,
        None => {
            let n: u32 = body.parse().ok()?;
            match body.len() {
                1 | 2 => (n, 0),
                3 | 4 => (n / 100, n % 100),
                _ => return None,
            }
        }
    };
    if m > 59 {
        return None;
    }
    let h = match ampm {
        Some(p) if (1..=12).contains(&h) => h % 12 + if p { 12 } else { 0 },
        Some(_) => return None,
        // "0730" is the 24-hour clock either way
        None if h12 && (1..=12).contains(&h) && !body.starts_with('0') => h % 12 + if pm { 12 } else { 0 },
        None if h < 24 => h,
        None => return None,
    };
    Some((h, m, used))
}

/// Reads the time box: a time ("10:32pm", "6 pm", "18:30", "630p", "noon") and, optionally, when it repeats
/// ("every day", "weekdays", "mon wed fri", "dec 25", "every year on mar 3", "monthly on the 1st", "once").
/// Words it doesn't know are skipped, so "gym at 6pm on weekends" works.
pub fn parse_when(s: &str, h12: bool, pm: bool) -> Parsed {
    let low = s.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace([',', '/', '-'], " ");
    let toks: Vec<&str> = low.split_whitespace().collect();
    let mut out = Parsed::default();
    let mut rep = None;
    let mut every = false;
    let mut i = 0;
    while i < toks.len() {
        let (t, next) = (toks[i], toks.get(i + 1).copied());
        if let (Some(mo), Some((d, _))) = (month_of(t), next.and_then(day_num)) {
            out.date = Some((mo, d));
            i += 2;
            continue;
        }
        if let Some((d, ord)) = day_num(t) {
            if let Some(mo) = next.and_then(month_of) {
                out.date = Some((mo, d));
                i += 2;
                continue;
            }
            if ord {
                out.date = Some((0, d));
                i += 1;
                continue;
            }
        }
        if out.time.is_none() {
            if let Some((h, m, used)) = time_tok(t, next, h12, pm) {
                out.time = Some((h, m));
                i += 1 + used as usize;
                continue;
            }
        }
        match t {
            "every" | "each" => every = true,
            "day" if every => out.days |= EVERY_DAY,
            "everyday" | "daily" => out.days |= EVERY_DAY,
            "weekday" | "weekdays" => out.days |= WEEKDAYS,
            "weekend" | "weekends" => out.days |= WEEKEND,
            "once" | "today" | "tomorrow" => rep = Some(Repeat::Once),
            "monthly" => rep = Some(Repeat::Monthly),
            "month" if every => rep = Some(Repeat::Monthly),
            "yearly" | "annually" | "annual" => rep = Some(Repeat::Yearly),
            "year" if every => rep = Some(Repeat::Yearly),
            _ => {
                if let Some(d) = weekday_of(t) {
                    out.days |= 1 << d;
                }
            }
        }
        i += 1;
    }
    out.repeat = match (rep, out.date, out.days) {
        (Some(r @ (Repeat::Monthly | Repeat::Yearly)), _, _) => Some(r),
        (_, Some(_), _) => Some(Repeat::Date),
        (_, None, d) if d != 0 => Some(Repeat::Days),
        (r, _, _) => r,
    };
    out
}

/// "in 9 h 12 min", "in 3 days"
pub fn until(ms: i64, now: i64) -> String {
    let mins = ((ms - now) as f64 / 60_000.0).ceil() as i64;
    if mins <= 1 {
        return "in a minute".into();
    }
    if mins < 60 {
        return format!("in {mins} min");
    }
    let (h, m) = (mins / 60, mins % 60);
    if h < 24 {
        return if m == 0 { format!("in {h} h") } else { format!("in {h} h {m} min") };
    }
    let d = (h as f64 / 24.0).round() as i64;
    if d == 1 {
        format!("in 1 day {} h", h - 24)
    } else {
        format!("in {d} days")
    }
}

/// "Today 7:00", "Tomorrow 7:00", "Tue 7:00", "Dec 25 7:00"
pub fn when(ms: i64) -> String {
    let Some(t) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let d = t.date_naive();
    let today = calendar::today();
    let time = hm(t.format("%H").to_string().parse().unwrap_or(0), t.format("%M").to_string().parse().unwrap_or(0));
    let day = match (d - today).num_days() {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        2..=6 => DAYS3[d.weekday().num_days_from_monday() as usize].to_string(),
        _ => format!("{} {}", MONTHS3[d.month0() as usize], d.day()),
    };
    format!("{day} {time}")
}

/// Calendar reminders: minutes before the event (an all-day event counts from 9:00 that day).
pub const REMIND: [(i32, &str, &str); 6] = [(0, "At the time", "That morning (9:00)"), (5, "5 min before", "5 min before 9:00"), (15, "15 min before", "15 min before 9:00"), (60, "1 hour before", "8:00 that day"), (1440, "1 day before", "The day before (9:00)"), (10080, "1 week before", "A week before (9:00)")];

pub fn remind_label(e: &Event, m: i32) -> String {
    let s = REMIND.iter().find(|r| r.0 == m).map(|r| if e.time.is_empty() { r.2 } else { r.1 }.to_string()).unwrap_or_else(|| format!("{m} min before"));
    if h12() { s.replace("9:00", &hm(9, 0)).replace("8:00", &hm(8, 0)) } else { s }
}

fn event_hm(e: &Event) -> (u32, u32) {
    let mut it = e.time.split(':');
    match (it.next().and_then(|h| h.trim().parse().ok()), it.next().and_then(|m| m.trim().parse().ok())) {
        (Some(h), Some(m)) if h < 24 && m < 60 => (h, m),
        _ => (9, 0),
    }
}

/// The first reminder for `e` after `after` (unix ms).
pub fn event_fire(e: &Event, after: i64) -> Option<i64> {
    let m = e.remind? as i64;
    let (h, mi) = event_hm(e);
    let at = |y: i32| -> Option<i64> {
        let mo = e.ymd[1].clamp(1, 12) as u32;
        let d = NaiveDate::from_ymd_opt(y, mo, (e.ymd[2].max(1) as u32).min(last_day(y, mo)))?;
        local_ms(d, h, mi).map(|t| t - m * 60_000)
    };
    if e.yearly {
        let y = day_of(after).year();
        (y..=y + 2).filter_map(at).find(|t| *t > after)
    } else {
        at(e.ymd[0]).filter(|t| *t > after)
    }
}

fn own_events(app: &App) -> impl Iterator<Item = &Event> {
    app.s.calendar.events.iter().filter(|e| e.remind.is_some())
}

fn ring_for_ms(app: &App) -> i64 {
    app.s.alarms.ring_for.clamp(1, 60) as i64 * 60_000
}

/// Every frame, any page: ring what came due, schedule what's next with the alarm thread (timers included).
pub fn tick(app: &mut App) {
    H12.store(super::clock::h12(app), Ordering::Relaxed);
    let now = crate::sys::now_ms();
    let first = app.alarms.started == 0;
    if first {
        app.alarms.started = now;
        app.alarms.last_tick = now;
    }
    let last = app.alarms.last_tick;
    let started = app.alarms.started;
    let def = app.s.alarms.sound.clone();
    let mut missed = Vec::new();

    // alarms
    for a in app.s.alarms.list.iter_mut() {
        if !a.on {
            continue;
        }
        if a.next == 0 {
            a.next = next_after(a, now).unwrap_or(0);
            if a.next == 0 {
                a.on = false;
            }
            continue;
        }
        if a.next > now {
            continue;
        }
        let due = a.next;
        if due > started - 1000 {
            let key = format!("a{}@{due}", a.id);
            if !app.alarms.ringing.iter().any(|r| r.key == key) {
                app.alarms.ringing.push(Ringing {
                    key,
                    source: Source::Alarm(a.id),
                    title: hm(a.hour, a.minute),
                    sub: if a.name.is_empty() { format!("Alarm \u{00B7} {}", describe(a)) } else { a.name.clone() },
                    at: due,
                    sound: sounds::resolve(&a.sound, &def),
                    snooze: a.snooze.max(1),
                });
            }
        } else if now - due < 12 * 3_600_000 {
            missed.push(format!("{} {}", hm(a.hour, a.minute), a.name).trim().to_string());
        }
        match a.repeat {
            Repeat::Once | Repeat::Date => {
                a.on = false;
                a.next = 0;
            }
            _ => a.next = next_after(a, now.max(due)).unwrap_or(0),
        }
    }

    // calendar reminders that came due since the last frame
    let due_events: Vec<Ringing> = own_events(app)
        .filter_map(|e| {
            let f = event_fire(e, last)?;
            (f <= now && !first).then(|| Ringing {
                key: format!("c{}@{f}", e.id),
                source: Source::Event(e.id),
                title: e.title.clone(),
                sub: format!("Reminder \u{00B7} {}", event_when(e, f)),
                at: f,
                sound: sounds::resolve("", &def),
                snooze: 10,
            })
        })
        .collect();
    for r in due_events {
        if !app.alarms.ringing.iter().any(|x| x.key == r.key) {
            app.alarms.ringing.push(r);
        }
    }

    // snoozes that are up
    let (up, wait): (Vec<Ringing>, Vec<Ringing>) = std::mem::take(&mut app.alarms.snoozed).into_iter().partition(|r| r.at <= now);
    app.alarms.snoozed = wait;
    app.alarms.ringing.extend(up);

    // an alarm nobody answered stops by itself
    let give_up = ring_for_ms(app);
    app.alarms.ringing.retain(|r| now - r.at < give_up);

    if !missed.is_empty() {
        app.toast(format!("Missed while KainzTools was closed: {}", missed.join(", ")));
    }
    app.alarms.last_tick = now;

    // hand the thread everything that's coming (and what rings now, in case it hasn't started yet)
    let mut rings: Vec<Ring> = Vec::new();
    for t in app.s.timers.iter().filter(|t| t.running()) {
        if let Some(end) = t.end_ms.filter(|e| *e > now) {
            rings.push(Ring { at: end, key: format!("t{}@{end}", t.id), sound: sounds::resolve(&t.sound, &def), alarm: false, title: String::new(), body: String::new() });
        }
    }
    for a in app.s.alarms.list.iter().filter(|a| a.on && a.next > 0) {
        let body = if a.name.is_empty() { hm(a.hour, a.minute) } else { format!("{}  {}", hm(a.hour, a.minute), a.name) };
        rings.push(Ring { at: a.next, key: format!("a{}@{}", a.id, a.next), sound: sounds::resolve(&a.sound, &def), alarm: true, title: "Alarm".into(), body });
    }
    for e in own_events(app) {
        if let Some(f) = event_fire(e, now) {
            rings.push(Ring { at: f, key: format!("c{}@{f}", e.id), sound: sounds::resolve("", &def), alarm: true, title: "Reminder".into(), body: format!("{}, {}", e.title, event_when(e, f)) });
        }
    }
    for r in app.alarms.ringing.iter().chain(app.alarms.snoozed.iter()) {
        rings.push(Ring { at: r.at, key: r.key.clone(), sound: r.sound.clone(), alarm: true, title: "Alarm".into(), body: format!("{}  {}", r.title, r.sub) });
    }
    crate::sys::alarm::set(rings, app.s.volume, give_up);
}

/// "today at 18:30", "tomorrow", "Dec 25" for a reminder that fires at `fire`.
fn event_when(e: &Event, fire: i64) -> String {
    let m = e.remind.unwrap_or(0) as i64;
    let start = fire + m * 60_000;
    let d = day_of(start);
    let fd = day_of(fire);
    let day = match (d - fd).num_days() {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        n if n < 7 => format!("on {}", DAYS3[d.weekday().num_days_from_monday() as usize]),
        _ => format!("on {} {}", MONTHS3[d.month0() as usize], d.day()),
    };
    if e.time.is_empty() {
        day
    } else {
        format!("{day} at {}", e.time)
    }
}

pub fn dismiss(app: &mut App, key: &str) {
    app.alarms.ringing.retain(|r| r.key != key);
    crate::sys::alarm::stop(Some(key));
}

pub fn snooze(app: &mut App, key: &str) {
    let Some(i) = app.alarms.ringing.iter().position(|r| r.key == key) else { return };
    let mut r = app.alarms.ringing.remove(i);
    crate::sys::alarm::stop(Some(key));
    let now = crate::sys::now_ms();
    r.at = now + r.snooze as i64 * 60_000;
    r.key = format!("{}~{}", key.split('~').next().unwrap_or(key), r.at);
    app.toast(format!("Snoozed for {} min", r.snooze));
    app.alarms.snoozed.push(r);
}

/// The tray's "Stop the alarm".
pub fn dismiss_all(app: &mut App) {
    app.alarms.ringing.clear();
    crate::sys::alarm::stop(None);
}

pub fn ringing(app: &App) -> bool {
    !app.alarms.ringing.is_empty()
}

/// The next alarm or reminder: (when, what).
pub fn next(app: &App) -> Option<(i64, String)> {
    let now = crate::sys::now_ms();
    let a = app.s.alarms.list.iter().filter(|a| a.on && a.next > now).map(|a| (a.next, if a.name.is_empty() { "Alarm".to_string() } else { a.name.clone() }));
    let e = own_events(app).filter_map(|e| event_fire(e, now).map(|f| (f, e.title.clone())));
    let s = app.alarms.snoozed.iter().map(|r| (r.at, format!("{} (snoozed)", r.title)));
    a.chain(e).chain(s).min_by_key(|x| x.0)
}

pub fn tile_line(app: &App) -> String {
    if ringing(app) {
        return "Ringing".into();
    }
    match next(app) {
        Some((t, _)) => format!("Next: {}", when(t)),
        None if app.s.alarms.list.is_empty() => String::new(),
        None => "All off".into(),
    }
}

/// A new alarm: once, at your wake-up time (7:00 without one).
fn blank(app: &App) -> Alarm {
    let [hour, minute] = app.s.profile.wake.unwrap_or([7, 0]);
    Alarm { hour, minute, repeat: Repeat::Once, ..Default::default() }
}

fn add_alarm(app: &mut App, mut a: Alarm) -> u64 {
    let id = app.s.alarms.next_id.max(1);
    app.s.alarms.next_id = id + 1;
    a.id = id;
    a.next = if a.on { next_after(&a, crate::sys::now_ms()).unwrap_or(0) } else { 0 };
    app.s.alarms.list.push(a);
    id
}

/// Adds (`id` None) or changes an alarm from words, like the time box does ("6pm every weekday", "tomorrow 7:30 am").
/// `date` is an exact day and wins over a day in the words. Returns its id; nothing changes on an error.
#[allow(clippy::too_many_arguments)]
pub fn set_from_words(app: &mut App, id: Option<u64>, words: Option<&str>, date: Option<NaiveDate>, name: Option<&str>, snooze: Option<u32>, on: Option<bool>) -> Result<u64, String> {
    let a = match id {
        Some(id) => app.s.alarms.list.iter().find(|a| a.id == id).cloned().ok_or(format!("There is no alarm with id {id}"))?,
        None => blank(app),
    };
    let mut date = date;
    let mut f = Form { id, text: String::new(), list: None, focus: false, month: calendar::today(), a };
    match words {
        Some(t) => {
            let got = parse_when(t, h12(), f.a.hour >= 12);
            if got == Parsed::default() || (id.is_none() && got.time.is_none()) {
                return Err(format!("Couldn't read a time in \"{t}\". Try \"7:30 am every weekday\""));
            }
            if t.to_lowercase().contains("tomorrow") {
                date = date.or(calendar::today().succ_opt());
            }
            apply_parsed(&mut f, &got);
        }
        None if id.is_none() => return Err("An alarm needs `when`, like \"7:30 am every weekday\"".into()),
        None => {}
    }
    let mut a = f.a;
    if let Some(d) = date {
        a.repeat = Repeat::Date;
        a.date = [d.year(), d.month() as i32, d.day() as i32];
    }
    if let Some(n) = name {
        a.name = n.trim().to_string();
    }
    if let Some(s) = snooze {
        a.snooze = s.clamp(1, 60);
    }
    a.on = on.unwrap_or(true);
    a.next = if a.on { next_after(&a, crate::sys::now_ms()).ok_or("That time has already passed")? } else { 0 };
    match id {
        Some(id) => {
            if let Some(slot) = app.s.alarms.list.iter_mut().find(|x| x.id == id) {
                *slot = a;
            }
            Ok(id)
        }
        None => Ok(add_alarm(app, a)),
    }
}

pub fn set_on(app: &mut App, id: u64, on: bool) {
    let now = crate::sys::now_ms();
    if let Some(a) = app.s.alarms.list.iter_mut().find(|a| a.id == id) {
        a.on = on;
        a.next = if on { next_after(a, now).unwrap_or(0) } else { 0 };
        if on && a.next == 0 {
            a.on = false;
            app.toast("That date has already passed");
        } else if on {
            let t = a.next;
            app.toast(format!("Rings {}", until(t, now)));
        }
    }
}

// ---------------------------------------------------------------- the page

fn hue() -> Color32 {
    Page::Alarms.hue()
}

pub fn hue_pub() -> Color32 {
    hue()
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let now = crate::sys::now_ms();
    let sub = match next(app) {
        Some((t, _)) => format!("Next: {}, {}", when(t), until(t, now)),
        None => String::new(),
    };
    let body = crate::app::page_title(ui, &p, content, "Alarms", &sub);

    // add button, top right
    let ab = Rect::from_min_size(pos2(body.right() - 150.0, content.top() + 14.0), vec2(150.0, 32.0));
    if cards::icon_text_button(ui, &p, ab, Id::new("alm-add"), glyph::ADD, "Add an alarm", true) {
        open_form(app, None);
    }

    let reminders = reminder_rows(app, now);
    if app.s.alarms.list.is_empty() && reminders.is_empty() {
        empty(app, ui, &p, body);
    } else {
        let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(body));
        sui.set_clip_rect(body.expand2(vec2(6.0, 0.0)));
        egui::ScrollArea::vertical().id_salt("alarms").auto_shrink([false, false]).show(&mut sui, |ui| {
            list(app, ui, &p, body.width(), now, &reminders);
        });
    }

    if let Some(pick) = app.take_pick("alm:") {
        let rest = &pick[4..];
        let (what, id) = rest.split_once(':').unwrap_or((rest, "0"));
        let id: u64 = id.parse().unwrap_or(0);
        match what {
            "edit" => open_form(app, Some(id)),
            "dup" => {
                if let Some(mut a) = app.s.alarms.list.iter().find(|a| a.id == id).cloned() {
                    a.name = if a.name.is_empty() { String::new() } else { format!("{} copy", a.name) };
                    add_alarm(app, a);
                }
            }
            "del" => app.alarms.delete = Some(id),
            _ => {}
        }
    }
    form_dialog(app, ui, &p);
    delete_dialog(app, ui, &p);
}

fn empty(app: &mut App, ui: &mut Ui, p: &Palette, body: Rect) {
    let c = body.center() - vec2(0.0, 60.0);
    cards::badge(ui.painter(), c, 34.0, GLYPH, hue());
    ui.painter().text(c + vec2(0.0, 58.0), Align2::CENTER_CENTER, "No alarms yet", semi(16.0), p.text);
    ui.painter().text(c + vec2(0.0, 82.0), Align2::CENTER_CENTER, "Wake-ups, weekly things, a date to remember. Each can have its own sound", font(13.0), p.text2);
    ui.painter().text(c + vec2(0.0, 102.0), Align2::CENTER_CENTER, "Calendar events can ring too: the bell on an event in the Calendar", font(13.0), p.text3);
    let br = Rect::from_center_size(c + vec2(0.0, 142.0), vec2(160.0, 32.0));
    if cards::icon_text_button(ui, p, br, Id::new("alm-add-empty"), glyph::ADD, "Add an alarm", true) {
        open_form(app, None);
    }
}

struct Reminder {
    fire: i64,
    title: String,
    what: String,
    color: Color32,
    ymd: [i32; 3],
}

fn reminder_rows(app: &App, now: i64) -> Vec<Reminder> {
    let mut v: Vec<Reminder> = own_events(app)
        .filter_map(|e| {
            let f = event_fire(e, now)?;
            Some(Reminder { fire: f, title: e.title.clone(), what: format!("{}  \u{00B7}  {}", remind_label(e, e.remind.unwrap_or(0)), if e.yearly { "every year" } else { "once" }), color: calendar::COLORS[e.color as usize % calendar::COLORS.len()], ymd: e.ymd })
        })
        .collect();
    v.sort_by_key(|r| r.fire);
    v
}

fn list(app: &mut App, ui: &mut Ui, p: &Palette, width: f32, now: i64, reminders: &[Reminder]) {
    let n = app.s.alarms.list.len();
    let cols = ((width + 16.0) / 316.0).floor().max(1.0) as usize;
    let cw = (width - 16.0 * (cols as f32 - 1.0)) / cols as f32;
    let ch = 150.0;
    let rows = n.div_ceil(cols);
    let grid_h = if n == 0 { 0.0 } else { rows as f32 * (ch + 16.0) };
    let rem_h = 40.0 + reminders.len().max(1) as f32 * 48.0 + 8.0;
    let (area, _) = ui.allocate_exact_size(vec2(width, grid_h + rem_h), Sense::hover());
    let mut toggle = None;
    let mut edit = None;
    let mut menu = None;
    for (i, a) in app.s.alarms.list.iter().enumerate() {
        let r = Rect::from_min_size(pos2(area.left() + (i % cols) as f32 * (cw + 16.0), area.top() + (i / cols) as f32 * (ch + 16.0)), vec2(cw, ch));
        match alarm_card(ui, p, r, a, now) {
            CardAct::Toggle(on) => toggle = Some((a.id, on)),
            CardAct::Edit => edit = Some(a.id),
            CardAct::Menu(pos) => menu = Some((a.id, pos)),
            CardAct::None => {}
        }
    }
    if let Some((id, on)) = toggle {
        set_on(app, id, on);
    }
    if let Some(id) = edit {
        open_form(app, Some(id));
    }
    if let Some((id, pos)) = menu {
        let items = vec![MenuItem::act(w::sid(format!("alm:edit:{id}")), "Edit", glyph::EDIT), MenuItem::act(w::sid(format!("alm:dup:{id}")), "Duplicate", glyph::COPY), MenuItem::Sep, MenuItem::act(w::sid(format!("alm:del:{id}")), "Delete", glyph::DELETE)];
        app.open_menu(ui.ctx(), pos, items);
    }

    // calendar reminders
    let mut y = area.top() + grid_h + 4.0;
    cards::caption(ui, p, pos2(area.left(), y + 10.0), "Calendar reminders");
    y += 34.0;
    if reminders.is_empty() {
        let r = Rect::from_min_size(pos2(area.left(), y), vec2(width, 44.0));
        panel(ui, p, r);
        ui.painter().text(pos2(r.left() + 18.0, r.center().y), Align2::LEFT_CENTER, glyph::CALENDAR, icon(14.0), p.text3);
        ui.painter().text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, "Any event in the Calendar can ring: click the bell on it. Birthdays ring every year", font(13.0), p.text2);
        let resp = ui.interact(r, Id::new("alm-cal-hint"), Sense::click());
        if resp.clicked() {
            app.set_page(Page::Calendar);
        }
        return;
    }
    let mut go = None;
    for (i, rm) in reminders.iter().enumerate() {
        let r = Rect::from_min_size(pos2(area.left(), y), vec2(width, 42.0));
        let resp = ui.interact(r, Id::new("alm-rem").with(i), Sense::click());
        panel(ui, p, r);
        if resp.hovered() {
            ui.painter().rect_filled(r.shrink(1.0), w::r(6), p.hover);
        }
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(10.0, 9.0), vec2(3.0, 24.0)), w::r(2), rm.color);
        let clip = ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0)));
        clip.text(pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, &rm.title, semi(13.0), p.text);
        let tw = ui.painter().layout_no_wrap(rm.title.clone(), semi(13.0), p.text).size().x;
        clip.text(pos2(r.left() + 24.0 + tw + 12.0, r.center().y), Align2::LEFT_CENTER, &rm.what, font(12.0), p.text3);
        let right = format!("{}  \u{00B7}  {}", when(rm.fire), until(rm.fire, now));
        ui.painter().text(pos2(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, right, font(12.0), p.text2);
        if resp.clicked() {
            go = Some(rm.ymd);
        }
        y += 48.0;
    }
    if let Some([yy, mm, dd]) = go {
        if let Some(d) = NaiveDate::from_ymd_opt(yy, mm as u32, dd as u32) {
            let today = calendar::today();
            // a yearly event: show this year's (or next year's) day
            let d = if d < today { NaiveDate::from_ymd_opt(today.year(), d.month(), d.day()).filter(|x| *x >= today).or_else(|| NaiveDate::from_ymd_opt(today.year() + 1, d.month(), d.day())).unwrap_or(d) } else { d };
            app.calendar.sel = Some(d);
            app.calendar.month = NaiveDate::from_ymd_opt(d.year(), d.month(), 1);
            app.s.calendar.year_view = false;
        }
        app.set_page(Page::Calendar);
    }
}

enum CardAct {
    None,
    Toggle(bool),
    Edit,
    Menu(egui::Pos2),
}

fn alarm_card(ui: &mut Ui, p: &Palette, r: Rect, a: &Alarm, now: i64) -> CardAct {
    let id = Id::new("alarm").with(a.id);
    let resp = ui.interact(r, id, Sense::click());
    panel(ui, p, r);
    if resp.hovered() {
        ui.painter().rect_filled(r.shrink(1.0), w::r(7), p.hover.gamma_multiply(0.5));
    }
    let mut out = CardAct::None;
    let dim = |c: Color32| if a.on { c } else { c.gamma_multiply(0.55) };
    let x = r.left() + 20.0;
    // big time
    big_time(ui.painter(), pos2(x - 2.0, r.top() + 40.0), a.hour, a.minute, 42.0, dim(p.text));
    // switch
    let tr = Rect::from_min_size(pos2(r.right() - 64.0, r.top() + 18.0), vec2(44.0, 32.0));
    let mut on = a.on;
    w::toggle(ui, p, tr, id.with("on"), &mut on);
    if on != a.on {
        out = CardAct::Toggle(on);
    }
    // name + repeat
    let name = if a.name.is_empty() { "Alarm" } else { a.name.as_str() };
    let clip = ui.painter().with_clip_rect(r.shrink2(vec2(16.0, 0.0)));
    clip.text(pos2(x, r.top() + 80.0), Align2::LEFT_CENTER, name, semi(14.0), dim(p.text));
    if a.repeat == Repeat::Days {
        // the week as seven letters, the picked days lit
        for i in 0..7 {
            let c = pos2(x + 9.0 + i as f32 * 22.0, r.top() + 104.0);
            let lit = a.days & (1 << i) != 0;
            if lit {
                ui.painter().circle_filled(c, 9.5, dim(hue()).gamma_multiply(if p.dark { 0.85 } else { 0.9 }));
            }
            ui.painter().text(c, Align2::CENTER_CENTER, DAYS1[i], if lit { semi(11.0) } else { font(11.0) }, if lit { dim(Color32::WHITE) } else { p.text3 });
        }
    } else {
        clip.text(pos2(x, r.top() + 104.0), Align2::LEFT_CENTER, describe(a), font(12.0), dim(p.text2));
    }
    // bottom line: when it rings + the sound
    let by = r.bottom() - 20.0;
    let left = if a.on && a.next > now { until(a.next, now) } else if a.on { "Scheduling\u{2026}".into() } else { "Off".into() };
    ui.painter().text(pos2(x, by), Align2::LEFT_CENTER, left, font(12.0), if a.on { hue() } else { p.text3 });
    let sname = if a.sound.is_empty() { String::new() } else { sounds::name(&a.sound) };
    if !sname.is_empty() {
        ui.painter().text(pos2(r.right() - 20.0, by), Align2::RIGHT_CENTER, &sname, font(12.0), p.text3);
        let sw = ui.painter().layout_no_wrap(sname, font(12.0), p.text3).size().x;
        ui.painter().text(pos2(r.right() - 26.0 - sw, by), Align2::RIGHT_CENTER, MUSIC, icon(11.0), p.text3);
    }
    if matches!(out, CardAct::None) {
        if resp.clicked() {
            out = CardAct::Edit;
        } else if resp.secondary_clicked() {
            out = CardAct::Menu(resp.interact_pointer_pos().unwrap_or(r.center()));
        }
    }
    out
}

pub const MUSIC: &str = "\u{EC4F}";

// ---------------------------------------------------------------- editor

pub fn open_form(app: &mut App, id: Option<u64>) {
    let a = id.and_then(|id| app.s.alarms.list.iter().find(|a| a.id == id).cloned()).unwrap_or_default();
    let month = NaiveDate::from_ymd_opt(a.date[0], a.date[1].clamp(1, 12) as u32, 1).unwrap_or_else(calendar::today);
    app.alarms.form = Some(Form { id, text: hm(a.hour, a.minute), list: None, focus: id.is_none(), a, month });
}

fn form_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut f) = app.alarms.form.clone() else { return };
    let now = crate::sys::now_ms();
    let mut probe = f.a.clone();
    probe.on = true;
    let next = next_after(&probe, now);
    let problem = match (f.a.repeat, next) {
        (Repeat::Days, _) if f.a.days == 0 => Some("Pick at least one day"),
        (_, None) => Some("That date has already passed"),
        _ => None,
    };
    let editing = f.id.is_some();
    let def = app.s.alarms.sound.clone();
    let mut sound_click = None;
    let pick = w::dialog(ui.ctx(), p, if editing { "Edit alarm" } else { "New alarm" }, 520.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 472.0;
        let row = |ui: &mut Ui, h: f32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            Rect::from_min_size(pos2(x0, r.top()), vec2(fw, h))
        };
        // time: typed ("10:32pm", "6pm weekdays") or picked from the list
        let h12 = h12();
        let r = row(ui, 44.0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Time", font(13.0), p.text2);
        let tr = Rect::from_min_max(pos2(r.left() + 84.0, r.top()), pos2(r.right() - if h12 { 110.0 } else { 0.0 }, r.bottom()));
        let resp = w::text_box_sized(ui, p, tr, Id::new("alm-time"), &mut f.text, if h12 { "7:30am" } else { "7:30" }, 22.0, 34.0);
        // a new alarm starts in the time box; focusing it selects the time so typing replaces it
        if f.focus {
            resp.request_focus();
            f.focus = false;
        }
        if resp.gained_focus() {
            w::select_all(ui.ctx(), Id::new("alm-time"), &f.text);
        }
        let cr = Rect::from_min_size(pos2(tr.right() - 38.0, tr.top() + 6.0), vec2(32.0, 32.0));
        let cresp = ui.interact(cr, Id::new("alm-time-list"), Sense::click()).on_hover_text("Pick from a list");
        if cresp.hovered() || f.list.is_some() {
            ui.painter().rect_filled(cr, w::r(4), p.hover);
        }
        ui.painter().text(cr.center(), Align2::CENTER_CENTER, glyph::CHEVRON_DOWN, icon(11.0), p.text2);
        if cresp.clicked() {
            f.list = if f.list.is_some() { None } else { Some((tr, false)) };
        }
        if resp.changed() {
            let got = parse_when(&f.text, h12, f.a.hour >= 12);
            apply_parsed(&mut f, &got);
        }
        if resp.lost_focus() {
            f.text = hm(f.a.hour, f.a.minute);
        }
        if h12 {
            let ar = Rect::from_min_size(pos2(r.right() - 100.0, r.top() + 6.0), vec2(100.0, 32.0));
            if let Some(i) = cards::segmented(ui, p, ar, Id::new("alm-ampm"), &["AM", "PM"], (f.a.hour >= 12) as usize) {
                f.a.hour = f.a.hour % 12 + if i == 1 { 12 } else { 0 };
                f.text = hm(f.a.hour, f.a.minute);
            }
        }
        ui.add_space(4.0);
        let r = row(ui, 18.0);
        let tip = if h12 { "Type it, like 10:32pm, 6pm weekdays or 7am mon wed fri" } else { "Type it, like 22:32, 18:00 weekdays or 7:00 mon wed fri" };
        ui.painter().text(pos2(r.left() + 84.0, r.center().y), Align2::LEFT_CENTER, tip, font(12.0), p.text3);
        ui.add_space(12.0);

        // name
        let r = row(ui, 32.0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Name", font(13.0), p.text2);
        let nr = Rect::from_min_size(pos2(r.left() + 84.0, r.top()), vec2(r.width() - 84.0, 32.0));
        w::text_box_at(ui, p, nr, Id::new("alm-name"), &mut f.a.name, "Wake up, Gym, Take out the bins\u{2026}");
        ui.add_space(14.0);

        // repeat
        let r = row(ui, 32.0);
        let kinds = ["Once", "Days", "Date", "Monthly", "Yearly"];
        let ki = [Repeat::Once, Repeat::Days, Repeat::Date, Repeat::Monthly, Repeat::Yearly].iter().position(|k| *k == f.a.repeat).unwrap_or(0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Repeat", font(13.0), p.text2);
        let seg = Rect::from_min_size(pos2(r.left() + 84.0, r.top()), vec2(r.width() - 84.0, 32.0));
        if let Some(i) = cards::segmented(ui, p, seg, Id::new("alm-rep"), &kinds, ki) {
            f.a.repeat = [Repeat::Once, Repeat::Days, Repeat::Date, Repeat::Monthly, Repeat::Yearly][i];
            if f.a.repeat == Repeat::Days && f.a.days == 0 {
                f.a.days = WEEKDAYS;
            }
        }
        ui.add_space(12.0);
        match f.a.repeat {
            Repeat::Once => {
                let r = row(ui, 24.0);
                let msg = match next {
                    Some(t) => format!("Rings {} ({}), then turns off", when(t).to_lowercase_first(), until(t, now)),
                    None => String::new(),
                };
                ui.painter().text(pos2(r.left() + 84.0, r.center().y), Align2::LEFT_CENTER, msg, font(13.0), p.text2);
            }
            Repeat::Days => {
                let r = row(ui, 36.0);
                for i in 0..7 {
                    let c = pos2(r.left() + 84.0 + 18.0 + i as f32 * 42.0, r.center().y);
                    let br = Rect::from_center_size(c, vec2(36.0, 36.0));
                    let resp = ui.interact(br, Id::new("alm-day").with(i), Sense::click());
                    let on = f.a.days & (1 << i) != 0;
                    let fill = if on { hue() } else if resp.hovered() { p.hover } else { p.control };
                    ui.painter().circle_filled(c, 17.0, fill);
                    if !on {
                        ui.painter().circle_stroke(c, 17.0, Stroke::new(1.0, p.control_border));
                    }
                    ui.painter().text(c, Align2::CENTER_CENTER, &DAYS3[i][..2], semi(12.0), if on { Color32::WHITE } else { p.text });
                    if resp.clicked() {
                        f.a.days ^= 1 << i;
                    }
                }
                ui.add_space(6.0);
                let r = row(ui, 28.0);
                let mut cx = r.left() + 84.0;
                for (label, mask) in [("Every day", EVERY_DAY), ("Weekdays", WEEKDAYS), ("Weekends", WEEKEND)] {
                    let g = ui.painter().layout_no_wrap(label.to_string(), font(12.0), p.text);
                    let cr = Rect::from_min_size(pos2(cx, r.top()), vec2(g.size().x + 22.0, 26.0));
                    let resp = ui.interact(cr, Id::new("alm-quick").with(label), Sense::click());
                    let on = f.a.days == mask;
                    ui.painter().rect_filled(cr, w::r(13), if on { hue().gamma_multiply(0.22) } else if resp.hovered() { p.hover } else { Color32::TRANSPARENT });
                    ui.painter().rect_stroke(cr, w::r(13), Stroke::new(1.0, if on { hue() } else { p.control_border }), StrokeKind::Inside);
                    ui.painter().text(cr.center(), Align2::CENTER_CENTER, label, font(12.0), if on { p.text } else { p.text2 });
                    if resp.clicked() {
                        f.a.days = mask;
                    }
                    cx = cr.right() + 8.0;
                }
            }
            _ => {
                let r = row(ui, 196.0);
                let pr = Rect::from_min_size(pos2(r.left() + 84.0, r.top()), vec2(232.0, 196.0));
                date_picker(ui, p, pr, &mut f);
                let tx = pr.right() + 20.0;
                let tip = match f.a.repeat {
                    Repeat::Date => format!("{}\nRings once, then turns off", describe(&f.a)),
                    Repeat::Monthly => format!("Every month on the {}\nThe last day in shorter months", ordinal(f.a.date[2])),
                    _ => format!("Every {} {}\nBirthdays, anniversaries", MONTHS3[(f.a.date[1] - 1).clamp(0, 11) as usize], f.a.date[2]),
                };
                let g = ui.painter().layout(tip, font(12.0), p.text2, r.right() - tx);
                ui.painter().galley(pos2(tx, pr.top() + 34.0), g, p.text2);
            }
        }
        ui.add_space(14.0);

        // sound + snooze
        let r = row(ui, 32.0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Sound", font(13.0), p.text2);
        let label = if f.a.sound.is_empty() { format!("Default ({})", sounds::name(&def)) } else { sounds::name(&f.a.sound) };
        let sr = Rect::from_min_size(pos2(r.left() + 84.0, r.top()), vec2(r.width() - 84.0 - 210.0, 32.0));
        if w::combo_box(ui, p, sr, Id::new("alm-sound"), &label, true).clicked() {
            sound_click = Some(sr.left_bottom() + vec2(0.0, 4.0));
        }
        ui.painter().text(pos2(sr.right() + 20.0, r.center().y), Align2::LEFT_CENTER, "Snooze", font(13.0), p.text2);
        let mut sn = f.a.snooze as f32;
        if w::stepper(ui, p, Rect::from_min_size(pos2(r.right() - 124.0, r.top()), vec2(124.0, 32.0)), Id::new("alm-snooze"), &mut sn, 1.0, 1.0, 60.0, " min") {
            f.a.snooze = sn as u32;
        }
        ui.add_space(10.0);
        let r = row(ui, 26.0);
        match (problem, next) {
            (Some(m), _) => {
                ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, m, font(13.0), Color32::from_rgb(0xF0, 0x6A, 0x6A));
            }
            (None, Some(t)) => {
                let sr = ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, sentence(&f.a), semi(14.0), p.text);
                let rest = format!("  \u{00B7}  next {}, {}", when(t).to_lowercase_first(), until(t, now));
                ui.painter().text(pos2(sr.right(), r.center().y), Align2::LEFT_CENTER, rest, font(12.0), p.text3);
            }
            _ => {}
        }
        ui.add_space(8.0);
        if editing {
            w::dialog_buttons(ui, p, &[("Save", true), ("Delete", false), ("Cancel", false)], problem.is_none())
        } else {
            w::dialog_buttons(ui, p, &[("Add", true), ("Cancel", false)], problem.is_none()).map(|i| if i == 1 { 2 } else { i })
        }
    });
    if let Some(pos) = sound_click {
        f.list = None;
        super::sounds::open(app, pos, super::sounds::Target::AlarmForm, &f.a.sound, true);
    }
    let list_was_open = f.list.is_some();
    time_list(ui.ctx(), p, &mut f);
    let popup = super::sounds::is_open(app) || list_was_open;
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape)) && !popup;
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && problem.is_none() && !popup;
    match pick {
        Some(0) => save_form(app, f),
        None if enter => save_form(app, f),
        Some(1) => {
            app.alarms.delete = f.id;
            app.alarms.form = None;
        }
        Some(_) => close_form(app),
        None if esc => close_form(app),
        None => app.alarms.form = Some(f),
    }
}

fn apply_parsed(f: &mut Form, got: &Parsed) {
    if let Some((h, m)) = got.time {
        f.a.hour = h;
        f.a.minute = m;
    }
    if let Some(rep) = got.repeat {
        f.a.repeat = rep;
        if rep == Repeat::Days {
            f.a.days = got.days;
        }
    }
    if let Some((mo, d)) = got.date {
        let today = calendar::today();
        let mo = if mo == 0 { f.a.date[1].clamp(1, 12) as u32 } else { mo };
        let mut y = today.year();
        if f.a.repeat == Repeat::Date && NaiveDate::from_ymd_opt(y, mo, d).is_some_and(|x| x < today) {
            y += 1;
        }
        f.a.date = [y, mo as i32, d as i32];
        f.month = NaiveDate::from_ymd_opt(y, mo, 1).unwrap_or(f.month);
    }
}

/// The list of times (every 15 minutes) under the time box.
fn time_list(ctx: &egui::Context, p: &Palette, f: &mut Form) {
    let Some((anchor, scrolled)) = f.list else { return };
    let rect = Rect::from_min_size(anchor.left_bottom() + vec2(0.0, 4.0), vec2(anchor.width(), 280.0));
    let cur = (f.a.hour, f.a.minute);
    let mut picked = None;
    egui::Area::new(Id::new("alm-times")).fade_in(false).order(egui::Order::Debug).fixed_pos(rect.min).show(ctx, |ui| {
        let painter = ui.painter().clone();
        for k in 1..=8 {
            painter.rect_filled(rect.expand(k as f32).translate(vec2(0.0, k as f32)), w::r(8 + k), Color32::from_black_alpha(10));
        }
        painter.rect_filled(rect, w::r(8), p.flyout);
        painter.rect_stroke(rect, w::r(8), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
        ui.allocate_rect(rect, Sense::click()); // allocated so the wheel scrolls this list, not the page under it
        let lr = rect.shrink(4.0);
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(lr));
        lui.set_clip_rect(lr);
        let mut sa = egui::ScrollArea::vertical().id_salt("alm-times-list").auto_shrink([false, false]);
        if !scrolled {
            let k = (cur.0 * 4 + cur.1 / 15) as f32;
            sa = sa.vertical_scroll_offset((k * 32.0 - 4.0 * 32.0).max(0.0));
        }
        sa.show(&mut lui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for k in 0..96u32 {
                let (h, m) = (k / 4, (k % 4) * 15);
                let (r, resp) = ui.allocate_exact_size(vec2(lr.width() - 10.0, 32.0), Sense::click());
                if (h, m) == cur {
                    ui.painter().rect_filled(r, w::r(5), p.accent.gamma_multiply(if p.dark { 0.16 } else { 0.12 }));
                    ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 2.5, r.center().y), vec2(3.0, 16.0)), w::r(2), p.accent);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, w::r(5), p.hover);
                }
                ui.painter().text(pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, hm(h, m), if (h, m) == cur { semi(14.0) } else { font(14.0) }, p.text);
                if resp.clicked() {
                    picked = Some((h, m));
                }
            }
        });
    });
    f.list = Some((anchor, true));
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rect.contains(q) && !anchor.contains(q)));
    if let Some((h, m)) = picked {
        f.a.hour = h;
        f.a.minute = m;
        f.text = hm(h, m);
        f.list = None;
    } else if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        f.list = None;
    }
}

fn close_form(app: &mut App) {
    app.alarms.form = None;
    super::sounds::close(app);
}

fn save_form(app: &mut App, f: Form) {
    let mut a = f.a;
    a.on = true;
    let now = crate::sys::now_ms();
    match f.id {
        Some(id) => {
            a.next = next_after(&a, now).unwrap_or(0);
            if let Some(slot) = app.s.alarms.list.iter_mut().find(|x| x.id == id) {
                a.id = id;
                *slot = a.clone();
            }
        }
        None => {
            add_alarm(app, a.clone());
            a.next = next_after(&a, now).unwrap_or(0);
        }
    }
    if a.next > 0 {
        app.toast(format!("Rings {}", until(a.next, now)));
    }
    close_form(app);
}

/// A small month calendar for picking the date (the day for Monthly, month + day for Yearly).
fn date_picker(ui: &mut Ui, p: &Palette, r: Rect, f: &mut Form) {
    ui.painter().rect_filled(r, w::r(6), p.control);
    ui.painter().rect_stroke(r, w::r(6), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
    let m = f.month;
    let head = Rect::from_min_size(r.min, vec2(r.width(), 30.0));
    let title = if f.a.repeat == Repeat::Yearly { MONTHS3[m.month0() as usize].to_string() } else { format!("{} {}", MONTHS3[m.month0() as usize], m.year()) };
    ui.painter().text(pos2(head.left() + 12.0, head.center().y), Align2::LEFT_CENTER, title, semi(13.0), p.text);
    for (k, g) in [(0, glyph::CHEVRON_UP), (1, glyph::CHEVRON_DOWN)] {
        let br = Rect::from_center_size(pos2(head.right() - 44.0 + k as f32 * 28.0, head.center().y), vec2(26.0, 24.0));
        if cards::tool_button(ui, p, br, Id::new("alm-dp").with(k), g, if k == 0 { "Previous month" } else { "Next month" }) {
            f.month = calendar::add_months(m, if k == 0 { -1 } else { 1 });
        }
    }
    let gx = r.left() + 6.0;
    let cw = (r.width() - 12.0) / 7.0;
    let ch = 24.0;
    for (i, d) in DAYS1.iter().enumerate() {
        ui.painter().text(pos2(gx + cw * (i as f32 + 0.5), head.bottom() + 6.0), Align2::CENTER_CENTER, *d, font(11.0), p.text3);
    }
    let start = calendar::grid_start(m, 0);
    let today = calendar::today();
    for k in 0..42 {
        let d = start + Duration::days(k);
        let c = pos2(gx + cw * ((k % 7) as f32 + 0.5), head.bottom() + 24.0 + ch * (k / 7) as f32);
        let cr = Rect::from_center_size(c, vec2(cw - 2.0, ch - 2.0));
        let inm = d.month() == m.month();
        let sel = match f.a.repeat {
            Repeat::Monthly => inm && d.day() as i32 == f.a.date[2],
            Repeat::Yearly => inm && d.day() as i32 == f.a.date[2] && d.month() as i32 == f.a.date[1],
            _ => [d.year(), d.month() as i32, d.day() as i32] == f.a.date,
        };
        let past = f.a.repeat == Repeat::Date && d < today;
        let resp = ui.interact(cr, Id::new("alm-dpd").with(k), if past { Sense::hover() } else { Sense::click() });
        if sel {
            ui.painter().circle_filled(c, 11.0, hue());
        } else if resp.hovered() && !past {
            ui.painter().circle_filled(c, 11.0, p.hover);
        } else if d == today {
            ui.painter().circle_stroke(c, 11.0, Stroke::new(1.0, hue()));
        }
        let col = if sel { Color32::WHITE } else if past || !inm { p.text3.gamma_multiply(if inm { 1.0 } else { 0.6 }) } else { p.text };
        ui.painter().text(c, Align2::CENTER_CENTER, d.day().to_string(), font(12.0), col);
        if resp.clicked() && !past {
            f.a.date = [d.year(), d.month() as i32, d.day() as i32];
            if !inm {
                f.month = NaiveDate::from_ymd_opt(d.year(), d.month(), 1).unwrap_or(m);
            }
        }
    }
}

fn delete_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(id) = app.alarms.delete else { return };
    let Some(a) = app.s.alarms.list.iter().find(|a| a.id == id).cloned() else {
        app.alarms.delete = None;
        return;
    };
    let name = if a.name.is_empty() { format!("the {} alarm", hm(a.hour, a.minute)) } else { a.name.clone() };
    let pick = w::dialog(ui.ctx(), p, &format!("Delete {name}?"), 420.0, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        ui.painter().text(pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, describe(&a), font(13.0), p.text2);
        ui.add_space(8.0);
        w::dialog_buttons(ui, p, &[("Delete", true), ("Cancel", false)], true)
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match pick {
        Some(0) => {
            app.s.alarms.list.retain(|x| x.id != id);
            app.alarms.delete = None;
        }
        Some(_) => app.alarms.delete = None,
        None if esc => app.alarms.delete = None,
        None => {}
    }
}

trait LowerFirst {
    fn to_lowercase_first(&self) -> String;
}

impl LowerFirst for String {
    fn to_lowercase_first(&self) -> String {
        let mut c = self.chars();
        match c.next() {
            Some(f) if !self.starts_with(|ch: char| ch.is_ascii_digit()) && !MONTHS3.iter().any(|m| self.starts_with(m)) && !DAYS3.iter().any(|d| self.starts_with(d)) => f.to_lowercase().chain(c).collect(),
            _ => self.clone(),
        }
    }
}

// ---------------------------------------------------------------- the ringing banner (every page)

pub fn banner(app: &mut App, ctx: &egui::Context, content: Rect) {
    if app.alarms.ringing.is_empty() {
        return;
    }
    let p = app.pal.clone();
    let list = app.alarms.ringing.clone();
    let mut act: Option<(bool, String)> = None;
    let wd = 460.0f32.min(content.width() - 40.0);
    let pulse = ((app.now * 2.6).sin() * 0.5 + 0.5) as f32;
    for (i, r) in list.iter().rev().take(3).enumerate() {
        let rect = Rect::from_min_size(pos2(content.center().x - wd / 2.0, content.top() + 14.0 + i as f32 * 86.0), vec2(wd, 76.0));
        egui::Area::new(Id::new("alm-banner").with(i)).fade_in(false).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            let painter = ui.painter();
            for k in 1..=6 {
                painter.rect_filled(rect.expand(k as f32).translate(vec2(0.0, k as f32 * 0.8)), w::r(10 + k), Color32::from_black_alpha(14));
            }
            painter.rect_filled(rect, w::r(10), p.flyout);
            painter.rect_stroke(rect, w::r(10), Stroke::new(1.0, hue().gamma_multiply(0.4 + 0.4 * pulse)), StrokeKind::Inside);
            let c = pos2(rect.left() + 38.0, rect.center().y);
            painter.circle_filled(c, 24.0 + 3.0 * pulse, hue().gamma_multiply(0.18 + 0.12 * pulse));
            painter.circle_filled(c, 20.0, hue());
            let g = if matches!(r.source, Source::Event(_)) { glyph::CALENDAR } else { GLYPH };
            painter.text(c, Align2::CENTER_CENTER, g, icon(17.0), Color32::WHITE);
            let tx = rect.left() + 72.0;
            let bw = 92.0;
            let clip = painter.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right() - bw * 2.0 - 24.0, rect.bottom())));
            clip.text(pos2(tx, rect.top() + 28.0), Align2::LEFT_CENTER, &r.title, if matches!(r.source, Source::Alarm(_)) { light(24.0) } else { semi(16.0) }, p.text);
            clip.text(pos2(tx, rect.top() + 54.0), Align2::LEFT_CENTER, &r.sub, font(12.0), p.text2);
            let b1 = Rect::from_min_size(pos2(rect.right() - 16.0 - bw * 2.0 - 8.0, rect.center().y - 16.0), vec2(bw, 32.0));
            let b2 = Rect::from_min_size(pos2(rect.right() - 16.0 - bw, rect.center().y - 16.0), vec2(bw, 32.0));
            if cards::button_at(ui, &p, b1, Id::new("alm-snz").with(&r.key), &format!("{} min", r.snooze), false, true) {
                act = Some((false, r.key.clone()));
            }
            if cards::button_at(ui, &p, b2, Id::new("alm-dis").with(&r.key), "Dismiss", true, true) {
                act = Some((true, r.key.clone()));
            }
        });
    }
    match act {
        Some((true, k)) => dismiss(app, &k),
        Some((false, k)) => snooze(app, &k),
        None => {}
    }
}

// ---------------------------------------------------------------- screenshots

/// --demo: a few alarms; --tab 1 the editor (weekdays), 2 the editor (a date), 3 ringing, 4 empty.
pub fn demo(app: &mut App, tab: usize) {
    let now = crate::sys::now_ms();
    let today = calendar::today();
    app.s.alarms.list.clear();
    if tab == 4 {
        app.s.calendar.events.retain(|e| e.remind.is_none());
        return;
    }
    let mk = |name: &str, h: u32, m: u32, repeat: Repeat, days: u8, date: NaiveDate, sound: &str, on: bool| Alarm { name: name.into(), hour: h, minute: m, repeat, days, date: [date.year(), date.month() as i32, date.day() as i32], sound: sound.into(), on, ..Default::default() };
    let wk = today + Duration::days(9);
    for a in [
        mk("Wake up", 7, 0, Repeat::Days, WEEKDAYS, today, "sunrise", true),
        mk("Weekend lie-in", 9, 30, Repeat::Days, WEEKEND, today, "harp", true),
        mk("Gym", 18, 15, Repeat::Days, 0b0010101, today, "", true),
        mk("Rent is due", 10, 0, Repeat::Monthly, 0, NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today), "doorbell", true),
        mk("Dentist", 14, 40, Repeat::Date, 0, wk, "", true),
        mk("Bins out", 20, 0, Repeat::Days, 0b0001000, today, "digital", false),
    ] {
        add_alarm(app, a);
    }
    // a birthday with a reminder in the calendar
    let bday = today + Duration::days(12);
    let id = app.s.calendar.next_id.max(1);
    app.s.calendar.next_id = id + 1;
    app.s.calendar.events.push(Event { id, ymd: [1998, bday.month() as i32, bday.day() as i32], title: "Mia's birthday".into(), time: String::new(), color: 3, yearly: true, source: 0, remind: Some(1440) });
    match tab {
        1 => open_form(app, Some(1)),
        5 => {
            open_form(app, Some(1));
            app.sound_popup = None;
            super::sounds::open(app, egui::pos2(488.0, 470.0), super::sounds::Target::AlarmForm, "", true);
        }
        2 => open_form(app, Some(5)),
        3 => {
            app.alarms.started = now - 60_000;
            app.alarms.last_tick = now;
            app.alarms.ringing.push(Ringing { key: "demo".into(), source: Source::Alarm(1), title: "7:00".into(), sub: "Wake up".into(), at: now - 20_000, sound: "sunrise".into(), snooze: 10 });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(d: NaiveDate, h: u32, m: u32) -> i64 {
        local_ms(d, h, m).unwrap()
    }

    #[test]
    fn typed_times() {
        let t = |s: &str| parse_when(s, true, false);
        assert_eq!(t("10:32pm").time, Some((22, 32)));
        assert_eq!(t("10:32 PM").time, Some((22, 32)));
        assert_eq!(t("10.32 p.m.").time, Some((22, 32)));
        assert_eq!(t("6pm").time, Some((18, 0)));
        assert_eq!(t("630p").time, Some((18, 30)));
        assert_eq!(t("12am").time, Some((0, 0)));
        assert_eq!(t("12pm").time, Some((12, 0)));
        assert_eq!(t("noon").time, Some((12, 0)));
        assert_eq!(t("18:30").time, Some((18, 30)));
        assert_eq!(t("0730").time, Some((7, 30)));
        assert_eq!(t("7").time, Some((7, 0)));
        assert_eq!(parse_when("7", true, true).time, Some((19, 0)));
        assert_eq!(parse_when("7:15", false, true).time, Some((7, 15)));
        assert_eq!(t("13pm").time, None);
        assert_eq!(t("10:75").time, None);
        assert_eq!(t("10:3").time, None);
        assert_eq!(t("").time, None);
        let w = t("6pm every weekday");
        assert_eq!((w.time, w.repeat, w.days), (Some((18, 0)), Some(Repeat::Days), WEEKDAYS));
        let w = t("10:32pm everyday");
        assert_eq!((w.time, w.repeat, w.days), (Some((22, 32)), Some(Repeat::Days), EVERY_DAY));
        let w = t("10:32pm every day");
        assert_eq!((w.repeat, w.days), (Some(Repeat::Days), EVERY_DAY));
        assert_eq!(t("7am mon wed fri").days, 0b10101);
        assert_eq!(t("7:15 Tuesdays and Thursdays").days, 0b01010);
        let w = t("gym at 6pm on weekends");
        assert_eq!((w.time, w.days), (Some((18, 0)), WEEKEND));
        let w = t("9am dec 25");
        assert_eq!((w.time, w.repeat, w.date), (Some((9, 0)), Some(Repeat::Date), Some((12, 25))));
        let w = t("8pm every year on mar 3");
        assert_eq!((w.time, w.repeat, w.date), (Some((20, 0)), Some(Repeat::Yearly), Some((3, 3))));
        let w = t("every month on the 1st 10am");
        assert_eq!((w.time, w.repeat, w.date), (Some((10, 0)), Some(Repeat::Monthly), Some((0, 1))));
        let w = t("6pm");
        assert_eq!((w.repeat, w.days), (None, 0));
    }

    #[test]
    fn next_times() {
        let mon = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(); // a Monday
        let a = Alarm { hour: 7, minute: 0, repeat: Repeat::Days, days: WEEKDAYS, ..Default::default() };
        // Monday 6:00 -> Monday 7:00; Friday 8:00 -> next Monday
        assert_eq!(next_after(&a, at(mon, 6, 0)), Some(at(mon, 7, 0)));
        let fri = mon + Duration::days(4);
        assert_eq!(next_after(&a, at(fri, 8, 0)), Some(at(mon + Duration::days(7), 7, 0)));
        // once: the next 7:00
        let once = Alarm { repeat: Repeat::Once, ..a.clone() };
        assert_eq!(next_after(&once, at(mon, 7, 0)), Some(at(mon + Duration::days(1), 7, 0)));
        // a date in the past never rings
        let past = Alarm { repeat: Repeat::Date, date: [2020, 1, 1], ..a.clone() };
        assert_eq!(next_after(&past, at(mon, 0, 0)), None);
        // monthly on the 31st rings on the last day of February
        let m31 = Alarm { repeat: Repeat::Monthly, date: [2026, 1, 31], ..a.clone() };
        let feb = NaiveDate::from_ymd_opt(2027, 2, 1).unwrap();
        assert_eq!(next_after(&m31, at(feb, 0, 0)), Some(at(NaiveDate::from_ymd_opt(2027, 2, 28).unwrap(), 7, 0)));
        // yearly Feb 29 rings on Feb 28 in other years
        let leap = Alarm { repeat: Repeat::Yearly, date: [2024, 2, 29], ..a.clone() };
        assert_eq!(next_after(&leap, at(mon, 0, 0)), Some(at(NaiveDate::from_ymd_opt(2027, 2, 28).unwrap(), 7, 0)));
        // no days picked: never
        assert_eq!(next_after(&Alarm { days: 0, ..a }, at(mon, 0, 0)), None);
    }

    #[test]
    fn reminders() {
        let mon = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        // a birthday on Dec 25, all day, one day before: Dec 24 9:00
        let e = Event { id: 1, ymd: [1990, 12, 25], title: "B".into(), yearly: true, remind: Some(1440), ..Default::default() };
        assert_eq!(event_fire(&e, at(mon, 0, 0)), Some(at(NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(), 9, 0)));
        // after this year's: next year's
        assert_eq!(event_fire(&e, at(NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(), 10, 0)), Some(at(NaiveDate::from_ymd_opt(2027, 12, 24).unwrap(), 9, 0)));
        // a timed one-off, 15 min before 18:30
        let t = Event { id: 2, ymd: [2026, 12, 22], time: "18:30".into(), remind: Some(15), ..Default::default() };
        assert_eq!(event_fire(&t, at(mon, 0, 0)), Some(at(NaiveDate::from_ymd_opt(2026, 12, 22).unwrap(), 18, 15)));
        // no reminder: never
        assert_eq!(event_fire(&Event { remind: None, ..t }, 0), None);
    }

    #[test]
    fn words() {
        assert_eq!(describe(&Alarm { repeat: Repeat::Days, days: 0b0000101, ..Default::default() }), "Mon, Wed");
        assert_eq!(describe(&Alarm { repeat: Repeat::Monthly, date: [2026, 1, 22], ..Default::default() }), "Every month on the 22nd");
        assert_eq!(until(0, -90 * 60_000), "in 1 h 30 min");
        assert_eq!(ordinal(11), "11th");
    }
}
