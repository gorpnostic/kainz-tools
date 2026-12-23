//! Weather: Open-Meteo (free, no key) for the forecast and city search, Windows location for "my location".
//! Apple Weather is the inspiration (a sky hero, an hourly strip, 10-day range bars, detail tiles), drawn in
//! KainzTools' own Fluent cards. Forecasts are cached in state.json, so the page opens instantly and refreshes
//! every 15 minutes while the app runs. Everything is stored metric; °F / mph / in are display-only.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::sys::net::{self, Slot};
use crate::theme::{font, glyph, icon, light, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use serde::{Deserialize, Serialize};

const REFRESH_MS: i64 = 15 * 60_000;
const RETRY_MS: i64 = 60_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Current {
    /// location-local "2026-12-21T14:30"
    pub time: String,
    pub temp: f32,
    pub feels: f32,
    pub humidity: f32,
    pub dew: f32,
    pub is_day: bool,
    pub code: i32,
    pub pressure: f32,
    pub wind: f32,
    pub wind_dir: f32,
    pub gusts: f32,
    pub visibility: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hour {
    pub time: String,
    pub temp: f32,
    pub code: i32,
    pub pop: f32,
    pub is_day: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    pub date: String,
    pub code: i32,
    pub max: f32,
    pub min: f32,
    pub sunrise: String,
    pub sunset: String,
    pub uv: f32,
    pub pop: f32,
    pub precip: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Forecast {
    pub fetched_ms: i64,
    /// IANA zone Open-Meteo resolved for the place ("Asia/Tokyo")
    pub tz: String,
    pub current: Current,
    pub hourly: Vec<Hour>,
    pub daily: Vec<Day>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    /// from Windows location ("My location")
    pub here: bool,
    /// IANA zone ("Asia/Tokyo"); from the city search, or filled in by the first forecast
    pub tz: String,
    pub fc: Option<Forecast>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub places: Vec<Place>,
    pub sel: usize,
    /// None = follow the Windows region (US -> °F)
    pub fahrenheit: Option<bool>,
    /// the all-places grid instead of one place's detail
    pub view_all: bool,
}

#[derive(Default)]
pub struct State {
    pub query: String,
    search: Option<Slot<Vec<Place>>>,
    results: Option<Vec<Place>>,
    fetch: Option<(f64, f64, Slot<Forecast>)>,
    locating: Option<Slot<Place>>,
    pub err: Option<String>,
    /// when the last fetch failed (back off a minute before trying again)
    last_fail: i64,
}

impl State {
    pub fn busy(&self) -> bool {
        self.search.is_some() || self.fetch.is_some() || self.locating.is_some()
    }
}

// ---------------------------------------------------------------- units + codes

pub fn fahrenheit(app: &App) -> bool {
    app.s.weather.fahrenheit.unwrap_or_else(us_region)
}

pub fn us_region() -> bool {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    let loc = String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
    ["-US", "-LR", "-MM"].iter().any(|s| loc.ends_with(s))
}

pub fn temp(c: f32, f: bool) -> String {
    format!("{}\u{00B0}", (if f { c * 9.0 / 5.0 + 32.0 } else { c }).round() as i32)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Sleet,
    Storm,
}

/// WMO weather code -> (label, icon)
pub fn wmo(code: i32) -> (&'static str, Sky) {
    match code {
        0 => ("Clear", Sky::Clear),
        1 => ("Mostly Clear", Sky::Clear),
        2 => ("Partly Cloudy", Sky::Partly),
        3 => ("Cloudy", Sky::Cloudy),
        45 | 48 => ("Foggy", Sky::Fog),
        51 | 53 | 55 => ("Drizzle", Sky::Drizzle),
        56 | 57 => ("Freezing Drizzle", Sky::Sleet),
        61 => ("Light Rain", Sky::Rain),
        63 => ("Rain", Sky::Rain),
        65 => ("Heavy Rain", Sky::Rain),
        66 | 67 => ("Freezing Rain", Sky::Sleet),
        71 => ("Light Snow", Sky::Snow),
        73 => ("Snow", Sky::Snow),
        75 => ("Heavy Snow", Sky::Snow),
        77 => ("Snow Grains", Sky::Snow),
        80 => ("Showers", Sky::Rain),
        81 => ("Rain Showers", Sky::Rain),
        82 => ("Heavy Showers", Sky::Rain),
        85 | 86 => ("Snow Showers", Sky::Snow),
        95 => ("Thunderstorms", Sky::Storm),
        96 | 99 => ("Hail Storms", Sky::Storm),
        _ => ("Unknown", Sky::Cloudy),
    }
}

pub fn label(code: i32, is_day: bool) -> &'static str {
    match (code, is_day) {
        (0, false) => "Clear",
        (1, false) => "Mostly Clear",
        _ => wmo(code).0,
    }
}

/// Sky gradient for the hero card (top, bottom).
pub fn sky_colors(s: Sky, day: bool) -> (Color32, Color32) {
    let c = |h: u32| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
    match (s, day) {
        (Sky::Clear, true) => (c(0x2E6FD0), c(0x6DB3F2)),
        (Sky::Partly, true) => (c(0x3A72BE), c(0x7FB0E0)),
        (Sky::Clear | Sky::Partly, false) => (c(0x0B1533), c(0x243B70)),
        (Sky::Cloudy, true) => (c(0x5C7189), c(0x93A6BB)),
        (Sky::Fog, _) => (c(0x6D7883), c(0xA3ACB5)),
        (Sky::Drizzle | Sky::Rain | Sky::Sleet, true) => (c(0x3D4C5E), c(0x6C7D90)),
        (Sky::Snow, true) => (c(0x7C93AC), c(0xC2D0DE)),
        (Sky::Storm, _) => (c(0x1E2232), c(0x434A63)),
        (_, false) => (c(0x161D2C), c(0x313C52)),
    }
}

/// Temperature colour for the range bars (°C in).
fn temp_color(t: f32) -> Color32 {
    let stops: [(f32, [f32; 3]); 6] = [
        (-10.0, [0.36, 0.55, 0.98]),
        (2.0, [0.35, 0.78, 0.98]),
        (12.0, [0.49, 0.84, 0.54]),
        (20.0, [0.97, 0.82, 0.27]),
        (28.0, [0.96, 0.62, 0.26]),
        (36.0, [0.94, 0.33, 0.27]),
    ];
    let t = t.clamp(stops[0].0, stops[5].0);
    for k in 0..5 {
        let (t0, a) = stops[k];
        let (t1, b) = stops[k + 1];
        if t <= t1 {
            let f = (t - t0) / (t1 - t0);
            let m = |i: usize| ((a[i] + (b[i] - a[i]) * f) * 255.0) as u8;
            return Color32::from_rgb(m(0), m(1), m(2));
        }
    }
    Color32::WHITE
}

// ---------------------------------------------------------------- icons (drawn, so they're crisp and coloured)

const SUN: Color32 = Color32::from_rgb(0xFF, 0xCE, 0x3D);
const RAIN: Color32 = Color32::from_rgb(0x5A, 0xC8, 0xFA);
const BOLT: Color32 = Color32::from_rgb(0xFF, 0xD6, 0x0A);

fn sun(pt: &egui::Painter, c: Pos2, s: f32) {
    pt.circle_filled(c, s * 0.2, SUN);
    for k in 0..8 {
        let a = k as f32 * std::f32::consts::TAU / 8.0;
        let (sn, cs) = a.sin_cos();
        pt.line_segment([c + vec2(cs, sn) * s * 0.29, c + vec2(cs, sn) * s * 0.4], Stroke::new((s * 0.065).max(1.2), SUN));
    }
}

fn moon(pt: &egui::Painter, c: Pos2, s: f32, col: Color32) {
    // a crescent: strip between the left half of a circle and a flatter inner arc
    let r = s * 0.3;
    let mut m = Mesh::default();
    let n = 24;
    for i in 0..=n {
        let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / n as f32;
        let (sn, cs) = a.sin_cos();
        m.colored_vertex(c + vec2(cs * r, -sn * r), col);
        m.colored_vertex(c + vec2(cs * r * 0.35 + r * 0.12, -sn * r), col);
    }
    for i in 0..n as u32 {
        let a = i * 2;
        m.add_triangle(a, a + 1, a + 2);
        m.add_triangle(a + 1, a + 3, a + 2);
    }
    pt.add(Shape::mesh(m));
}

fn cloud(pt: &egui::Painter, c: Pos2, s: f32, col: Color32) {
    pt.circle_filled(c + vec2(-0.17, 0.04) * s, 0.15 * s, col);
    pt.circle_filled(c + vec2(0.02, -0.05) * s, 0.21 * s, col);
    pt.circle_filled(c + vec2(0.2, 0.06) * s, 0.13 * s, col);
    pt.rect_filled(Rect::from_min_max(c + vec2(-0.3, 0.05) * s, c + vec2(0.33, 0.19) * s), w::r((0.07 * s) as u8), col);
}

pub fn draw_icon(pt: &egui::Painter, c: Pos2, s: f32, code: i32, day: bool, cloud_col: Color32) {
    let (_, sky) = wmo(code);
    let grey = cloud_col.lerp_to_gamma(Color32::from_gray(0x70), 0.35);
    match sky {
        Sky::Clear if code == 1 && day => {
            sun(pt, c + vec2(0.0, -0.04) * s, s);
            cloud(pt, c + vec2(0.16, 0.22) * s, s * 0.45, cloud_col);
        }
        Sky::Clear => {
            if day {
                sun(pt, c, s)
            } else {
                moon(pt, c, s, Color32::from_rgb(0xE6, 0xEC, 0xF7))
            }
        }
        Sky::Partly => {
            if day {
                sun(pt, c + vec2(0.13, -0.13) * s, s * 0.82);
            } else {
                moon(pt, c + vec2(0.14, -0.14) * s, s * 0.8, Color32::from_rgb(0xE6, 0xEC, 0xF7));
            }
            cloud(pt, c + vec2(-0.04, 0.08) * s, s * 0.95, cloud_col);
        }
        Sky::Cloudy => {
            cloud(pt, c + vec2(0.12, -0.1) * s, s * 0.7, grey);
            cloud(pt, c + vec2(-0.03, 0.06) * s, s, cloud_col);
        }
        Sky::Fog => {
            cloud(pt, c + vec2(0.0, -0.1) * s, s * 0.9, cloud_col);
            for (k, wd) in [(0, 0.5), (1, 0.36)] {
                let y = c.y + (0.18 + k as f32 * 0.12) * s;
                pt.line_segment([pos2(c.x - wd * s * 0.6, y), pos2(c.x + wd * s * 0.6, y)], Stroke::new(s * 0.06, grey));
            }
        }
        Sky::Drizzle | Sky::Rain | Sky::Sleet | Sky::Snow | Sky::Storm => {
            let cc = if sky == Sky::Storm { grey } else { cloud_col };
            cloud(pt, c + vec2(0.0, -0.12) * s, s, cc);
            let base = c.y + 0.16 * s;
            for k in 0..3 {
                let x = c.x + (k as f32 - 1.0) * 0.17 * s;
                match sky {
                    Sky::Snow => {
                        pt.circle_filled(pos2(x, base + 0.08 * s), s * 0.045, Color32::WHITE);
                        pt.circle_filled(pos2(x - 0.06 * s, base + 0.2 * s), s * 0.04, Color32::WHITE);
                    }
                    Sky::Drizzle => {
                        pt.circle_filled(pos2(x, base + 0.08 * s), s * 0.035, RAIN);
                        pt.circle_filled(pos2(x - 0.05 * s, base + 0.2 * s), s * 0.035, RAIN);
                    }
                    Sky::Sleet if k == 1 => {
                        pt.circle_filled(pos2(x, base + 0.12 * s), s * 0.045, Color32::WHITE);
                    }
                    Sky::Storm if k == 1 => {}
                    _ => {
                        pt.line_segment([pos2(x + 0.04 * s, base + 0.03 * s), pos2(x - 0.04 * s, base + 0.22 * s)], Stroke::new(s * 0.06, RAIN));
                    }
                }
            }
            if sky == Sky::Storm {
                let b = |x: f32, y: f32| c + vec2(x, y) * s;
                pt.add(Shape::convex_polygon(vec![b(0.03, 0.08), b(-0.1, 0.27), b(0.0, 0.27)], BOLT, Stroke::NONE));
                pt.add(Shape::convex_polygon(vec![b(0.03, 0.24), b(0.08, 0.24), b(-0.04, 0.44)], BOLT, Stroke::NONE));
            }
        }
    }
}

pub fn cloud_color(p: &Palette) -> Color32 {
    if p.dark {
        Color32::from_rgb(0xEE, 0xF2, 0xF7)
    } else {
        Color32::from_rgb(0xC9, 0xD3, 0xDE)
    }
}

// ---------------------------------------------------------------- fetching

fn fetch(lat: f64, lon: f64) -> Result<Forecast, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}\
         &current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,pressure_msl,wind_speed_10m,wind_direction_10m,wind_gusts_10m,visibility,dew_point_2m\
         &hourly=temperature_2m,weather_code,precipitation_probability,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max,precipitation_probability_max,precipitation_sum\
         &timezone=auto&forecast_days=10&forecast_hours=25"
    );
    let v: serde_json::Value = serde_json::from_str(&net::get(&url)?).map_err(|_| "Unexpected answer from Open-Meteo".to_string())?;
    let f = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0) as f32;
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
    let cur = &v["current"];
    let current = Current {
        time: s(&cur["time"]),
        temp: f(&cur["temperature_2m"]),
        feels: f(&cur["apparent_temperature"]),
        humidity: f(&cur["relative_humidity_2m"]),
        dew: f(&cur["dew_point_2m"]),
        is_day: cur["is_day"].as_i64() == Some(1),
        code: cur["weather_code"].as_i64().unwrap_or(0) as i32,
        pressure: f(&cur["pressure_msl"]),
        wind: f(&cur["wind_speed_10m"]),
        wind_dir: f(&cur["wind_direction_10m"]),
        gusts: f(&cur["wind_gusts_10m"]),
        visibility: f(&cur["visibility"]),
    };
    let h = &v["hourly"];
    let n = h["time"].as_array().map_or(0, |a| a.len());
    let hourly = (0..n)
        .map(|i| Hour { time: s(&h["time"][i]), temp: f(&h["temperature_2m"][i]), code: h["weather_code"][i].as_i64().unwrap_or(0) as i32, pop: f(&h["precipitation_probability"][i]), is_day: h["is_day"][i].as_i64() == Some(1) })
        .collect();
    let d = &v["daily"];
    let n = d["time"].as_array().map_or(0, |a| a.len());
    let daily = (0..n)
        .map(|i| Day {
            date: s(&d["time"][i]),
            code: d["weather_code"][i].as_i64().unwrap_or(0) as i32,
            max: f(&d["temperature_2m_max"][i]),
            min: f(&d["temperature_2m_min"][i]),
            sunrise: s(&d["sunrise"][i]),
            sunset: s(&d["sunset"][i]),
            uv: f(&d["uv_index_max"][i]),
            pop: f(&d["precipitation_probability_max"][i]),
            precip: f(&d["precipitation_sum"][i]),
        })
        .collect();
    if current.time.is_empty() {
        return Err("Open-Meteo sent no current weather".into());
    }
    Ok(Forecast { fetched_ms: crate::sys::now_ms(), tz: s(&v["timezone"]), current, hourly, daily })
}

