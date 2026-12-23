//! Your profile: name, birthday, body, food, routine, units. One page to fill in; Fitness, Calories, Calendar,
//! Alarms, Weather, Home, setup and Ask AI all read it from here.
//! Weight itself lives in Fitness (it has a history), activity and aim in Calories' `Body`.

use super::calories::{self, Body, ACTIVITY, AIMS};
use super::fitness::{self, thousands};
use super::{alarms, calendar, cards, clock, weather, widgets as w};
use crate::app::{App, Page};
use crate::theme::{font, glyph, icon, light, semi, Palette};
use chrono::{Datelike, NaiveDate};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use serde::{Deserialize, Serialize};

pub const GLYPH: &str = "\u{E77B}";
pub const DIETS: [&str; 5] = ["Anything", "Pescatarian", "Vegetarian", "Vegan", "Keto"];
/// kcal in a kilogram of body weight, roughly
const KCAL_KG: f32 = 7700.0;
/// cm and kg that can be a person
const HEIGHTS: std::ops::RangeInclusive<f32> = 90.0..=250.0;
const WEIGHTS: std::ops::RangeInclusive<f32> = 20.0..=400.0;

pub fn hue() -> Color32 {
    Color32::from_rgb(0x4C, 0xC2, 0xA0)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// year, month, day
    pub birthday: Option<[i32; 3]>,
    pub male: Option<bool>,
    /// 0 = not filled in
    pub cm: f32,
    /// 0 = none
    pub goal_kg: f32,
    /// index into DIETS
    pub diet: usize,
    /// allergies and dislikes, as typed
    pub avoid: String,
    /// hour, minute
    pub wake: Option<[u32; 2]>,
    pub bed: Option<[u32; 2]>,
    /// workouts a week to aim for, 0 = none
    pub weekly: u32,
    /// calorie and water goals follow the profile; None = unless a goal was set by hand
    pub drive: Option<bool>,
    /// it was saved once
    pub filled: bool,
    /// "Not now" on the card that asks for it
    pub later: bool,
}

#[derive(Default)]
pub struct State {
    form: Option<Form>,
    /// the form as last saved
    was: Option<Form>,
    changed: f64,
    seen: Option<(NaiveDate, Option<[i32; 3]>, usize)>,
}

// ---------------------------------------------------------------- facts

pub fn years(b: [i32; 3], on: NaiveDate) -> i32 {
    on.year() - b[0] - ((on.month() as i32, on.day() as i32) < (b[1], b[2])) as i32
}

pub fn age(app: &App) -> Option<f32> {
    match app.s.profile.birthday {
        Some(b) => Some(years(b, calendar::today()) as f32),
        // the calorie calculator asked for an age before there were profiles
        None => app.s.calories.worked_out.then_some(app.s.calories.body.age),
    }
}

/// Body and weight, when enough is known to work out calories.
pub fn ready(app: &App) -> Option<(Body, f32)> {
    let s = &app.s.profile;
    let c = &app.s.calories.body;
    if s.cm <= 0.0 {
        return None;
    }
    Some((Body { male: s.male?, age: age(app)?, cm: s.cm, activity: c.activity, aim: c.aim }, fitness::body_kg(app)?))
}

/// Glasses (240 ml) a day: about 33 ml per kg, a fifth of which comes from food.
pub fn water(kg: f32) -> u32 {
    (kg * 33.0 * 0.8 / 240.0).round().clamp(6.0, 16.0) as u32
}

pub fn bmi(kg: f32, cm: f32) -> f32 {
    kg / (cm / 100.0).powi(2)
}

/// Easy to moderate cardio, 64-76% of the estimated top heart rate (220 - age).
pub fn zone(age: f32) -> (f32, f32) {
    let max = 220.0 - age;
    ((max * 0.64).round(), (max * 0.76).round())
}

pub fn zone_text(age: f32) -> String {
    let (a, z) = zone(age);
    format!("{a}\u{2013}{z} bpm")
}

/// Weeks to the goal weight at the pace the aim sets; None when it isn't heading there.
pub fn weeks(kg: f32, goal: f32, aim: usize) -> Option<f32> {
    let pace = AIMS[aim.min(2)].1 * 7.0 / KCAL_KG;
    let w = (goal - kg) / pace;
    (goal > 0.0 && w.is_finite() && w > 0.0).then_some(w)
}

/// Goals worked out from the profile follow it: called after a weigh-in, a birthday or an edit.
pub fn refresh(app: &mut App) {
    if !app.s.calories.worked_out {
        return;
    }
    if let Some((b, kg)) = ready(app) {
        app.s.calories.goal = calories::worked_out(&b, kg).2;
        app.s.calories.body = b;
    }
}

/// "March 14, 1997", "14 mar 1997", "1997-03-14", "3/14/1997". `month_first` settles 3/4/1997.
pub fn parse_birthday(text: &str, month_first: bool) -> Option<NaiveDate> {
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let t = text.to_lowercase();
    let mut month = None;
    let mut nums: Vec<(i32, usize)> = Vec::new();
    for tok in t.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()) {
        let digits: String = tok.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            if !matches!(&tok[digits.len()..], "" | "st" | "nd" | "rd" | "th") {
                return None;
            }
            nums.push((digits.parse().ok()?, digits.len()));
        } else if let Some(i) = M.iter().position(|m| tok.starts_with(m)) {
            month = Some(i as i32 + 1);
        } else if tok != "of" {
            return None;
        }
    }
    let yi = nums.iter().position(|n| n.1 == 4)?;
    let y = nums.remove(yi).0;
    let (m, d) = match (month, nums.as_slice()) {
        (Some(m), [d]) => (m, d.0),
        (None, [a, b]) if yi == 0 => (a.0, b.0),
        (None, [a, b]) if a.0 > 12 || (!month_first && b.0 <= 12) => (b.0, a.0),
        (None, [a, b]) => (a.0, b.0),
        _ => return None,
    };
    let date = NaiveDate::from_ymd_opt(y, m as u32, d as u32)?;
    (y >= 1900 && date <= calendar::today()).then_some(date)
}

