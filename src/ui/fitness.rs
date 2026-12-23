//! Fitness: log workouts (sets of weight x reps, started from a routine or empty) with a rest timer between
//! sets, cardio, and body weight, then see what it adds up to: the week, a streak, an activity map, history and
//! personal bests. Weights are stored in kg and shown in lb or kg.

use super::cards::{self, panel};
use super::widgets::{self as w, MenuItem};
use crate::app::App;
use crate::theme::{font, glyph, icon, light, semi, Palette};
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

pub const GLYPH: &str = "\u{E805}";
const WALK: &str = "\u{E805}";
const SCALE: &str = "\u{E9D9}";
const KG_PER_LB: f32 = 0.453_592_37;

pub fn hue() -> Color32 {
    Color32::from_rgb(0xF2, 0x5C, 0x8C)
}

pub const GROUPS: [&str; 7] = ["Chest", "Back", "Legs", "Shoulders", "Arms", "Core", "Full body"];

/// name, muscle group (index into GROUPS), bodyweight (the weight column is extra load)
pub const LIBRARY: &[(&str, usize, bool)] = &[
    ("Bench press", 0, false),
    ("Incline bench press", 0, false),
    ("Dumbbell bench press", 0, false),
    ("Incline dumbbell press", 0, false),
    ("Chest fly", 0, false),
    ("Cable crossover", 0, false),
    ("Push-up", 0, true),
    ("Dip", 0, true),
    ("Deadlift", 1, false),
    ("Pull-up", 1, true),
    ("Chin-up", 1, true),
    ("Barbell row", 1, false),
    ("Dumbbell row", 1, false),
    ("Lat pulldown", 1, false),
    ("Seated cable row", 1, false),
    ("T-bar row", 1, false),
    ("Face pull", 1, false),
    ("Back extension", 1, true),
    ("Squat", 2, false),
    ("Front squat", 2, false),
    ("Leg press", 2, false),
    ("Romanian deadlift", 2, false),
    ("Lunge", 2, false),
    ("Bulgarian split squat", 2, false),
    ("Goblet squat", 2, false),
    ("Leg extension", 2, false),
    ("Leg curl", 2, false),
    ("Hip thrust", 2, false),
    ("Calf raise", 2, false),
    ("Overhead press", 3, false),
    ("Dumbbell shoulder press", 3, false),
    ("Arnold press", 3, false),
    ("Lateral raise", 3, false),
    ("Rear delt fly", 3, false),
    ("Upright row", 3, false),
    ("Shrug", 3, false),
    ("Barbell curl", 4, false),
    ("Dumbbell curl", 4, false),
    ("Hammer curl", 4, false),
    ("Preacher curl", 4, false),
    ("Tricep pushdown", 4, false),
    ("Skull crusher", 4, false),
    ("Overhead tricep extension", 4, false),
    ("Close-grip bench press", 4, false),
    ("Crunch", 5, true),
    ("Hanging leg raise", 5, true),
    ("Cable crunch", 5, false),
    ("Russian twist", 5, true),
    ("Ab wheel rollout", 5, true),
    ("Sit-up", 5, true),
    ("Kettlebell swing", 6, false),
    ("Power clean", 6, false),
    ("Thruster", 6, false),
    ("Burpee", 6, true),
    ("Farmer's carry", 6, false),
];