pub fn search(q: String) -> Result<Vec<Place>, String> {
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=en&format=json", net::enc(&q));
    let v: serde_json::Value = serde_json::from_str(&net::get(&url)?).map_err(|_| "Unexpected answer".to_string())?;
    let list = v["results"].as_array().cloned().unwrap_or_default();
    Ok(list
        .iter()
        .map(|r| Place {
            name: r["name"].as_str().unwrap_or("?").to_string(),
            region: [r["admin1"].as_str(), r["country"].as_str()].iter().flatten().cloned().collect::<Vec<_>>().join(", "),
            lat: r["latitude"].as_f64().unwrap_or(0.0),
            lon: r["longitude"].as_f64().unwrap_or(0.0),
            tz: r["timezone"].as_str().unwrap_or("").to_string(),
            ..Default::default()
        })
        .collect())
}

/// Every frame: collect finished requests, refresh the selected place when stale.
pub fn pump(app: &mut App) {
    let now = crate::sys::now_ms();
    if let Some(r) = net::take(&mut app.weather.search) {
        match r {
            Ok(v) => app.weather.results = Some(v),
            Err(e) => app.weather.err = Some(e),
        }
    }
    if let Some(r) = net::take(&mut app.weather.locating) {
        match r {
            Ok(pl) => {
                app.s.weather.places.retain(|p| !p.here);
                app.s.weather.places.insert(0, pl);
                app.s.weather.sel = 0;
                app.weather.err = None;
            }
            Err(e) => app.weather.err = Some(e),
        }
    }
    let done = app.weather.fetch.as_ref().and_then(|(lat, lon, slot)| slot.lock().unwrap().take().map(|r| (*lat, *lon, r)));
    if let Some((lat, lon, r)) = done {
        app.weather.fetch = None;
        match r {
            Ok(fc) => {
                for p in app.s.weather.places.iter_mut().filter(|p| p.lat == lat && p.lon == lon) {
                    if p.tz.is_empty() {
                        p.tz = fc.tz.clone();
                    }
                    p.fc = Some(fc.clone());
                }
                app.weather.err = None;
            }
            Err(e) => {
                app.weather.err = Some(e);
                app.weather.last_fail = now;
            }
        }
    }
    if app.cli.demo || app.cli.shot.is_some() || app.weather.fetch.is_some() || now - app.weather.last_fail < RETRY_MS {
        return;
    }
    // the selected place first, then any other stale one (one request at a time)
    let sel = app.s.weather.sel.min(app.s.weather.places.len().saturating_sub(1));
    let stale = |pl: &Place| pl.fc.as_ref().is_none_or(|f| now - f.fetched_ms > REFRESH_MS);
    let next = app.s.weather.places.get(sel).filter(|pl| stale(pl)).or_else(|| app.s.weather.places.iter().find(|pl| stale(pl)));
    if let Some(pl) = next {
        let (lat, lon) = (pl.lat, pl.lon);
        app.weather.fetch = Some((lat, lon, net::spawn(move || fetch(lat, lon))));
    }
}

