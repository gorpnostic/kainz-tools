//! AI that can run KainzTools. One set of tools (`tools.rs`) with two ways in:
//!
//! * the Ask AI bar (`ui/ask.rs`): `engine.rs` runs the Claude Code or Codex CLI you're already signed in to
//! * any other AI app: `KainzTools.exe --mcp` is an MCP server (`serve.rs`)
//!
//! Both end up in `call`, on the UI thread of the running copy. Every change is recorded as the exact values it
//! touched, so it can be undone on its own, and undo refuses when you've changed the same thing since.

pub mod engine;
pub mod serve;
pub mod tools;

use crate::app::{App, Page, Saved};
use serde_json::{Map, Value};

/// How the in-app bar's own calls identify themselves.
pub const IN_APP: &str = "app";

struct Leaf {
    path: Vec<String>,
    before: Option<Value>,
    after: Option<Value>,
}

/// One thing an AI did.
pub struct Act {
    pub id: u64,
    /// `IN_APP`, or the outside app's name ("Claude Code")
    pub who: String,
    pub text: String,
    pub page: Page,
    pub at: i64,
    pub undone: bool,
    leaves: Vec<Leaf>,
}

impl Act {
    /// It changed something (as opposed to only opening a page).
    pub fn can_undo(&self) -> bool {
        !self.undone && !self.leaves.is_empty()
    }
}

#[derive(Default)]
pub struct State {
    /// oldest first, this run only
    pub acts: Vec<Act>,
    next: u64,
}

/// Bookkeeping that isn't part of what an AI changed.
const SKIP: [&str; 9] = ["next_id", "next_timer_id", "last_page", "window", "maximized", "mini_pos", "ask", "holidays", "recent"];

/// What sets a list's items apart: their id, or the day for weigh-ins.
fn key(v: &Value) -> Option<String> {
    let v = v.get("id").or_else(|| v.get("day"))?;
    v.as_u64().map(|n| format!("#{n}")).or_else(|| v.as_str().map(|s| format!("#{s}")))
}

/// A list's items by key, if every one has its own.
fn keyed(v: &[Value]) -> Option<Vec<String>> {
    let ks: Vec<String> = v.iter().map(key).collect::<Option<_>>()?;
    let mut u = ks.clone();
    u.sort();
    u.dedup();
    (u.len() == ks.len()).then_some(ks)
}

/// The smallest set of values that differ, so breakfast can come off after lunch went in.
fn diff(path: &mut Vec<String>, a: Option<&Value>, b: Option<&Value>, out: &mut Vec<Leaf>) {
    if a == b {
        return;
    }
    fn step(path: &mut Vec<String>, out: &mut Vec<Leaf>, k: String, x: Option<&Value>, y: Option<&Value>) {
        path.push(k);
        diff(path, x, y, out);
        path.pop();
    }
    match (a, b) {
        // a day's first entry: compare with an empty day, more may be added to it later
        (None, Some(Value::Object(_))) if path.len() >= 2 && path[path.len() - 2] == "log" => {
            let empty = serde_json::to_value(crate::ui::calories::Day::default()).unwrap_or_default();
            return diff(path, Some(&empty), b, out);
        }
        (Some(Value::Object(x)), Some(Value::Object(y))) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))).collect();
            keys.sort();
            for k in keys.into_iter().filter(|k| !SKIP.contains(&k.as_str())) {
                step(path, out, k.clone(), x.get(k), y.get(k));
            }
            return;
        }
        (Some(Value::Array(x)), Some(Value::Array(y))) => {
            if let (Some(kx), Some(ky)) = (keyed(x), keyed(y)) {
                for (i, k) in kx.iter().enumerate() {
                    step(path, out, k.clone(), Some(&x[i]), ky.iter().position(|q| q == k).map(|j| &y[j]));
                }
                for (j, k) in ky.iter().enumerate().filter(|(_, k)| !kx.contains(k)) {
                    step(path, out, k.clone(), None, Some(&y[j]));
                }
                return;
            }
            if x.len() == y.len() && x.iter().chain(y).all(|v| v.is_object()) {
                for i in 0..x.len() {
                    step(path, out, format!("@{i}"), Some(&x[i]), Some(&y[i]));
                }
                return;
            }
        }
        _ => {}
    }
    out.push(Leaf { path: path.clone(), before: a.cloned(), after: b.cloned() });
}

/// Where a path step leads in a list.
fn index(v: &[Value], k: &str) -> Option<usize> {
    match k.strip_prefix('@') {
        Some(i) => i.parse().ok().filter(|i| *i < v.len()),
        None => v.iter().position(|x| key(x).as_deref() == Some(k)),
    }
}

fn at<'a>(v: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match v {
        Value::Array(l) => index(l, k).map(|i| &l[i]),
        _ => v.get(k),
    })
}

