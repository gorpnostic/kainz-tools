//! Your profile: birthday, sex, height, weight, goal weight, activity, how you eat. One place to fill it in; the
//! calorie and water goals, Fitness, the calendar, the Home greeting and Ask AI all read it from here.
//! Weight itself lives in Fitness (it has a history), activity and aim in Calories' `Body`.

use super::calories::{self, Body, ACTIVITY, AIMS};
use super::fitness::{self, thousands};
use super::{calendar, cards, widgets as w};
use crate::app::App;
use crate::theme::{font, light, semi, Palette};
use chrono::{Datelike, NaiveDate};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use serde::{Deserialize, Serialize};

pub const GLYPH: &str = "\u{E77B}";
pub const DIETS: [&str; 5] = ["Anything", "Pescatarian", "Vegetarian", "Vegan", "Keto"];
/// kcal in a kilogram of body weight, roughly
const KCAL_KG: f32 = 7700.0;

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
    /// it was saved once
    pub filled: bool,
    /// "Not now" on the card that asks for it
    pub later: bool,
}

#[derive(Default)]
pub struct State {
    form: Option<Form>,
    seen: Option<(NaiveDate, Option<[i32; 3]>, usize)>,
}

struct Form {
    name: String,
    birthday: String,
    male: Option<bool>,
    lb: bool,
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
    /// work the calorie and water goals out from this
    drive: bool,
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

// ---------------------------------------------------------------- the dialog

pub fn open(app: &mut App) {
    let s = &app.s.profile;
    let c = &app.s.calories;
    let lb = fitness::lbs(app);
    let kg = fitness::body_kg(app).unwrap_or(0.0);
    let mut f = Form {
        name: app.s.user_name.clone(),
        birthday: s.birthday.and_then(|b| NaiveDate::from_ymd_opt(b[0], b[1] as u32, b[2] as u32)).map_or(String::new(), |d| d.format("%B %-d, %Y").to_string()),
        male: s.male,
        lb,
        cm: s.cm,
        feet: 0.0,
        inches: 0.0,
        weight: round1(fitness::to_disp(kg, lb)),
        goal: round1(fitness::to_disp(s.goal_kg, lb)),
        activity: c.body.activity,
        aim: c.body.aim,
        diet: s.diet.min(DIETS.len() - 1),
        avoid: s.avoid.clone(),
        drive: c.worked_out || !s.filled,
    };
    f.split_height();
    app.calories.close_goal();
    app.profile.form = Some(f);
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

impl Form {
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
        ((90.0..=250.0).contains(&self.cm) && (20.0..=400.0).contains(&self.kg())).then_some(Body { male: self.male?, age, cm: self.cm, activity: self.activity, aim: self.aim })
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
}

fn ymd(d: NaiveDate) -> [i32; 3] {
    [d.year(), d.month() as i32, d.day() as i32]
}

pub fn dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut f) = app.profile.form.take() else { return };
    let p = &app.pal.clone();
    let screen = ctx.content_rect();
    let wide = screen.width() >= 800.0;
    let mut out = None;
    let fw = if wide { 456.0 } else { (screen.width() - 80.0).min(456.0) };
    let dw = if wide { 24.0 + fw + 20.0 + 236.0 + 24.0 } else { fw + 48.0 };
    w::dialog(ctx, p, "Your profile", dw, |ui| {
        let x0 = ui.max_rect().left() + 24.0;
        let room = (screen.height() - 190.0).max(200.0);
        egui::ScrollArea::vertical().id_salt("profile").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            let top = ui.cursor().top();
            form(&mut f, ui, p, x0, fw);
            if wide {
                results(&mut f, ui, p, Rect::from_min_max(pos2(x0 + fw + 20.0, top), pos2(x0 + fw + 256.0, ui.cursor().top() - 10.0)));
            } else {
                let (r, _) = ui.allocate_exact_size(vec2(dw, 286.0), Sense::hover());
                results(&mut f, ui, p, Rect::from_min_size(pos2(x0, r.top()), vec2(fw, 276.0)));
            }
        });
        ui.add_space(6.0);
        out = w::dialog_buttons(ui, p, &[("Save", true), ("Cancel", false)], f.birthday.trim().is_empty() || parse_birthday(&f.birthday, f.lb).is_some());
    });
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    match out {
        Some(0) => save(app, f),
        Some(_) => {}
        None if esc => {}
        None => app.profile.form = Some(f),
    }
}