pub fn add_place(app: &mut App, pl: Place) {
    if let Some(i) = app.s.weather.places.iter().position(|p| (p.lat - pl.lat).abs() < 0.01 && (p.lon - pl.lon).abs() < 0.01) {
        app.s.weather.sel = i;
    } else {
        app.s.weather.places.push(pl);
        app.s.weather.sel = app.s.weather.places.len() - 1;
    }
    app.weather.last_fail = 0;
    app.weather.results = None;
    app.weather.query.clear();
    app.s.weather.view_all = false;
}

fn use_my_location(app: &mut App) {
    if app.weather.locating.is_some() {
        return;
    }
    app.weather.err = None;
    app.weather.locating = Some(net::spawn(|| {
        let (lat, lon) = net::locate()?;
        let (name, region) = net::place_name(lat, lon).unwrap_or(("My Location".into(), String::new()));
        Ok(Place { name, region, lat, lon, here: true, tz: String::new(), fc: None })
    }));
}

pub fn selected(app: &App) -> Option<&Place> {
    let w = &app.s.weather;
    w.places.get(w.sel.min(w.places.len().saturating_sub(1)))
}

// ---------------------------------------------------------------- page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let now = crate::sys::now_ms();
    let f = fahrenheit(app);
    let sub = match (&app.weather.err, selected(app).and_then(|pl| pl.fc.as_ref())) {
        (Some(e), _) => e.clone(),
        _ if app.weather.locating.is_some() => "Finding you...".into(),
        _ if app.weather.fetch.is_some() => "Updating...".into(),
        (None, Some(fc)) => {
            let mins = (now - fc.fetched_ms) / 60_000;
            if mins < 1 { "Updated just now".into() } else { format!("Updated {mins} min ago") }
        }
        _ => "Open-Meteo, no account needed".into(),
    };
    let body = crate::app::page_title(ui, &p, content, "Weather", &sub);

    // ---- top right: search, my location, units
    let ur = Rect::from_min_size(pos2(body.right() - 96.0, content.top() + 15.0), vec2(96.0, 32.0));
    let ui_f = cards::segmented(ui, &p, ur, Id::new("wx-unit"), &["\u{00B0}C", "\u{00B0}F"], f as usize);
    if let Some(i) = ui_f {
        app.s.weather.fahrenheit = Some(i == 1);
    }
    let lr = Rect::from_min_size(pos2(ur.left() - 44.0, ur.top()), vec2(36.0, 32.0));
    if cards::tool_button(ui, &p, lr, Id::new("wx-here"), "\u{E81D}", "Use my location (Windows location)") {
        use_my_location(app);
    }
    let ar = Rect::from_min_size(pos2(lr.left() - 40.0, ur.top()), vec2(36.0, 32.0));
    if !app.s.weather.places.is_empty() {
        let on = app.s.weather.view_all;
        if on {
            ui.painter().rect_filled(ar, w::r(6), p.accent.gamma_multiply(0.22));
        }
        if cards::tool_button(ui, &p, ar, Id::new("wx-all"), "\u{E8A9}", if on { "Back to the forecast" } else { "All places" }) {
            app.s.weather.view_all = !on;
        }
    }
    let sr = Rect::from_min_size(pos2(ar.left() - 8.0 - 250.0, ur.top()), vec2(250.0, 32.0));
    let sid = Id::new("wx-search");
    let resp = w::text_box(ui, &p, sr, sid, &mut app.weather.query, "Search a city", Some(glyph::SEARCH));
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !app.weather.query.trim().is_empty() {
        let q = app.weather.query.trim().to_string();
        app.weather.err = None;
        app.weather.search = Some(net::spawn(move || search(q)));
    }
    if resp.changed() {
        app.weather.results = None;
    }
    results_flyout(app, ui, sr);

    // ---- saved places as pills, after the title
    let title_w = ui.painter().layout_no_wrap("Weather".into(), semi(24.0), p.text).size().x;
    let sub_w = ui.painter().layout_no_wrap(sub.clone(), font(13.0), p.text3).size().x;
    let mut x = content.left() + 28.0 + title_w + 14.0 + sub_w + 24.0;
    let mut remove = None;
    for (i, pl) in app.s.weather.places.iter().enumerate() {
        let label = if pl.here { format!("\u{E81D}  {}", pl.name) } else { pl.name.clone() };
        let g = ui.painter().layout_no_wrap(pl.name.clone(), font(13.0), p.text);
        let pw = g.size().x + if pl.here { 44.0 } else { 26.0 };
        let r = Rect::from_min_size(pos2(x, ur.top()), vec2(pw, 32.0));
        if r.right() > sr.left() - 12.0 {
            break;
        }
        let resp = ui.interact(r, Id::new("wx-pl").with(i), Sense::click());
        let on = i == app.s.weather.sel;
        ui.painter().rect_filled(r, w::r(16), if on { p.accent } else if resp.hovered() { p.hover } else { p.card });
        if !on {
            ui.painter().rect_stroke(r, w::r(16), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        }
        let col = if on { p.on_accent } else { p.text };
        if pl.here {
            ui.painter().text(pos2(r.left() + 18.0, r.center().y), Align2::CENTER_CENTER, "\u{E81D}", icon(11.0), col);
            ui.painter().text(pos2(r.left() + 31.0, r.center().y), Align2::LEFT_CENTER, &pl.name, font(13.0), col);
        } else {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, &pl.name, font(13.0), col);
        }
        if resp.clicked() {
            app.s.weather.sel = i;
        }
        if resp.secondary_clicked() {
            remove = Some(i);
        }
        let _ = resp.on_hover_text(format!("{}{}  (right-click removes)", label, if pl.region.is_empty() { String::new() } else { format!(", {}", pl.region) }));
        x = r.right() + 8.0;
    }
    if let Some(i) = remove {
        app.s.weather.places.remove(i);
        app.s.weather.sel = app.s.weather.sel.min(app.s.weather.places.len().saturating_sub(1));
    }

    let Some(pl) = selected(app).cloned() else {
        empty_state(app, ui, body);
        return;
    };
    if app.s.weather.view_all {
        all_places(app, ui, body, content);
        return;
    }
    let Some(fc) = pl.fc.clone() else {
        ui.painter().text(body.center(), Align2::CENTER_CENTER, if app.weather.err.is_some() { "Couldn't load the forecast" } else { "Loading the forecast..." }, font(14.0), p.text2);
        return;
    };

    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    cui.set_clip_rect(Rect::from_min_max(body.min - vec2(2.0, 2.0), pos2(body.right() + 14.0, content.bottom())));
    egui::ScrollArea::vertical().id_salt("wx").auto_shrink([false, false]).show(&mut cui, |ui| {
        let wd = body.width() - 4.0;
        let two = wd > 860.0;
        let gap = 16.0;
        let hero_h = 300.0;
        let hourly_h = 152.0;
        let tile_h = 118.0;
        let tiles_cols = if two { 4 } else { 2 };
        let tile_rows = 8usize.div_ceil(tiles_cols);
        let days_h = if two { hero_h + gap + hourly_h } else { 52.0 + 42.0 * fc.daily.len() as f32 };
        let total = if two { days_h } else { hero_h + gap + hourly_h + gap + days_h } + gap + tile_rows as f32 * (tile_h + gap);
        let (area, _) = ui.allocate_exact_size(vec2(wd, total), Sense::hover());
        let lw = if two { ((wd - gap) * 0.5).floor() } else { wd };
        let hero = Rect::from_min_size(area.min, vec2(lw, hero_h));
        let hourly_r = Rect::from_min_size(pos2(area.left(), hero.bottom() + gap), vec2(lw, hourly_h));
        let days_r = if two { Rect::from_min_size(pos2(area.left() + lw + gap, area.top()), vec2(wd - lw - gap, days_h)) } else { Rect::from_min_size(pos2(area.left(), hourly_r.bottom() + gap), vec2(wd, days_h)) };
        hero_card(ui, &p, hero, &pl, &fc, f);
        hourly_card(ui, &p, hourly_r, &fc, f);
        days_card(ui, &p, days_r, &fc, f);
        let ty = days_r.bottom().max(hourly_r.bottom()) + gap;
        let tw = (wd - gap * (tiles_cols as f32 - 1.0)) / tiles_cols as f32;
        for k in 0..8 {
            let r = Rect::from_min_size(pos2(area.left() + (k % tiles_cols) as f32 * (tw + gap), ty + (k / tiles_cols) as f32 * (tile_h + gap)), vec2(tw, tile_h));
            tile(ui, &p, r, k, &fc, f);
        }
    });
}