/// cardio kinds and their MET (energy per kg per hour) for the calorie estimate
pub const CARDIO: [(&str, f32); 6] = [("Run", 9.8), ("Walk", 3.5), ("Cycle", 7.5), ("Swim", 8.0), ("Row", 7.0), ("Other", 6.0)];
/// a strength session's MET
const LIFT_MET: f32 = 5.0;
const REST_CHOICES: [u32; 7] = [0, 30, 60, 90, 120, 150, 180];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Set {
    pub kg: f32,
    pub reps: f32,
    pub done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lift {
    pub ex: String,
    pub sets: Vec<Set>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cardio {
    /// index into CARDIO
    pub kind: usize,
    pub mins: f32,
    pub km: f32,
    pub kcal: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workout {
    pub id: u64,
    pub name: String,
    /// unix ms
    pub start: i64,
    pub end: i64,
    pub lifts: Vec<Lift>,
    pub cardio: Option<Cardio>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Routine {
    pub name: String,
    pub exercises: Vec<String>,
    /// sets per exercise
    pub sets: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Weigh {
    /// yyyy-mm-dd
    pub day: String,
    pub kg: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// oldest first
    pub history: Vec<Workout>,
    pub routines: Vec<Routine>,
    /// the workout in progress
    pub active: Option<Workout>,
    /// by day, oldest first
    pub weights: Vec<Weigh>,
    /// exercises you added yourself
    pub custom: Vec<String>,
    /// None = follow the region (lb in the US)
    pub lbs: Option<bool>,
    /// rest between sets, seconds (0 = off)
    pub rest: u32,
    pub next_id: u64,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { history: Vec::new(), routines: default_routines(), active: None, weights: Vec::new(), custom: Vec::new(), lbs: None, rest: 90, next_id: 1 }
    }
}

fn default_routines() -> Vec<Routine> {
    let r = |name: &str, ex: &[&str]| Routine { name: name.into(), exercises: ex.iter().map(|s| s.to_string()).collect(), sets: 3 };
    vec![
        r("Push", &["Bench press", "Overhead press", "Incline dumbbell press", "Lateral raise", "Tricep pushdown"]),
        r("Pull", &["Deadlift", "Pull-up", "Barbell row", "Face pull", "Barbell curl"]),
        r("Legs", &["Squat", "Romanian deadlift", "Leg press", "Leg curl", "Calf raise"]),
        r("Full body", &["Squat", "Bench press", "Barbell row", "Overhead press", "Hanging leg raise"]),
    ]
}

#[derive(Default)]
pub struct State {
    picker: Option<Picker>,
    routine: Option<RoutineForm>,
    cardio: Option<CardioForm>,
    /// the weight dialog's value, in the units shown
    weigh: Option<f32>,
    /// the history entry shown in detail
    detail: Option<u64>,
    /// asking whether to throw the running workout away
    cancel: bool,
    /// rest timer: ends at (unix ms), its length (ms); 0 = not resting
    rest_end: i64,
    rest_len: i64,
    rest_rang: bool,
}

struct Picker {
    query: String,
    /// None = every group
    group: Option<usize>,
    for_routine: bool,
    focus: bool,
}

struct RoutineForm {
    idx: Option<usize>,
    r: Routine,
}

struct CardioForm {
    c: Cardio,
    /// distance in the units shown (km or mi)
    dist: f32,
    /// calories follow duration until typed over
    auto: bool,
    yesterday: bool,
}

// ---------------------------------------------------------------- numbers

pub fn lbs(app: &App) -> bool {
    app.s.fitness.lbs.unwrap_or_else(super::weather::us_region)
}

pub fn unit(lbs: bool) -> &'static str {
    if lbs { "lb" } else { "kg" }
}

pub fn to_disp(kg: f32, lbs: bool) -> f32 {
    if lbs { kg / KG_PER_LB } else { kg }
}

pub fn from_disp(v: f32, lbs: bool) -> f32 {
    if lbs { v * KG_PER_LB } else { v }
}

/// 61.235 kg -> "135" lb, 62.5 -> "62.5" kg
pub fn fmt_w(kg: f32, lbs: bool) -> String {
    let v = (to_disp(kg, lbs) * 10.0).round() / 10.0;
    let s = w::fmt_num(v, 1);
    if s.is_empty() { "0".into() } else { s }
}

/// 18450.3 -> "18,450"
pub fn thousands(v: f32) -> String {
    let n = v.round() as i64;
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("\u{2212}{out}") } else { out }
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

pub fn day_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn local_day(ms: i64) -> NaiveDate {
    Local.timestamp_millis_opt(ms).single().map(|t| t.date_naive()).unwrap_or_else(super::calendar::today)
}

fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

pub fn mmss(ms: i64) -> String {
    let s = (ms.max(0) / 1000) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn group_of(ex: &str) -> Option<usize> {
    LIBRARY.iter().find(|e| e.0 == ex).map(|e| e.1)
}

fn bodyweight(ex: &str) -> bool {
    LIBRARY.iter().any(|e| e.0 == ex && e.2)
}

/// Total weight moved (kg): weight x reps over the checked sets.
pub fn volume(wk: &Workout) -> f32 {
    wk.lifts.iter().flat_map(|l| &l.sets).filter(|s| s.done).map(|s| s.kg * s.reps).sum()
}

fn done_sets(wk: &Workout) -> usize {
    wk.lifts.iter().flat_map(|l| &l.sets).filter(|s| s.done).count()
}

pub fn minutes(wk: &Workout) -> f32 {
    match &wk.cardio {
        Some(c) => c.mins,
        None => ((wk.end - wk.start).max(0) as f32 / 60_000.0).round(),
    }
}

/// Calories burned, estimated: cardio keeps its own number, lifting is MET 5 for the time it took.
pub fn kcal(wk: &Workout, body_kg: f32) -> f32 {
    match &wk.cardio {
        Some(c) => c.kcal,
        None => LIFT_MET * body_kg * minutes(wk) / 60.0,
    }
}

pub fn body_kg(app: &App) -> Option<f32> {
    app.s.fitness.weights.last().map(|w| w.kg)
}

/// Estimated calories burned in workouts on day `d`.
pub fn burned_on(app: &App, d: NaiveDate) -> f32 {
    let kg = body_kg(app).unwrap_or(70.0);
    app.s.fitness.history.iter().filter(|wk| local_day(wk.start) == d).map(|wk| kcal(wk, kg)).sum()
}

/// Epley's estimated one-rep max.
fn e1rm(kg: f32, reps: f32) -> f32 {
    if reps <= 1.0 { kg } else { kg * (1.0 + reps / 30.0) }
}

/// The last time `ex` was done (its checked sets).
fn previous<'a>(hist: &'a [Workout], ex: &str) -> Option<&'a Lift> {
    hist.iter().rev().flat_map(|wk| wk.lifts.iter()).find(|l| l.ex == ex && l.sets.iter().any(|s| s.done))
}

/// Weeks in a row with at least one workout, counting back from this week (or last week, if this week has
/// none yet).
/// Monday to Sunday of this week: whether anything was logged that day.
pub fn week_days(app: &App) -> [bool; 7] {
    let today = super::calendar::today();
    let ws = week_start(today);
    let mut out = [false; 7];
    for wk in &app.s.fitness.history {
        let d = local_day(wk.start);
        if d >= ws && d <= today {
            out[(d - ws).num_days().clamp(0, 6) as usize] = true;
        }
    }
    out
}

pub fn week_streak(hist: &[Workout], today: NaiveDate) -> u32 {
    let weeks: std::collections::HashSet<NaiveDate> = hist.iter().map(|wk| week_start(local_day(wk.start))).collect();
    let mut wk = week_start(today);
    if !weeks.contains(&wk) {
        wk -= Duration::days(7);
    }
    let mut n = 0;
    while weeks.contains(&wk) {
        n += 1;
        wk -= Duration::days(7);
    }
    n
}

fn sets_from(prev: Option<&Lift>, n: usize) -> Vec<Set> {
    let done: Vec<&Set> = prev.map(|l| l.sets.iter().filter(|s| s.done).collect()).unwrap_or_default();
    (0..n.max(1)).map(|i| done.get(i).or(done.last()).map(|s| Set { kg: s.kg, reps: s.reps, done: false }).unwrap_or_default()).collect()
}

// ---------------------------------------------------------------- doing things

fn next_id(app: &mut App) -> u64 {
    let id = app.s.fitness.next_id.max(1);
    app.s.fitness.next_id = id + 1;
    id
}

pub fn start_workout(app: &mut App, routine: Option<usize>) {
    let id = next_id(app);
    let f = &app.s.fitness;
    let (name, lifts) = match routine.and_then(|i| f.routines.get(i)) {
        Some(r) => (r.name.clone(), r.exercises.iter().map(|ex| Lift { ex: ex.clone(), sets: sets_from(previous(&f.history, ex), r.sets as usize) }).collect()),
        None => (format!("{} workout", day_part()), Vec::new()),
    };
    app.s.fitness.active = Some(Workout { id, name, start: crate::sys::now_ms(), end: 0, lifts, cardio: None });
    app.fitness.rest_end = 0;
}

fn day_part() -> &'static str {
    let h = Local::now().format("%H").to_string().parse::<u32>().unwrap_or(12);
    match h {
        5..=11 => "Morning",
        12..=16 => "Afternoon",
        17..=21 => "Evening",
        _ => "Late",
    }
}

fn add_lift(app: &mut App, ex: &str) {
    let prev = previous(&app.s.fitness.history, ex).cloned();
    if let Some(a) = app.s.fitness.active.as_mut() {
        a.lifts.push(Lift { ex: ex.to_string(), sets: sets_from(prev.as_ref(), 3) });
    }
}

fn finish(app: &mut App) {
    let Some(mut wk) = app.s.fitness.active.take() else { return };
    app.fitness.rest_end = 0;
    wk.end = crate::sys::now_ms();
    for l in wk.lifts.iter_mut() {
        l.sets.retain(|s| s.done);
    }
    wk.lifts.retain(|l| !l.sets.is_empty());
    if wk.lifts.is_empty() {
        app.toast("Nothing was checked off, so nothing was saved");
        return;
    }
    let (mins, sets, vol) = (minutes(&wk), done_sets(&wk), volume(&wk));
    let lb = lbs(app);
    app.toast(format!("Saved: {} min, {}, {} {} lifted", mins, plural(sets, "set"), thousands(to_disp(vol, lb)), unit(lb)));
    app.s.fitness.history.push(wk);
}

fn log_weight(app: &mut App, kg: f32) {
    log_weight_on(app, super::calendar::today(), kg);
}

pub fn log_weight_on(app: &mut App, d: NaiveDate, kg: f32) {
    let day = day_key(d);
    let list = &mut app.s.fitness.weights;
    match list.iter_mut().find(|x| x.day == day) {
        Some(x) => x.kg = kg,
        None => list.push(Weigh { day, kg }),
    }
    list.sort_by(|a, b| a.day.cmp(&b.day));
    // a worked-out calorie goal follows your weight
    super::profile::refresh(app);
}

/// Files a finished workout where its date belongs. Returns its id.
pub fn add_workout(app: &mut App, mut wk: Workout) -> u64 {
    wk.id = next_id(app);
    let id = wk.id;
    let hist = &mut app.s.fitness.history;
    let at = hist.iter().position(|x| x.start > wk.start).unwrap_or(hist.len());
    hist.insert(at, wk);
    id
}

/// The library's spelling of an exercise ("bench press" -> "Bench press"); a new one joins your own exercises.
pub fn exercise_name(app: &mut App, typed: &str) -> String {
    let t = typed.trim();
    let known = LIBRARY.iter().map(|e| e.0.to_string()).chain(app.s.fitness.custom.iter().cloned()).find(|e| e.eq_ignore_ascii_case(t));
    known.unwrap_or_else(|| {
        app.s.fitness.custom.push(t.to_string());
        t.to_string()
    })
}

/// Every frame: the rest timer's chime, wherever you are.
pub fn pump(app: &mut App) {
    let st = &mut app.fitness;
    if st.rest_end == 0 {
        return;
    }
    let now = crate::sys::now_ms();
    if now >= st.rest_end && !st.rest_rang {
        st.rest_rang = true;
        if app.cli.shot.is_none() {
            let id = crate::sys::sounds::resolve(&app.s.alarms.sound, "");
            crate::sys::sounds::play_bg(&id, app.s.volume, crate::sys::sounds::Mode::Preview);
        }
    }
    if now >= app.fitness.rest_end + 5_000 {
        app.fitness.rest_end = 0;
    }
}

pub fn resting(app: &App) -> bool {
    app.fitness.rest_end > 0
}

pub fn active(app: &App) -> bool {
    app.s.fitness.active.is_some()
}

/// Nav badge: how long the workout has been going.
pub fn badge(app: &App) -> Option<String> {
    let a = app.s.fitness.active.as_ref()?;
    Some(mmss(crate::sys::now_ms() - a.start))
}

pub fn tile_line(app: &App) -> String {
    if let Some(a) = &app.s.fitness.active {
        return format!("{} going, {}", a.name, mmss(crate::sys::now_ms() - a.start));
    }
    let today = super::calendar::today();
    let n = app.s.fitness.history.iter().filter(|wk| local_day(wk.start) >= week_start(today)).count();
    let goal = app.s.profile.weekly as usize;
    if goal > 0 { format!("{n} of {goal} workouts this week") } else if n == 0 { "Start a workout or log a run".into() } else { format!("{} this week", plural(n, "workout")) }
}

// ---------------------------------------------------------------- page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    if app.s.fitness.active.is_some() {
        workout_view(app, ui, &p, content);
    } else {
        overview(app, ui, &p, content);
    }
    picks(app);
    picker_dialog(app, ui, &p);
    routine_dialog(app, ui, &p);
    cardio_dialog(app, ui, &p);
    weigh_dialog(app, ui, &p);
    detail_dialog(app, ui, &p);
    cancel_dialog(app, ui, &p);
    rest_pill(app, ui, &p, content);
}