/// Is it their birthday?
pub fn birthday_today(app: &App) -> bool {
    let t = calendar::today();
    app.s.profile.birthday.is_some_and(|b| (b[1], b[2]) == (t.month() as i32, t.day() as i32))
}

/// Every frame, does something when the day, the birthday or the calendar changed.
pub fn pump(app: &mut App) {
    if app.page != Page::Profile && app.setup.is_none() && app.profile.form.is_some() {
        close(app);
    }
    let key = (calendar::today(), app.s.profile.birthday, app.s.calendar.events.len());
    if app.profile.seen == Some(key) {
        return;
    }
    app.profile.seen = Some(key);
    // what the calorie calculator already knew
    let c = &app.s.calories;
    if c.worked_out && !app.s.profile.filled && app.s.profile.cm == 0.0 {
        app.s.profile.cm = c.body.cm;
        app.s.profile.male = Some(c.body.male);
    }
    if age(app).is_some_and(|a| a != app.s.calories.body.age) {
        refresh(app);
    }
    // on the calendar, unless it's already there
    app.calendar.birthday = app.s.profile.birthday.filter(|b| !app.s.calendar.events.iter().any(|e| e.yearly && e.ymd[1..] == b[1..] && e.title.to_lowercase().contains("birthday"))).map(calendar::own_birthday);
}

// ---------------------------------------------------------------- editing