fn results_flyout(app: &mut App, ui: &mut Ui, sr: Rect) {
    let p = app.pal.clone();
    let searching = app.weather.search.is_some();
    let Some(list) = app.weather.results.clone().or(if searching { Some(Vec::new()) } else { None }) else { return };
    let (pick, close) = place_flyout(ui, &p, sr, &list, searching, "wx");
    if let Some(pl) = pick {
        add_place(app, pl);
    }
    if close {
        app.weather.results = None;
    }
}

/// Search hits under a search box (shared by Weather and Time). Returns (picked place, should close).
pub fn place_flyout(ui: &mut Ui, p: &Palette, sr: Rect, list: &[Place], searching: bool, salt: &str) -> (Option<Place>, bool) {
    let ctx = ui.ctx().clone();
    let rows = list.len().max(1);
    let fr = Rect::from_min_size(pos2(sr.left(), sr.bottom() + 4.0), vec2(sr.width().max(300.0), 8.0 + 48.0 * rows as f32));
    let mut pick = None;
    // background and rows in one area (a separate background layer could end up above the rows)
    egui::Area::new(Id::new("hits").with(salt)).fade_in(false).order(egui::Order::Tooltip).fixed_pos(fr.min).show(&ctx, |aui| {
        let painter = aui.painter().clone().with_clip_rect(ctx.content_rect());
        for i in 1..=6 {
            painter.rect_filled(fr.expand(i as f32).translate(vec2(0.0, i as f32 * 0.6)), w::r(8 + i as u8), Color32::from_black_alpha(if p.dark { 14 } else { 6 }));
        }
        painter.rect_filled(fr, w::r(8), p.flyout);
        painter.rect_stroke(fr, w::r(8), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
        if list.is_empty() {
            painter.text(pos2(fr.left() + 16.0, fr.top() + 28.0), Align2::LEFT_CENTER, if searching { "Searching..." } else { "No place by that name" }, font(14.0), p.text2);
        }
        aui.allocate_rect(fr, Sense::hover());
        for (i, pl) in list.iter().enumerate() {
            let ir = Rect::from_min_size(pos2(fr.left() + 4.0, fr.top() + 4.0 + 48.0 * i as f32), vec2(fr.width() - 8.0, 46.0));
            let r = aui.interact(ir, Id::new("hit").with((salt, i)), Sense::click());
            if r.hovered() {
                aui.painter().rect_filled(ir, w::r(4), p.hover);
            }
            aui.painter().text(pos2(ir.left() + 20.0, ir.center().y), Align2::CENTER_CENTER, "\u{E81D}", icon(14.0), p.text2);
            aui.painter().text(pos2(ir.left() + 42.0, ir.center().y - 8.0), Align2::LEFT_CENTER, &pl.name, font(14.0), p.text);
            aui.painter().text(pos2(ir.left() + 42.0, ir.center().y + 10.0), Align2::LEFT_CENTER, &pl.region, font(12.0), p.text2);
            if r.clicked() {
                pick = Some(pl.clone());
            }
        }
    });
    // click elsewhere / Esc closes
    let close = !searching && (ctx.input(|i| i.key_pressed(egui::Key::Escape)) || (ctx.input(|i| i.pointer.any_pressed()) && !ctx.input(|i| i.pointer.interact_pos()).is_some_and(|q| fr.contains(q) || sr.contains(q))));
    (pick, close)
}

/// Every saved place at a glance (Apple's locations list): sky card with local time, temp, condition, H/L.
/// Click opens it; right-click for Time / remove.
fn all_places(app: &mut App, ui: &mut Ui, body: Rect, content: Rect) {
    let p = app.pal.clone();
    let f = fahrenheit(app);
    let h12 = super::clock::h12(app);
    let gap = 16.0;
    let cols = if body.width() > 860.0 { 3 } else if body.width() > 540.0 { 2 } else { 1 };
    let cw = (body.width() - 4.0 - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = 150.0;
    let places = app.s.weather.places.clone();
    let mut add_tile = false;
    let mut open = None;
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    cui.set_clip_rect(Rect::from_min_max(body.min - vec2(2.0, 2.0), pos2(body.right() + 14.0, content.bottom())));
    egui::ScrollArea::vertical().id_salt("wx-all").auto_shrink([false, false]).show(&mut cui, |ui| {
        let rows = (places.len() + 1).div_ceil(cols);
        let (area, _) = ui.allocate_exact_size(vec2(body.width() - 4.0, rows as f32 * (ch + gap)), Sense::hover());
        // the last cell: add a place (focuses the search box)
        let k = places.len();
        let ar = Rect::from_min_size(pos2(area.left() + (k % cols) as f32 * (cw + gap), area.top() + (k / cols) as f32 * (ch + gap)), vec2(cw, ch));
        if cards::drop_zone(ui, &p, ar, Id::new("wx-add"), "Add a place", "search any city, top right", glyph::ADD, false).clicked() {
            add_tile = true;
        }
        for (i, pl) in places.iter().enumerate() {
            let r = Rect::from_min_size(pos2(area.left() + (i % cols) as f32 * (cw + gap), area.top() + (i / cols) as f32 * (ch + gap)), vec2(cw, ch));
            let resp = ui.interact(r, Id::new("wx-card").with(i), Sense::click());
            let (code, day) = pl.fc.as_ref().map_or((3, true), |fc| (fc.current.code, fc.current.is_day));
            let (top, bottom) = sky_colors(wmo(code).1, day);
            let pt = ui.painter().with_clip_rect(r);
            gradient_card(&pt, &p, r, top, bottom);
            if day && matches!(wmo(code).1, Sky::Clear | Sky::Partly) {
                cards::glow(&pt, r, pos2(r.right() - 40.0, r.top()), r.width() * 0.6, Color32::from_rgb(0xFF, 0xF3, 0xC8), 0.35);
            }
            if resp.hovered() {
                pt.rect_filled(r, 0.0, Color32::from_white_alpha(10));
            }
            ui.painter().rect_stroke(r.expand(4.0), w::r(12), Stroke::new(7.0, p.window), StrokeKind::Inside);
            let white = Color32::WHITE;
            let soft = white.gamma_multiply(0.8);
            let clip = ui.painter().with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 110.0, r.bottom())));
            let g = clip.layout_no_wrap(pl.name.clone(), semi(18.0), white);
            let nw = g.size().x;
            clip.galley(pos2(r.left() + 18.0, r.top() + 30.0 - g.size().y / 2.0), g, white);
            if pl.here {
                clip.text(pos2(r.left() + 18.0 + nw + 8.0, r.top() + 31.0), Align2::LEFT_CENTER, "\u{E81D}", icon(12.0), soft);
            }
            let tz = if pl.tz.is_empty() { pl.fc.as_ref().map(|fc| fc.tz.clone()).unwrap_or_default() } else { pl.tz.clone() };
            let sub = match (super::clock::time_in(&tz, h12), super::clock::offset_from_here(&tz)) {
                (Some(t), Some(o)) if o != 0 => format!("{t}  \u{00B7}  {}", super::clock::fmt_offset(o)),
                (Some(t), _) => t,
                _ => pl.region.clone(),
            };
            clip.text(pos2(r.left() + 18.0, r.top() + 54.0), Align2::LEFT_CENTER, sub, font(13.0), soft);
            match &pl.fc {
                Some(fc) => {
                    ui.painter().text(pos2(r.right() - 18.0, r.top() + 44.0), Align2::RIGHT_CENTER, temp(fc.current.temp, f), light(52.0), white);
                    draw_icon(ui.painter(), pos2(r.left() + 30.0, r.bottom() - 26.0), 26.0, fc.current.code, fc.current.is_day, Color32::from_white_alpha(235));
                    ui.painter().text(pos2(r.left() + 52.0, r.bottom() - 26.0), Align2::LEFT_CENTER, label(fc.current.code, fc.current.is_day), font(13.0), white);
                    if let Some(d) = fc.daily.first() {
                        ui.painter().text(pos2(r.right() - 18.0, r.bottom() - 26.0), Align2::RIGHT_CENTER, format!("H:{}  L:{}", temp(d.max, f), temp(d.min, f)), semi(13.0), white);
                    }
                }
                None => {
                    ui.painter().text(pos2(r.left() + 18.0, r.bottom() - 22.0), Align2::LEFT_CENTER, "Loading...", font(13.0), soft);
                }
            }
            if resp.clicked() {
                open = Some(i);
            }
            if resp.secondary_clicked() {
                let in_time = app.s.clock.cities.iter().any(|c| (c.lat - pl.lat).abs() < 0.01 && (c.lon - pl.lon).abs() < 0.01);
                let mut items = vec![w::MenuItem::act(w::sid(format!("wxp:open:{i}")), "Open forecast", "\u{E753}")];
                if !in_time {
                    items.push(w::MenuItem::act(w::sid(format!("wxp:time:{i}")), "Add to Time", "\u{E909}"));
                }
                items.push(w::MenuItem::Sep);
                items.push(w::MenuItem::act(w::sid(format!("wxp:rm:{i}")), "Remove", glyph::DELETE));
                app.open_menu(ui.ctx(), ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.center()), items);
            }
        }
    });
    if let Some(i) = open {
        app.s.weather.sel = i;
        app.s.weather.view_all = false;
    }
    if add_tile {
        ui.memory_mut(|m| m.request_focus(Id::new("wx-search")));
    }
    if let Some(id) = app.take_pick("wxp:") {
        let mut it = id.split(':').skip(1);
        let (what, i) = (it.next().unwrap_or(""), it.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(usize::MAX));
        if let Some(pl) = app.s.weather.places.get(i).cloned() {
            match what {
                "open" => {
                    app.s.weather.sel = i;
                    app.s.weather.view_all = false;
                }
                "time" => super::clock::add_city(app, pl),
                "rm" => {
                    app.s.weather.places.remove(i);
                    app.s.weather.sel = app.s.weather.sel.min(app.s.weather.places.len().saturating_sub(1));
                    if app.s.weather.places.is_empty() {
                        app.s.weather.view_all = false;
                    }
                }
                _ => {}
            }
        }
    }
}