fn picks(app: &mut App) {
    let Some(pick) = app.take_pick("fit:") else { return };
    let parts: Vec<&str> = pick.split(':').collect();
    let num = |i: usize| parts.get(i).and_then(|s| s.parse::<usize>().ok());
    match parts.get(1).copied() {
        Some("start") => start_workout(app, num(2)),
        Some("rest") => app.s.fitness.rest = num(2).unwrap_or(90) as u32,
        Some("lift") => {
            let (Some(i), Some(what)) = (num(2), parts.get(3)) else { return };
            if let Some(a) = app.s.fitness.active.as_mut() {
                match *what {
                    "up" if i > 0 && i < a.lifts.len() => a.lifts.swap(i, i - 1),
                    "down" if i + 1 < a.lifts.len() => a.lifts.swap(i, i + 1),
                    "del" if i < a.lifts.len() => {
                        a.lifts.remove(i);
                    }
                    _ => {}
                }
            }
        }
        Some("rt") => {
            let (Some(i), Some(what)) = (num(2), parts.get(3)) else { return };
            match *what {
                "start" => start_workout(app, Some(i)),
                "edit" => {
                    if let Some(r) = app.s.fitness.routines.get(i).cloned() {
                        app.fitness.routine = Some(RoutineForm { idx: Some(i), r });
                    }
                }
                "del" if i < app.s.fitness.routines.len() => {
                    app.s.fitness.routines.remove(i);
                }
                _ => {}
            }
        }
        Some("hist") => {
            let id = parts.get(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            match parts.get(3).copied() {
                Some("del") => app.s.fitness.history.retain(|wk| wk.id != id),
                _ => app.fitness.detail = Some(id),
            }
        }
        _ => {}
    }
}

fn start_menu(app: &App) -> Vec<MenuItem> {
    let mut items = vec![w::menu_caption("Routines")];
    for (i, r) in app.s.fitness.routines.iter().enumerate() {
        items.push(MenuItem::act(w::sid(format!("fit:start:{i}")), r.name.clone(), GLYPH));
    }
    items.push(MenuItem::Sep);
    items.push(MenuItem::act("fit:start:empty", "Empty workout", glyph::ADD));
    items
}

// ---------------------------------------------------------------- overview

struct Stats {
    week_n: usize,
    week_min: f32,
    week_vol: f32,
    streak: u32,
    burned_today: f32,
    today_n: usize,
}

fn stats(app: &App) -> Stats {
    let today = super::calendar::today();
    let ws = week_start(today);
    let h = &app.s.fitness.history;
    let week: Vec<&Workout> = h.iter().filter(|wk| local_day(wk.start) >= ws).collect();
    Stats {
        week_n: week.len(),
        week_min: week.iter().map(|wk| minutes(wk)).sum(),
        week_vol: week.iter().map(|wk| volume(wk)).sum(),
        streak: week_streak(h, today),
        burned_today: burned_on(app, today),
        today_n: h.iter().filter(|wk| local_day(wk.start) == today).count(),
    }
}

fn overview(app: &mut App, ui: &mut Ui, p: &Palette, content: Rect) {
    let st = stats(app);
    let sub = if st.week_n == 0 { "Nothing logged this week yet".to_string() } else { format!("{} this week", plural(st.week_n, "workout")) };
    let body = crate::app::page_title(ui, p, content, "Fitness", &sub);
    // commands, top right
    let sb = Rect::from_min_size(pos2(body.right() - 160.0, content.top() + 14.0), vec2(160.0, 32.0));
    if cards::icon_text_button(ui, p, sb, Id::new("fit-start"), glyph::PLAY, "Start workout", true) {
        let items = start_menu(app);
        app.open_menu(ui.ctx(), sb.left_bottom() + vec2(0.0, 4.0), items);
    }
    let cb = Rect::from_min_size(pos2(sb.left() - 8.0 - 128.0, sb.top()), vec2(128.0, 32.0));
    if cards::icon_text_button(ui, p, cb, Id::new("fit-cardio"), WALK, "Log cardio", false) {
        open_cardio(app);
    }
    let wb = Rect::from_min_size(pos2(cb.left() - 8.0 - 132.0, sb.top()), vec2(132.0, 32.0));
    if cards::icon_text_button(ui, p, wb, Id::new("fit-weigh"), SCALE, "Log weight", false) {
        open_weigh(app);
    }

    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    sui.set_clip_rect(body.expand2(vec2(6.0, 0.0)));
    egui::ScrollArea::vertical().id_salt("fitness").auto_shrink([false, false]).show(&mut sui, |ui| {
        super::profile::ask(app, ui, p, body.width(), "Your weight, age and goal make the numbers here fit you");
        overview_body(app, ui, p, body.width(), &st);
    });
}

fn overview_body(app: &mut App, ui: &mut Ui, p: &Palette, wd: f32, st: &Stats) {
    let lb = lbs(app);
    let gap = 12.0;
    let left_w = ((wd - gap) * 0.58).floor();
    let right_w = wd - gap - left_w;
    let n_rt = app.s.fitness.routines.len();
    let mid_h = (44.0 + n_rt as f32 * 52.0 + 52.0).max(236.0);
    let hist_n = app.s.fitness.history.len().clamp(1, 10);
    let bests = personal_bests(app);
    let low_h = (52.0 + hist_n as f32 * 56.0 + 8.0).max(52.0 + bests.len().max(1) as f32 * 44.0 + 8.0);
    let total = 108.0 + gap + mid_h + gap + low_h + 8.0;
    let (area, _) = ui.allocate_exact_size(vec2(wd, total), Sense::hover());

    // ---- stat tiles
    let tw = (wd - 3.0 * gap) / 4.0;
    let tile = |i: usize| Rect::from_min_size(pos2(area.left() + i as f32 * (tw + gap), area.top()), vec2(tw, 108.0));
    let goal = app.s.profile.weekly;
    let of = if goal > 0 { format!("of {goal} workouts") } else if st.week_n == 1 { "workout".into() } else { "workouts".into() };
    stat_tile(ui, p, tile(0), "This week", &st.week_n.to_string(), &of, &if st.week_vol > 0.0 { format!("{} min \u{00B7} {} {} lifted", st.week_min.round(), thousands(to_disp(st.week_vol, lb)), unit(lb)) } else if st.week_n > 0 { format!("{} min of cardio", st.week_min.round()) } else { "Nothing yet this week".to_string() }, None);
    let streak_sub = if st.streak == 0 { "Work out this week to start one".to_string() } else { "in a row with a workout".to_string() };
    stat_tile(ui, p, tile(1), "Streak", &st.streak.to_string(), if st.streak == 1 { "week" } else { "weeks" }, &streak_sub, None);
    let ws = &app.s.fitness.weights;
    let (big, wsub, spark) = match ws.last() {
        Some(last) => {
            let today = super::calendar::today();
            let month_ago = day_key(today - Duration::days(30));
            let base = ws.iter().rev().find(|x| x.day <= month_ago).or(ws.first()).map(|x| x.kg).unwrap_or(last.kg);
            let d = to_disp(last.kg, lb) - to_disp(base, lb);
            let goal = app.s.profile.goal_kg;
            let sub = if goal > 0.0 {
                let left = to_disp((last.kg - goal).abs(), lb);
                if left < 0.05 { "At your goal weight".to_string() } else { format!("{left:.1} {} to your goal of {}", unit(lb), fmt_w(goal, lb)) }
            } else if ws.len() < 2 { "Log it again to see the trend".to_string() } else if d.abs() < 0.05 { "Same as a month ago".into() } else { format!("{}{:.1} {} in 30 days", if d > 0.0 { "+" } else { "\u{2212}" }, d.abs(), unit(lb)) };
            (fmt_w(last.kg, lb), sub, Some(ws.iter().rev().take(30).rev().map(|x| x.kg).collect::<Vec<f32>>()))
        }
        None => ("\u{2013}".to_string(), "Click to log your weight".to_string(), None),
    };
    if stat_tile(ui, p, tile(2), "Body weight", &big, unit(lb), &wsub, spark.as_deref()) {
        open_weigh(app);
    }
    let bsub = if st.today_n == 0 { "Nothing logged today".to_string() } else { format!("from {} today (estimate)", plural(st.today_n, "workout")) };
    stat_tile(ui, p, tile(3), "Burned today", &thousands(st.burned_today), "kcal", &bsub, None);

    // ---- activity map + routines
    let y = area.top() + 108.0 + gap;
    let ar = Rect::from_min_size(pos2(area.left(), y), vec2(left_w, mid_h));
    activity(app, ui, p, ar);
    let rr = Rect::from_min_size(pos2(ar.right() + gap, y), vec2(right_w, mid_h));
    routines_card(app, ui, p, rr);

    // ---- history + bests
    let y = y + mid_h + gap;
    let hr = Rect::from_min_size(pos2(area.left(), y), vec2(left_w, low_h));
    history_card(app, ui, p, hr);
    let br = Rect::from_min_size(pos2(hr.right() + gap, y), vec2(right_w, low_h));
    bests_card(app, ui, p, br, &bests);
}

/// A stat card: label, big number + unit, a line under it, optionally a sparkline. Returns clicked.
fn stat_tile(ui: &mut Ui, p: &Palette, r: Rect, label: &str, big: &str, unit_s: &str, sub: &str, spark: Option<&[f32]>) -> bool {
    let resp = ui.interact(r, Id::new("fit-tile").with(label), Sense::click());
    panel(ui, p, r);
    let clickable = label == "Body weight";
    if clickable && resp.hovered() {
        ui.painter().rect_filled(r.shrink(1.0), w::r(7), p.hover.gamma_multiply(0.5));
    }
    let x = r.left() + 18.0;
    ui.painter().text(pos2(x, r.top() + 22.0), Align2::LEFT_CENTER, label, font(13.0), p.text2);
    let br = ui.painter().text(pos2(x - 1.0, r.top() + 56.0), Align2::LEFT_CENTER, big, light(34.0), p.text);
    ui.painter().text(pos2(br.right() + 6.0, r.top() + 63.0), Align2::LEFT_CENTER, unit_s, font(13.0), p.text2);
    let clip = ui.painter().with_clip_rect(r.shrink(2.0));
    clip.text(pos2(x, r.bottom() - 18.0), Align2::LEFT_CENTER, sub, font(12.0), p.text3);
    if let Some(v) = spark.filter(|v| v.len() >= 2) {
        let sr = Rect::from_min_max(pos2(r.right() - 96.0, r.top() + 40.0), pos2(r.right() - 16.0, r.top() + 72.0));
        let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        let span = (hi - lo).max(0.5);
        let pts: Vec<egui::Pos2> = v.iter().enumerate().map(|(i, &x)| pos2(sr.left() + sr.width() * i as f32 / (v.len() - 1) as f32, sr.bottom() - (x - lo) / span * sr.height())).collect();
        ui.painter().add(egui::Shape::line(pts.clone(), Stroke::new(2.0, hue())));
        if let Some(last) = pts.last() {
            ui.painter().circle_filled(*last, 3.5, hue());
        }
    }
    clickable && resp.clicked()
}

/// Minutes per day for the activity map.
fn minutes_by_day(app: &App) -> std::collections::HashMap<NaiveDate, (f32, String)> {
    let mut m: std::collections::HashMap<NaiveDate, (f32, String)> = std::collections::HashMap::new();
    for wk in &app.s.fitness.history {
        let e = m.entry(local_day(wk.start)).or_default();
        e.0 += minutes(wk).max(1.0);
        if !e.1.is_empty() {
            e.1.push_str(", ");
        }
        e.1.push_str(&wk.name);
    }
    m
}

fn activity(app: &App, ui: &mut Ui, p: &Palette, r: Rect) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 24.0), Align2::LEFT_CENTER, "Activity", semi(14.0), p.text);
    let days = minutes_by_day(app);
    let today = super::calendar::today();
    let cell = 15.0;
    let pitch = cell + 4.0;
    let left = r.left() + 50.0;
    let weeks = (((r.width() - 50.0 - 18.0) / pitch).floor() as i64).clamp(4, 30);
    let first = week_start(today) - Duration::days(7 * (weeks - 1));
    let top = r.top() + 66.0;
    for (i, l) in [(0, "Mon"), (2, "Wed"), (4, "Fri"), (6, "Sun")] {
        ui.painter().text(pos2(r.left() + 18.0, top + i as f32 * pitch + cell / 2.0), Align2::LEFT_CENTER, l, font(11.0), p.text3);
    }
    let mut last_month = 0;
    let mut label_end = f32::MIN;
    let mut active_days = 0;
    for wi in 0..weeks {
        let wd0 = first + Duration::days(7 * wi);
        if wd0.month() != last_month {
            last_month = wd0.month();
            let lx = left + wi as f32 * pitch;
            if wi < weeks - 1 && lx > label_end + 6.0 {
                label_end = ui.painter().text(pos2(lx, top - 14.0), Align2::LEFT_CENTER, wd0.format("%b").to_string(), font(11.0), p.text3).right();
            }
        }
        for di in 0..7 {
            let d = wd0 + Duration::days(di);
            if d > today {
                continue;
            }
            let cr = Rect::from_min_size(pos2(left + wi as f32 * pitch, top + di as f32 * pitch), vec2(cell, cell));
            let (mins, names) = days.get(&d).cloned().unwrap_or_default();
            let fill = match mins {
                m if m <= 0.0 => if p.dark { p.g(0x33) } else { p.g(0xE6) },
                m if m < 30.0 => hue().gamma_multiply(0.35),
                m if m < 60.0 => hue().gamma_multiply(0.6),
                m if m < 90.0 => hue().gamma_multiply(0.82),
                _ => hue(),
            };
            if mins > 0.0 {
                active_days += 1;
            }
            ui.painter().rect_filled(cr, w::r(3), fill);
            if d == today {
                ui.painter().rect_stroke(cr.expand(1.5), w::r(4), Stroke::new(1.5, p.text2), StrokeKind::Outside);
            }
            let resp = ui.interact(cr, Id::new("fit-day").with(d), Sense::hover());
            if resp.hovered() {
                let tip = if mins > 0.0 { format!("{}: {} min, {}", d.format("%a, %b %-d"), mins.round(), names) } else { format!("{}: rest day", d.format("%a, %b %-d")) };
                resp.on_hover_text(tip);
            }
        }
    }
    ui.painter().text(pos2(r.right() - 18.0, r.top() + 24.0), Align2::RIGHT_CENTER, format!("{} active days in {} weeks", active_days, weeks), font(12.0), p.text3);
    // legend
    let ly = (top + 7.0 * pitch + 16.0).min(r.bottom() - 18.0);
    let mut x = r.right() - 18.0;
    let more = ui.painter().text(pos2(x, ly), Align2::RIGHT_CENTER, "More", font(11.0), p.text3);
    x = more.left() - 6.0;
    for f in [1.0, 0.82, 0.6, 0.35, 0.0] {
        let cr = Rect::from_min_size(pos2(x - 11.0, ly - 5.5), vec2(11.0, 11.0));
        ui.painter().rect_filled(cr, w::r(2), if f == 0.0 { if p.dark { p.g(0x33) } else { p.g(0xE6) } } else { hue().gamma_multiply(f) });
        x -= 14.0;
    }
    ui.painter().text(pos2(x - 4.0, ly), Align2::RIGHT_CENTER, "Less", font(11.0), p.text3);
}