fn form(f: &mut Form, ui: &mut Ui, p: &Palette, x0: f32, fw: f32) {
    let lx = 92.0;
    let row = |ui: &mut Ui, label: &str| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
        ui.painter().text(pos2(x0, r.top() + 16.0), Align2::LEFT_CENTER, label, font(13.0), p.text2);
        Rect::from_min_max(pos2(x0 + lx, r.top()), pos2(x0 + fw, r.top() + 32.0))
    };
    let after = |ui: &Ui, r: Rect, t: &str| {
        ui.painter().text(pos2(r.right() + 7.0, r.center().y), Align2::LEFT_CENTER, t, font(13.0), p.text2);
    };
    let cut = |r: Rect, x: f32, wd: f32| Rect::from_min_size(pos2(r.left() + x, r.top()), vec2(wd, 32.0));

    let r = row(ui, "Name");
    w::text_box_at(ui, p, cut(r, 0.0, 200.0), Id::new("prof-name"), &mut f.name, "What to call you");
    let r = row(ui, "Birthday");
    let br = cut(r, 0.0, 200.0);
    w::text_box_at(ui, p, br, Id::new("prof-bday"), &mut f.birthday, "March 14, 1997");
    let (say, col) = match parse_birthday(&f.birthday, f.lb) {
        Some(d) => (format!("{}, {} years old", d.format("%b %-d"), years(ymd(d), calendar::today())), p.text2),
        None if f.birthday.trim().is_empty() => (String::new(), p.text2),
        None => ("Day, month and year".into(), p.text3),
    };
    ui.painter().text(pos2(br.right() + 12.0, br.center().y), Align2::LEFT_CENTER, say, font(12.0), col);
    let r = row(ui, "Sex");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 150.0), Id::new("prof-sex"), &["Male", "Female"], f.male.map_or(9, |m| !m as usize)) {
        f.male = Some(i == 0);
    }
    if let Some(i) = cards::segmented(ui, p, cut(r, r.width() - 150.0, 150.0), Id::new("prof-units"), &["ft, lb", "cm, kg"], !f.lb as usize) {
        f.units(i == 0);
    }
    let r = row(ui, "Height");
    if f.lb {
        let a = cut(r, 0.0, 52.0);
        let mut ch = w::num_box(ui, p, a, Id::new("prof-ft"), &mut f.feet, 0, "5");
        after(ui, a, "ft");
        let b = cut(r, 82.0, 52.0);
        // 0 inches shows as an empty box
        ch |= w::num_box(ui, p, b, Id::new("prof-in"), &mut f.inches, 0, if f.feet > 0.0 { "0" } else { "10" });
        after(ui, b, "in");
        if ch {
            f.cm = (f.feet * 12.0 + f.inches) * 2.54;
        }
    } else {
        let a = cut(r, 0.0, 74.0);
        w::num_box(ui, p, a, Id::new("prof-cm"), &mut f.cm, 0, "175");
        after(ui, a, "cm");
    }
    let r = row(ui, "Weight");
    let a = cut(r, 0.0, 74.0);
    let mut moved = w::num_box(ui, p, a, Id::new("prof-kg"), &mut f.weight, 1, if f.lb { "170" } else { "77" });
    after(ui, a, fitness::unit(f.lb));
    ui.painter().text(pos2(r.left() + 134.0, r.center().y), Align2::LEFT_CENTER, "Goal weight", font(13.0), p.text2);
    let b = cut(r, 220.0, 74.0);
    moved |= w::num_box(ui, p, b, Id::new("prof-goal"), &mut f.goal, 1, "None");
    after(ui, b, fitness::unit(f.lb));
    if moved && f.goal > 0.0 && f.weight > 0.0 {
        // the aim follows the goal weight
        let d = f.goal_kg() - f.kg();
        f.aim = if d < -0.5 { 0 } else if d > 0.5 { 2 } else { 1 };
    }
    let r = row(ui, "Aim");
    if let Some(i) = cards::segmented(ui, p, cut(r, 0.0, 250.0), Id::new("prof-aim"), &["Lose", "Maintain", "Gain"], f.aim) {
        f.aim = i;
    }
    let r = row(ui, "Activity");
    let names: Vec<&str> = ACTIVITY.iter().map(|a| a.0).collect();
    if let Some(i) = cards::segmented(ui, p, r, Id::new("prof-act"), &names, f.activity) {
        f.activity = i;
    }
    let r = row(ui, "Diet");
    if let Some(i) = cards::segmented(ui, p, r, Id::new("prof-diet"), &DIETS, f.diet) {
        f.diet = i;
    }
    let r = row(ui, "Avoid");
    w::text_box_at(ui, p, r, Id::new("prof-avoid"), &mut f.avoid, "Allergies, foods you don't eat");
}