/// What the page edits, as typed. `State` keeps the last saved copy beside it; only what differs is written back.
#[derive(Clone, PartialEq)]
struct Form {
    name: String,
    birthday: String,
    male: Option<bool>,
    lb: bool,
    fahrenheit: bool,
    h12: bool,
    cm: f32,
    feet: f32,
    inches: f32,
    /// in the units shown
    weight: f32,
    goal: f32,
    activity: usize,
    aim: usize,
    diet: usize,
    avoid: String,
    wake: String,
    bed: String,
    weekly: f32,
    /// work the calorie and water goals out from this
    drive: bool,
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn ymd(d: NaiveDate) -> [i32; 3] {
    [d.year(), d.month() as i32, d.day() as i32]
}

fn parse_time(t: &str, h12: bool, pm: bool) -> Option<[u32; 2]> {
    alarms::parse_when(t, h12, pm).time.map(|(h, m)| [h, m])
}

impl Form {
    fn of(app: &App) -> Form {
        let s = &app.s.profile;
        let b = &app.s.calories.body;
        let lb = fitness::lbs(app);
        let h12 = clock::h12(app);
        let time = |t: Option<[u32; 2]>| t.map_or(String::new(), |t| clock::hm(t[0], t[1], h12));
        let mut f = Form {
            name: app.s.user_name.clone(),
            birthday: s.birthday.and_then(|b| NaiveDate::from_ymd_opt(b[0], b[1] as u32, b[2] as u32)).map_or(String::new(), |d| d.format("%B %-d, %Y").to_string()),
            male: s.male,
            lb,
            fahrenheit: weather::fahrenheit(app),
            h12,
            cm: s.cm,
            feet: 0.0,
            inches: 0.0,
            weight: round1(fitness::to_disp(fitness::body_kg(app).unwrap_or(0.0), lb)),
            goal: round1(fitness::to_disp(s.goal_kg, lb)),
            activity: b.activity,
            aim: b.aim,
            diet: s.diet.min(DIETS.len() - 1),
            avoid: s.avoid.clone(),
            wake: time(s.wake),
            bed: time(s.bed),
            weekly: s.weekly as f32,
            drive: drives(app),
        };
        f.split_height();
        f
    }
    fn split_height(&mut self) {
        let inch = (self.cm / 2.54).round();
        self.feet = (inch / 12.0).floor();
        self.inches = inch % 12.0;
    }
    fn kg(&self) -> f32 {
        fitness::from_disp(self.weight, self.lb)
    }
    fn goal_kg(&self) -> f32 {
        fitness::from_disp(self.goal, self.lb)
    }
    fn body(&self) -> Option<Body> {
        let age = years(ymd(parse_birthday(&self.birthday, self.lb)?), calendar::today()) as f32;
        (HEIGHTS.contains(&self.cm) && WEIGHTS.contains(&self.kg())).then_some(Body { male: self.male?, age, cm: self.cm, activity: self.activity, aim: self.aim })
    }
    fn units(&mut self, lb: bool) {
        if lb != self.lb {
            let (a, b) = (self.kg(), self.goal_kg());
            self.lb = lb;
            self.weight = round1(fitness::to_disp(a, lb));
            self.goal = round1(fitness::to_disp(b, lb));
            self.split_height();
        }
    }
    /// Something is typed that can't be read yet; keep it on screen instead of putting the saved value back.
    fn unread(&self) -> bool {
        (!self.birthday.trim().is_empty() && parse_birthday(&self.birthday, self.lb).is_none())
            || (!self.wake.trim().is_empty() && parse_time(&self.wake, self.h12, false).is_none())
            || (!self.bed.trim().is_empty() && parse_time(&self.bed, self.h12, true).is_none())
            || (self.cm > 0.0 && !HEIGHTS.contains(&self.cm))
            || [self.kg(), self.goal_kg()].iter().any(|k| *k > 0.0 && !WEIGHTS.contains(k))
    }
    /// Writes what changed since `was`.
    fn save(&self, was: &Form, app: &mut App) {
        if self.name != was.name {
            app.s.user_name = self.name.trim().chars().take(40).collect();
        }
        let s = &mut app.s.profile;
        if self.birthday != was.birthday {
            match parse_birthday(&self.birthday, self.lb) {
                Some(d) => s.birthday = Some(ymd(d)),
                None if self.birthday.trim().is_empty() => s.birthday = None,
                None => {}
            }
        }
        for (now, old, slot, pm) in [(&self.wake, &was.wake, &mut s.wake, false), (&self.bed, &was.bed, &mut s.bed, true)] {
            if now != old {
                match parse_time(now, self.h12, pm) {
                    Some(t) => *slot = Some(t),
                    None if now.trim().is_empty() => *slot = None,
                    None => {}
                }
            }
        }
        s.male = self.male;
        if self.cm != was.cm && (self.cm == 0.0 || HEIGHTS.contains(&self.cm)) {
            s.cm = self.cm;
        }
        // switching units rounds the numbers; that isn't a change
        let goal = self.goal_kg();
        if (goal - was.goal_kg()).abs() > 0.06 && (goal == 0.0 || WEIGHTS.contains(&goal)) {
            s.goal_kg = goal;
        }
        s.diet = self.diet;
        s.avoid = self.avoid.trim().to_string();
        s.weekly = self.weekly as u32;
        s.filled = true;
        if self.drive != was.drive {
            s.drive = Some(self.drive);
        }
        if self.lb != was.lb {
            app.s.fitness.lbs = Some(self.lb);
        }
        if self.fahrenheit != was.fahrenheit {
            app.s.weather.fahrenheit = Some(self.fahrenheit);
        }
        if self.h12 != was.h12 {
            app.s.clock.h12 = Some(self.h12);
        }
        app.s.calories.body.activity = self.activity;
        app.s.calories.body.aim = self.aim;
        let kg = self.kg();
        let weighed = (kg - was.kg()).abs() > 0.06 && WEIGHTS.contains(&kg);
        if weighed {
            fitness::log_weight_on(app, calendar::today(), kg);
        }
        settle(app, weighed);
    }
}

/// Is the calorie goal meant to follow the profile? Not over a goal someone set by hand, unless they say so.
fn drives(app: &App) -> bool {
    app.s.profile.drive.unwrap_or(app.s.calories.worked_out || app.s.calories.goal == 2000.0)
}

/// Turns the worked-out goals on or off after an edit; a new weight (or the first time) also sets the water goal.
pub fn settle(app: &mut App, weighed: bool) {
    let was = app.s.calories.worked_out;
    let known = ready(app);
    app.s.calories.worked_out = drives(app) && known.is_some();
    if let (true, Some((_, kg))) = (app.s.calories.worked_out, known) {
        if weighed || !was {
            app.s.calories.water_goal = water(kg);
        }
        refresh(app);
    }
}

/// Opens the page.
pub fn open(app: &mut App) {
    app.calories.close_goal();
    app.set_page(Page::Profile);
}

/// The form for this frame: a fresh copy of what's saved unless something is being edited.
fn take(app: &mut App, ctx: &egui::Context) -> Form {
    let typing = ctx.memory(|m| m.focused().is_some());
    match app.profile.form.take() {
        Some(f) if typing || f != app.profile.was.clone().unwrap_or_else(|| f.clone()) || f.unread() => f,
        _ => {
            let f = Form::of(app);
            app.profile.was = Some(f.clone());
            f
        }
    }
}

/// Saves once a box is left, or after a second without a change while typing.
fn put(app: &mut App, ctx: &egui::Context, before: &Form, f: Form) {
    if f != *before {
        app.profile.changed = app.now;
    }
    let was = app.profile.was.clone().unwrap_or_else(|| f.clone());
    if f != was {
        let typing = ctx.memory(|m| m.focused().is_some());
        if !typing || app.now - app.profile.changed > 1.0 {
            f.save(&was, app);
            app.profile.was = Some(f.clone());
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(1050));
    }
    app.profile.form = Some(f);
}

/// Left the page with something still in a box.
fn close(app: &mut App) {
    if let (Some(f), Some(was)) = (app.profile.form.take(), app.profile.was.take()) {
        if f != was {
            f.save(&was, app);
        }
    }
}

// ---------------------------------------------------------------- sections

const ROW: f32 = 42.0;

fn sec_h(rows: usize) -> f32 {
    50.0 + rows as f32 * ROW
}

fn sec(ui: &Ui, p: &Palette, r: Rect, title: &str) {
    cards::panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 18.0, r.top() + 24.0), Align2::LEFT_CENTER, title, semi(14.0), p.text);
}

/// Row `i` of a section: draws its label, returns where its controls go.
fn row(ui: &Ui, p: &Palette, r: Rect, i: usize, label: &str) -> Rect {
    let y = r.top() + 46.0 + i as f32 * ROW;
    ui.painter().text(pos2(r.left() + 18.0, y + 16.0), Align2::LEFT_CENTER, label, font(13.0), p.text2);
    Rect::from_min_max(pos2(r.left() + 104.0, y), pos2(r.right() - 18.0, y + 32.0))
}