fn routines_card(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 24.0), Align2::LEFT_CENTER, "Routines", semi(14.0), p.text);
    let nb = Rect::from_min_size(pos2(r.right() - 14.0 - 82.0, r.top() + 10.0), vec2(82.0, 28.0));
    if cards::icon_text_button(ui, p, nb, Id::new("fit-rt-new"), glyph::ADD, "New", false) {
        app.fitness.routine = Some(RoutineForm { idx: None, r: Routine { name: String::new(), exercises: Vec::new(), sets: 3 } });
    }
    let mut act = None;
    for (i, rt) in app.s.fitness.routines.iter().enumerate() {
        let row = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 48.0 + i as f32 * 52.0), vec2(r.width() - 16.0, 48.0));
        let resp = ui.interact(row, Id::new("fit-rt").with(i), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(row, w::r(5), p.hover);
        }
        ui.painter().text(pos2(row.left() + 10.0, row.top() + 15.0), Align2::LEFT_CENTER, &rt.name, semi(14.0), p.text);
        let sub = format!("{} \u{00B7} {}", plural(rt.exercises.len(), "exercise"), rt.exercises.join(", "));
        let sub = w::elide(ui.painter(), &sub, font(12.0), row.width() - 66.0);
        ui.painter().text(pos2(row.left() + 10.0, row.top() + 34.0), Align2::LEFT_CENTER, sub, font(12.0), p.text3);
        let pb = Rect::from_center_size(pos2(row.right() - 22.0, row.center().y), vec2(34.0, 34.0));
        let presp = ui.interact(pb, Id::new("fit-rt-go").with(i), Sense::click()).on_hover_text("Start this routine");
        ui.painter().circle_filled(pb.center(), 16.0, if presp.hovered() { hue() } else { hue().gamma_multiply(0.18) });
        ui.painter().text(pb.center() + vec2(1.0, 0.0), Align2::CENTER_CENTER, glyph::PLAY, icon(12.0), if presp.hovered() { Color32::WHITE } else { hue() });
        if presp.clicked() {
            act = Some((i, "start", None));
        } else if resp.clicked() {
            act = Some((i, "edit", None));
        } else if resp.secondary_clicked() {
            act = Some((i, "menu", resp.interact_pointer_pos()));
        }
    }
    if app.s.fitness.routines.is_empty() {
        ui.painter().text(pos2(r.center().x, r.top() + 100.0), Align2::CENTER_CENTER, "Save the exercises you repeat as a routine", font(13.0), p.text3);
    }
    match act {
        Some((i, "start", _)) => start_workout(app, Some(i)),
        Some((i, "edit", _)) => app.fitness.routine = app.s.fitness.routines.get(i).cloned().map(|r| RoutineForm { idx: Some(i), r }),
        Some((i, _, Some(pos))) => {
            let items = vec![MenuItem::act(w::sid(format!("fit:rt:{i}:start")), "Start", glyph::PLAY), MenuItem::act(w::sid(format!("fit:rt:{i}:edit")), "Edit", glyph::EDIT), MenuItem::Sep, MenuItem::act(w::sid(format!("fit:rt:{i}:del")), "Delete", glyph::DELETE)];
            app.open_menu(ui.ctx(), pos, items);
        }
        _ => {}
    }
}

fn history_card(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 24.0), Align2::LEFT_CENTER, "History", semi(14.0), p.text);
    let lb = lbs(app);
    let total = app.s.fitness.history.len();
    if total > 10 {
        ui.painter().text(pos2(r.right() - 18.0, r.top() + 24.0), Align2::RIGHT_CENTER, format!("Last 10 of {total}"), font(12.0), p.text3);
    }
    if total == 0 {
        ui.painter().text(pos2(r.left() + 18.0, r.top() + 70.0), Align2::LEFT_CENTER, "Workouts you finish and cardio you log show up here", font(13.0), p.text3);
        return;
    }
    let mut act = None;
    for (i, wk) in app.s.fitness.history.iter().rev().take(10).enumerate() {
        let row = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 48.0 + i as f32 * 56.0), vec2(r.width() - 16.0, 52.0));
        let resp = ui.interact(row, Id::new("fit-hist").with(wk.id), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(row, w::r(5), p.hover);
        }
        let d = local_day(wk.start);
        let dr = Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 6.0), vec2(40.0, 40.0));
        ui.painter().rect_filled(dr, w::r(8), if wk.cardio.is_some() { Color32::from_rgb(0x4F, 0xB3, 0xF6).gamma_multiply(0.18) } else { hue().gamma_multiply(0.16) });
        ui.painter().text(pos2(dr.center().x, dr.top() + 15.0), Align2::CENTER_CENTER, d.day().to_string(), semi(15.0), p.text);
        ui.painter().text(pos2(dr.center().x, dr.top() + 31.0), Align2::CENTER_CENTER, d.format("%b").to_string(), font(10.0), p.text2);
        let x = dr.right() + 14.0;
        ui.painter().text(pos2(x, row.top() + 17.0), Align2::LEFT_CENTER, &wk.name, semi(14.0), p.text);
        let sub = match &wk.cardio {
            Some(c) => {
                let dist = if c.km > 0.0 { format!("{} \u{00B7} ", fmt_dist(c.km, lb)) } else { String::new() };
                format!("{}{} min \u{00B7} {} kcal", dist, c.mins.round(), thousands(c.kcal))
            }
            None => format!("{} min \u{00B7} {} \u{00B7} {} {}", minutes(wk), plural(done_sets(wk), "set"), thousands(to_disp(volume(wk), lb)), unit(lb)),
        };
        ui.painter().text(pos2(x, row.top() + 36.0), Align2::LEFT_CENTER, sub, font(12.0), p.text3);
        ui.painter().text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, d.format("%a").to_string(), font(12.0), p.text3);
        if resp.clicked() {
            act = Some((wk.id, None));
        } else if resp.secondary_clicked() {
            act = Some((wk.id, resp.interact_pointer_pos()));
        }
    }
    match act {
        Some((id, None)) => app.fitness.detail = Some(id),
        Some((id, Some(pos))) => {
            let items = vec![MenuItem::act(w::sid(format!("fit:hist:{id}:open")), "Details", glyph::DETAILS), MenuItem::Sep, MenuItem::act(w::sid(format!("fit:hist:{id}:del")), "Delete", glyph::DELETE)];
            app.open_menu(ui.ctx(), pos, items);
        }
        None => {}
    }
}

fn fmt_dist(km: f32, lbs: bool) -> String {
    if lbs { format!("{:.1} mi", km / 1.609_344) } else { format!("{km:.1} km") }
}

/// Best set per exercise (by estimated one-rep max), most recently trained first.
fn personal_bests(app: &App) -> Vec<(String, Set, f32)> {
    let mut out: Vec<(String, Set, f32)> = Vec::new();
    for wk in app.s.fitness.history.iter().rev() {
        for l in &wk.lifts {
            for s in l.sets.iter().filter(|s| s.done && s.reps > 0.0) {
                let e = e1rm(s.kg, s.reps);
                match out.iter_mut().find(|o| o.0 == l.ex) {
                    Some(o) if e > o.2 => {
                        o.1 = s.clone();
                        o.2 = e;
                    }
                    Some(_) => {}
                    None => out.push((l.ex.clone(), s.clone(), e)),
                }
            }
        }
    }
    out.truncate(8);
    out
}