fn empty_state(app: &mut App, ui: &mut Ui, body: Rect) {
    let p = app.pal.clone();
    let c = pos2(body.center().x, body.top() + body.height() * 0.36);
    draw_icon(ui.painter(), c, 120.0, 2, true, cloud_color(&p));
    ui.painter().text(c + vec2(0.0, 92.0), Align2::CENTER_CENTER, "Where should I check?", semi(20.0), p.text);
    ui.painter().text(c + vec2(0.0, 120.0), Align2::CENTER_CENTER, "Search a city at the top right, or use your location", font(13.0), p.text2);
    let br = Rect::from_center_size(c + vec2(0.0, 170.0), vec2(200.0, 36.0));
    let label = if app.weather.locating.is_some() { "Finding you..." } else { "Use my location" };
    if cards::icon_text_button(ui, &p, br, Id::new("wx-here-big"), "\u{E81D}", label, true) {
        use_my_location(app);
    }
}

/// A vertical gradient with rounded corners (masked with the page colour, like the colour square).
pub fn gradient_card(pt: &egui::Painter, p: &Palette, r: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(r.left_top(), top);
    m.colored_vertex(r.right_top(), top);
    m.colored_vertex(r.left_bottom(), bottom);
    m.colored_vertex(r.right_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    pt.add(Shape::mesh(m));
    let _ = p;
}

/// `gradient_card` with real rounded corners (a soft 1 px edge), for cards that sit on a picture or the sky.
pub fn rounded_gradient(pt: &egui::Painter, r: Rect, radius: f32, top: Color32, bottom: Color32) {
    let at = |y: f32| crate::theme::mix(top, bottom, ((y - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0));
    let mut m = Mesh::default();
    m.colored_vertex(r.center(), at(r.center().y));
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let corners = [
        (pos2(r.right() - rad, r.top() + rad), -90.0f32),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), 90.0),
        (pos2(r.left() + rad, r.top() + rad), 180.0),
    ];
    const STEPS: u32 = 8;
    for (c, a0) in corners {
        for i in 0..=STEPS {
            let a = (a0 + 90.0 * i as f32 / STEPS as f32).to_radians();
            let d = vec2(a.cos(), a.sin());
            let inner = c + d * (rad - 0.5);
            m.colored_vertex(inner, at(inner.y));
            m.colored_vertex(c + d * (rad + 0.5), Color32::TRANSPARENT);
        }
    }
    let n = 4 * (STEPS + 1);
    for i in 0..n {
        let (a, b) = (1 + i * 2, 1 + (i + 1) % n * 2);
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b);
        m.add_triangle(b, a + 1, b + 1);
    }
    pt.add(Shape::mesh(m));
}