fn cut(r: Rect, x: f32, wd: f32) -> Rect {
    Rect::from_min_size(pos2(r.left() + x, r.top()), vec2(wd.min(r.width() - x), 32.0))
}

fn after(ui: &Ui, p: &Palette, r: Rect, t: &str) {
    ui.painter().text(pos2(r.right() + 7.0, r.center().y), Align2::LEFT_CENTER, t, font(13.0), p.text2);
}

fn you(f: &mut Form, ui: &mut Ui, p: &Palette, s: Rect) {
    sec(ui, p, s, "About you");
    let r = row(ui, p, s, 0, "Birthday");
    let br = cut(r, 0.0, 170.0);
    w::text_box_at(ui, p, br, Id::new("prof-bday"), &mut f.birthday, "March 14, 1997");
    let (say, col) = match parse_birthday(&f.birthday, f.lb) {
        Some(d) => (format!("{}, {} years old", d.format("%b %-d"), years(ymd(d), calendar::today())), p.text2),
        None if f.birthday.trim().is_empty() => (String::new(), p.text2),
        None => ("Day, month and year".into(), p.text3),
    };
    ui.painter().text(pos2(br.right() + 12.0, br.center().y), Align2::LEFT_CENTER, say, font(12.0), col);
    let r = row(ui, p, s, 1, "Sex");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 170.0), Id::new("prof-sex"), &["Male", "Female"], f.male.map_or(9, |m| !m as usize)) {
        f.male = Some(i == 0);
    }
}

fn body(f: &mut Form, ui: &mut Ui, p: &Palette, s: Rect) {
    sec(ui, p, s, "Body");
    let r = row(ui, p, s, 0, "Height");
    if f.lb {
        let a = cut(r, 0.0, 52.0);
        let mut ch = w::num_box(ui, p, a, Id::new("prof-ft"), &mut f.feet, 0, "5");
        after(ui, p, a, "ft");
        let b = cut(r, 82.0, 52.0);
        // 0 inches shows as an empty box
        ch |= w::num_box(ui, p, b, Id::new("prof-in"), &mut f.inches, 0, if f.feet > 0.0 { "0" } else { "10" });
        after(ui, p, b, "in");
        if ch {
            f.cm = (f.feet * 12.0 + f.inches) * 2.54;
        }
    } else {
        let a = cut(r, 0.0, 74.0);
        w::num_box(ui, p, a, Id::new("prof-cm"), &mut f.cm, 0, "175");
        after(ui, p, a, "cm");
    }
    let r = row(ui, p, s, 1, "Weight");
    let a = cut(r, 0.0, 74.0);
    let mut moved = w::num_box(ui, p, a, Id::new("prof-kg"), &mut f.weight, 1, if f.lb { "170" } else { "77" });
    after(ui, p, a, fitness::unit(f.lb));
    let gx = (r.width() - 98.0).min(190.0);
    ui.painter().text(pos2(r.left() + gx - 10.0, r.center().y), Align2::RIGHT_CENTER, "Goal", font(13.0), p.text2);
    let b = cut(r, gx, 74.0);
    moved |= w::num_box(ui, p, b, Id::new("prof-goal"), &mut f.goal, 1, "None");
    after(ui, p, b, fitness::unit(f.lb));
    if moved && f.goal > 0.0 && f.weight > 0.0 {
        // the aim follows the goal weight
        let d = f.goal_kg() - f.kg();
        f.aim = if d < -0.5 { 0 } else if d > 0.5 { 2 } else { 1 };
    }
    let r = row(ui, p, s, 2, "Aim");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 250.0), Id::new("prof-aim"), &["Lose", "Maintain", "Gain"], f.aim) {
        f.aim = i;
    }
    let r = row(ui, p, s, 3, "Activity");
    let names: Vec<&str> = ACTIVITY.iter().map(|a| a.0).collect();
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 400.0), Id::new("prof-act"), &names, f.activity) {
        f.activity = i;
    }
}

fn food(f: &mut Form, ui: &mut Ui, p: &Palette, s: Rect) {
    sec(ui, p, s, "Food");
    let r = row(ui, p, s, 0, "Diet");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 400.0), Id::new("prof-diet"), &DIETS, f.diet) {
        f.diet = i;
    }
    let r = row(ui, p, s, 1, "Avoid");
    w::text_box_at(ui, p, cut(r, 0.0, 400.0), Id::new("prof-avoid"), &mut f.avoid, "Allergies, foods you don't eat");
}

fn units(f: &mut Form, ui: &mut Ui, p: &Palette, s: Rect) {
    sec(ui, p, s, "Units");
    let r = row(ui, p, s, 0, "Body, lifts");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 170.0), Id::new("prof-units"), &["ft, lb", "cm, kg"], !f.lb as usize) {
        f.units(i == 0);
    }
    let r = row(ui, p, s, 1, "Weather");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 170.0), Id::new("prof-temp"), &["\u{00B0}F", "\u{00B0}C"], !f.fahrenheit as usize) {
        f.fahrenheit = i == 0;
    }
    let r = row(ui, p, s, 2, "Clock");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 170.0), Id::new("prof-clock"), &["12-hour", "24-hour"], !f.h12 as usize) {
        let (wake, bed) = (parse_time(&f.wake, f.h12, false), parse_time(&f.bed, f.h12, true));
        f.h12 = i == 0;
        for (t, s) in [(wake, &mut f.wake), (bed, &mut f.bed)] {
            if let Some(t) = t {
                *s = clock::hm(t[0], t[1], f.h12);
            }
        }
    }
}