fn bests_card(app: &App, ui: &mut Ui, p: &Palette, r: Rect, bests: &[(String, Set, f32)]) {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 24.0), Align2::LEFT_CENTER, "Personal bests", semi(14.0), p.text);
    let lb = lbs(app);
    if bests.is_empty() {
        ui.painter().text(pos2(r.left() + 18.0, r.top() + 70.0), Align2::LEFT_CENTER, "Your best set of each lift", font(13.0), p.text3);
        return;
    }
    for (i, (ex, s, e)) in bests.iter().enumerate() {
        let y = r.top() + 48.0 + i as f32 * 44.0;
        let bw = bodyweight(ex) && s.kg == 0.0;
        let set = if bw { format!("{} reps", s.reps.round()) } else { format!("{} \u{00D7} {}", fmt_w(s.kg, lb), s.reps.round()) };
        // against your own weight, for lifts of at least half of it
        let set = match body_kg(app) {
            Some(kg) if !bw && s.kg >= kg * 0.5 => format!("{set} \u{00B7} {:.1}\u{00D7} your weight", s.kg / kg),
            _ => set,
        };
        ui.painter().text(pos2(r.left() + 18.0, y + 12.0), Align2::LEFT_CENTER, ex, semi(13.0), p.text);
        ui.painter().text(pos2(r.left() + 18.0, y + 30.0), Align2::LEFT_CENTER, set, font(12.0), p.text2);
        if !bw {
            ui.painter().text(pos2(r.right() - 18.0, y + 21.0), Align2::RIGHT_CENTER, format!("1RM \u{2248} {} {}", thousands(to_disp(*e, lb)), unit(lb)), font(12.0), p.text3);
        }
    }
}

// ---------------------------------------------------------------- the workout in progress

fn workout_view(app: &mut App, ui: &mut Ui, p: &Palette, content: Rect) {
    let now = crate::sys::now_ms();
    let lb = lbs(app);
    let Some(a) = app.s.fitness.active.as_ref() else { return };
    let total: usize = a.lifts.iter().map(|l| l.sets.len()).sum();
    let sub = format!("{} \u{00B7} {} of {} sets", mmss(now - a.start), done_sets(a), total);
    let title = a.name.clone();
    let body = crate::app::page_title(ui, p, content, &title, &sub);
    let fb = Rect::from_min_size(pos2(body.right() - 120.0, content.top() + 14.0), vec2(120.0, 32.0));
    if cards::icon_text_button(ui, p, fb, Id::new("fit-finish"), glyph::CHECK, "Finish", true) {
        finish(app);
        return;
    }
    let xb = Rect::from_min_size(pos2(fb.left() - 8.0 - 96.0, fb.top()), vec2(96.0, 32.0));
    if cards::button_at(ui, p, xb, Id::new("fit-cancel"), "Cancel", false, true) {
        app.fitness.cancel = true;
    }
    let rb = Rect::from_min_size(pos2(xb.left() - 8.0 - 120.0, fb.top()), vec2(120.0, 32.0));
    let rest = app.s.fitness.rest;
    let rl = if rest == 0 { "Rest off".to_string() } else { format!("Rest {}", mmss(rest as i64 * 1000)) };
    if cards::icon_text_button(ui, p, rb, Id::new("fit-rest"), glyph::TIMER, &rl, false) {
        let items = REST_CHOICES.iter().map(|&s| MenuItem::check(w::sid(format!("fit:rest:{s}")), if s == 0 { "No rest timer".to_string() } else { format!("{} between sets", mmss(s as i64 * 1000)) }, s == rest)).collect();
        app.open_menu(ui.ctx(), rb.left_bottom() + vec2(0.0, 4.0), items);
    }

    let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    sui.set_clip_rect(body.expand2(vec2(6.0, 0.0)));
    let wd = body.width();
    let mut act: Option<LiftAct> = None;
    egui::ScrollArea::vertical().id_salt("fit-workout").auto_shrink([false, false]).show(&mut sui, |ui| {
        let hist = app.s.fitness.history.clone();
        let Some(a) = app.s.fitness.active.as_mut() else { return };
        for (li, lift) in a.lifts.iter_mut().enumerate() {
            let h = 52.0 + 26.0 + lift.sets.len() as f32 * 42.0 + 44.0;
            let (r, _) = ui.allocate_exact_size(vec2(wd, h), Sense::hover());
            if let Some(x) = lift_block(ui, p, r, li, lift, previous(&hist, &lift.ex), lb) {
                act = Some(x);
            }
            ui.add_space(12.0);
        }
        if a.lifts.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(wd, 120.0), Sense::hover());
            ui.painter().text(pos2(r.center().x, r.top() + 50.0), Align2::CENTER_CENTER, "Add your first exercise", semi(16.0), p.text);
            ui.painter().text(pos2(r.center().x, r.top() + 76.0), Align2::CENTER_CENTER, "Check off each set as you do it; the rest timer starts on its own", font(13.0), p.text3);
        }
        let (r, _) = ui.allocate_exact_size(vec2(wd, 44.0), Sense::hover());
        let ab = Rect::from_center_size(r.center(), vec2(200.0, 36.0));
        if cards::icon_text_button(ui, p, ab, Id::new("fit-add-ex"), glyph::ADD, "Add exercise", false) {
            act = Some(LiftAct::AddExercise);
        }
        ui.add_space(80.0);
    });
    match act {
        Some(LiftAct::Done(li, si)) => {
            let now_done = app.s.fitness.active.as_mut().and_then(|a| a.lifts.get_mut(li)).and_then(|l| l.sets.get_mut(si)).map(|s| {
                s.done = !s.done;
                s.done
            });
            if now_done == Some(true) && app.s.fitness.rest > 0 {
                let len = app.s.fitness.rest as i64 * 1000;
                app.fitness.rest_end = crate::sys::now_ms() + len;
                app.fitness.rest_len = len;
                app.fitness.rest_rang = false;
            }
        }
        Some(LiftAct::AddSet(li)) => {
            if let Some(l) = app.s.fitness.active.as_mut().and_then(|a| a.lifts.get_mut(li)) {
                let s = l.sets.last().map(|s| Set { kg: s.kg, reps: s.reps, done: false }).unwrap_or_default();
                l.sets.push(s);
            }
        }
        Some(LiftAct::DelSet(li, si)) => {
            if let Some(l) = app.s.fitness.active.as_mut().and_then(|a| a.lifts.get_mut(li)) {
                if si < l.sets.len() {
                    l.sets.remove(si);
                }
            }
        }
        Some(LiftAct::Menu(li, pos)) => {
            let n = app.s.fitness.active.as_ref().map_or(0, |a| a.lifts.len());
            let mut items = Vec::new();
            if li > 0 {
                items.push(MenuItem::act(w::sid(format!("fit:lift:{li}:up")), "Move up", glyph::CHEVRON_UP));
            }
            if li + 1 < n {
                items.push(MenuItem::act(w::sid(format!("fit:lift:{li}:down")), "Move down", glyph::CHEVRON_DOWN));
            }
            if !items.is_empty() {
                items.push(MenuItem::Sep);
            }
            items.push(MenuItem::act(w::sid(format!("fit:lift:{li}:del")), "Remove exercise", glyph::DELETE));
            app.open_menu(ui.ctx(), pos, items);
        }
        Some(LiftAct::AddExercise) => app.fitness.picker = Some(Picker { query: String::new(), group: None, for_routine: false, focus: true }),
        None => {}
    }
}

enum LiftAct {
    Done(usize, usize),
    AddSet(usize),
    DelSet(usize, usize),
    Menu(usize, egui::Pos2),
    AddExercise,
}

fn lift_block(ui: &mut Ui, p: &Palette, r: Rect, li: usize, lift: &mut Lift, prev: Option<&Lift>, lb: bool) -> Option<LiftAct> {
    let mut act = None;
    panel(ui, p, r);
    let x = r.left() + 18.0;
    let tr = ui.painter().text(pos2(x, r.top() + 26.0), Align2::LEFT_CENTER, &lift.ex, semi(16.0), p.text);
    let grp = group_of(&lift.ex).map(|g| GROUPS[g]).unwrap_or("Your exercise");
    ui.painter().text(pos2(tr.right() + 10.0, r.top() + 27.0), Align2::LEFT_CENTER, grp, font(12.0), p.text3);
    let mb = Rect::from_center_size(pos2(r.right() - 26.0, r.top() + 26.0), vec2(32.0, 32.0));
    if cards::tool_button(ui, p, mb, Id::new("fit-lift-more").with(li), glyph::MORE, "") {
        act = Some(LiftAct::Menu(li, mb.left_bottom()));
    }
    // columns
    let bw = bodyweight(&lift.ex);
    let c_set = x + 12.0;
    let c_prev = x + 48.0;
    let c_w = r.left() + (r.width() * 0.42).max(210.0);
    let c_r = c_w + 112.0;
    let c_chk = r.right() - 70.0;
    let hy = r.top() + 62.0;
    for (cx, t) in [(c_set - 8.0, "SET"), (c_prev, "PREVIOUS"), (c_w, if bw { "+ WEIGHT" } else { unit(lb) }), (c_r, "REPS")] {
        ui.painter().text(pos2(cx, hy), Align2::LEFT_CENTER, t.to_uppercase(), semi(11.0), p.text3);
    }
    let prev_done: Vec<&Set> = prev.map(|l| l.sets.iter().filter(|s| s.done).collect()).unwrap_or_default();
    for (si, s) in lift.sets.iter_mut().enumerate() {
        let row = Rect::from_min_size(pos2(r.left() + 6.0, r.top() + 78.0 + si as f32 * 42.0), vec2(r.width() - 12.0, 38.0));
        let hovered = ui.rect_contains_pointer(row);
        if s.done {
            ui.painter().rect_filled(row, w::r(6), hue().gamma_multiply(if p.dark { 0.14 } else { 0.10 }));
        } else if hovered {
            ui.painter().rect_filled(row, w::r(6), p.hover.gamma_multiply(0.6));
        }
        ui.painter().text(pos2(c_set, row.center().y), Align2::CENTER_CENTER, (si + 1).to_string(), semi(13.0), p.text2);
        let pt = match prev_done.get(si) {
            Some(ps) if bw && ps.kg == 0.0 => format!("{} reps", ps.reps.round()),
            Some(ps) => format!("{} \u{00D7} {}", fmt_w(ps.kg, lb), ps.reps.round()),
            None => "\u{2013}".into(),
        };
        ui.painter().text(pos2(c_prev, row.center().y), Align2::LEFT_CENTER, pt, font(13.0), p.text3);
        let mut v = (to_disp(s.kg, lb) * 10.0).round() / 10.0;
        let wr = Rect::from_min_size(pos2(c_w - 2.0, row.top() + 3.0), vec2(96.0, 32.0));
        if w::num_box(ui, p, wr, Id::new("fit-w").with((li, si)), &mut v, 1, if bw { "BW" } else { "0" }) {
            s.kg = from_disp(v, lb);
        }
        let rr = Rect::from_min_size(pos2(c_r - 2.0, row.top() + 3.0), vec2(72.0, 32.0));
        w::num_box(ui, p, rr, Id::new("fit-r").with((li, si)), &mut s.reps, 0, "0");
        s.reps = s.reps.round();
        let cb = Rect::from_center_size(pos2(c_chk + 14.0, row.center().y), vec2(32.0, 32.0));
        let cresp = ui.interact(cb, Id::new("fit-done").with((li, si)), Sense::click()).on_hover_text(if s.done { "Not done" } else { "Done" });
        let c = cb.center();
        if s.done {
            ui.painter().circle_filled(c, 14.0, hue());
            ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon(13.0), Color32::WHITE);
        } else {
            ui.painter().circle_filled(c, 14.0, if cresp.hovered() { p.hover } else { p.control });
            ui.painter().circle_stroke(c, 14.0, Stroke::new(1.0, p.control_border));
            if cresp.hovered() {
                ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon(13.0), p.text3);
            }
        }
        if cresp.clicked() {
            act = Some(LiftAct::Done(li, si));
        }
        if hovered {
            let db = Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), vec2(28.0, 28.0));
            if cards::tool_button(ui, p, db, Id::new("fit-del-set").with((li, si)), glyph::DISMISS, "Remove this set") {
                act = Some(LiftAct::DelSet(li, si));
            }
        }
    }
    let ar = Rect::from_min_size(pos2(x - 6.0, r.bottom() - 42.0), vec2(110.0, 32.0));
    let resp = ui.interact(ar, Id::new("fit-add-set").with(li), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(ar, w::r(4), p.hover);
    }
    ui.painter().text(pos2(ar.left() + 16.0, ar.center().y), Align2::CENTER_CENTER, glyph::ADD, icon(11.0), hue());
    ui.painter().text(pos2(ar.left() + 30.0, ar.center().y), Align2::LEFT_CENTER, "Add set", semi(13.0), hue());
    if resp.clicked() {
        act = Some(LiftAct::AddSet(li));
    }
    act
}

