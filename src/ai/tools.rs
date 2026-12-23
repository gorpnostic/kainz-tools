//! What an AI can do here. Left out on purpose: two-factor codes, clipboard history, files, installing or removing
//! apps, and the Actions widget's buttons (they can run commands).

use crate::app::{App, Page, ThemeMode};
use crate::ui::{alarms, calendar, calories, dash, fitness, profile, timer, weather};
use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use serde_json::{json, Map, Value};

pub struct Out {
    pub data: Value,
    /// what it did, in a few words, and the page that shows it
    pub did: Option<(String, Page)>,
}

type Res = Result<Out, String>;

fn told(data: Value) -> Res {
    Ok(Out { data, did: None })
}
fn did(data: Value, text: impl Into<String>, page: Page) -> Res {
    Ok(Out { data, did: Some((text.into(), page)) })
}

// ---------------------------------------------------------------- the list

/// name, read-only, description, required, properties
fn table() -> Vec<(&'static str, bool, &'static str, &'static [&'static str], Value)> {
    let date = json!({ "type": "string", "description": "YYYY-MM-DD, \"today\" or \"yesterday\" (default today)" });
    let id = json!({ "type": "integer" });
    let text = json!({ "type": "string" });
    let num = json!({ "type": "number" });
    let food = json!({
        "name": text, "brand": text,
        "kcal": { "type": "number", "description": "for ONE serving" },
        "protein": { "type": "number", "description": "grams in one serving" },
        "carbs": { "type": "number", "description": "grams in one serving" },
        "fat": { "type": "number", "description": "grams in one serving" },
        "serving": { "type": "string", "description": "one serving in words: \"1 large egg\", \"1 cup (158 g)\"" },
        "grams": { "type": "number", "description": "weight of one serving, if known" },
        "qty": { "type": "number", "description": "how many servings, default 1" },
        "meal": { "type": "string", "enum": ["breakfast", "lunch", "dinner", "snacks"], "description": "default: by the time of day" }
    });
    let mut food_edit = food.clone();
    food_edit["id"] = id.clone();
    food_edit["date"] = date.clone();
    vec![
        ("overview", true, "Today at a glance: date and time, food and calories left, workouts, timers, alarms, events, weather. Start here for open questions like \"how's my day\".", &[], json!({})),
        ("food_day", true, "Everything eaten on one day, with entry ids, totals, goals and water.", &[], json!({ "date": date })),
        ("search_food", true, "Look up a food's calories and macros: the user's own and recent foods, a built-in list, and with online=true Open Food Facts (brands, packaged food). Use it for brands or when unsure; for ordinary food your own estimate is fine.", &["query"], json!({ "query": text, "online": { "type": "boolean" } })),
        ("log_food", false, "Log what the user ate or drank. Estimate calories and macros yourself when they aren't given. One item per food.", &["items"], json!({ "items": { "type": "array", "items": { "type": "object", "properties": food, "required": ["name", "kcal"] } }, "date": date })),
        ("edit_food", false, "Change a logged food (id from food_day). Only the fields you pass change.", &["id"], food_edit),
        ("remove_food", false, "Remove logged foods by id.", &["ids"], json!({ "ids": { "type": "array", "items": id }, "date": date })),
        ("log_water", false, "Add glasses of water (negative takes some off), or set=true to set the day's total.", &["glasses"], json!({ "glasses": { "type": "integer" }, "set": { "type": "boolean" }, "date": date })),
        ("set_food_goal", false, "Daily calorie goal, water goal and macro split.", &[], json!({ "kcal": num, "water_glasses": { "type": "integer" }, "split": { "type": "string", "enum": ["Balanced", "High protein", "Low carb"] } })),
        ("fitness", true, "Workout history with ids, this week, streak, body weight, routines, and the user's weight unit.", &[], json!({ "days": { "type": "integer", "description": "how far back, default 14" } })),
        ("log_workout", false, "Log a finished workout: strength (exercises) or cardio. Weights and distances are in the user's unit unless unit says otherwise.", &[], json!({
            "name": text, "date": date,
            "time": { "type": "string", "description": "when it started, HH:MM (24-hour); default: it just ended" },
            "minutes": { "type": "number", "description": "how long it took" },
            "unit": { "type": "string", "enum": ["lb", "kg"], "description": "lb goes with miles, kg with km" },
            "exercises": { "type": "array", "items": { "type": "object", "properties": { "name": text, "sets": { "type": "array", "items": { "type": "object", "properties": { "weight": num, "reps": num }, "required": ["reps"] } } }, "required": ["name", "sets"] } },
            "cardio": { "type": "object", "properties": { "kind": { "type": "string", "enum": ["Run", "Walk", "Cycle", "Swim", "Row", "Other"] }, "minutes": num, "distance": num, "kcal": { "type": "number", "description": "estimated when left out" } }, "required": ["kind", "minutes"] }
        })),
        ("remove_workout", false, "Remove a workout by id.", &["id"], json!({ "id": id })),
        ("log_weight", false, "Log body weight.", &["weight"], json!({ "weight": num, "unit": { "type": "string", "enum": ["lb", "kg"] }, "date": date })),
        ("profile", true, "Age, birthday, sex, height, weight, goal weight, aim, activity, workouts a week, diet, what the user avoids (allergies, dislikes), wake-up and bed time. Read it before suggesting food or workouts.", &[], json!({})),
        ("set_profile", false, "Change the user's profile. Only the fields you pass change; a calorie goal worked out from it follows.", &[], json!({
            "birthday": { "type": "string", "description": "YYYY-MM-DD" }, "sex": { "type": "string", "enum": ["male", "female"] }, "height_cm": num,
            "goal_weight": { "type": "number", "description": "0 clears it" }, "unit": { "type": "string", "enum": ["lb", "kg"], "description": "for goal_weight; default the user's" },
            "aim": { "type": "string", "enum": ["Lose", "Maintain", "Gain"] }, "activity": { "type": "string", "enum": calories::ACTIVITY.map(|a| a.0) },
            "diet": { "type": "string", "enum": profile::DIETS }, "avoid": { "type": "string", "description": "the whole list, replaces what was there" },
            "wake": { "type": "string", "description": "usual wake-up time, with am/pm" }, "bed": { "type": "string", "description": "usual bedtime, with am/pm" }, "workouts_a_week": { "type": "integer", "description": "target, 0 for none" }
        })),
        ("list_alarms", true, "All alarms with ids, when they repeat and when they ring next.", &[], json!({})),
        ("set_alarm", false, "Add an alarm, or change one (pass its id). For \"in 20 minutes\" use start_timer.", &[], json!({
            "id": id, "name": text,
            "when": { "type": "string", "description": "time, always with am/pm, and optionally when it repeats: \"7:30 am every weekday\", \"6 pm mon wed fri\", \"9 am every year on mar 3\", \"8 am tomorrow\"" },
            "date": { "type": "string", "description": "YYYY-MM-DD, for one exact day" },
            "on": { "type": "boolean" }, "snooze_minutes": { "type": "integer" }
        })),
        ("remove_alarm", false, "Remove an alarm by id.", &["id"], json!({ "id": id })),
        ("start_timer", false, "Start a countdown.", &[], json!({ "name": text, "minutes": num, "seconds": num })),
        ("timer", false, "Control a timer from overview.", &["id", "action"], json!({ "id": id, "action": { "type": "string", "enum": ["pause", "resume", "restart", "remove"] } })),
        ("stopwatch", false, "Control the stopwatch.", &["action"], json!({ "action": { "type": "string", "enum": ["start", "stop", "lap", "reset"] } })),
        ("calendar", true, "Events and holidays. Events with an id can be changed; the rest come from a synced calendar and are read-only.", &[], json!({ "from": date, "days": { "type": "integer", "description": "default 14, at most 120" } })),
        ("add_event", false, "Add a calendar event.", &["title", "date"], json!({ "title": text, "date": date, "time": { "type": "string", "description": "HH:MM (24-hour) or \"3:30 pm\"; leave out for all day" }, "yearly": { "type": "boolean", "description": "birthdays, anniversaries" }, "remind_minutes": { "type": "integer", "description": "ring this many minutes before (all-day events count from 9:00)" } })),
        ("edit_event", false, "Change an event. Only the fields you pass change; time \"\" makes it all day, remind_minutes -1 turns the reminder off.", &["id"], json!({ "id": id, "title": text, "date": date, "time": text, "yearly": { "type": "boolean" }, "remind_minutes": { "type": "integer" } })),
        ("remove_event", false, "Remove an event by id.", &["id"], json!({ "id": id })),
        ("weather", true, "Now and the next days for the places on the Weather page.", &[], json!({})),
        ("boards", true, "The Home dashboard: boards and their widgets (ids, places on the 24-column grid, notes' text), and the kinds of widget there are with their options.", &[], json!({})),
        ("add_widget", false, "Add a widget to a board; it goes in the first free spot. `text` fills a notes widget.", &["kind"], json!({ "kind": text, "board": { "type": "string", "description": "board name, default the one showing" }, "text": text, "options": { "type": "object" } })),
        ("edit_widget", false, "Change a widget's text (notes), options, place or size.", &["id"], json!({ "id": id, "text": text, "options": { "type": "object" }, "x": id, "y": id, "w": id, "h": id })),
        ("remove_widget", false, "Remove a widget by id.", &["id"], json!({ "id": id })),
        ("settings", true, "Current settings and the values they can take.", &[], json!({})),
        ("set_settings", false, "Change settings. Only the fields you pass change.", &[], json!({ "theme": text, "user_name": text, "size_percent": { "type": "integer", "description": "50-300" }, "volume": { "type": "integer", "description": "0-100" }, "always_on_top": { "type": "boolean" }, "show_tools": { "type": "array", "items": text }, "hide_tools": { "type": "array", "items": text } })),
        ("open_page", false, "Show a page in KainzTools. Only when the user asks to see something.", &["page"], json!({ "page": { "type": "string", "enum": Page::NAV.iter().chain([&Page::Profile, &Page::Settings]).map(|p| p.slug()).collect::<Vec<_>>() } })),
        ("undo", false, "Undo a change an AI made here: the last one, or one by change_id.", &[], json!({ "id": id })),
    ]
}