fn results(f: &mut Form, ui: &mut Ui, p: &Palette, r: Rect) {
    let hue = calories::hue();
    ui.painter().rect_filled(r, w::r(8), hue.gamma_multiply(if p.dark { 0.10 } else { 0.12 }));
    let x = r.left() + 16.0;
    let body = f.body();
    let kg = f.kg();
    let dash = || "\u{2013}".to_string();
    ui.painter().text(pos2(x, r.top() + 20.0), Align2::LEFT_CENTER, "Worked out for you", semi(12.0), p.text2);
    let (big, note) = match &body {
        Some(b) => {
            let (_, m, g) = calories::worked_out(b, kg);
            (thousands(g), format!("{} keeps your weight", thousands(m)))
        }
        None => (dash(), "Fill in your details to see it".into()),
    };
    let g = ui.painter().text(pos2(x, r.top() + 52.0), Align2::LEFT_CENTER, big, light(34.0), p.text);
    ui.painter().text(pos2(g.right() + 7.0, r.top() + 59.0), Align2::LEFT_CENTER, "kcal a day", font(12.0), p.text2);
    ui.painter().text(pos2(x, r.top() + 82.0), Align2::LEFT_CENTER, note, font(12.0), p.text2);
    let mut y = r.top() + 112.0;
    let mut line = |label: &str, v: String| {
        ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, label, font(12.0), p.text2);
        ui.painter().text(pos2(r.right() - 16.0, y), Align2::RIGHT_CENTER, v, semi(13.0), p.text);
        y += 25.0;
    };
    line("Water", body.as_ref().map_or_else(dash, |_| format!("{} glasses", water(kg))));
    let adult = body.as_ref().is_some_and(|b| b.age >= 20.0);
    if body.is_none() || adult {
        line("BMI", body.as_ref().map_or_else(dash, |b| format!("{:.1}", bmi(kg, b.cm))));
        line("Healthy range", body.as_ref().map_or_else(dash, |b| {
            let at = |v: f32| fitness::to_disp(v * (b.cm / 100.0).powi(2), f.lb).round();
            format!("{}\u{2013}{} {}", at(18.5), at(24.9), fitness::unit(f.lb))
        }));
    }
    line("Easy cardio", body.as_ref().map_or_else(dash, |b| {
        let (a, z) = zone(b.age);
        format!("{a}\u{2013}{z} bpm")
    }));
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
    let g = ui.painter().layout(say, font(12.0), p.text2, r.width() - 32.0);
    ui.painter().galley(pos2(x, y - 6.0), g, p.text2);
    // the switch sits at the bottom
    let tr = Rect::from_min_size(pos2(x, r.bottom() - 40.0), vec2(40.0, 32.0));
    w::toggle(ui, p, tr, Id::new("prof-drive"), &mut f.drive);
    ui.painter().text(pos2(tr.right() + 10.0, tr.center().y), Align2::LEFT_CENTER, "Use as my daily goals", font(13.0), p.text);
}

fn save(app: &mut App, f: Form) {
    let body = f.body();
    let s = &mut app.s.profile;
    s.birthday = parse_birthday(&f.birthday, f.lb).map(ymd);
    s.male = f.male;
    s.cm = f.cm;
    s.goal_kg = f.goal_kg();
    s.diet = f.diet;
    s.avoid = f.avoid.trim().to_string();
    s.filled = true;
    app.s.user_name = f.name.trim().to_string();
    app.s.fitness.lbs = Some(f.lb);
    app.s.calories.body.activity = f.activity;
    app.s.calories.body.aim = f.aim;
    let kg = f.kg();
    if kg > 0.0 && fitness::body_kg(app).is_none_or(|old| (old - kg).abs() > 0.05) {
        fitness::log_weight_on(app, calendar::today(), kg);
    }
    app.s.calories.worked_out = f.drive && body.is_some();
    if f.drive && body.is_some() {
        app.s.calories.water_goal = water(kg);
        refresh(app);
        app.toast(format!("Daily goal: {} kcal, {} glasses of water", thousands(app.s.calories.goal), app.s.calories.water_goal));
    } else {
        app.toast("Profile saved");
    }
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
    app.s.profile = Saved { birthday: Some([1997, 3, 14]), male: Some(true), cm: 180.0, goal_kg: 79.4, diet: 0, avoid: "Peanuts".into(), filled: true, later: false };
}

#[cfg(test)]
mod tests {
    use super::*;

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