/// The rest countdown, bottom center, after a set is checked off.
fn rest_pill(app: &mut App, ui: &mut Ui, p: &Palette, content: Rect) {
    if app.fitness.rest_end == 0 || app.s.fitness.active.is_none() {
        return;
    }
    let now = crate::sys::now_ms();
    let left = app.fitness.rest_end - now;
    let r = Rect::from_center_size(pos2(content.center().x, content.bottom() - 52.0), vec2(360.0, 56.0));
    let painter = ui.painter();
    for k in 1..=6 {
        painter.rect_filled(r.expand(k as f32).translate(vec2(0.0, k as f32)), w::r(28 + k), Color32::from_black_alpha(12));
    }
    painter.rect_filled(r, w::r(28), p.flyout);
    painter.rect_stroke(r, w::r(28), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
    let c = pos2(r.left() + 30.0, r.center().y);
    let frac = if app.fitness.rest_len > 0 { (left as f32 / app.fitness.rest_len as f32).clamp(0.0, 1.0) } else { 0.0 };
    cards::ring(painter, c, 16.0, 4.0, frac, p.control, hue());
    if left > 0 {
        painter.text(pos2(c.x + 28.0, r.center().y - 8.0), Align2::LEFT_CENTER, "Rest", font(12.0), p.text2);
        painter.text(pos2(c.x + 28.0, r.center().y + 9.0), Align2::LEFT_CENTER, mmss(left + 999), semi(18.0), p.text);
    } else {
        painter.text(pos2(c.x + 28.0, r.center().y), Align2::LEFT_CENTER, "Time for the next set", semi(15.0), hue());
    }
    let mut x = r.right() - 12.0;
    let mut clicked = None;
    for (label, delta) in [("Skip", 0i64), ("+15", 15_000), ("\u{2212}15", -15_000)] {
        if left <= 0 && delta != 0 {
            continue;
        }
        let bw = if label == "Skip" { 64.0 } else { 52.0 };
        let br = Rect::from_min_size(pos2(x - bw, r.center().y - 16.0), vec2(bw, 32.0));
        if cards::button_at(ui, p, br, Id::new("fit-rest-btn").with(label), label, false, true) {
            clicked = Some(delta);
        }
        x -= bw + 6.0;
    }
    match clicked {
        Some(0) => app.fitness.rest_end = 0,
        Some(d) => {
            app.fitness.rest_end = (app.fitness.rest_end + d).max(now + 1000);
            app.fitness.rest_len = (app.fitness.rest_len + d).max(1000);
        }
        None => {}
    }
}

// ---------------------------------------------------------------- dialogs

fn picker_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut pk) = app.fitness.picker.take() else { return };
    let custom = app.s.fitness.custom.clone();
    let mut chosen: Option<String> = None;
    let mut close = false;
    let title = if pk.for_routine { "Add to the routine" } else { "Add an exercise" };
    w::dialog(ui.ctx(), p, title, 540.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 492.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let sr = Rect::from_min_size(pos2(x0, r.top()), vec2(fw, 34.0));
        let resp = w::text_box_at(ui, p, sr, Id::new("fit-pick-q"), &mut pk.query, "Search, or type a new one");
        if pk.focus {
            resp.request_focus();
            pk.focus = false;
        }
        ui.add_space(10.0);
        // group chips
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let mut cx = x0;
        for (gi, g) in GROUPS.iter().enumerate() {
            let gl = ui.painter().layout_no_wrap(g.to_string(), font(12.0), p.text);
            let cr = Rect::from_min_size(pos2(cx, r.top()), vec2(gl.size().x + 20.0, 26.0));
            let cresp = ui.interact(cr, Id::new("fit-pick-g").with(gi), Sense::click());
            let on = pk.group == Some(gi);
            ui.painter().rect_filled(cr, w::r(13), if on { hue().gamma_multiply(0.22) } else if cresp.hovered() { p.hover } else { Color32::TRANSPARENT });
            ui.painter().rect_stroke(cr, w::r(13), Stroke::new(1.0, if on { hue() } else { p.control_border }), StrokeKind::Inside);
            ui.painter().text(cr.center(), Align2::CENTER_CENTER, *g, font(12.0), if on { p.text } else { p.text2 });
            if cresp.clicked() {
                pk.group = if on { None } else { Some(gi) };
            }
            cx = cr.right() + 6.0;
        }
        ui.add_space(10.0);
        // the list
        let q = pk.query.trim().to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        let hit = |name: &str| words.iter().all(|wd| name.to_lowercase().contains(wd));
        let mut rows: Vec<(String, String)> = custom.iter().filter(|c| pk.group.is_none() && hit(c)).map(|c| (c.clone(), "Yours".to_string())).collect();
        rows.extend(LIBRARY.iter().filter(|e| pk.group.is_none_or(|g| g == e.1) && hit(e.0)).map(|e| (e.0.to_string(), GROUPS[e.1].to_string())));
        let exact = rows.iter().any(|r| r.0.to_lowercase() == q);
        let (lr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 320.0), Sense::hover());
        let list_r = Rect::from_min_size(pos2(x0 - 4.0, lr.top()), vec2(fw + 8.0, 320.0));
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list_r));
        lui.set_clip_rect(list_r);
        egui::ScrollArea::vertical().id_salt("fit-pick-list").auto_shrink([false, false]).show(&mut lui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if !q.is_empty() && !exact {
                let label = format!("Add \u{201C}{}\u{201D} as a new exercise", pk.query.trim());
                let (r, resp) = ui.allocate_exact_size(vec2(fw, 40.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, w::r(5), p.hover);
                }
                ui.painter().text(pos2(r.left() + 14.0, r.center().y), Align2::CENTER_CENTER, glyph::ADD, icon(11.0), hue());
                ui.painter().text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, label, semi(13.0), hue());
                if resp.clicked() {
                    chosen = Some(pk.query.trim().to_string());
                }
            }
            for (name, grp) in &rows {
                let (r, resp) = ui.allocate_exact_size(vec2(fw, 40.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, w::r(5), p.hover);
                }
                ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, name, font(14.0), p.text);
                ui.painter().text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, grp, font(12.0), p.text3);
                if resp.clicked() {
                    chosen = Some(name.clone());
                }
            }
            if rows.is_empty() && q.is_empty() {
                ui.label("");
            }
        });
        ui.add_space(14.0);
        if w::dialog_buttons(ui, p, &[("Close", false)], true).is_some() {
            close = true;
        }
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if let Some(ex) = chosen {
        let known = LIBRARY.iter().any(|e| e.0 == ex) || app.s.fitness.custom.contains(&ex);
        if !known {
            app.s.fitness.custom.push(ex.clone());
        }
        if pk.for_routine {
            if let Some(f) = app.fitness.routine.as_mut() {
                f.r.exercises.push(ex);
            }
        } else {
            add_lift(app, &ex);
        }
        return;
    }
    if !close {
        app.fitness.picker = Some(pk);
    }
}