/// As MCP wants them.
pub fn list() -> Vec<Value> {
    table()
        .into_iter()
        .map(|(name, ro, desc, req, props)| {
            json!({
                "name": name,
                "description": desc,
                "inputSchema": { "type": "object", "properties": props, "required": req },
                "annotations": { "readOnlyHint": ro, "destructiveHint": name.starts_with("remove"), "openWorldHint": false }
            })
        })
        .collect()
}

pub fn run(app: &mut App, tool: &str, a: &Value) -> Res {
    match tool {
        "overview" => told(overview(app)),
        "food_day" => told(food_day(app, date(a, "date")?)),
        "search_food" => told(json!({ "foods": calories::local_matches(app, need(a, "query")?).iter().take(12).map(|(f, from)| food_json(f, from)).collect::<Vec<_>>() })),
        "log_food" => log_food(app, a),
        "edit_food" => edit_food(app, a),
        "remove_food" => remove_food(app, a),
        "log_water" => log_water(app, a),
        "set_food_goal" => set_food_goal(app, a),
        "fitness" => told(fitness_json(app, int(a, "days").unwrap_or(14).clamp(1, 3650))),
        "log_workout" => log_workout(app, a),
        "remove_workout" => {
            let id = need_id(a)?;
            let h = &mut app.s.fitness.history;
            let i = h.iter().position(|x| x.id == id).ok_or(format!("There is no workout with id {id}"))?;
            let wk = h.remove(i);
            did(json!({ "removed": wk.name }), format!("Removed {}", wk.name), Page::Fitness)
        }
        "log_weight" => {
            let lb = is_lb(app, a);
            let v = num(a, "weight").filter(|v| *v > 0.0 && *v < 1500.0).ok_or("weight must be a real body weight")?;
            fitness::log_weight_on(app, past(a, "date")?, fitness::from_disp(v, lb));
            did(json!({ "ok": true }), format!("Weight: {} {}", trim(v), fitness::unit(lb)), Page::Fitness)
        }
        "profile" => told(profile_json(app)),
        "set_profile" => set_profile(app, a),
        "list_alarms" => told(json!({ "alarms": alarms_json(app) })),
        "set_alarm" => set_alarm(app, a),
        "remove_alarm" => {
            let id = need_id(a)?;
            let l = &mut app.s.alarms.list;
            let i = l.iter().position(|x| x.id == id).ok_or(format!("There is no alarm with id {id}"))?;
            let al = l.remove(i);
            did(json!({ "removed": alarms::sentence(&al) }), format!("Removed the alarm: {}", alarms::sentence(&al)), Page::Alarms)
        }
        "start_timer" => {
            let ms = ((num(a, "minutes").unwrap_or(0.0) as f64 * 60.0 + num(a, "seconds").unwrap_or(0.0) as f64) * 1000.0) as i64;
            if !(1000..=99 * 3_600_000).contains(&ms) {
                return Err("Give minutes and / or seconds, up to 99 hours".into());
            }
            let name = text(a, "name").unwrap_or("").to_string();
            timer::add(app, &name, ms, true);
            let left = timer::fmt_short(ms);
            did(json!({ "id": app.s.timers[0].id, "rings": alarms::when(crate::sys::now_ms() + ms) }), format!("Timer {left}{}", dash_name(&name)), Page::Timer)
        }
        "timer" => timer_do(app, a),
        "stopwatch" => {
            let now = crate::sys::now_ms();
            let w = &mut app.s.watch;
            let act = need(a, "action")?;
            match act {
                "start" if !w.running() => w.toggle(now),
                "stop" if w.running() => w.toggle(now),
                "start" | "stop" => {}
                "lap" => w.lap(now),
                "reset" => w.reset(),
                _ => return Err("action: start, stop, lap or reset".into()),
            }
            let v = json!({ "running": w.running(), "time": crate::ui::stopwatch::fmt_full(w.elapsed(now)) });
            did(v, format!("Stopwatch: {act}"), Page::Stopwatch)
        }
        "calendar" => {
            let from = date(a, "from")?;
            told(json!({ "days": days_json(app, from, int(a, "days").unwrap_or(14).clamp(1, 120)) }))
        }
        "add_event" => add_event(app, a),
        "edit_event" => edit_event(app, a),
        "remove_event" => {
            let id = need_id(a)?;
            let l = &mut app.s.calendar.events;
            let i = l.iter().position(|x| x.id == id).ok_or(format!("There is no event with id {id} that can be changed here"))?;
            let e = l.remove(i);
            did(json!({ "removed": e.title }), format!("Removed {}", e.title), Page::Calendar)
        }
        "weather" => told(weather_json(app)),
        "boards" => told(boards(app)),
        "add_widget" => add_widget(app, a),
        "edit_widget" => edit_widget(app, a),
        "remove_widget" => {
            let id = need_id(a)?;
            let b = board_of(app, id)?;
            let ws = &mut app.s.dash.boards[b].widgets;
            let i = ws.iter().position(|v| v.id == id).unwrap_or(0);
            let v = ws.remove(i);
            let name = dash::kinds::spec(&v.kind).map_or("widget", |s| s.name);
            did(json!({ "removed": name }), format!("Removed the {name} widget"), Page::Home)
        }
        "settings" => told(settings_json(app)),
        "set_settings" => set_settings(app, a),
        "open_page" => {
            let pg = page(need(a, "page")?)?;
            app.set_page(pg);
            did(json!({ "ok": true }), format!("Opened {}", pg.title()), pg)
        }
        _ => Err(format!("There is no tool called {tool}")),
    }
}