fn hero_card(ui: &Ui, p: &Palette, r: Rect, pl: &Place, fc: &Forecast, f: bool) {
    let cur = &fc.current;
    let (_, sky) = wmo(cur.code);
    let (top, bottom) = sky_colors(sky, cur.is_day);
    let pt = ui.painter().with_clip_rect(r);
    gradient_card(&pt, p, r, top, bottom);
    // scenery: sun glow, soft clouds, stars, rain streaks; static, so it costs nothing between frames
    let white = Color32::WHITE;
    if cur.is_day && matches!(sky, Sky::Clear | Sky::Partly) {
        cards::glow(&pt, r, pos2(r.left() + r.width() * 0.18, r.top() + 10.0), r.width() * 0.75, Color32::from_rgb(0xFF, 0xF3, 0xC8), 0.5);
    }
    if !cur.is_day && !matches!(sky, Sky::Storm | Sky::Rain | Sky::Snow) {
        let mut seed = 7u32;
        for _ in 0..46 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let x = r.left() + (seed >> 8) as f32 % r.width();
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let y = r.top() + (seed >> 8) as f32 % (r.height() * 0.7);
            let a = 0.25 + ((seed >> 4) % 60) as f32 / 100.0;
            pt.circle_filled(pos2(x, y), if seed % 7 == 0 { 1.3 } else { 0.8 }, white.gamma_multiply(a));
        }
    }
    if !matches!(sky, Sky::Clear) {
        let a = if matches!(sky, Sky::Partly) { 0.10 } else { 0.16 };
        // soft cloud banks: clusters of radial puffs (no hard edges)
        let banks = [(0.12, 52.0, 150.0, 1.0), (0.86, 30.0, 170.0, 0.9), (0.5, r.height() - 6.0, 210.0, 0.7)];
        for (fx, y, sz, k) in banks {
            let c = pos2(r.left() + r.width() * fx, r.top() + y);
            for (dx, dy, rr) in [(-0.45, 0.12, 0.55), (0.0, -0.12, 0.7), (0.42, 0.06, 0.55), (0.12, 0.22, 0.5)] {
                cards::glow(&pt, r, c + vec2(dx, dy) * sz, rr * sz, white, a * k * 2.0);
            }
        }
    }
    if matches!(sky, Sky::Rain | Sky::Drizzle | Sky::Storm | Sky::Sleet) {
        let mut seed = 3u32;
        for _ in 0..60 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let x = r.left() + (seed >> 8) as f32 % (r.width() + 40.0);
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let y = r.top() + (seed >> 8) as f32 % r.height();
            pt.line_segment([pos2(x, y), pos2(x - 5.0, y + 16.0)], Stroke::new(1.0, white.gamma_multiply(0.12)));
        }
    }
    if matches!(sky, Sky::Snow) {
        let mut seed = 11u32;
        for _ in 0..70 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let x = r.left() + (seed >> 8) as f32 % r.width();
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let y = r.top() + (seed >> 8) as f32 % r.height();
            pt.circle_filled(pos2(x, y), 1.0 + (seed % 3) as f32 * 0.6, white.gamma_multiply(0.5));
        }
    }
    // round the corners
    ui.painter().rect_stroke(r.expand(4.0), w::r(12), Stroke::new(7.0, p.window), StrokeKind::Inside);

    let cx = r.center().x;
    let shadow = Color32::from_black_alpha(40);
    let txt = |y: f32, s: &str, fid: egui::FontId, col: Color32| {
        ui.painter().text(pos2(cx, y + 1.0), Align2::CENTER_CENTER, s, fid.clone(), shadow);
        ui.painter().text(pos2(cx, y), Align2::CENTER_CENTER, s, fid, col);
    };
    let cap = if pl.here { "MY LOCATION".to_string() } else { pl.region.to_uppercase() };
    txt(r.top() + 34.0, &cap, semi(11.0), white.gamma_multiply(0.85));
    txt(r.top() + 62.0, &pl.name, font(26.0), white);
    txt(r.top() + 138.0, &temp(cur.temp, f), light(92.0), white);
    txt(r.top() + 212.0, label(cur.code, cur.is_day), semi(16.0), white);
    if let Some(d) = fc.daily.first() {
        txt(r.top() + 238.0, &format!("H:{}  L:{}", temp(d.max, f), temp(d.min, f)), semi(16.0), white);
    }
    txt(r.bottom() - 22.0, &format!("Feels like {}", temp(cur.feels, f)), font(12.0), white.gamma_multiply(0.75));
}

fn card_head(ui: &Ui, p: &Palette, r: Rect, g: &str, title: &str, note: &str) -> f32 {
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 16.0, r.top() + 20.0), Align2::LEFT_CENTER, g, icon(11.0), p.text2);
    ui.painter().text(pos2(r.left() + 34.0, r.top() + 20.0), Align2::LEFT_CENTER, title, semi(11.0), p.text2);
    if !note.is_empty() {
        let clip = ui.painter().with_clip_rect(r.shrink(4.0));
        let tw = ui.painter().layout_no_wrap(title.to_string(), semi(11.0), p.text2).size().x;
        clip.text(pos2(r.left() + 34.0 + tw + 12.0, r.top() + 20.0), Align2::LEFT_CENTER, note, font(12.0), p.text3);
    }
    ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 38.0), vec2(r.width() - 32.0, 1.0)), 0.0, p.divider);
    r.top() + 38.0
}

/// "14:00" -> "14" (or "2PM" with °F, which tracks US habits)
pub fn hour_label(time: &str, us: bool) -> String {
    let h: i32 = time.get(11..13).and_then(|x| x.parse().ok()).unwrap_or(0);
    if us {
        format!("{}{}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h:02}")
    }
}

fn clock(time: &str, us: bool) -> String {
    let h: i32 = time.get(11..13).and_then(|x| x.parse().ok()).unwrap_or(0);
    let m = time.get(14..16).unwrap_or("00");
    if us {
        format!("{}:{m} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
    } else {
        format!("{h:02}:{m}")
    }
}

fn hourly_card(ui: &mut Ui, p: &Palette, r: Rect, fc: &Forecast, f: bool) {
    // a one-line outlook, like Apple's "Rain expected around 3PM"
    let now_group = wmo(fc.current.code).1;
    let wet = |s: Sky| matches!(s, Sky::Rain | Sky::Drizzle | Sky::Storm | Sky::Snow | Sky::Sleet);
    let note = match fc.hourly.iter().skip(1).find(|h| wet(wmo(h.code).1) != wet(now_group) || (wet(wmo(h.code).1) && h.pop >= 50.0 && !wet(now_group))) {
        Some(h) if wet(wmo(h.code).1) => format!("{} expected around {}", wmo(h.code).0, clock(&h.time, f)),
        Some(h) => format!("Drying up around {}", clock(&h.time, f)),
        None if wet(now_group) => format!("{} for the next 24 hours", wmo(fc.current.code).0),
        None => "No rain in the next 24 hours".into(),
    };
    let top = card_head(ui, p, r, glyph::CLOCK, "HOURLY FORECAST", &note);
    let inner = Rect::from_min_max(pos2(r.left() + 6.0, top + 2.0), pos2(r.right() - 6.0, r.bottom() - 4.0));
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    cui.set_clip_rect(inner);
    let cw = 58.0;
    let cc = cloud_color(p);
    egui::ScrollArea::horizontal().id_salt("wx-hourly").auto_shrink([false, false]).show(&mut cui, |ui| {
        let (area, _) = ui.allocate_exact_size(vec2(cw * fc.hourly.len() as f32 + 8.0, inner.height() - 6.0), Sense::hover());
        for (i, h) in fc.hourly.iter().enumerate() {
            let x = area.left() + 4.0 + i as f32 * cw + cw / 2.0;
            let t = if i == 0 { "Now".to_string() } else { hour_label(&h.time, f) };
            ui.painter().text(pos2(x, area.top() + 18.0), Align2::CENTER_CENTER, t, if i == 0 { semi(13.0) } else { font(13.0) }, p.text);
            let (code, day) = if i == 0 { (fc.current.code, fc.current.is_day) } else { (h.code, h.is_day) };
            draw_icon(ui.painter(), pos2(x, area.top() + 50.0), 30.0, code, day, cc);
            if h.pop >= 20.0 && i > 0 {
                ui.painter().text(pos2(x, area.top() + 72.0), Align2::CENTER_CENTER, format!("{:.0}%", (h.pop / 10.0).round() * 10.0), semi(10.0), RAIN);
            }
            let tv = if i == 0 { fc.current.temp } else { h.temp };
            ui.painter().text(pos2(x, area.top() + 92.0), Align2::CENTER_CENTER, temp(tv, f), semi(15.0), p.text);
        }
    });
}

const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

fn weekday(date: &str) -> &'static str {
    let n: Vec<i64> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    if n.len() < 3 {
        return "";
    }
    let (y, m, d) = (n[0], n[1], n[2]);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    WEEKDAYS[days.rem_euclid(7) as usize]
}