fn routine_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    if app.fitness.picker.is_some() {
        // the exercise picker sits on top of this one; keep it, draw it next frame
        if app.fitness.routine.is_some() {
            return;
        }
    }
    let Some(mut f) = app.fitness.routine.take() else { return };
    let editing = f.idx.is_some();
    let mut add = false;
    let mut out = None;
    let ok = !f.r.name.trim().is_empty() && !f.r.exercises.is_empty();
    w::dialog(ui.ctx(), p, if editing { "Edit routine" } else { "New routine" }, 520.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 472.0;
        let row = |ui: &mut Ui, h: f32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            Rect::from_min_size(pos2(x0, r.top()), vec2(fw, h))
        };
        let r = row(ui, 32.0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Name", font(13.0), p.text2);
        w::text_box_at(ui, p, Rect::from_min_max(pos2(r.left() + 84.0, r.top()), r.max), Id::new("fit-rt-name"), &mut f.r.name, "Push day, Legs, Upper A\u{2026}");
        ui.add_space(12.0);
        let r = row(ui, 32.0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Sets each", font(13.0), p.text2);
        let mut s = f.r.sets as f32;
        if w::stepper(ui, p, Rect::from_min_size(pos2(r.left() + 84.0, r.top()), vec2(124.0, 32.0)), Id::new("fit-rt-sets"), &mut s, 1.0, 1.0, 10.0, "") {
            f.r.sets = s as u32;
        }
        ui.painter().text(pos2(r.left() + 224.0, r.center().y), Align2::LEFT_CENTER, "Filled in from last time when you start it", font(12.0), p.text3);
        ui.add_space(14.0);
        let mut mv = None;
        let n = f.r.exercises.len();
        for (i, ex) in f.r.exercises.iter().enumerate() {
            let r = row(ui, 36.0);
            ui.painter().rect_filled(r, w::r(5), if p.dark { p.g(0x33) } else { p.g(0xF3) });
            ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, format!("{}.", i + 1), font(13.0), p.text3);
            ui.painter().text(pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, ex, font(14.0), p.text);
            let mut bx = r.right() - 4.0;
            for (g, tip, what) in [(glyph::DISMISS, "Remove", 2), (glyph::CHEVRON_DOWN, "Move down", 1), (glyph::CHEVRON_UP, "Move up", 0)] {
                let br = Rect::from_min_size(pos2(bx - 30.0, r.top() + 3.0), vec2(30.0, 30.0));
                bx -= 32.0;
                if (what == 0 && i == 0) || (what == 1 && i + 1 == n) {
                    continue;
                }
                if cards::tool_button(ui, p, br, Id::new("fit-rt-mv").with((i, what)), g, tip) {
                    mv = Some((i, what));
                }
            }
            ui.add_space(4.0);
        }
        match mv {
            Some((i, 0)) => f.r.exercises.swap(i, i - 1),
            Some((i, 1)) => f.r.exercises.swap(i, i + 1),
            Some((i, _)) => {
                f.r.exercises.remove(i);
            }
            None => {}
        }
        let r = row(ui, 36.0);
        if cards::icon_text_button(ui, p, Rect::from_min_size(r.min, vec2(170.0, 34.0)), Id::new("fit-rt-add"), glyph::ADD, "Add exercise", false) {
            add = true;
        }
        ui.add_space(14.0);
        out = if editing { w::dialog_buttons(ui, p, &[("Save", true), ("Delete", false), ("Cancel", false)], ok) } else { w::dialog_buttons(ui, p, &[("Save", true), ("Cancel", false)], ok).map(|i| if i == 1 { 2 } else { i }) };
    });
    if add {
        app.fitness.picker = Some(Picker { query: String::new(), group: None, for_routine: true, focus: true });
        app.fitness.routine = Some(f);
        return;
    }
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match out {
        Some(0) => {
            f.r.name = f.r.name.trim().to_string();
            match f.idx.and_then(|i| app.s.fitness.routines.get_mut(i)) {
                Some(slot) => *slot = f.r,
                None => app.s.fitness.routines.push(f.r),
            }
        }
        Some(1) => {
            if let Some(i) = f.idx.filter(|i| *i < app.s.fitness.routines.len()) {
                app.s.fitness.routines.remove(i);
            }
        }
        Some(_) => {}
        None if esc => {}
        None => app.fitness.routine = Some(f),
    }
}

fn open_cardio(app: &mut App) {
    let kg = body_kg(app).unwrap_or(70.0);
    let mut c = Cardio { kind: 0, mins: 30.0, km: 0.0, kcal: 0.0 };
    c.kcal = (CARDIO[0].1 * kg * c.mins / 60.0).round();
    app.fitness.cardio = Some(CardioForm { c, dist: 0.0, auto: true, yesterday: false });
}

fn cardio_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut f) = app.fitness.cardio.take() else { return };
    let lb = lbs(app);
    let kg = body_kg(app).unwrap_or(70.0);
    let easy = super::profile::age(app).map(super::profile::zone_text);
    let mut out = None;
    w::dialog(ui.ctx(), p, "Log cardio", 500.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let fw = 452.0;
        let row = |ui: &mut Ui, h: f32| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            Rect::from_min_size(pos2(x0, r.top()), vec2(fw, h))
        };
        let labels: Vec<&str> = CARDIO.iter().map(|c| c.0).collect();
        let r = row(ui, 32.0);
        if let Some(i) = cards::segmented(ui, p, r, Id::new("fit-c-kind"), &labels, f.c.kind) {
            f.c.kind = i;
        }
        ui.add_space(16.0);
        let field = |ui: &mut Ui, label: &str, v: &mut f32, unit_s: &str, id: &str, dec: usize| -> bool {
            let r = row(ui, 32.0);
            ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, font(13.0), p.text2);
            let br = Rect::from_min_size(pos2(r.left() + 110.0, r.top()), vec2(110.0, 32.0));
            let ch = w::num_box(ui, p, br, Id::new(id), v, dec, "0");
            ui.painter().text(pos2(br.right() + 10.0, r.center().y), Align2::LEFT_CENTER, unit_s, font(13.0), p.text2);
            ui.add_space(10.0);
            ch
        };
        let top = ui.cursor().top();
        field(ui, "Time", &mut f.c.mins, "min", "fit-c-min", 0);
        if let Some(z) = &easy {
            ui.painter().text(pos2(x0 + fw, top + 16.0), Align2::RIGHT_CENTER, format!("Easy pace {z}"), font(12.0), p.text3);
        }
        field(ui, "Distance", &mut f.dist, if lb { "mi (optional)" } else { "km (optional)" }, "fit-c-dist", 2);
        if f.auto {
            f.c.kcal = (CARDIO[f.c.kind].1 * kg * f.c.mins / 60.0).round();
        }
        if field(ui, "Calories", &mut f.c.kcal, if f.auto { "kcal, estimated" } else { "kcal" }, "fit-c-kcal", 0) {
            f.auto = false;
        }
        let r = row(ui, 32.0);
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "When", font(13.0), p.text2);
        if let Some(i) = cards::segmented(ui, p, Rect::from_min_size(pos2(r.left() + 110.0, r.top()), vec2(200.0, 32.0)), Id::new("fit-c-when"), &["Today", "Yesterday"], f.yesterday as usize) {
            f.yesterday = i == 1;
        }
        ui.add_space(16.0);
        out = w::dialog_buttons(ui, p, &[("Save", true), ("Cancel", false)], f.c.mins > 0.0);
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match out {
        Some(0) => {
            f.c.km = if lb { f.dist * 1.609_344 } else { f.dist };
            let end = crate::sys::now_ms() - if f.yesterday { 86_400_000 } else { 0 };
            let start = end - (f.c.mins * 60_000.0) as i64;
            let id = next_id(app);
            let name = CARDIO[f.c.kind].0.to_string();
            let wk = Workout { id, name, start, end, lifts: Vec::new(), cardio: Some(f.c) };
            let at = app.s.fitness.history.iter().position(|x| x.start > wk.start).unwrap_or(app.s.fitness.history.len());
            app.s.fitness.history.insert(at, wk);
            app.toast("Cardio logged");
        }
        Some(_) => {}
        None if esc => {}
        None => app.fitness.cardio = Some(f),
    }
}

fn open_weigh(app: &mut App) {
    let lb = lbs(app);
    let v = body_kg(app).map(|kg| (to_disp(kg, lb) * 10.0).round() / 10.0).unwrap_or(0.0);
    app.fitness.weigh = Some(v);
}

fn weigh_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(mut v) = app.fitness.weigh.take() else { return };
    let mut lb = lbs(app);
    let last = app.s.fitness.weights.last().cloned();
    let mut out = None;
    let mut flip = None;
    w::dialog(ui.ctx(), p, "Log your weight", 440.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let br = Rect::from_min_size(pos2(x0, r.top()), vec2(150.0, 44.0));
        let id = Id::new("fit-weigh-v");
        let mut s = w::fmt_num(v, 1);
        let resp = w::text_box_sized(ui, p, br, id, &mut s, "0", 22.0, 0.0);
        if resp.changed() {
            v = s.trim().replace(',', ".").parse().unwrap_or(0.0);
        }
        if !resp.has_focus() && ui.ctx().memory(|m| m.focused().is_none()) {
            resp.request_focus();
        }
        if let Some(i) = cards::segmented(ui, p, Rect::from_min_size(pos2(br.right() + 12.0, r.top() + 6.0), vec2(110.0, 32.0)), Id::new("fit-unit"), &["lb", "kg"], (!lb) as usize) {
            flip = Some(i == 0);
        }
        ui.add_space(10.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let note = match &last {
            Some(l) => format!("Last: {} {} on {}", fmt_w(l.kg, lb), unit(lb), l.day),
            None => "One a day; logging again today replaces it".to_string(),
        };
        ui.painter().text(pos2(x0, r.center().y), Align2::LEFT_CENTER, note, font(12.0), p.text3);
        ui.add_space(16.0);
        out = w::dialog_buttons(ui, p, &[("Save", true), ("Cancel", false)], v > 0.0);
    });
    if let Some(to_lbs) = flip {
        if to_lbs != lb {
            v = (to_disp(from_disp(v, lb), to_lbs) * 10.0).round() / 10.0;
            app.s.fitness.lbs = Some(to_lbs);
            lb = to_lbs;
        }
    }
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && v > 0.0;
    match out {
        Some(0) => log_weight(app, from_disp(v, lb)),
        None if enter => log_weight(app, from_disp(v, lb)),
        Some(_) => {}
        None if esc => {}
        None => app.fitness.weigh = Some(v),
    }
}