// ---------------------------------------------------------------- arguments (models send numbers as text sometimes)

fn text<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(|v| v.as_str()).map(str::trim)
}
fn need<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    text(a, k).filter(|s| !s.is_empty()).ok_or(format!("`{k}` is missing"))
}
fn num(a: &Value, k: &str) -> Option<f32> {
    let v = a.get(k)?;
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).map(|x| x as f32).filter(|x| x.is_finite())
}
fn int(a: &Value, k: &str) -> Option<i64> {
    num(a, k).map(|x| x.round() as i64)
}
pub fn as_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())
}
fn need_id(a: &Value) -> Result<u64, String> {
    a.get("id").and_then(as_u64).ok_or("`id` is missing".into())
}
fn flag(a: &Value, k: &str) -> Option<bool> {
    let v = a.get(k)?;
    v.as_bool().or_else(|| v.as_str()?.parse().ok())
}

fn parse_date(s: &str) -> Result<NaiveDate, String> {
    let t = calendar::today();
    match s.to_lowercase().as_str() {
        "" | "today" => Ok(t),
        "yesterday" => Ok(t - Duration::days(1)),
        "tomorrow" => Ok(t + Duration::days(1)),
        s => NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().filter(|d| (1900..=2200).contains(&d.year())).ok_or(format!("\"{s}\" isn't a date (YYYY-MM-DD)")),
    }
}
fn date(a: &Value, k: &str) -> Result<NaiveDate, String> {
    parse_date(text(a, k).unwrap_or(""))
}
/// For logs of things that happened.
fn past(a: &Value, k: &str) -> Result<NaiveDate, String> {
    let d = date(a, k)?;
    if d > calendar::today() { Err(format!("{d} is in the future")) } else { Ok(d) }
}

/// "15:30", "3:30 pm" -> hours, minutes
fn clock(s: &str) -> Result<(u32, u32), String> {
    let t = alarms::parse_when(s, false, false).time;
    t.ok_or(format!("\"{s}\" isn't a time (HH:MM)"))
}

fn page(s: &str) -> Result<Page, String> {
    let l = s.trim().to_lowercase();
    Page::from_name(&l)
        .or_else(|| Page::NAV.iter().copied().find(|p| p.title().eq_ignore_ascii_case(&l)))
        .ok_or_else(|| format!("There is no page \"{s}\". Pages: {}", Page::NAV.iter().map(|p| p.slug()).collect::<Vec<_>>().join(", ")))
}

fn r1(v: f32) -> f64 {
    // + 0.0: no "-0.0"
    (v as f64 * 10.0).round() / 10.0 + 0.0
}
fn trim(v: f32) -> String {
    let s = crate::ui::widgets::fmt_num(v, 1);
    if s.is_empty() { "0".into() } else { s }
}
fn dash_name(n: &str) -> String {
    if n.is_empty() { String::new() } else { format!(" \u{00B7} {n}") }
}
/// " (yesterday)", " (Dec 20)"; nothing for today
fn on_day(d: NaiveDate) -> String {
    match (calendar::today() - d).num_days() {
        0 => String::new(),
        1 => " (yesterday)".into(),
        _ => format!(" ({})", d.format("%b %-d")),
    }
}
fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

// ---------------------------------------------------------------- food

fn food_json(f: &calories::Food, from: &str) -> Value {
    json!({ "name": f.name, "brand": f.brand, "serving": f.serving, "grams": f.grams, "kcal": r1(f.kcal), "protein": r1(f.protein), "carbs": r1(f.carbs), "fat": r1(f.fat), "from": from })
}

/// `search_food` with online=true (called off the UI thread).
pub fn search_online(q: &str) -> Result<Value, String> {
    let v = calories::search_online(q.to_string())?;
    Ok(json!({ "foods": v.iter().take(12).map(|f| food_json(f, "Open Food Facts")).collect::<Vec<_>>() }))
}

fn totals(app: &App, d: NaiveDate) -> Value {
    let m = calories::macros(app, d);
    let g = calories::macro_goals(app.s.calories.goal, app.s.calories.split);
    json!({
        "date": d.to_string(),
        "eaten_kcal": r1(calories::eaten(app, d)),
        "goal_kcal": app.s.calories.goal,
        "left_kcal": r1(calories::left(app, d)),
        "burned_in_workouts_kcal": r1(fitness::burned_on(app, d)),
        "protein_g": r1(m[0]), "carbs_g": r1(m[1]), "fat_g": r1(m[2]),
        "goal_protein_g": r1(g[0]), "goal_carbs_g": r1(g[1]), "goal_fat_g": r1(g[2]),
        "water_glasses": calories::day(app, d).map_or(0, |x| x.water), "goal_water_glasses": app.s.calories.water_goal,
    })
}