fn days_card(ui: &Ui, p: &Palette, r: Rect, fc: &Forecast, f: bool) {
    let top = card_head(ui, p, r, "\u{E787}", &format!("{}-DAY FORECAST", fc.daily.len()), "");
    let n = fc.daily.len().max(1);
    let rh = (r.bottom() - top - 6.0) / n as f32;
    let lo = fc.daily.iter().map(|d| d.min).fold(f32::MAX, f32::min);
    let hi = fc.daily.iter().map(|d| d.max).fold(f32::MIN, f32::max);
    let span = (hi - lo).max(1.0);
    let cc = cloud_color(p);
    for (i, d) in fc.daily.iter().enumerate() {
        let y = top + 3.0 + rh * (i as f32 + 0.5);
        if i > 0 {
            ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 16.0, top + 3.0 + rh * i as f32), vec2(r.width() - 32.0, 1.0)), 0.0, p.divider.gamma_multiply(0.6));
        }
        let name = if i == 0 { "Today" } else { weekday(&d.date) };
        ui.painter().text(pos2(r.left() + 18.0, y), Align2::LEFT_CENTER, name, font(14.0), p.text);
        let ix = r.left() + 100.0;
        let wet = d.pop >= 30.0 && !matches!(wmo(d.code).1, Sky::Clear | Sky::Partly | Sky::Cloudy);
        draw_icon(ui.painter(), pos2(ix, y - if wet { 5.0 } else { 0.0 }), 24.0, d.code, true, cc);
        if wet {
            ui.painter().text(pos2(ix, y + 11.0), Align2::CENTER_CENTER, format!("{:.0}%", (d.pop / 10.0).round() * 10.0), semi(9.0), RAIN);
        }
        let bar_l = r.left() + 186.0;
        let bar_r = r.right() - 60.0;
        ui.painter().text(pos2(bar_l - 12.0, y), Align2::RIGHT_CENTER, temp(d.min, f), font(14.0), p.text2);
        ui.painter().text(pos2(r.right() - 16.0, y), Align2::RIGHT_CENTER, temp(d.max, f), font(14.0), p.text);
        // range bar: track, then this day's span coloured by temperature
        let track = Rect::from_min_max(pos2(bar_l, y - 2.5), pos2(bar_r, y + 2.5));
        ui.painter().rect_filled(track, w::r(3), if p.dark { Color32::from_black_alpha(90) } else { p.g(0xE2) });
        let x0 = bar_l + (d.min - lo) / span * (bar_r - bar_l);
        let x1 = bar_l + (d.max - lo) / span * (bar_r - bar_l);
        range_bar(ui.painter(), x0, x1.max(x0 + 5.0), y, d.min, d.max);
        if i == 0 {
            let cx = bar_l + (fc.current.temp.clamp(lo, hi) - lo) / span * (bar_r - bar_l);
            ui.painter().circle_filled(pos2(cx, y), 4.5, if p.dark { p.g(0x2B) } else { Color32::WHITE });
            ui.painter().circle_filled(pos2(cx, y), 3.0, if p.dark { Color32::WHITE } else { p.g(0x30) });
        }
    }
}

fn range_bar(pt: &egui::Painter, x0: f32, x1: f32, y: f32, t0: f32, t1: f32) {
    let steps = 12;
    let mut m = Mesh::default();
    for k in 0..=steps {
        let f = k as f32 / steps as f32;
        let x = x0 + 2.5 + (x1 - x0 - 5.0) * f;
        let c = temp_color(t0 + (t1 - t0) * f);
        m.colored_vertex(pos2(x, y - 2.5), c);
        m.colored_vertex(pos2(x, y + 2.5), c);
    }
    for k in 0..steps as u32 {
        let a = k * 2;
        m.add_triangle(a, a + 1, a + 2);
        m.add_triangle(a + 1, a + 3, a + 2);
    }
    pt.add(Shape::mesh(m));
    pt.circle_filled(pos2(x0 + 2.5, y), 2.5, temp_color(t0));
    pt.circle_filled(pos2(x1 - 2.5, y), 2.5, temp_color(t1));
}

fn compass(d: f32) -> &'static str {
    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][(((d + 22.5).rem_euclid(360.0)) / 45.0) as usize % 8]
}