/// True when the wake-up alarm button was clicked.
fn routine(f: &mut Form, ui: &mut Ui, p: &Palette, s: Rect, has_alarm: bool) -> bool {
    sec(ui, p, s, "Your day");
    let (hw, hb) = if f.h12 { ("7 am", "11 pm") } else { ("7:00", "23:00") };
    let r = row(ui, p, s, 0, "Wake up");
    let a = cut(r, 0.0, 96.0);
    w::text_box_at(ui, p, a, Id::new("prof-wake"), &mut f.wake, hw);
    let wake = parse_time(&f.wake, f.h12, false);
    let mut add = false;
    if wake.is_some() && !has_alarm {
        add = cards::button_at(ui, p, cut(r, 106.0, 110.0), Id::new("prof-alarm"), "Add alarm", false, true);
    }
    let r = row(ui, p, s, 1, "Bedtime");
    let a = cut(r, 0.0, 96.0);
    w::text_box_at(ui, p, a, Id::new("prof-bed"), &mut f.bed, hb);
    if let (Some(u), Some(b)) = (wake, parse_time(&f.bed, f.h12, true)) {
        ui.painter().text(pos2(a.right() + 12.0, a.center().y), Align2::LEFT_CENTER, format!("{} of sleep", span(asleep(b, u))), font(12.0), p.text2);
    }
    let r = row(ui, p, s, 2, "Workouts");
    let a = cut(r, 0.0, 130.0);
    w::stepper(ui, p, a, Id::new("prof-week"), &mut f.weekly, 1.0, 0.0, 14.0, "");
    ui.painter().text(pos2(a.right() + 12.0, a.center().y), Align2::LEFT_CENTER, "a week", font(12.0), p.text2);
    add
}

fn asleep(bed: [u32; 2], wake: [u32; 2]) -> u32 {
    (wake[0] * 60 + wake[1] + 1440 - bed[0] * 60 - bed[1]) % 1440
}

fn span(min: u32) -> String {
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// "Bed in 40 min", in the last hour before it.
pub fn bed_soon(app: &App) -> Option<String> {
    let b = app.s.profile.bed?;
    let t = chrono::Local::now();
    let left = asleep([chrono::Timelike::hour(&t), chrono::Timelike::minute(&t)], b);
    (1..=60).contains(&left).then(|| format!("Bed in {}", span(left)))
}

fn results(f: &mut Form, ui: &mut Ui, p: &Palette, r: Rect) {
    cards::panel(ui, p, r);
    ui.painter().rect_filled(r, w::r(8), calories::hue().gamma_multiply(if p.dark { 0.08 } else { 0.10 }));
    let x = r.left() + 18.0;
    let body = f.body();
    let kg = f.kg();
    let dash = || "\u{2013}".to_string();
    ui.painter().text(pos2(x, r.top() + 24.0), Align2::LEFT_CENTER, "Worked out for you", semi(14.0), p.text);
    let (big, note) = match &body {
        Some(b) => {
            let (_, m, g) = calories::worked_out(b, kg);
            (thousands(g), format!("{} keeps your weight", thousands(m)))
        }
        None => (dash(), "Needs birthday, sex, height and weight".into()),
    };
    let g = ui.painter().text(pos2(x, r.top() + 58.0), Align2::LEFT_CENTER, big, light(34.0), p.text);
    ui.painter().text(pos2(g.right() + 7.0, r.top() + 65.0), Align2::LEFT_CENTER, "kcal a day", font(12.0), p.text2);
    ui.painter().text(pos2(x, r.top() + 88.0), Align2::LEFT_CENTER, note, font(12.0), p.text2);
    let mut y = r.top() + 116.0;
    let mut line = |label: &str, v: String| {
        ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, label, font(12.0), p.text2);
        ui.painter().text(pos2(r.right() - 18.0, y), Align2::RIGHT_CENTER, v, semi(13.0), p.text);
        y += 24.0;
    };
    line("Water", body.as_ref().map_or_else(dash, |_| format!("{} glasses", water(kg))));
    line("Easy cardio", body.as_ref().map_or_else(dash, |b| zone_text(b.age)));
    if body.as_ref().is_none_or(|b| b.age >= 20.0) {
        line("BMI", body.as_ref().map_or_else(dash, |b| format!("{:.1}", bmi(kg, b.cm))));
        line("Healthy range", body.as_ref().map_or_else(dash, |b| {
            let at = |v: f32| fitness::to_disp(v * (b.cm / 100.0).powi(2), f.lb).round();
            format!("{}\u{2013}{} {}", at(18.5), at(24.9), fitness::unit(f.lb))
        }));
    }
    let say = body.as_ref().and_then(|b| {
        if b.age < 18.0 && b.aim == 0 {
            return Some("Under 18, the goal doesn't go below what keeps your weight.".to_string());
        }
        if b.age >= 20.0 && f.goal > 0.0 && bmi(f.goal_kg(), b.cm) < 18.5 {
            return Some("That goal weight is under the healthy range for your height.".to_string());
        }
        weeks(kg, f.goal_kg(), f.aim).map(|n| if n < 1.5 { "About a week to your goal weight.".into() } else { format!("About {} weeks to your goal weight.", n.round()) })
    });
    let say = say.unwrap_or_else(|| "Estimates, not medical advice.".into());
    let g = ui.painter().layout(say, font(12.0), p.text2, r.width() - 36.0);
    ui.painter().galley(pos2(x, y - 5.0), g, p.text2);
    let tr = Rect::from_min_size(pos2(x, r.bottom() - 42.0), vec2(40.0, 32.0));
    w::toggle(ui, p, tr, Id::new("prof-drive"), &mut f.drive);
    ui.painter().text(pos2(tr.right() + 10.0, tr.center().y), Align2::LEFT_CENTER, "Use as my daily goals", font(13.0), p.text);
}