fn put(v: &mut Value, path: &[String], to: Option<Value>) {
    let Some((last, dirs)) = path.split_last() else { return };
    let mut v = v;
    for k in dirs {
        v = match v {
            Value::Array(l) => match index(l, k) {
                Some(i) => &mut l[i],
                None => return,
            },
            Value::Object(m) => m.entry(k.clone()).or_insert_with(|| Value::Object(Map::new())),
            _ => return,
        };
    }
    match v {
        Value::Object(m) => {
            match to {
                Some(x) => m.insert(last.clone(), x),
                None => m.remove(last),
            };
        }
        Value::Array(l) => match (index(l, last), to) {
            (Some(i), Some(x)) => l[i] = x,
            (Some(i), None) => {
                l.remove(i);
            }
            // back where its id sorts: lists here are in the order things were added
            (None, Some(x)) => {
                let id = |v: &Value| v.get("id").and_then(Value::as_u64);
                let i = l.iter().position(|o| if id(&x).is_some() { id(o) > id(&x) } else { key(o) > key(&x) }).unwrap_or(l.len());
                l.insert(i, x);
            }
            _ => {}
        },
        _ => {}
    }
}

fn revert(app: &mut App, leaves: &[Leaf]) -> Result<(), String> {
    let mut v = serde_json::to_value(&app.s).map_err(|e| e.to_string())?;
    if leaves.iter().any(|l| at(&v, &l.path) != l.after.as_ref()) {
        return Err("That was changed again since, so it can't be undone on its own".into());
    }
    for l in leaves {
        put(&mut v, &l.path, l.before.clone());
    }
    app.s = serde_json::from_value::<Saved>(v).map_err(|e| e.to_string())?;
    Ok(())
}

/// Runs a tool for `who`. Returns its answer and the id of the act it recorded, if it did something.
pub fn call(app: &mut App, ctx: &egui::Context, who: &str, tool: &str, args: &Value) -> Result<(Value, Option<u64>), String> {
    if tool == "undo" {
        let id = args.get("id").and_then(tools::as_u64);
        let id = id.or_else(|| app.ai.acts.iter().rev().find(|a| a.can_undo()).map(|a| a.id)).ok_or("There is nothing to undo")?;
        let text = undo(app, ctx, id)?;
        return Ok((serde_json::json!({ "undone": text }), None));
    }
    let before = serde_json::to_value(&app.s).map_err(|e| e.to_string())?;
    let out = tools::run(app, tool, args);
    let after = serde_json::to_value(&app.s).map_err(|e| e.to_string())?;
    let mut leaves = Vec::new();
    diff(&mut Vec::new(), Some(&before), Some(&after), &mut leaves);
    let out = match out {
        Ok(o) => o,
        Err(e) => {
            // half a change is worse than none
            if before != after {
                app.s = serde_json::from_value(before).map_err(|e| e.to_string())?;
            }
            return Err(e);
        }
    };
    let mut act = None;
    if let Some((text, page)) = out.did {
        app.ai.next += 1;
        let id = app.ai.next;
        app.ai.acts.push(Act { id, who: who.to_string(), text, page, at: crate::sys::now_ms(), undone: false, leaves });
        if app.ai.acts.len() > 200 {
            app.ai.acts.remove(0);
        }
        act = Some(id);
    }
    apply(app, ctx);
    Ok((out.data, act))
}

/// Undoes one act; returns what it was.
pub fn undo(app: &mut App, ctx: &egui::Context, id: u64) -> Result<String, String> {
    let i = app.ai.acts.iter().position(|a| a.id == id).ok_or(format!("There is no change with id {id}"))?;
    if !app.ai.acts[i].can_undo() {
        return Err("That was already undone".into());
    }
    let leaves = std::mem::take(&mut app.ai.acts[i].leaves);
    let res = revert(app, &leaves);
    app.ai.acts[i].leaves = leaves;
    res?;
    app.ai.acts[i].undone = true;
    apply(app, ctx);
    Ok(app.ai.acts[i].text.clone())
}