fn food_day(app: &App, d: NaiveDate) -> Value {
    let items: Vec<Value> = calories::day(app, d)
        .map(|x| {
            x.items
                .iter()
                .map(|e| {
                    let mut v = food_json(&e.food, "");
                    v["id"] = json!(e.id);
                    v["qty"] = json!(r1(e.qty));
                    v["meal"] = json!(calories::MEALS[e.meal.min(3)]);
                    v["total_kcal"] = json!(r1(e.kcal()));
                    v.as_object_mut().map(|m| m.remove("from"));
                    v
                })
                .collect()
        })
        .unwrap_or_default();
    json!({ "day": totals(app, d), "items": items })
}

fn meal(a: &Value) -> Result<Option<usize>, String> {
    match text(a, "meal") {
        None | Some("") => Ok(None),
        Some(m) => {
            let m = m.to_lowercase();
            calories::MEALS.iter().position(|x| x.to_lowercase().trim_end_matches('s') == m.trim_end_matches('s')).map(Some).ok_or(format!("\"{m}\" isn't a meal"))
        }
    }
}

fn amount(a: &Value, k: &str, max: f32) -> Result<Option<f32>, String> {
    if a.get(k).is_none_or(|v| v.is_null()) {
        return Ok(None);
    }
    num(a, k).filter(|v| (0.0..=max).contains(v)).map(Some).ok_or(format!("`{k}` must be a number from 0 to {max}"))
}

/// Puts the food fields that were passed into `f`.
fn fill_food(a: &Value, f: &mut calories::Food) -> Result<(), String> {
    if let Some(n) = text(a, "name").filter(|n| !n.is_empty()) {
        f.name = n.chars().take(120).collect();
    }
    if let Some(b) = text(a, "brand") {
        f.brand = b.to_string();
    }
    if let Some(s) = text(a, "serving").filter(|s| !s.is_empty()) {
        f.serving = s.to_string();
    }
    for (k, slot, max) in [("grams", &mut f.grams, 10_000.0), ("kcal", &mut f.kcal, 10_000.0), ("protein", &mut f.protein, 1_000.0), ("carbs", &mut f.carbs, 2_000.0), ("fat", &mut f.fat, 1_000.0)] {
        if let Some(v) = amount(a, k, max)? {
            *slot = v;
        }
    }
    Ok(())
}

fn log_food(app: &mut App, a: &Value) -> Res {
    let d = past(a, "date")?;
    let items = a.get("items").and_then(|v| v.as_array()).filter(|v| !v.is_empty()).ok_or("`items` is empty")?;
    if items.len() > 60 {
        return Err("At most 60 foods at once".into());
    }
    let mut kcal = 0.0;
    let mut names = Vec::new();
    for it in items {
        let mut f = calories::Food { serving: "1 serving".into(), ..Default::default() };
        need(it, "name")?;
        amount(it, "kcal", 10_000.0)?.ok_or("Every food needs `kcal`")?;
        fill_food(it, &mut f)?;
        let qty = amount(it, "qty", 1_000.0)?.unwrap_or(1.0);
        let m = meal(it)?.unwrap_or(if d == calendar::today() { calories::meal_now() } else { 3 });
        kcal += f.kcal * qty;
        names.push(f.name.clone());
        calories::log_food(app, d, m, f, qty);
    }
    let what = if names.len() <= 2 { names.join(" and ") } else { count(names.len(), "food") };
    did(food_day(app, d), format!("Logged {what}, {} kcal{}", fitness::thousands(kcal), on_day(d)), Page::Calories)
}

fn edit_food(app: &mut App, a: &Value) -> Res {
    let (d, id) = (date(a, "date")?, need_id(a)?);
    let m = meal(a)?;
    let qty = amount(a, "qty", 1_000.0)?;
    let e = app.s.calories.log.get_mut(&fitness::day_key(d)).and_then(|x| x.items.iter_mut().find(|e| e.id == id)).ok_or(format!("There is no food with id {id} on {d}"))?;
    fill_food(a, &mut e.food)?;
    e.meal = m.unwrap_or(e.meal);
    e.qty = qty.unwrap_or(e.qty);
    let t = format!("Changed {}, {} kcal", e.food.name, fitness::thousands(e.kcal()));
    did(food_day(app, d), t, Page::Calories)
}

fn remove_food(app: &mut App, a: &Value) -> Res {
    let d = date(a, "date")?;
    let ids: Vec<u64> = a.get("ids").and_then(|v| v.as_array()).ok_or("`ids` is missing")?.iter().filter_map(as_u64).collect();
    let items = &mut app.s.calories.log.get_mut(&fitness::day_key(d)).ok_or(format!("Nothing is logged on {d}"))?.items;
    let gone: Vec<String> = items.iter().filter(|e| ids.contains(&e.id)).map(|e| e.food.name.clone()).collect();
    if gone.is_empty() || gone.len() != ids.len() {
        return Err(format!("Not all of those ids are on {d}; check food_day"));
    }
    items.retain(|e| !ids.contains(&e.id));
    let what = if gone.len() <= 2 { gone.join(" and ") } else { count(gone.len(), "food") };
    did(food_day(app, d), format!("Removed {what}{}", on_day(d)), Page::Calories)
}

fn log_water(app: &mut App, a: &Value) -> Res {
    let d = past(a, "date")?;
    let n = int(a, "glasses").ok_or("`glasses` is missing")?;
    let day = app.s.calories.log.entry(fitness::day_key(d)).or_default();
    let v = if flag(a, "set") == Some(true) { n } else { day.water as i64 + n };
    day.water = v.clamp(0, 99) as u32;
    let w = day.water;
    did(json!({ "water_glasses": w, "goal": app.s.calories.water_goal }), format!("Water: {} of {} glasses{}", w, app.s.calories.water_goal, on_day(d)), Page::Calories)
}

fn set_food_goal(app: &mut App, a: &Value) -> Res {
    let mut said = Vec::new();
    if let Some(k) = num(a, "kcal") {
        if !(800.0..=10_000.0).contains(&k) {
            return Err("A calorie goal has to be 800 to 10,000".into());
        }
        app.s.calories.goal = k.round();
        app.s.calories.worked_out = false;
        app.s.profile.drive = Some(false);
        said.push(format!("{} kcal", fitness::thousands(k)));
    }
    if let Some(n) = int(a, "water_glasses") {
        app.s.calories.water_goal = n.clamp(1, 40) as u32;
        said.push(count(app.s.calories.water_goal as usize, "glass").replace("glasss", "glasses"));
    }
    if let Some(s) = text(a, "split") {
        let i = calories::SPLITS.iter().position(|x| x.0.eq_ignore_ascii_case(s)).ok_or("split: Balanced, High protein or Low carb")?;
        app.s.calories.split = i;
        said.push(calories::SPLITS[i].0.to_lowercase());
    }
    if said.is_empty() {
        return Err("Pass kcal, water_glasses or split".into());
    }
    did(totals(app, calendar::today()), format!("Daily goal: {}", said.join(", ")), Page::Calories)
}