// ---------------------------------------------------------------- the page

/// Your initial in a circle (a person before there's a name).
pub fn avatar(painter: &egui::Painter, p: &Palette, c: egui::Pos2, r: f32, name: &str) {
    painter.circle_filled(c, r, p.accent);
    match name.trim().chars().next() {
        Some(ch) => painter.text(c, Align2::CENTER_CENTER, ch.to_uppercase().to_string(), semi(r * 1.05), p.on_accent),
        None => painter.text(c, Align2::CENTER_CENTER, GLYPH, icon(r), p.on_accent),
    };
}

/// Where the profile shows up: page (None = Ask AI), title, what it does there now.
fn uses(app: &App) -> Vec<(Option<Page>, &'static str, String)> {
    let s = &app.s.profile;
    let t = calendar::today();
    let mut v = Vec::new();
    v.push((Some(Page::Fitness), "Fitness", fitness::tile_line(app)));
    v.push((Some(Page::Calories), "Calories", format!("{} kcal, {} glasses a day", thousands(app.s.calories.goal), app.s.calories.water_goal)));
    v.push((Some(Page::Calendar), "Calendar", match s.birthday {
        Some(b) => match (0..=1461).find(|i| calendar::own_birthday(b).on(t + chrono::Duration::days(*i))) {
            Some(0) => "Happy birthday!".into(),
            Some(1) => "Your birthday is tomorrow".into(),
            Some(n) => format!("Your birthday is in {n} days"),
            None => String::new(),
        },
        None => "Shows your birthday".into(),
    }));
    v.push((Some(Page::Alarms), "Alarms", match s.wake {
        Some(k) => format!("New alarms start at {}", clock::hm(k[0], k[1], clock::h12(app))),
        None => "New alarms start at your wake-up time".into(),
    }));
    v.push((Some(Page::Home), "Home", if app.s.user_name.trim().is_empty() { "Greets you by name".into() } else { format!("Greets you as {}", app.s.user_name.trim()) }));
    let knows = if s.avoid.is_empty() { "Reads your diet and goals when you ask".into() } else { format!("Knows you avoid {}", s.avoid.to_lowercase()) };
    v.push((None, "Ask AI", knows));
    v
}

const USES_H: f32 = 50.0 + 6.0 * 44.0 + 6.0;
const RESULTS_H: f32 = 292.0;

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let ctx = ui.ctx().clone();
    let mut f = take(app, &ctx);
    let before = f.clone();
    let mut go = None;
    let mut add_alarm = false;
    cards::page(app, ui, content, "Profile", |app, ui, wd| {
        let p = &app.pal.clone();
        hero(&mut f, ui, p, wd);
        ui.add_space(12.0);
        let has_alarm = app.s.profile.wake.is_some_and(|k| app.s.alarms.list.iter().any(|a| [a.hour, a.minute] == k));
        let gap = 12.0;
        let wide = wd >= 760.0;
        let left = [sec_h(2), sec_h(4), sec_h(2), sec_h(3)];
        let right = [RESULTS_H, sec_h(3), USES_H];
        let sum = |v: &[f32]| v.iter().sum::<f32>() + gap * (v.len() as f32 - 1.0);
        let h = if wide { sum(&left).max(sum(&right)) } else { sum(&left) + gap + sum(&right) };
        let (area, _) = ui.allocate_exact_size(vec2(wd, h), Sense::hover());
        let lw = if wide { ((wd - gap) * 0.57).floor() } else { wd };
        let mut y = area.top();
        let mut next = |x: f32, wdt: f32, h: f32, y: &mut f32| {
            let r = Rect::from_min_size(pos2(x, *y), vec2(wdt, h));
            *y += h + gap;
            r
        };
        you(&mut f, ui, p, next(area.left(), lw, left[0], &mut y));
        body(&mut f, ui, p, next(area.left(), lw, left[1], &mut y));
        food(&mut f, ui, p, next(area.left(), lw, left[2], &mut y));
        units(&mut f, ui, p, next(area.left(), lw, left[3], &mut y));
        let (rx, rw) = if wide { (area.left() + lw + gap, wd - lw - gap) } else { (area.left(), wd) };
        if wide {
            y = area.top();
        }
        results(&mut f, ui, p, next(rx, rw, right[0], &mut y));
        add_alarm = routine(&mut f, ui, p, next(rx, rw, right[1], &mut y), has_alarm);
        let r = next(rx, rw, right[2], &mut y);
        sec(ui, p, r, "Where it's used");
        for (i, (pg, title, say)) in uses(app).into_iter().enumerate() {
            let rr = Rect::from_min_size(pos2(r.left() + 8.0, r.top() + 46.0 + i as f32 * 44.0), vec2(r.width() - 16.0, 42.0));
            let resp = ui.interact(rr, Id::new("prof-use").with(i), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rr, w::r(6), p.hover);
            }
            let c = pos2(rr.left() + 24.0, rr.center().y);
            match pg {
                Some(pg) => cards::badge(ui.painter(), c, 14.0, pg.glyph(), pg.hue()),
                None => super::ask::sparkle(ui.painter(), c, 8.0, p.accent),
            }
            ui.painter().text(pos2(rr.left() + 48.0, rr.center().y - 9.0), Align2::LEFT_CENTER, title, semi(13.0), p.text);
            super::setup::elided(ui, pos2(rr.left() + 48.0, rr.center().y + 9.0), &say, font(12.0), p.text2, rr.width() - 60.0);
            if resp.clicked() {
                go = Some(pg);
            }
        }
        let (r, _) = ui.allocate_exact_size(vec2(wd, 34.0), Sense::hover());
        ui.painter().text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, "Everything is optional, saves by itself and stays on this PC. Ask AI sends what it reads to the AI you picked.", font(12.0), p.text3);
    });
    put(app, &ctx, &before, f);
    if add_alarm {
        close(app);
        if let Some(k) = app.s.profile.wake {
            match alarms::set_from_words(app, None, Some(&format!("{} every weekday", clock::hm(k[0], k[1], true))), None, Some("Wake up"), None, None) {
                Ok(_) => app.toast(format!("Alarm {} every weekday", clock::hm(k[0], k[1], clock::h12(app)))),
                Err(e) => app.toast(e),
            }
        }
    }
    match go {
        Some(Some(pg)) => app.set_page(pg),
        Some(None) => super::ask::open(app),
        None => {}
    }
}