fn detail_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    let Some(id) = app.fitness.detail else { return };
    let Some(wk) = app.s.fitness.history.iter().find(|x| x.id == id).cloned() else {
        app.fitness.detail = None;
        return;
    };
    let lb = lbs(app);
    let mut out = None;
    let d = local_day(wk.start);
    w::dialog(ui.ctx(), p, &wk.name, 500.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let head = match &wk.cardio {
            Some(c) => format!("{} \u{00B7} {} min{} \u{00B7} {} kcal", d.format("%A, %B %-d"), c.mins.round(), if c.km > 0.0 { format!(" \u{00B7} {}", fmt_dist(c.km, lb)) } else { String::new() }, thousands(c.kcal)),
            None => format!("{} \u{00B7} {} min \u{00B7} {} {} lifted", d.format("%A, %B %-d"), minutes(&wk), thousands(to_disp(volume(&wk), lb)), unit(lb)),
        };
        ui.painter().text(pos2(x0, r.center().y), Align2::LEFT_CENTER, head, font(13.0), p.text2);
        ui.add_space(12.0);
        for l in &wk.lifts {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            ui.painter().text(pos2(x0, r.top() + 12.0), Align2::LEFT_CENTER, &l.ex, semi(14.0), p.text);
            let sets = l.sets.iter().map(|s| if bodyweight(&l.ex) && s.kg == 0.0 { format!("{}", s.reps.round()) } else { format!("{}\u{00D7}{}", fmt_w(s.kg, lb), s.reps.round()) }).collect::<Vec<_>>().join("   ");
            let clip = ui.painter().with_clip_rect(Rect::from_min_max(pos2(x0, r.top()), pos2(x0 + 452.0, r.bottom())));
            clip.text(pos2(x0, r.top() + 31.0), Align2::LEFT_CENTER, sets, font(13.0), p.text2);
        }
        ui.add_space(10.0);
        out = if wk.lifts.is_empty() { w::dialog_buttons(ui, p, &[("Close", true), ("Delete", false)], true).map(|i| [0, 2][i]) } else { w::dialog_buttons(ui, p, &[("Close", true), ("Save as routine", false), ("Delete", false)], true) };
    });
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match out {
        Some(0) => app.fitness.detail = None,
        Some(1) => {
            app.fitness.detail = None;
            let sets = wk.lifts.iter().map(|l| l.sets.len()).max().unwrap_or(3) as u32;
            app.fitness.routine = Some(RoutineForm { idx: None, r: Routine { name: wk.name.clone(), exercises: wk.lifts.iter().map(|l| l.ex.clone()).collect(), sets } });
        }
        Some(_) => {
            app.s.fitness.history.retain(|x| x.id != id);
            app.fitness.detail = None;
        }
        None if esc => app.fitness.detail = None,
        None => {}
    }
}

fn cancel_dialog(app: &mut App, ui: &mut Ui, p: &Palette) {
    if !app.fitness.cancel {
        return;
    }
    let mut out = None;
    w::dialog(ui.ctx(), p, "Throw this workout away?", 440.0, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let g = ui.painter().layout("Nothing from it is saved. To keep the sets you checked off, use Finish instead.".to_string(), font(14.0), p.text2, 392.0);
        ui.painter().galley(pos2(x0, r.top()), g, p.text2);
        ui.add_space(12.0);
        out = w::dialog_buttons(ui, p, &[("Throw away", true), ("Keep going", false)], true);
    });
    match out {
        Some(0) => {
            app.s.fitness.active = None;
            app.fitness.rest_end = 0;
            app.fitness.cancel = false;
        }
        Some(_) => app.fitness.cancel = false,
        None if ui.input(|i| i.key_pressed(egui::Key::Escape)) => app.fitness.cancel = false,
        None => {}
    }
}

// ---------------------------------------------------------------- demo

/// Made-up history for screenshots: ~4 months of push/pull/legs plus runs, weight drifting down.
pub fn seed_demo(app: &mut App) {
    let today = super::calendar::today();
    let f = &mut app.s.fitness;
    f.lbs = Some(true);
    f.history.clear();
    f.weights.clear();
    let mut id = 1;
    let mut rng = 0x2545_F491_u32;
    let mut rand = move || {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        rng
    };
    let plan = [("Push", 0usize), ("Pull", 1), ("Legs", 2)];
    let mut pi = 0;
    let start_day = today - Duration::days(120);
    for k in 0..=120i64 {
        let d = start_day + Duration::days(k);
        let wd = d.weekday().num_days_from_monday();
        let r = rand() % 100;
        let lift_day = matches!(wd, 0 | 2 | 4) && r < 85 || (wd == 5 && r < 30);
        let run_day = matches!(wd, 1 | 3 | 6) && r < 40;
        let prog = k as f32 / 120.0;
        if lift_day && d < today {
            let (name, ri) = plan[pi % 3];
            pi += 1;
            let rt = &default_routines()[ri];
            let base = |ex: &str| -> f32 {
                match ex {
                    "Bench press" => 165.0,
                    "Overhead press" => 95.0,
                    "Incline dumbbell press" => 55.0,
                    "Lateral raise" => 20.0,
                    "Tricep pushdown" => 50.0,
                    "Deadlift" => 255.0,
                    "Pull-up" => 0.0,
                    "Barbell row" => 135.0,
                    "Face pull" => 40.0,
                    "Barbell curl" => 65.0,
                    "Squat" => 205.0,
                    "Romanian deadlift" => 165.0,
                    "Leg press" => 270.0,
                    "Leg curl" => 80.0,
                    _ => 90.0,
                }
            };
            let lifts = rt.exercises.iter().map(|ex| {
                let lb = ((base(ex) * (1.0 + 0.12 * prog)) / 5.0).round() * 5.0;
                let reps = if ex == "Pull-up" { 8.0 } else { 8.0 - (rand() % 3) as f32 };
                Lift { ex: ex.clone(), sets: (0..3).map(|_| Set { kg: lb * KG_PER_LB, reps, done: true }).collect() }
            }).collect();
            let start = Local.from_local_datetime(&d.and_hms_opt(18, (rand() % 50) as u32, 0).unwrap()).earliest().map(|t| t.timestamp_millis()).unwrap_or(0);
            let mins = 48 + (rand() % 25) as i64;
            f.history.push(Workout { id, name: name.into(), start, end: start + mins * 60_000, lifts, cardio: None });
            id += 1;
        } else if run_day && d < today {
            let mins = 22.0 + (rand() % 18) as f32;
            let km = mins / 5.8;
            let start = Local.from_local_datetime(&d.and_hms_opt(7, 10, 0).unwrap()).earliest().map(|t| t.timestamp_millis()).unwrap_or(0);
            f.history.push(Workout { id, name: "Run".into(), start, end: start + (mins * 60_000.0) as i64, lifts: Vec::new(), cardio: Some(Cardio { kind: 0, mins, km, kcal: (9.8 * 84.0 * mins / 60.0).round() }) });
            id += 1;
        }
        if k % 3 == 0 || k == 120 {
            let lbv = 191.0 - 8.5 * prog + ((rand() % 20) as f32 - 10.0) * 0.08;
            f.weights.push(Weigh { day: day_key(d), kg: lbv * KG_PER_LB });
        }
    }
    // a run this morning
    let start = Local.from_local_datetime(&today.and_hms_opt(7, 5, 0).unwrap()).earliest().map(|t| t.timestamp_millis()).unwrap_or(0);
    f.history.push(Workout { id, name: "Run".into(), start, end: start + 31 * 60_000, lifts: Vec::new(), cardio: Some(Cardio { kind: 0, mins: 31.0, km: 5.2, kcal: 412.0 }) });
    f.next_id = id + 1;
}

pub fn demo(app: &mut App, tab: usize) {
    match tab {
        1 | 3 => {
            start_workout(app, Some(0));
            let now = crate::sys::now_ms();
            if let Some(a) = app.s.fitness.active.as_mut() {
                a.start = now - 34 * 60_000 - 12_000;
                for (i, l) in a.lifts.iter_mut().enumerate() {
                    for (j, s) in l.sets.iter_mut().enumerate() {
                        s.done = i < 1 || (i == 1 && j < 2);
                        if i == 0 {
                            s.kg += 5.0 * KG_PER_LB;
                        }
                    }
                }
            }
            app.fitness.rest_end = now + 72_000;
            app.fitness.rest_len = 90_000;
            if tab == 3 {
                app.fitness.picker = Some(Picker { query: String::new(), group: Some(0), for_routine: false, focus: false });
            }
        }
        2 => open_cardio(app),
        4 => {
            if let Some(r) = app.s.fitness.routines.first().cloned() {
                app.fitness.routine = Some(RoutineForm { idx: Some(0), r });
            }
        }
        5 => app.fitness.detail = app.s.fitness.history.iter().rev().find(|w| w.cardio.is_none()).map(|w| w.id),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(fmt_w(61.235, true), "135");
        assert_eq!(fmt_w(62.5, false), "62.5");
        assert_eq!(thousands(18450.3), "18,450");
        assert_eq!(thousands(999.0), "999");
        assert_eq!(thousands(1_000_000.0), "1,000,000");
        assert!((e1rm(100.0, 5.0) - 116.666).abs() < 0.01);
        assert_eq!(e1rm(100.0, 1.0), 100.0);
    }

    #[test]
    fn streaks_and_sets() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(); // a Wednesday
        let at = |d: NaiveDate| Local.from_local_datetime(&d.and_hms_opt(18, 0, 0).unwrap()).earliest().unwrap().timestamp_millis();
        let wk = |d: NaiveDate| Workout { start: at(d), end: at(d) + 3_600_000, ..Default::default() };
        // last week and the two before, nothing yet this week -> 3
        let h = vec![wk(today - Duration::days(17)), wk(today - Duration::days(10)), wk(today - Duration::days(3))];
        assert_eq!(week_streak(&h, today), 3);
        // a gap breaks it
        let h = vec![wk(today - Duration::days(23)), wk(today)];
        assert_eq!(week_streak(&h, today), 1);
        assert_eq!(week_streak(&[], today), 0);
        // new sets copy last time's checked sets, repeating the last one
        let prev = Lift { ex: "Squat".into(), sets: vec![Set { kg: 100.0, reps: 5.0, done: true }, Set { kg: 105.0, reps: 3.0, done: true }, Set { kg: 0.0, reps: 0.0, done: false }] };
        let s = sets_from(Some(&prev), 3);
        assert_eq!(s.iter().map(|s| (s.kg, s.reps, s.done)).collect::<Vec<_>>(), vec![(100.0, 5.0, false), (105.0, 3.0, false), (105.0, 3.0, false)]);
        assert_eq!(sets_from(None, 2).len(), 2);
    }
}