// ---------------------------------------------------------------- profile

fn profile_json(app: &App) -> Value {
    let s = &app.s.profile;
    let b = &app.s.calories.body;
    let lb = fitness::lbs(app);
    json!({
        "name": app.s.user_name,
        "birthday": s.birthday.map(|b| format!("{}-{:02}-{:02}", b[0], b[1], b[2])),
        "age": profile::age(app),
        "sex": s.male.map(|m| if m { "male" } else { "female" }),
        "height_cm": (s.cm > 0.0).then(|| r1(s.cm)),
        "weight": fitness::body_kg(app).map(|k| r1(fitness::to_disp(k, lb))),
        "goal_weight": (s.goal_kg > 0.0).then(|| r1(fitness::to_disp(s.goal_kg, lb))),
        "weight_unit": fitness::unit(lb),
        "aim": calories::AIMS[b.aim.min(2)].0, "activity": calories::ACTIVITY[b.activity.min(4)].0,
        "diet": profile::DIETS[s.diet.min(4)], "avoid": s.avoid,
        "wake": s.wake.map(|t| format!("{:02}:{:02}", t[0], t[1])), "bed": s.bed.map(|t| format!("{:02}:{:02}", t[0], t[1])), "workouts_a_week": s.weekly,
        "goal_kcal": app.s.calories.goal, "goal_worked_out_from_profile": app.s.calories.worked_out,
    })
}

fn set_profile(app: &mut App, a: &Value) -> Res {
    let pick = |k: &str, names: &[&str]| -> Result<Option<usize>, String> {
        text(a, k).map(|v| names.iter().position(|n| n.eq_ignore_ascii_case(v)).ok_or(format!("{k}: {}", names.join(", ")))).transpose()
    };
    let mut said = Vec::new();
    if let Some(t) = text(a, "birthday") {
        let d = profile::parse_birthday(t, true).ok_or("birthday has to be a past date, YYYY-MM-DD")?;
        app.s.profile.birthday = Some([d.year(), d.month() as i32, d.day() as i32]);
        said.push(format!("birthday {}", d.format("%B %-d, %Y")));
    }
    if let Some(i) = pick("sex", &["male", "female"])? {
        app.s.profile.male = Some(i == 0);
        said.push(["male", "female"][i].to_string());
    }
    if let Some(cm) = num(a, "height_cm") {
        if !(90.0..=250.0).contains(&cm) {
            return Err("height_cm has to be 90 to 250".into());
        }
        app.s.profile.cm = cm;
        said.push(format!("{} cm", trim(cm)));
    }
    if let Some(g) = num(a, "goal_weight") {
        let lb = is_lb(app, a);
        let kg = fitness::from_disp(g, lb);
        if g != 0.0 && !(20.0..=400.0).contains(&kg) {
            return Err("goal_weight must be a real body weight".into());
        }
        app.s.profile.goal_kg = kg;
        said.push(if g == 0.0 { "no goal weight".into() } else { format!("goal weight {} {}", trim(g), fitness::unit(lb)) });
    }
    if let Some(i) = pick("aim", &calories::AIMS.map(|x| x.0))? {
        app.s.calories.body.aim = i;
        said.push(calories::AIMS[i].0.to_lowercase());
    }
    if let Some(i) = pick("activity", &calories::ACTIVITY.map(|x| x.0))? {
        app.s.calories.body.activity = i;
        said.push(format!("{} activity", calories::ACTIVITY[i].0.to_lowercase()));
    }
    if let Some(i) = pick("diet", &profile::DIETS)? {
        app.s.profile.diet = i;
        said.push(format!("diet: {}", profile::DIETS[i].to_lowercase()));
    }
    for (k, pm) in [("wake", false), ("bed", true)] {
        if let Some(t) = text(a, k) {
            let (h, m) = alarms::parse_when(t, true, pm).time.ok_or(format!("{k}: a time like \"7:30 am\""))?;
            let slot = if pm { &mut app.s.profile.bed } else { &mut app.s.profile.wake };
            *slot = Some([h, m]);
            said.push(format!("{} {h:02}:{m:02}", if pm { "bedtime" } else { "wakes up" }));
        }
    }
    if let Some(n) = int(a, "workouts_a_week") {
        app.s.profile.weekly = n.clamp(0, 14) as u32;
        said.push(format!("{} workouts a week", app.s.profile.weekly));
    }
    if let Some(t) = text(a, "avoid") {
        app.s.profile.avoid = t.chars().take(300).collect();
        said.push(if t.is_empty() { "nothing to avoid".into() } else { format!("avoids {t}") });
    }
    if said.is_empty() {
        return Err("Nothing to change; see profile".into());
    }
    app.s.profile.filled = true;
    profile::settle(app, false);
    did(profile_json(app), format!("Profile: {}", said.join(", ")), Page::Profile)
}

// ---------------------------------------------------------------- fitness

fn is_lb(app: &App, a: &Value) -> bool {
    match text(a, "unit") {
        Some("lb") => true,
        Some("kg") => false,
        _ => fitness::lbs(app),
    }
}