fn hero(f: &mut Form, ui: &mut Ui, p: &Palette, wd: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(wd, 104.0), Sense::hover());
    cards::panel(ui, p, r);
    avatar(ui.painter(), p, pos2(r.left() + 56.0, r.center().y), 34.0, &f.name);
    let x = r.left() + 108.0;
    let nr = Rect::from_min_size(pos2(x, r.top() + 20.0), vec2(260.0f32.min(r.right() - 18.0 - x), 34.0));
    w::text_box_at(ui, p, nr, Id::new("prof-name"), &mut f.name, "What should KainzTools call you?");
    let have = [!f.name.trim().is_empty(), parse_birthday(&f.birthday, f.lb).is_some(), f.male.is_some(), f.cm > 0.0, f.weight > 0.0, !f.wake.is_empty(), !f.bed.is_empty(), f.weekly > 0.0];
    let n = have.iter().filter(|b| **b).count();
    let full = n == have.len();
    let sub = if full { "All filled in".to_string() } else { format!("{n} of {} filled in", have.len()) };
    ui.painter().text(pos2(x + 2.0, r.top() + 74.0), Align2::LEFT_CENTER, sub, font(12.0), p.text2);
    if r.width() > 560.0 {
        let c = pos2(r.right() - 52.0, r.center().y);
        cards::ring(ui.painter(), c, 26.0, 5.0, n as f32 / have.len() as f32, p.control_border, hue());
        if full {
            ui.painter().text(c, Align2::CENTER_CENTER, glyph::CHECK, icon(16.0), hue());
        } else {
            ui.painter().text(c, Align2::CENTER_CENTER, format!("{}%", (n * 100) / have.len()), semi(12.0), p.text);
        }
    }
}

/// The "About you" step of the first-run setup.
pub fn setup_step(app: &mut App, ui: &mut Ui, wd: f32) {
    let ctx = ui.ctx().clone();
    let p = &app.pal.clone();
    let mut f = take(app, &ctx);
    let before = f.clone();
    let gap = 12.0;
    let two = wd >= 700.0;
    let h = if two { sec_h(2) + sec_h(4) + gap } else { sec_h(2) + sec_h(4) + 2.0 * sec_h(3) + 3.0 * gap };
    let (a, _) = ui.allocate_exact_size(vec2(wd, h), Sense::hover());
    let lw = if two { ((wd - gap) * 0.57).floor() } else { wd };
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(a.left() + x, a.top() + y), vec2(w, h));
    you(&mut f, ui, p, at(0.0, 0.0, lw, sec_h(2)));
    body(&mut f, ui, p, at(0.0, sec_h(2) + gap, lw, sec_h(4)));
    let (x, y, w2) = if two { (lw + gap, 0.0, wd - lw - gap) } else { (0.0, sec_h(2) + sec_h(4) + 2.0 * gap, wd) };
    units(&mut f, ui, p, at(x, y, w2, sec_h(3)));
    routine(&mut f, ui, p, at(x, y + sec_h(3) + gap, w2, sec_h(3)), true);
    put(app, &ctx, &before, f);
}

/// The card that asks for it, on Calories and Fitness until it's filled in or waved off.
pub fn ask(app: &mut App, ui: &mut Ui, p: &Palette, wd: f32, why: &str) {
    if app.s.profile.filled || app.s.profile.later {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(wd, 64.0), Sense::hover());
    cards::panel(ui, p, r);
    cards::badge(ui.painter(), pos2(r.left() + 34.0, r.center().y), 17.0, GLYPH, hue());
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 240.0, r.bottom())));
    clip.text(pos2(r.left() + 64.0, r.center().y - 9.0), Align2::LEFT_CENTER, "Set up your profile", semi(14.0), p.text);
    clip.text(pos2(r.left() + 64.0, r.center().y + 11.0), Align2::LEFT_CENTER, why, font(12.0), p.text2);
    let nb = Rect::from_min_size(pos2(r.right() - 16.0 - 86.0, r.center().y - 16.0), vec2(86.0, 32.0));
    if cards::button_at(ui, p, nb, Id::new("prof-later"), "Not now", false, true) {
        app.s.profile.later = true;
    }
    if cards::button_at(ui, p, nb.translate(vec2(-94.0, 0.0)), Id::new("prof-start"), "Fill it in", true, true) {
        open(app);
    }
    ui.add_space(12.0);
}