/// Settings that live outside `Saved` too.
fn apply(app: &mut App, ctx: &egui::Context) {
    app.apply_theme(ctx);
    if app.s.ui_scale > 0 && app.cli.shot.is_none() {
        let z = app.s.ui_scale as f32 / 100.0;
        if (ctx.zoom_factor() - z).abs() > 0.001 {
            ctx.set_zoom_factor(z);
            app.zoom_seen = Some(z);
        }
    }
    app.save_now();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Cli;
    use serde_json::json;

    fn app() -> (App, egui::Context) {
        let ctx = egui::Context::default();
        // a shot run never writes state.json
        let cli = Cli { shot: Some(String::new()), ..Default::default() };
        (App::new(&ctx, Saved::default(), cli), ctx)
    }

    #[test]
    fn food_is_logged_and_undone() {
        let (mut a, ctx) = app();
        let food = json!({ "items": [{ "name": "Eggs", "kcal": 72, "protein": 6, "qty": 2, "meal": "breakfast" }, { "name": "Toast", "kcal": "90" }] });
        let (v, id) = call(&mut a, &ctx, "t", "log_food", &food).unwrap();
        assert_eq!(v["day"]["eaten_kcal"], json!(234.0));
        let (_, id2) = call(&mut a, &ctx, "t", "log_water", &json!({ "glasses": 2 })).unwrap();
        // the older change comes off on its own; the newer one stays
        undo(&mut a, &ctx, id.unwrap()).unwrap();
        let day = a.s.calories.log.values().next().unwrap();
        assert!(day.items.is_empty() && day.water == 2);
        assert!(undo(&mut a, &ctx, id.unwrap()).is_err());
        undo(&mut a, &ctx, id2.unwrap()).unwrap();
        assert_eq!(a.s.calories.log.values().map(|d| d.water).sum::<u32>(), 0);
    }

    #[test]
    fn older_changes_come_off_on_their_own() {
        let (mut a, ctx) = app();
        let mut go = |a: &mut App, t: &str, v: Value| call(a, &ctx, "t", t, &v).unwrap().1.unwrap();
        let eat = |n: &str| json!({ "items": [{ "name": n, "kcal": 100, "meal": "lunch" }] });
        let one = go(&mut a, "log_food", eat("One"));
        let two = go(&mut a, "log_food", eat("Two"));
        go(&mut a, "log_food", eat("Three"));
        undo(&mut a, &ctx, two).unwrap();
        undo(&mut a, &ctx, one).unwrap();
        let names = |a: &App| a.s.calories.log.values().next().unwrap().items.iter().map(|e| e.food.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&a), ["Three"]);
        // a removed one goes back to its place
        go(&mut a, "log_food", eat("Four"));
        let id = a.s.calories.log.values().next().unwrap().items[0].id;
        let day = a.s.calories.log.keys().next().unwrap().clone();
        let gone = go(&mut a, "remove_food", json!({ "ids": [id], "date": day }));
        undo(&mut a, &ctx, gone).unwrap();
        assert_eq!(names(&a), ["Three", "Four"]);
        // the same for weigh-ins, alarms and widgets
        let w = go(&mut a, "log_weight", json!({ "weight": 80, "unit": "kg", "date": "2026-01-02" }));
        go(&mut a, "log_weight", json!({ "weight": 81, "unit": "kg", "date": "2026-01-03" }));
        let al = go(&mut a, "set_alarm", json!({ "when": "7 am every day" }));
        go(&mut a, "set_alarm", json!({ "when": "8 am every day" }));
        let wi = go(&mut a, "add_widget", json!({ "kind": "notes" }));
        go(&mut a, "add_widget", json!({ "kind": "clock" }));
        let n = a.s.dash.boards[0].widgets.len();
        for id in [w, al, wi] {
            undo(&mut a, &ctx, id).unwrap();
        }
        assert_eq!((a.s.fitness.weights.len(), a.s.alarms.list.len(), a.s.dash.boards[0].widgets.len()), (1, 1, n - 1));
    }

    #[test]
    fn undo_leaves_your_own_changes_alone() {
        let (mut a, ctx) = app();
        let (_, id) = call(&mut a, &ctx, "t", "set_alarm", &json!({ "when": "7:30 am every weekday", "name": "Up" })).unwrap();
        a.s.alarms.list[0].name = "Mine".into();
        assert!(undo(&mut a, &ctx, id.unwrap()).is_err());
        assert_eq!(a.s.alarms.list[0].name, "Mine");
    }

    #[test]
    fn the_goal_follows_the_profile() {
        let (mut a, ctx) = app();
        a.s.calories.worked_out = true;
        let mut go = |a: &mut App, t: &str, v: Value| call(a, &ctx, "t", t, &v).unwrap();
        go(&mut a, "log_weight", json!({ "weight": 80, "unit": "kg" }));
        let (v, _) = go(&mut a, "set_profile", json!({ "birthday": "1990-01-01", "sex": "male", "height_cm": 180, "activity": "Moderate", "aim": "Lose", "avoid": "peanuts" }));
        assert_eq!((v["avoid"].as_str(), v["age"].as_f64()), (Some("peanuts"), crate::ui::profile::age(&a).map(|x| x as f64)));
        let was = a.s.calories.goal;
        go(&mut a, "log_weight", json!({ "weight": 90, "unit": "kg" }));
        // 10 kg more burns 10 * 10 * 1.55 more
        assert!((a.s.calories.goal - was - 155.0).abs() <= 10.0, "{was} {}", a.s.calories.goal);
        assert!(call(&mut a, &ctx, "t", "set_profile", &json!({ "diet": "air" })).is_err());
    }

    #[test]
    fn a_failed_call_changes_nothing() {
        let (mut a, ctx) = app();
        let before = serde_json::to_value(&a.s).unwrap();
        for (t, v) in [
            ("log_food", json!({ "items": [{ "name": "Ok", "kcal": 10 }, { "name": "Bad" }] })),
            ("log_food", json!({ "items": [{ "name": "Huge", "kcal": 1e12 }] })),
            ("log_workout", json!({ "exercises": [{ "name": "Made up lift", "sets": [{ "reps": 5 }] }], "date": "2999-01-01" })),
            ("set_alarm", json!({ "when": "whenever" })),
            ("set_alarm", json!({ "when": "7 am", "date": "2001-01-01" })),
            ("remove_alarm", json!({ "id": 99 })),
            ("add_event", json!({ "title": "x", "date": "2026-02-31" })),
            ("add_widget", json!({ "kind": "nope" })),
            ("set_settings", json!({ "user_name": "x", "theme": "nope" })),
            ("no_such_tool", json!({})),
        ] {
            assert!(call(&mut a, &ctx, "t", t, &v).is_err(), "{t} {v}");
        }
        assert_eq!(before, serde_json::to_value(&a.s).unwrap());
        assert!(a.ai.acts.is_empty());
    }

    #[test]
    fn everyday_things() {
        let (mut a, ctx) = app();
        let mut go = |t: &str, v: Value| call(&mut a, &ctx, "t", t, &v).unwrap_or_else(|e| panic!("{t}: {e}")).0;
        let r = go("log_workout", json!({ "name": "Push", "minutes": 50, "unit": "lb", "exercises": [{ "name": "bench press", "sets": [{ "weight": 135, "reps": 8 }, { "weight": 135, "reps": 6 }] }] }));
        let id = r["id"].as_u64().unwrap();
        let f = go("fitness", json!({ "days": 2 }));
        assert_eq!(f["workouts"][0]["exercises"][0]["name"], "Bench press");
        go("remove_workout", json!({ "id": id }));
        go("log_workout", json!({ "cardio": { "kind": "run", "minutes": 30, "distance": 3 } }));
        go("log_weight", json!({ "weight": 180, "unit": "lb" }));
        let e = go("add_event", json!({ "title": "Dentist", "date": "2030-05-02", "time": "3:30 pm", "remind_minutes": 60 }));
        let c = go("calendar", json!({ "from": "2030-05-02", "days": 1 }));
        assert_eq!((&c["days"][0]["events"][0]["title"], &c["days"][0]["events"][0]["time"]), (&json!("Dentist"), &json!("15:30")));
        go("edit_event", json!({ "id": e["id"], "title": "Dentist again" }));
        go("remove_event", json!({ "id": e["id"] }));
        let t = go("start_timer", json!({ "minutes": 10, "name": "Pasta" }));
        go("timer", json!({ "id": t["id"], "action": "pause" }));
        go("timer", json!({ "id": t["id"], "action": "remove" }));
        let w = go("add_widget", json!({ "kind": "notes", "text": "Milk" }));
        go("edit_widget", json!({ "id": w["id"], "text": "Milk, eggs", "options": { "paper": "Yellow" } }));
        assert!(go("boards", json!({})).to_string().contains("Milk, eggs"));
        go("remove_widget", json!({ "id": w["id"] }));
        go("set_settings", json!({ "theme": "forest", "volume": 40 }));
        go("open_page", json!({ "page": "calories" }));
        for t in ["overview", "profile", "food_day", "list_alarms", "weather", "settings", "search_food"] {
            go(t, json!({ "query": "egg" }));
        }
        assert!(a.page == Page::Calories && a.s.theme == crate::app::ThemeMode::Forest);
        // and all of it comes off again, newest first
        while let Some(id) = a.ai.acts.iter().rev().find(|x| x.can_undo()).map(|x| x.id) {
            undo(&mut a, &ctx, id).unwrap();
        }
        assert!(a.s.fitness.history.is_empty() && a.s.calendar.events.is_empty() && a.s.timers.is_empty());
        assert!(a.s.theme == crate::app::ThemeMode::System);
    }

    /// Every tool in the list runs, and says what it needs in a valid schema.
    #[test]
    fn schemas() {
        let (mut a, ctx) = app();
        for t in tools::list() {
            assert_eq!(t["inputSchema"]["type"], "object");
            for r in t["inputSchema"]["required"].as_array().unwrap() {
                assert!(t["inputSchema"]["properties"].get(r.as_str().unwrap()).is_some(), "{r}");
            }
            if let Err(e) = call(&mut a, &ctx, "t", t["name"].as_str().unwrap(), &json!({})) {
                assert!(!e.contains("no tool"), "{}: {e}", t["name"]);
            }
        }
    }
}