fn tile(ui: &Ui, p: &Palette, r: Rect, k: usize, fc: &Forecast, f: bool) {
    let c = &fc.current;
    let today = fc.daily.first().cloned().unwrap_or_default();
    let tomorrow = fc.daily.get(1).cloned().unwrap_or_default();
    let speed = |kmh: f32| if f { format!("{:.0} mph", kmh / 1.609) } else { format!("{kmh:.0} km/h") };
    let (g, title, value, sub): (&str, &str, String, String) = match k {
        0 => (
            "\u{E9CA}",
            "FEELS LIKE",
            temp(c.feels, f),
            if c.feels < c.temp - 1.5 {
                if c.wind > 15.0 { "Wind makes it feel colder".into() } else { "Feels colder than it is".into() }
            } else if c.feels > c.temp + 1.5 {
                "Humidity makes it feel warmer".into()
            } else {
                "Close to the actual temperature".into()
            },
        ),
        1 => ("\u{EB42}", "HUMIDITY", format!("{:.0}%", c.humidity), format!("Dew point is {} right now", temp(c.dew, f))),
        2 => ("\u{EC4A}", "WIND", speed(c.wind), format!("Gusts {}  \u{00B7}  from {}", speed(c.gusts), compass(c.wind_dir))),
        3 => {
            let uv = today.uv;
            let lvl = if uv < 3.0 { "Low" } else if uv < 6.0 { "Moderate" } else if uv < 8.0 { "High" } else if uv < 11.0 { "Very high" } else { "Extreme" };
            ("\u{E706}", "UV INDEX", format!("{uv:.0}"), format!("{lvl} today"))
        }
        4 => {
            let up = c.time < today.sunrise || c.time > today.sunset;
            if up {
                let next = if c.time < today.sunrise { &today.sunrise } else { &tomorrow.sunrise };
                ("\u{E706}", "SUNRISE", clock(next, f), format!("Sunset {}", clock(&today.sunset, f)))
            } else {
                ("\u{E708}", "SUNSET", clock(&today.sunset, f), format!("Sunrise {}", clock(&today.sunrise, f)))
            }
        }
        5 => {
            let amt = |mm: f32| if f { format!("{:.2} in", mm / 25.4) } else { format!("{mm:.1} mm") };
            ("\u{E753}", "PRECIPITATION", amt(today.precip), if tomorrow.precip > 0.05 { format!("{} expected tomorrow", amt(tomorrow.precip)) } else { "None expected tomorrow".into() })
        }
        6 => (
            "\u{EC48}",
            "PRESSURE",
            if f { format!("{:.2} inHg", c.pressure * 0.02953) } else { format!("{:.0} hPa", c.pressure) },
            (if c.pressure > 1022.0 { "High, settled weather" } else if c.pressure < 1000.0 { "Low, unsettled weather" } else { "Normal" }).into(),
        ),
        _ => {
            let km = c.visibility / 1000.0;
            (
                "\u{E7B3}",
                "VISIBILITY",
                if f { format!("{:.0} mi", km / 1.609) } else if km < 10.0 { format!("{km:.1} km") } else { format!("{km:.0} km") },
                (if km >= 10.0 { "Perfectly clear view" } else if km >= 5.0 { "Good" } else if km >= 2.0 { "Hazy" } else { "Poor, take care" }).into(),
            )
        }
    };
    panel(ui, p, r);
    ui.painter().text(pos2(r.left() + 16.0, r.top() + 20.0), Align2::LEFT_CENTER, g, icon(11.0), p.text2);
    ui.painter().text(pos2(r.left() + 34.0, r.top() + 20.0), Align2::LEFT_CENTER, title, semi(11.0), p.text2);
    ui.painter().text(pos2(r.left() + 16.0, r.top() + 56.0), Align2::LEFT_CENTER, &value, semi(26.0), p.text);
    let clip = ui.painter().with_clip_rect(r.shrink(6.0));
    clip.text(pos2(r.left() + 16.0, r.bottom() - 22.0), Align2::LEFT_CENTER, &sub, font(12.0), p.text2);

    // small visuals on the right of some tiles
    let vc = pos2(r.right() - 44.0, r.top() + 56.0);
    match k {
        2 if r.width() > 200.0 => {
            ui.painter().circle_stroke(vc, 24.0, Stroke::new(1.5, p.control_border_bottom));
            for (i, l) in ["N", "E", "S", "W"].iter().enumerate() {
                let a = i as f32 * std::f32::consts::FRAC_PI_2;
                ui.painter().text(vc + vec2(a.sin(), -a.cos()) * 16.0, Align2::CENTER_CENTER, *l, semi(8.0), p.text3);
            }
            // arrow points where the wind blows to
            let a = (c.wind_dir + 180.0).to_radians();
            let dir = vec2(a.sin(), -a.cos());
            let tip = vc + dir * 22.0;
            ui.painter().line_segment([vc - dir * 22.0, tip], Stroke::new(2.0, p.text));
            let side = vec2(-dir.y, dir.x);
            ui.painter().add(Shape::convex_polygon(vec![tip, tip - dir * 7.0 + side * 4.5, tip - dir * 7.0 - side * 4.5], p.text, Stroke::NONE));
            ui.painter().circle_filled(vc - dir * 22.0, 3.0, p.text);
        }
        3 => {
            let bar = Rect::from_min_size(pos2(r.left() + 16.0, r.top() + 80.0), vec2(r.width() - 32.0, 4.0));
            let cols = [(0.0, [0x6C, 0xCB, 0x5F]), (3.0, [0xF7, 0xD0, 0x46]), (6.0, [0xF5, 0x9E, 0x42]), (8.0, [0xEF, 0x55, 0x45]), (11.0, [0xA8, 0x5C, 0xF5])];
            let mut m = Mesh::default();
            for (v, col) in cols {
                let x = bar.left() + v / 11.0 * bar.width();
                let cc = Color32::from_rgb(col[0], col[1], col[2]);
                m.colored_vertex(pos2(x, bar.top()), cc);
                m.colored_vertex(pos2(x, bar.bottom()), cc);
            }
            for i in 0..4u32 {
                let a = i * 2;
                m.add_triangle(a, a + 1, a + 2);
                m.add_triangle(a + 1, a + 3, a + 2);
            }
            ui.painter().add(Shape::mesh(m));
            let x = bar.left() + (today.uv / 11.0).clamp(0.0, 1.0) * bar.width();
            ui.painter().circle_filled(pos2(x, bar.center().y), 5.0, p.card);
            ui.painter().circle_filled(pos2(x, bar.center().y), 3.5, p.text);
        }
        4 if r.width() > 200.0 => {
            // the sun's arc today, with where it is now
            let mins = |t: &str| t.get(11..13).and_then(|h| h.parse::<f32>().ok()).unwrap_or(0.0) * 60.0 + t.get(14..16).and_then(|m| m.parse::<f32>().ok()).unwrap_or(0.0);
            let (a, b, n) = (mins(&today.sunrise), mins(&today.sunset), mins(&c.time));
            let base = vc.y + 12.0;
            let pts: Vec<Pos2> = (0..=24).map(|i| {
                let t = i as f32 / 24.0;
                pos2(vc.x - 30.0 + 60.0 * t, base - (t * std::f32::consts::PI).sin() * 26.0)
            }).collect();
            ui.painter().line_segment([pos2(vc.x - 36.0, base), pos2(vc.x + 36.0, base)], Stroke::new(1.0, p.control_border_bottom));
            ui.painter().add(Shape::line(pts, Stroke::new(1.5, p.text3)));
            if b > a {
                let t = ((n - a) / (b - a)).clamp(0.0, 1.0);
                let sp = pos2(vc.x - 30.0 + 60.0 * t, base - (t * std::f32::consts::PI).sin() * 26.0);
                let up = n > a && n < b;
                ui.painter().circle_filled(sp, 4.5, if up { SUN } else { p.text3 });
            }
        }
        _ => {}
    }
    let _ = Page::Weather;
}

/// Home: a small "12° Partly Cloudy · Tokyo" line. Returns true when clicked.
pub fn home_chip(app: &App, ui: &mut Ui, right: Pos2) -> bool {
    let Some(pl) = selected(app) else { return false };
    let Some(fc) = &pl.fc else { return false };
    let p = &app.pal;
    let f = fahrenheit(app);
    let c = &fc.current;
    let t = temp(c.temp, f);
    let rest = format!("{}  \u{00B7}  {}", label(c.code, c.is_day), pl.name);
    let gt = ui.painter().layout_no_wrap(t.clone(), semi(15.0), p.text);
    let gr = ui.painter().layout_no_wrap(rest.clone(), font(13.0), p.text2);
    let wd = 26.0 + gt.size().x + 8.0 + gr.size().x;
    let r = Rect::from_min_size(pos2(right.x - wd, right.y - 12.0), vec2(wd, 24.0));
    let resp = ui.interact(r.expand(4.0), Id::new("home-wx"), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r.expand(4.0), w::r(6), p.hover);
    }
    draw_icon(ui.painter(), pos2(r.left() + 11.0, r.center().y), 22.0, c.code, c.is_day, cloud_color(p));
    ui.painter().galley(pos2(r.left() + 26.0, r.center().y - gt.size().y / 2.0), gt, p.text);
    ui.painter().galley(pos2(r.right() - gr.size().x, r.center().y - gr.size().y / 2.0), gr, p.text2);
    resp.on_hover_text("Open Weather").clicked()
}

/// Live calls (network): `cargo test --release -- --ignored weather --nocapture`
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore]
    fn weather_live() {
        let hits = search("Tokyo".into()).unwrap();
        println!("search: {:?}", hits.iter().map(|p| format!("{} ({})", p.name, p.region)).collect::<Vec<_>>());
        assert!(!hits.is_empty());
        assert_eq!(hits[0].tz, "Asia/Tokyo", "the search carries the time zone (the Time page needs it)");
        let fc = fetch(hits[0].lat, hits[0].lon).unwrap();
        assert_eq!(fc.tz, "Asia/Tokyo");
        let c = &fc.current;
        println!("now {} {:.1}C feels {:.1} code {} ({}) wind {:.0} vis {:.0}m", c.time, c.temp, c.feels, c.code, wmo(c.code).0, c.wind, c.visibility);
        println!("hours {} first {} days {} first {} {:.0}..{:.0} sunrise {}", fc.hourly.len(), fc.hourly[0].time, fc.daily.len(), fc.daily[0].date, fc.daily[0].min, fc.daily[0].max, fc.daily[0].sunrise);
        assert_eq!(fc.daily.len(), 10);
        assert!(fc.hourly.len() >= 24);
        assert!(fc.hourly[0].time[..13] == c.time[..13], "hourly starts at the current hour");
    }
    #[test]
    fn weekdays() {
        assert_eq!(weekday("2026-12-20"), "Sun");
        assert_eq!(weekday("1970-01-01"), "Thu");
        assert_eq!(net::enc("São Paulo"), "S%C3%A3o%20Paulo");
    }
}