/// One line about you, for Settings and the goal dialog.
pub fn line(app: &App) -> String {
    let lb = fitness::lbs(app);
    let mut v = Vec::new();
    if let Some(a) = age(app) {
        v.push(format!("{a} years old"));
    }
    let cm = app.s.profile.cm;
    if cm > 0.0 {
        let i = (cm / 2.54).round();
        v.push(if lb { format!("{} ft {} in", (i / 12.0).floor(), i % 12.0) } else { format!("{} cm", cm.round()) });
    }
    if let Some(kg) = fitness::body_kg(app) {
        v.push(format!("{} {}", fitness::fmt_w(kg, lb), fitness::unit(lb)));
    }
    v.join(" \u{00B7} ")
}

pub fn demo(app: &mut App) {
    app.s.profile = Saved { birthday: Some([1997, 3, 14]), male: Some(true), cm: 180.0, goal_kg: 79.4, diet: 0, avoid: "Peanuts".into(), wake: Some([7, 0]), bed: Some([23, 0]), weekly: 4, drive: None, filled: true, later: false };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_save_only_what_changed() {
        let cli = crate::app::Cli { shot: Some(String::new()), ..Default::default() };
        let mut a = App::new(&egui::Context::default(), Default::default(), cli);
        a.s.fitness.lbs = Some(false);
        a.s.clock.h12 = Some(true);
        fitness::log_weight_on(&mut a, calendar::today() - chrono::Duration::days(9), 80.0);
        let was = Form::of(&a);
        let mut f = was.clone();
        // switching to pounds and back is not a weigh-in
        f.units(true);
        f.save(&was, &mut a);
        assert_eq!((a.s.fitness.weights.len(), a.s.fitness.lbs), (1, Some(true)));
        let was = Form::of(&a);
        let mut f = was.clone();
        f.birthday = "1990-01-01".into();
        f.male = Some(true);
        f.cm = 180.0;
        f.wake = "6:30".into();
        f.bed = "11".into();
        f.save(&was, &mut a);
        assert_eq!((a.s.profile.wake, a.s.profile.bed), (Some([6, 30]), Some([23, 0])));
        assert!(a.s.calories.worked_out && a.s.calories.goal != 2000.0);
        // half-typed values don't wipe what was there
        let was = Form::of(&a);
        let mut f = was.clone();
        f.birthday = "march".into();
        f.weight = 1.0;
        assert!(f.unread());
        f.save(&was, &mut a);
        assert_eq!((a.s.profile.birthday, a.s.fitness.weights.len()), (Some([1990, 1, 1]), 1));
        // a goal set by hand stays
        a.s.profile.drive = None;
        a.s.calories.worked_out = false;
        a.s.calories.goal = 1800.0;
        settle(&mut a, true);
        assert_eq!((a.s.calories.goal, a.s.calories.worked_out), (1800.0, false));
    }

    #[test]
    fn birthdays() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d);
        for t in ["March 14, 1997", "14 mar 1997", "1997-03-14", "3/14/1997", "14/3/1997", "14.03.1997", "14th of March 1997", "mar 14th 1997"] {
            assert_eq!(parse_birthday(t, true), d(1997, 3, 14), "{t}");
        }
        assert_eq!(parse_birthday("3/4/1997", true), d(1997, 3, 4));
        assert_eq!(parse_birthday("3/4/1997", false), d(1997, 4, 3));
        assert_eq!(parse_birthday("3/14/1997", false), d(1997, 3, 14));
        for t in ["", "1997", "3/14", "3/14/97", "feb 30 1997", "1/1/2999", "13/13/1997"] {
            assert_eq!(parse_birthday(t, true), None, "{t}");
        }
        let on = d(2026, 3, 13).unwrap();
        assert_eq!(years([1997, 3, 14], on), 28);
        assert_eq!(years([1997, 3, 14], on.succ_opt().unwrap()), 29);
    }

    #[test]
    fn numbers() {
        assert_eq!((asleep([23, 0], [7, 0]), asleep([0, 30], [8, 0])), (480, 450));
        assert_eq!((span(480), span(450), span(40)), ("8 h".into(), "7 h 30 min".into(), "40 min".into()));
        assert_eq!(water(80.0), 9);
        assert!((bmi(80.0, 180.0) - 24.69).abs() < 0.01);
        assert_eq!(zone(30.0), (122.0, 144.0));
        // 5 kg at 500 kcal a day is 11 weeks; not when the aim points the other way
        assert_eq!(weeks(85.0, 80.0, 0).map(f32::round), Some(11.0));
        assert_eq!((weeks(85.0, 80.0, 2), weeks(85.0, 80.0, 1), weeks(85.0, 0.0, 0)), (None, None, None));
        // no deficit for teenagers
        let b = Body { male: true, age: 16.0, cm: 175.0, activity: 1, aim: 0 };
        let (_, m, g) = calories::worked_out(&b, 65.0);
        assert!((g - m).abs() <= 5.0);
    }
}