fn fitness_json(app: &App, days: i64) -> Value {
    let lb = fitness::lbs(app);
    let from = calendar::today() - Duration::days(days - 1);
    let body = fitness::body_kg(app);
    let dist = |km: f32| r1(if lb { km / 1.609_344 } else { km });
    let wks: Vec<Value> = app
        .s
        .fitness
        .history
        .iter()
        .rev()
        .filter(|wk| fitness::local_day(wk.start) >= from)
        .take(200)
        .map(|wk| {
            json!({
                "id": wk.id, "name": wk.name, "date": fitness::local_day(wk.start).to_string(),
                "minutes": fitness::minutes(wk), "kcal": fitness::kcal(wk, body.unwrap_or(70.0)).round(),
                "exercises": wk.lifts.iter().map(|l| json!({ "name": l.ex, "sets": l.sets.iter().filter(|s| s.done).map(|s| json!({ "weight": r1(fitness::to_disp(s.kg, lb)), "reps": s.reps })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
                "cardio": wk.cardio.as_ref().map(|c| json!({ "kind": fitness::CARDIO[c.kind.min(5)].0, "distance": dist(c.km) })),
            })
        })
        .collect();
    json!({
        "weight_unit": fitness::unit(lb), "distance_unit": if lb { "mi" } else { "km" },
        "days_trained_this_week": fitness::week_days(app).iter().filter(|d| **d).count(),
        "week_streak": fitness::week_streak(&app.s.fitness.history, calendar::today()),
        "body_weight": app.s.fitness.weights.iter().rev().take(10).map(|w| json!({ "date": w.day, "weight": r1(fitness::to_disp(w.kg, lb)) })).collect::<Vec<_>>(),
        "routines": app.s.fitness.routines.iter().map(|r| json!({ "name": r.name, "exercises": r.exercises })).collect::<Vec<_>>(),
        "in_progress": app.s.fitness.active.as_ref().map(|w| &w.name),
        "workouts": wks,
    })
}

fn log_workout(app: &mut App, a: &Value) -> Res {
    let d = past(a, "date")?;
    let lb = is_lb(app, a);
    let now = crate::sys::now_ms();
    let mut lifts = Vec::new();
    let mut mins = amount(a, "minutes", 1440.0)?.unwrap_or(0.0);
    let mut name = text(a, "name").unwrap_or("").to_string();
    let mut cardio = None;
    if let Some(c) = a.get("cardio").filter(|c| c.is_object()) {
        let kind = fitness::CARDIO.iter().position(|k| k.0.eq_ignore_ascii_case(text(c, "kind").unwrap_or(""))).unwrap_or(5);
        mins = amount(c, "minutes", 1440.0)?.filter(|m| *m > 0.0).unwrap_or(mins);
        if mins <= 0.0 {
            return Err("How many minutes did it take?".into());
        }
        let dist = amount(c, "distance", 1000.0)?.unwrap_or(0.0);
        let kg = fitness::body_kg(app).unwrap_or(70.0);
        let kcal = amount(c, "kcal", 20_000.0)?.unwrap_or_else(|| (fitness::CARDIO[kind].1 * kg * mins / 60.0).round());
        cardio = Some(fitness::Cardio { kind, mins, km: if lb { dist * 1.609_344 } else { dist }, kcal });
        if name.is_empty() {
            name = fitness::CARDIO[kind].0.into();
        }
    }
    let exercises = a.get("exercises").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if cardio.is_some() && !exercises.is_empty() {
        return Err("Log the lifting and the cardio as two workouts".into());
    }
    for x in &exercises {
        let sets = x.get("sets").and_then(|v| v.as_array()).filter(|s| !s.is_empty() && s.len() <= 100).ok_or("Every exercise needs `sets`")?;
        let mut out = Vec::new();
        for s in sets {
            let reps = amount(s, "reps", 10_000.0)?.filter(|r| *r > 0.0).ok_or("Every set needs `reps`")?;
            out.push(fitness::Set { kg: fitness::from_disp(amount(s, "weight", 5_000.0)?.unwrap_or(0.0), lb), reps, done: true });
        }
        lifts.push(fitness::Lift { ex: fitness::exercise_name(app, need(x, "name")?), sets: out });
    }
    if lifts.is_empty() && cardio.is_none() {
        return Err("Pass `exercises` or `cardio`".into());
    }
    let sets: usize = lifts.iter().map(|l| l.sets.len()).sum();
    if mins <= 0.0 {
        mins = sets as f32 * 3.0;
    }
    if name.is_empty() {
        name = "Workout".into();
    }
    let len = (mins * 60_000.0) as i64;
    let start = match text(a, "time").filter(|t| !t.is_empty()) {
        Some(t) => {
            let (h, m) = clock(t)?;
            alarms::local_ms(d, h, m).ok_or("That time doesn't exist on that day")?
        }
        None if d == calendar::today() => now - len,
        None => alarms::local_ms(d, 12, 0).ok_or("That day doesn't work")?,
    };
    if start > now {
        return Err("That is in the future".into());
    }
    let id = fitness::add_workout(app, fitness::Workout { id: 0, name: name.clone(), start, end: start + len, lifts, cardio });
    let what = if sets > 0 { count(sets, "set") } else { format!("{} min", trim(mins)) };
    did(json!({ "id": id, "minutes": mins, "burned_kcal": fitness::burned_on(app, d).round() }), format!("Logged {name}, {what}{}", on_day(d)), Page::Fitness)
}

// ---------------------------------------------------------------- alarms, timers

fn alarms_json(app: &App) -> Value {
    let v = app.s.alarms.list.iter().map(|x| json!({ "id": x.id, "name": x.name, "when": alarms::sentence(x), "on": x.on, "next": if x.on && x.next > 0 { alarms::when(x.next) } else { String::new() } }));
    Value::Array(v.collect())
}

fn set_alarm(app: &mut App, a: &Value) -> Res {
    let id = a.get("id").and_then(as_u64);
    let day = match text(a, "date").filter(|d| !d.is_empty()) {
        Some(d) => Some(parse_date(d)?),
        None => None,
    };
    let new = alarms::set_from_words(app, id, text(a, "when").filter(|w| !w.is_empty()), day, text(a, "name"), int(a, "snooze_minutes").map(|n| n.max(1) as u32), flag(a, "on"))?;
    let al = app.s.alarms.list.iter().find(|x| x.id == new).ok_or("The alarm went missing")?;
    let words = alarms::sentence(al);
    let next = if al.next > 0 { alarms::when(al.next) } else { "off".into() };
    let t = format!("Alarm {}{}", if al.on { words.clone() } else { format!("off: {words}") }, dash_name(&al.name));
    did(json!({ "id": new, "when": words, "next": next }), t, Page::Alarms)
}

fn timers_json(app: &App) -> Value {
    let now = crate::sys::now_ms();
    let v = app.s.timers.iter().map(|t| json!({ "id": t.id, "name": t.name, "left": timer::fmt_short(t.left_ms(now)), "state": if t.ringing { "ringing" } else if t.running() { "running" } else { "paused" } }));
    Value::Array(v.collect())
}

fn timer_do(app: &mut App, a: &Value) -> Res {
    let id = need_id(a)?;
    let now = crate::sys::now_ms();
    let i = app.s.timers.iter().position(|t| t.id == id).ok_or(format!("There is no timer with id {id}"))?;
    let act = need(a, "action")?;
    let t = &mut app.s.timers[i];
    let name = if t.name.is_empty() { timer::fmt_short(t.total_ms) } else { t.name.clone() };
    let word = match act {
        "pause" => {
            if t.running() {
                t.pause(now);
            }
            "Paused"
        }
        "resume" => {
            if !t.running() {
                t.start(now);
            }
            "Resumed"
        }
        "restart" => {
            t.reset();
            t.start(now);
            "Restarted"
        }
        "remove" => {
            app.s.timers.remove(i);
            "Removed"
        }
        _ => return Err("action: pause, resume, restart or remove".into()),
    };
    did(json!({ "timers": timers_json(app) }), format!("{word} the {name} timer"), Page::Timer)
}

// ---------------------------------------------------------------- calendar

fn days_json(app: &App, from: NaiveDate, days: i64) -> Vec<Value> {
    (0..days)
        .filter_map(|i| {
            let d = from + Duration::days(i);
            let ev: Vec<Value> = calendar::events_on(app, d)
                .into_iter()
                .map(|e| {
                    let mut m = Map::new();
                    if e.source == 0 {
                        m.insert("id".into(), json!(e.id));
                    } else {
                        m.insert("from".into(), json!(calendar::source_name(e.source)));
                    }
                    m.insert("title".into(), json!(e.title));
                    m.insert("time".into(), json!(if e.time.is_empty() { "all day" } else { &e.time }));
                    if e.yearly {
                        m.insert("yearly".into(), json!(true));
                    }
                    if let Some(r) = e.remind {
                        m.insert("remind_minutes".into(), json!(r));
                    }
                    Value::Object(m)
                })
                .collect();
            let hol = calendar::holidays_on(app, d);
            (!ev.is_empty() || !hol.is_empty()).then(|| json!({ "date": d.to_string(), "weekday": d.format("%A").to_string(), "events": ev, "holidays": hol }))
        })
        .collect()
}

fn event_time(s: &str) -> Result<String, String> {
    if s.is_empty() || s.eq_ignore_ascii_case("all day") {
        return Ok(String::new());
    }
    clock(s).map(|(h, m)| format!("{h:02}:{m:02}"))
}

fn event_words(e: &calendar::Event) -> String {
    let d = NaiveDate::from_ymd_opt(e.ymd[0], e.ymd[1] as u32, e.ymd[2] as u32).unwrap_or_else(calendar::today);
    let t = clock(&e.time).map(|(h, m)| format!(" {}", alarms::hm(h, m))).unwrap_or_default();
    format!("{} \u{00B7} {}{t}", e.title, calendar::relative(d, calendar::today()).to_lowercase())
}

fn add_event(app: &mut App, a: &Value) -> Res {
    let d = parse_date(need(a, "date")?)?;
    let title = need(a, "title")?.to_string();
    let time = event_time(text(a, "time").unwrap_or(""))?;
    let remind = int(a, "remind_minutes").filter(|m| *m >= 0).map(|m| m.min(40_320) as i32);
    let id = app.s.calendar.next_id.max(1);
    app.s.calendar.next_id = id + 1;
    let e = calendar::Event { id, ymd: [d.year(), d.month() as i32, d.day() as i32], title, time, color: 0, yearly: flag(a, "yearly").unwrap_or(false), source: 0, remind };
    let t = format!("Added {}", event_words(&e));
    app.s.calendar.events.push(e);
    did(json!({ "id": id }), t, Page::Calendar)
}

fn edit_event(app: &mut App, a: &Value) -> Res {
    let id = need_id(a)?;
    let day = match text(a, "date").filter(|d| !d.is_empty()) {
        Some(d) => Some(parse_date(d)?),
        None => None,
    };
    let time = text(a, "time").map(event_time).transpose()?;
    let e = app.s.calendar.events.iter_mut().find(|e| e.id == id).ok_or(format!("There is no event with id {id} that can be changed here"))?;
    if let Some(d) = day {
        e.ymd = [d.year(), d.month() as i32, d.day() as i32];
    }
    if let Some(t) = time {
        e.time = t;
    }
    if let Some(t) = text(a, "title").filter(|t| !t.is_empty()) {
        e.title = t.to_string();
    }
    if let Some(y) = flag(a, "yearly") {
        e.yearly = y;
    }
    if let Some(r) = int(a, "remind_minutes") {
        e.remind = (r >= 0).then_some(r.min(40_320) as i32);
    }
    let t = format!("Changed {}", event_words(e));
    did(json!({ "ok": true }), t, Page::Calendar)
}

// ---------------------------------------------------------------- weather, overview

fn weather_json(app: &App) -> Value {
    let f = weather::fahrenheit(app);
    let places = app.s.weather.places.iter().map(|p| {
        let Some(fc) = &p.fc else { return json!({ "place": p.name }) };
        let c = &fc.current;
        json!({
            "place": p.name,
            "now": { "sky": weather::wmo(c.code).0, "temp": weather::temp(c.temp, f), "feels_like": weather::temp(c.feels, f), "humidity": c.humidity, "wind_kmh": r1(c.wind) },
            "days": fc.daily.iter().take(7).map(|d| json!({ "date": d.date, "sky": weather::wmo(d.code).0, "high": weather::temp(d.max, f), "low": weather::temp(d.min, f), "rain_chance": d.pop })).collect::<Vec<_>>(),
        })
    });
    json!({ "unit": if f { "F" } else { "C" }, "places": places.collect::<Vec<_>>() })
}

fn overview(app: &App) -> Value {
    let now = Local::now();
    let t = calendar::today();
    let sky = app.s.weather.places.get(app.s.weather.sel).or(app.s.weather.places.first()).and_then(|p| p.fc.as_ref().map(|fc| (p, fc)));
    json!({
        "now": format!("{} {:02}:{:02}", now.format("%A %Y-%m-%d"), now.hour(), now.minute()),
        "food": totals(app, t),
        "workouts_today": app.s.fitness.history.iter().filter(|w| fitness::local_day(w.start) == t).map(|w| &w.name).collect::<Vec<_>>(),
        "days_trained_this_week": fitness::week_days(app).iter().filter(|d| **d).count(),
        "timers": timers_json(app),
        "stopwatch": if app.s.watch.running() { "running" } else { "stopped" },
        "next_alarm": alarms::next(app).map(|(ms, name)| json!({ "name": name, "when": alarms::when(ms) })),
        "next_7_days": days_json(app, t, 7),
        "weather": sky.map(|(p, fc)| format!("{} {} in {}", weather::temp(fc.current.temp, weather::fahrenheit(app)), weather::wmo(fc.current.code).0, p.name)),
        "page_open": app.page.slug(),
    })
}

// ---------------------------------------------------------------- the dashboard

fn board_of(app: &App, id: u64) -> Result<usize, String> {
    app.s.dash.boards.iter().position(|b| b.widgets.iter().any(|v| v.id == id)).ok_or(format!("There is no widget with id {id}"))
}

fn boards(app: &App) -> Value {
    use dash::kinds::{Opt, SPECS};
    let list = app.s.dash.boards.iter().enumerate().map(|(i, b)| {
        let ws = b.widgets.iter().map(|v| {
            let mut m = json!({ "id": v.id, "kind": v.kind, "x": v.x, "y": v.y, "w": v.w, "h": v.h });
            if !v.text.is_empty() {
                m["text"] = json!(v.text);
            }
            m
        });
        json!({ "name": b.name, "showing": i == app.s.dash.active, "widgets": ws.collect::<Vec<_>>() })
    });
    let kinds = SPECS.iter().filter(|s| addable(s.id)).map(|s| {
        let o: Map<String, Value> = s
            .opts
            .iter()
            .map(|o| match o {
                Opt::Toggle(k, l, _) => (k.to_string(), json!(format!("true/false: {l}"))),
                Opt::Choice(k, _, c, _) => (k.to_string(), json!(c)),
                Opt::Slider(k, l, lo, hi, _) => (k.to_string(), json!(format!("{lo} to {hi}: {l}"))),
                Opt::Text(k, l, _) => (k.to_string(), json!(format!("text: {l}"))),
            })
            .collect();
        json!({ "kind": s.id, "about": s.desc, "size": [s.size.0, s.size.1], "options": o })
    });
    json!({ "columns": dash::COLS, "boards": list.collect::<Vec<_>>(), "kinds": kinds.collect::<Vec<_>>() })
}

/// Pictures need a file and Actions run things: those are added by hand.
fn addable(kind: &str) -> bool {
    !matches!(kind, "image" | "actions")
}

fn set_options(v: &mut dash::Widget, a: &Value) -> Result<(), String> {
    use dash::kinds::Opt;
    let Some(o) = a.get("options").and_then(|o| o.as_object()) else { return Ok(()) };
    let spec = dash::kinds::spec(&v.kind).ok_or("Unknown widget")?;
    for (k, x) in o {
        let bad = || format!("{}: {x} doesn't fit option `{k}`; see boards", spec.id);
        let opt = spec.opts.iter().find(|o| matches!(o, Opt::Toggle(n, ..) | Opt::Choice(n, ..) | Opt::Slider(n, ..) | Opt::Text(n, ..) if n == k)).ok_or_else(bad)?;
        match opt {
            Opt::Toggle(..) => v.set(k, x.as_bool().ok_or_else(bad)?),
            Opt::Choice(_, _, c, _) => {
                let i = x.as_str().and_then(|s| c.iter().position(|n| n.eq_ignore_ascii_case(s))).or(x.as_u64().map(|i| i as usize)).filter(|i| *i < c.len());
                v.set(k, i.ok_or_else(bad)? as u64);
            }
            Opt::Slider(_, _, lo, hi, _) => v.set(k, x.as_f64().ok_or_else(bad)?.clamp(*lo as f64, *hi as f64)),
            Opt::Text(..) => v.set(k, x.as_str().ok_or_else(bad)?),
        }
    }
    Ok(())
}

fn add_widget(app: &mut App, a: &Value) -> Res {
    let kind = need(a, "kind")?.to_lowercase();
    let spec = dash::kinds::spec(&kind).filter(|s| addable(s.id)).ok_or(format!("There is no widget kind \"{kind}\" to add; see boards"))?;
    let b = match text(a, "board").filter(|b| !b.is_empty()) {
        Some(n) => app.s.dash.boards.iter().position(|b| b.name.eq_ignore_ascii_case(n)).ok_or(format!("There is no board \"{n}\""))?,
        None => app.s.dash.active.min(app.s.dash.boards.len().saturating_sub(1)),
    };
    let id = app.s.dash.next_id;
    let mut v = dash::kinds::make(spec.id, id);
    if let Some(t) = text(a, "text") {
        v.text = t.to_string();
    }
    set_options(&mut v, a)?;
    let board = app.s.dash.boards.get_mut(b).ok_or("There is no board")?;
    (v.x, v.y) = dash::free_spot(&board.widgets, v.w, v.h);
    board.widgets.push(v);
    let on = board.name.clone();
    app.s.dash.next_id = id + 1;
    did(json!({ "id": id, "board": on }), format!("Added {} to {on}", spec.name), Page::Home)
}

fn edit_widget(app: &mut App, a: &Value) -> Res {
    let id = need_id(a)?;
    let b = board_of(app, id)?;
    let ws = &mut app.s.dash.boards[b].widgets;
    let i = ws.iter().position(|v| v.id == id).unwrap_or(0);
    let v = &mut ws[i];
    let spec = dash::kinds::spec(&v.kind).ok_or("Unknown widget")?;
    set_options(v, a)?;
    if let Some(t) = a.get("text").and_then(|t| t.as_str()) {
        v.text = t.to_string();
    }
    let mut moved = false;
    for (k, slot, lo) in [("x", &mut v.x, 0), ("y", &mut v.y, 0), ("w", &mut v.w, spec.min.0), ("h", &mut v.h, spec.min.1)] {
        if let Some(n) = int(a, k) {
            *slot = n.clamp(lo as i64, 200) as i32;
            moved = true;
        }
    }
    if moved && !v.free {
        dash::settle(ws, Some(id));
    }
    did(json!({ "ok": true }), format!("Changed the {} widget", spec.name), Page::Home)
}

// ---------------------------------------------------------------- settings

fn settings_json(app: &App) -> Value {
    let theme = if app.s.theme == ThemeMode::Custom { app.s.custom_theme.clone() } else { app.s.theme.slug().to_string() };
    let own = app.themes.iter().map(|t| t.id.clone());
    json!({
        "theme": theme,
        "themes": ThemeMode::ALL.iter().map(|t| t.slug().to_string()).chain(own).collect::<Vec<_>>(),
        "user_name": app.s.user_name, "size_percent": app.s.ui_scale, "volume": (app.s.volume * 100.0).round(), "always_on_top": app.s.always_on_top,
        "hidden_tools": app.s.hidden,
        "tools": Page::NAV.iter().filter(|p| p.hideable()).map(|p| p.slug()).collect::<Vec<_>>(),
    })
}

fn set_settings(app: &mut App, a: &Value) -> Res {
    let mut said = Vec::new();
    if let Some(n) = text(a, "user_name") {
        app.s.user_name = n.chars().take(40).collect();
        said.push(format!("name {}", app.s.user_name));
    }
    if let Some(t) = text(a, "theme").filter(|t| !t.is_empty()) {
        let t = t.to_lowercase();
        if let Some(m) = ThemeMode::from_slug(&t) {
            app.s.theme = m;
            said.push(format!("theme {}", m.name()));
        } else if let Some(e) = app.themes.iter().find(|e| e.id.eq_ignore_ascii_case(&t) || e.spec.name.eq_ignore_ascii_case(&t)) {
            app.s.theme = ThemeMode::Custom;
            app.s.custom_theme = e.id.clone();
            said.push(format!("theme {}", e.spec.name));
        } else {
            return Err(format!("There is no theme \"{t}\"; see settings"));
        }
    }
    if let Some(z) = int(a, "size_percent") {
        app.s.ui_scale = z.clamp(50, 300) as u32;
        said.push(format!("size {}%", app.s.ui_scale));
    }
    if let Some(v) = int(a, "volume") {
        app.s.volume = v.clamp(0, 100) as f32 / 100.0;
        said.push(format!("volume {}%", v.clamp(0, 100)));
    }
    if let Some(on) = flag(a, "always_on_top") {
        app.s.always_on_top = on;
        said.push(format!("always on top {}", if on { "on" } else { "off" }));
    }
    for (k, on) in [("show_tools", true), ("hide_tools", false)] {
        for t in a.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default() {
            let pg = page(t.as_str().unwrap_or(""))?;
            app.set_shown(pg, on);
            said.push(format!("{} {}", if on { "showing" } else { "hid" }, pg.title()));
        }
    }
    if said.is_empty() {
        return Err("Nothing to change; see settings".into());
    }
    did(settings_json(app), format!("Settings: {}", said.join(", ")), Page::Settings)
}
