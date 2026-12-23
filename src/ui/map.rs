//! Map: OpenStreetMap tiles you can drag and zoom, search places, drop pins and measure real distances.
//!
//! Tiles come from tile.openstreetmap.org under its usage policy: our own User-Agent, at most two downloads at a
//! time, only tiles on screen (no prefetching), a disk cache kept for 14 days, and the attribution on the map.

use super::geo;
use super::widgets::{self as w, MenuItem};
use crate::app::{App, Page};
use crate::sys::net;
use crate::theme::{font, icon, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, ColorImage, Id, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

pub const GLYPH: &str = "\u{E819}";
pub fn hue() -> Color32 {
    Color32::from_rgb(0x3F, 0xC1, 0x8E)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

impl Default for Pin {
    fn default() -> Self {
        Pin { name: String::new(), lat: 0.0, lon: 0.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub lat: f64,
    pub lon: f64,
    /// 0 = never opened (starts at your Weather place)
    pub zoom: f64,
    pub pins: Vec<Pin>,
    /// dark tiles in the dark theme
    pub dark: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { lat: 30.0, lon: 10.0, zoom: 0.0, pins: Vec::new(), dark: true }
    }
}

type Key = (u8, u32, u32);

enum Tile {
    Ready(TextureHandle, u64),
    Failed(f64),
}

struct Fly {
    from: (f64, f64, f64),
    to: (f64, f64, f64),
    t0: f64,
}

#[derive(Default)]
pub struct State {
    tiles: HashMap<Key, Tile>,
    frame: u64,
    /// which look the loaded textures were made for
    tiles_dark: Option<bool>,
    search: String,
    results: Vec<super::weather::Place>,
    search_slot: Option<net::Slot<Vec<super::weather::Place>>>,
    search_msg: String,
    locate_slot: Option<net::Slot<(f64, f64)>>,
    here_slot: Option<net::Slot<String>>,
    /// a search result or a point sent from the Converter: a marker until you search again
    found: Option<Pin>,
    measure: Vec<(f64, f64)>,
    measuring: bool,
    menu_at: Option<(f64, f64)>,
    menu_pin: Option<usize>,
    fly: Option<Fly>,
    /// points to fit on screen once the map's size is known
    fit: Vec<(f64, f64)>,
}

// ---------------------------------------------------------------- Web Mercator

const MAX_LAT: f64 = 85.051_128_78;

/// lat/lon -> 0..1 world coordinates (x east, y south)
fn world(lat: f64, lon: f64) -> (f64, f64) {
    let s = lat.clamp(-MAX_LAT, MAX_LAT).to_radians().sin();
    ((lon + 180.0) / 360.0, 0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * std::f64::consts::PI))
}

fn unworld(x: f64, y: f64) -> (f64, f64) {
    let lon = x.rem_euclid(1.0) * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();
    (lat, lon)
}

/// The view: centre in world coords and the world's size in points.
#[derive(Clone, Copy)]
struct View {
    c: (f64, f64),
    size: f64,
    mid: Pos2,
}

impl View {
    fn to_screen(&self, wx: f64, wy: f64) -> Pos2 {
        // pick the copy of the world nearest the centre
        let mut dx = wx - self.c.0;
        dx -= dx.round();
        pos2(self.mid.x + (dx * self.size) as f32, self.mid.y + ((wy - self.c.1) * self.size) as f32)
    }
    fn ll_to_screen(&self, ll: (f64, f64)) -> Pos2 {
        let (x, y) = world(ll.0, ll.1);
        self.to_screen(x, y)
    }
    fn to_world(&self, p: Pos2) -> (f64, f64) {
        (self.c.0 + (p.x - self.mid.x) as f64 / self.size, self.c.1 + (p.y - self.mid.y) as f64 / self.size)
    }
    fn to_ll(&self, p: Pos2) -> (f64, f64) {
        let (x, y) = self.to_world(p);
        unworld(x, y.clamp(0.0, 1.0))
    }
}

// ---------------------------------------------------------------- tile loading (2 worker threads)

struct Loader {
    want: Mutex<Vec<Key>>,
    busy: Mutex<HashSet<Key>>,
    done: Mutex<Vec<(Key, Option<(usize, usize, Vec<u8>)>)>>,
    cv: Condvar,
    dir: PathBuf,
}

fn cache_dir() -> PathBuf {
    std::env::var_os("KT_TILES").map(PathBuf::from).unwrap_or_else(|| crate::sys::data_dir().join("map"))
}

fn loader() -> &'static Loader {
    static L: OnceLock<Loader> = OnceLock::new();
    static STARTED: OnceLock<()> = OnceLock::new();
    let l = L.get_or_init(|| Loader { want: Mutex::new(Vec::new()), busy: Mutex::new(HashSet::new()), done: Mutex::new(Vec::new()), cv: Condvar::new(), dir: cache_dir() });
    STARTED.get_or_init(|| {
        // the tile policy allows 2 connections
        for i in 0..2 {
            std::thread::Builder::new().name(format!("map-tiles-{i}")).spawn(move || worker(l)).ok();
        }
    });
    l
}

fn worker(l: &'static Loader) {
    loop {
        let key = {
            let mut want = l.want.lock().unwrap();
            while want.is_empty() {
                want = l.cv.wait(want).unwrap();
            }
            let k = want.pop().unwrap();
            l.busy.lock().unwrap().insert(k);
            k
        };
        let r = fetch(&l.dir, key);
        l.done.lock().unwrap().push((key, r));
        l.busy.lock().unwrap().remove(&key);
    }
}

fn tile_agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        // the app's name and version only, nothing about the user
        let ua: &'static str = Box::leak(format!("KainzTools/{} (desktop map)", env!("CARGO_PKG_VERSION")).into_boxed_str());
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).user_agent(ua).build().into()
    })
}

/// One tile: from the disk cache if it's under 14 days old, else downloaded (and cached). RGBA pixels.
fn fetch(dir: &Path, (z, x, y): Key) -> Option<(usize, usize, Vec<u8>)> {
    let path = dir.join(format!("{z}")).join(format!("{x}")).join(format!("{y}.png"));
    let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    let fresh = age.is_some_and(|a| a < Duration::from_secs(14 * 86_400));
    let bytes = if fresh {
        std::fs::read(&path).ok()?
    } else {
        let url = format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png");
        match tile_agent().get(&url).call().and_then(|mut r| r.body_mut().read_to_vec()) {
            Ok(b) => {
                if let Some(d) = path.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = std::fs::write(&path, &b);
                b
            }
            // offline: an old tile beats no tile
            Err(_) => std::fs::read(&path).ok()?,
        }
    };
    crate::png::read(&bytes)
}

/// Dark look for the light OSM style: flip brightness, keep the colours (water stays blue, parks green).
fn darken(px: &mut [u8]) {
    for c in px.chunks_exact_mut(4) {
        let (r, g, b) = (c[0] as f32, c[1] as f32, c[2] as f32);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        let (cb, cr) = (b - y, r - y);
        let t = 1.0 - y / 255.0;
        let ny = 22.0 + 222.0 * t.powf(0.92);
        let nr = ny + cr * 0.6;
        let nb = ny + cb * 0.6;
        let ng = (ny - 0.299 * nr - 0.114 * nb) / 0.587;
        c[0] = nr.clamp(0.0, 255.0) as u8;
        c[1] = ng.clamp(0.0, 255.0) as u8;
        c[2] = nb.clamp(0.0, 255.0) as u8;
    }
}

// ---------------------------------------------------------------- public helpers

/// Open the map on a point (and a second one, measured), from the Converter.
pub fn focus(app: &mut App, a: (f64, f64), b: Option<(f64, f64)>) {
    let st = &mut app.map;
    st.fly = None;
    st.measuring = false;
    st.found = None;
    match b {
        Some(b) => {
            st.measure = vec![a, b];
            st.fit = vec![a, b];
        }
        None => {
            st.measure.clear();
            st.found = Some(Pin { name: geo::decimal(a.0, a.1), lat: a.0, lon: a.1 });
            st.fit = vec![a];
        }
    }
    app.set_page(Page::Map);
}

pub fn demo(app: &mut App, t: usize) {
    let eiffel = (48.858_4, 2.294_5);
    app.s.map.pins = vec![Pin { name: "Eiffel Tower".into(), lat: eiffel.0, lon: eiffel.1 }, Pin { name: "Louvre".into(), lat: 48.860_6, lon: 2.337_6 }];
    match t {
        1 => {
            app.map.measure = vec![eiffel, (51.500_7, -0.124_6), (52.370_2, 4.895_2)];
            app.map.fit = app.map.measure.clone();
        }
        _ => {
            app.s.map.lat = 48.861;
            app.s.map.lon = 2.318;
            app.s.map.zoom = 13.6;
            app.map.measure = vec![eiffel, (48.860_6, 2.337_6)];
        }
    }
}

// ---------------------------------------------------------------- the page

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let hue = hue();
    let body = crate::app::page_title(ui, &p, content, "Map", "");
    let r = body;
    app.map.frame += 1;
    let now = app.now;
    let shot = app.cli.shot.is_some();

    // first open: start where your weather is
    if app.s.map.zoom < 0.5 {
        if let Some(pl) = app.s.weather.places.first() {
            app.s.map.lat = pl.lat;
            app.s.map.lon = pl.lon;
            app.s.map.zoom = 11.0;
        } else {
            app.s.map.zoom = 2.6;
        }
    }
    picks(app, ui);
    results_in(app);

    let ppp = ui.ctx().pixels_per_point() as f64;
    let min_zoom = ((r.height() as f64) / 256.0).log2().max(0.0);
    // fit points from the Converter / demo
    if !app.map.fit.is_empty() {
        let pts: Vec<(f64, f64)> = app.map.fit.drain(..).map(|(la, lo)| world(la, lo)).collect();
        let (x0, x1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
        let (y0, y1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
        let zoom = if pts.len() == 1 {
            14.0
        } else {
            let fx = (r.width() as f64 * 0.7) / ((x1 - x0).max(1e-9) * 256.0);
            let fy = (r.height() as f64 * 0.6) / ((y1 - y0).max(1e-9) * 256.0);
            fx.min(fy).log2().clamp(min_zoom, 17.0)
        };
        let (la, lo) = unworld((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        fly_to(app, (la, lo, zoom), shot);
    }
    // fly animation
    if let Some(f) = &app.map.fly {
        let t = ((now - f.t0) / 0.9).clamp(0.0, 1.0);
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        let (a, b) = (world(f.from.0, f.from.1), world(f.to.0, f.to.1));
        let mut dx = b.0 - a.0;
        dx -= dx.round();
        let (la, lo) = unworld(a.0 + dx * e, a.1 + (b.1 - a.1) * e);
        // zoom out a little in the middle of long flights
        let hop = ((b.1 - a.1).hypot(dx) * 4.0).min(3.0) * (std::f64::consts::PI * e).sin();
        app.s.map.lat = la;
        app.s.map.lon = lo;
        app.s.map.zoom = f.from.2 + (f.to.2 - f.from.2) * e - hop;
        if t >= 1.0 {
            app.map.fly = None;
        }
        ui.ctx().request_repaint();
    }
    app.s.map.zoom = app.s.map.zoom.clamp(min_zoom, 19.0);

    // ---- interaction on the map itself
    let resp = ui.interact(r, Id::new("map"), Sense::click_and_drag());
    let mut v = View { c: world(app.s.map.lat, app.s.map.lon), size: 256.0 * 2f64.powf(app.s.map.zoom), mid: r.center() };
    if resp.dragged() {
        let d = resp.drag_delta();
        v.c.0 -= d.x as f64 / v.size;
        v.c.1 -= d.y as f64 / v.size;
        app.map.fly = None;
    }
    if resp.hovered() {
        let wheel = ui.input(|i| i.smooth_scroll_delta.y + i.zoom_delta().ln() * 200.0) as f64;
        if wheel.abs() > 0.1 {
            if let Some(m) = resp.hover_pos() {
                let before = v.to_world(m);
                let z = (app.s.map.zoom + wheel * 0.004).clamp(min_zoom, 19.0);
                app.s.map.zoom = z;
                v.size = 256.0 * 2f64.powf(z);
                v.c = (before.0 - (m.x - v.mid.x) as f64 / v.size, before.1 - (m.y - v.mid.y) as f64 / v.size);
                app.map.fly = None;
            }
        }
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else if app.map.measuring { egui::CursorIcon::Crosshair } else { egui::CursorIcon::Grab });
    }
    if resp.double_clicked() && !app.map.measuring {
        if let Some(m) = resp.interact_pointer_pos() {
            let (la, lo) = v.to_ll(m);
            fly_to(app, (la, lo, (app.s.map.zoom + 1.0).min(19.0)), false);
        }
    }
    // keep the world on screen vertically
    let half_h = r.height() as f64 / 2.0 / v.size;
    v.c.1 = v.c.1.clamp(half_h.min(0.5), (1.0 - half_h).max(0.5));
    v.c.0 = v.c.0.rem_euclid(1.0);
    (app.s.map.lat, app.s.map.lon) = unworld(v.c.0, v.c.1);

    if resp.clicked() && app.map.measuring {
        if let Some(m) = resp.interact_pointer_pos() {
            app.map.measure.push(v.to_ll(m));
        }
    }
    if resp.secondary_clicked() {
        if let Some(m) = resp.interact_pointer_pos() {
            let at = v.to_ll(m);
            app.map.menu_at = Some(at);
            app.map.menu_pin = app.s.map.pins.iter().position(|pn| v.ll_to_screen((pn.lat, pn.lon)).distance(m) < 16.0);
            let mut items = vec![
                MenuItem::act("map:pin", "Drop a pin here", "\u{E718}"),
                MenuItem::act("map:measure", "Measure from here", "\u{ED5E}"),
                MenuItem::act("map:copy", "Copy coordinates", super::super::theme::glyph::COPY),
                MenuItem::act("map:here", "What's here?", "\u{E946}"),
                MenuItem::act("map:convert", "Open in Converter", super::super::theme::glyph::SWAP),
            ];
            if app.map.menu_pin.is_some() {
                items.push(MenuItem::act("map:unpin", "Remove this pin", super::super::theme::glyph::DELETE));
            }
            app.open_menu(ui.ctx(), m, items);
        }
    }
    if resp.hovered() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.map.measuring = false;
        app.map.measure.clear();
    }

    // ---- tiles
    let dark_tiles = p.dark && app.s.map.dark;
    if app.map.tiles_dark != Some(dark_tiles) {
        app.map.tiles.clear();
        app.map.tiles_dark = Some(dark_tiles);
    }
    let painter = ui.painter().with_clip_rect(r);
    let bg = if dark_tiles { Color32::from_rgb(0x1E, 0x20, 0x22) } else { Color32::from_rgb(0xE9, 0xE6, 0xDF) };
    painter.rect_filled(r, w::r(8), bg);
    let z = (app.s.map.zoom + ppp.log2()).round().clamp(0.0, 19.0) as u8;
    let n = 1u32 << z;
    let ts = v.size / n as f64;
    let left = v.c.0 * v.size - r.width() as f64 / 2.0;
    let top = v.c.1 * v.size - r.height() as f64 / 2.0;
    let (tx0, tx1) = ((left / ts).floor() as i64, ((left + r.width() as f64) / ts).floor() as i64);
    let (ty0, ty1) = (((top / ts).floor() as i64).max(0), (((top + r.height() as f64) / ts).floor() as i64).min(n as i64 - 1));
    let mut missing: Vec<(f64, Key)> = Vec::new();
    take_done(app, ui.ctx(), dark_tiles);
    let frame = app.map.frame;
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let xw = tx.rem_euclid(n as i64) as u32;
            let key = (z, xw, ty as u32);
            let sx = (r.center().x as f64 + tx as f64 * ts - v.c.0 * v.size) as f32;
            let sy = (r.center().y as f64 + ty as f64 * ts - v.c.1 * v.size) as f32;
            // a hair bigger so seams never show
            let rect = Rect::from_min_size(pos2(sx, sy), vec2(ts as f32 + 0.6, ts as f32 + 0.6));
            if shot && !app.map.tiles.contains_key(&key) {
                if let Some(img) = fetch(&cache_dir(), key) {
                    upload(app, ui.ctx(), key, img, dark_tiles);
                }
            }
            match app.map.tiles.get_mut(&key) {
                Some(Tile::Ready(tex, used)) => {
                    *used = frame;
                    painter.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    continue;
                }
                Some(Tile::Failed(t)) if now - *t < 20.0 => {}
                _ => {
                    let d = (rect.center() - r.center()).length() as f64;
                    missing.push((d, key));
                }
            }
            // while it loads: a parent tile, scaled up
            for k in 1..=6u8.min(z) {
                let pk = (z - k, xw >> k, (ty as u32) >> k);
                if let Some(Tile::Ready(tex, used)) = app.map.tiles.get_mut(&pk) {
                    *used = frame;
                    let s = 1.0 / (1u32 << k) as f32;
                    let ox = (xw & ((1 << k) - 1)) as f32 * s;
                    let oy = ((ty as u32) & ((1 << k) - 1)) as f32 * s;
                    painter.image(tex.id(), rect, Rect::from_min_size(pos2(ox, oy), vec2(s, s)), Color32::WHITE);
                    break;
                }
            }
        }
    }
    // ask the workers for what's missing, nearest the middle first
    if !shot {
        let l = loader();
        let busy = l.busy.lock().unwrap().clone();
        missing.retain(|(_, k)| !busy.contains(k));
        missing.sort_by(|a, b| b.0.total_cmp(&a.0));
        let pending = !missing.is_empty() || !busy.is_empty();
        *l.want.lock().unwrap() = missing.into_iter().map(|(_, k)| k).collect();
        l.cv.notify_all();
        if pending {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
    }
    // forget tiles not seen for a while
    if app.map.tiles.len() > 420 {
        let mut ages: Vec<(u64, Key)> = app.map.tiles.iter().map(|(k, t)| (if let Tile::Ready(_, u) = t { *u } else { 0 }, *k)).collect();
        ages.sort();
        for (_, k) in ages.iter().take(app.map.tiles.len() - 320) {
            app.map.tiles.remove(k);
        }
    }

    // ---- measured line (great circles), pins, the found marker
    let line_col = if dark_tiles { Color32::from_rgb(0xFF, 0xC8, 0x57) } else { Color32::from_rgb(0xE0, 0x4F, 0x2E) };
    let m = app.map.measure.clone();
    let mut total = 0.0;
    for seg in m.windows(2) {
        let pts = great_circle(seg[0], seg[1], &v);
        for part in pts {
            painter.add(egui::Shape::line(part.clone(), Stroke::new(5.0, Color32::from_black_alpha(90))));
            painter.add(egui::Shape::line(part, Stroke::new(2.6, line_col)));
        }
        let (d, _) = geo::distance(seg[0], seg[1]);
        total += d;
        if m.len() > 2 {
            let mid = geo::midpoint(seg[0], seg[1]);
            label(&painter, &p, v.ll_to_screen(mid) + vec2(0.0, -14.0), &geo::nice_m(d), dark_tiles);
        }
    }
    for (i, pt) in m.iter().enumerate() {
        let s = v.ll_to_screen(*pt);
        painter.circle(s, if i == 0 { 6.0 } else { 5.0 }, if i == 0 { line_col } else { Color32::WHITE }, Stroke::new(2.0, if i == 0 { Color32::WHITE } else { line_col }));
    }
    let hover_pin = resp.hover_pos();
    for pn in &app.s.map.pins {
        let s = v.ll_to_screen((pn.lat, pn.lon));
        if r.expand(40.0).contains(s) {
            pin_shape(&painter, s, hue);
            let near = hover_pin.is_some_and(|h| h.distance(s - vec2(0.0, 14.0)) < 18.0);
            if app.s.map.zoom > 9.0 || near {
                label(&painter, &p, s + vec2(0.0, 12.0), &pn.name, dark_tiles);
            }
        }
    }
    if let Some(f) = &app.map.found {
        let s = v.ll_to_screen((f.lat, f.lon));
        pin_shape(&painter, s, Color32::from_rgb(0xE8, 0x4C, 0x5A));
        label(&painter, &p, s + vec2(0.0, 12.0), &f.name, dark_tiles);
    }
    painter.rect_stroke(r, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);

    // ---- controls on top of the map
    search_box(app, ui, &p, r);
    side_buttons(app, ui, &p, r, &v, min_zoom);
    readout(app, ui, &p, r, &v, resp.hover_pos(), dark_tiles);
    if !m.is_empty() || app.map.measuring {
        measure_bar(app, ui, &p, r, total, m.len());
    }
    // attribution (required by the tile licence)
    let at = "\u{00A9} OpenStreetMap contributors";
    let ag = ui.painter().layout_no_wrap(at.into(), font(11.0), p.text2);
    let ar = Rect::from_min_size(pos2(r.right() - ag.size().x - 14.0, r.bottom() - ag.size().y - 8.0), ag.size() + vec2(10.0, 4.0));
    let aresp = ui.interact(ar, Id::new("map-attr"), Sense::click());
    ui.painter().rect_filled(ar, w::r(4), p.card.gamma_multiply(0.85));
    ui.painter().galley(ar.min + vec2(5.0, 2.0), ag, if aresp.hovered() { p.accent } else { p.text2 });
    if aresp.clicked() {
        crate::sys::shell::open("https://www.openstreetmap.org/copyright");
    }
    let _ = semi;
}

fn fly_to(app: &mut App, to: (f64, f64, f64), instant: bool) {
    if instant {
        (app.s.map.lat, app.s.map.lon, app.s.map.zoom) = to;
        app.map.fly = None;
    } else {
        app.map.fly = Some(Fly { from: (app.s.map.lat, app.s.map.lon, app.s.map.zoom), to, t0: app.now });
    }
}

fn upload(app: &mut App, ctx: &egui::Context, key: Key, (w_, h_, mut px): (usize, usize, Vec<u8>), dark: bool) {
    if dark {
        darken(&mut px);
    }
    let img = ColorImage::from_rgba_unmultiplied([w_, h_], &px);
    let tex = ctx.load_texture(format!("tile-{}-{}-{}", key.0, key.1, key.2), img, TextureOptions::LINEAR);
    app.map.tiles.insert(key, Tile::Ready(tex, app.map.frame));
}

fn take_done(app: &mut App, ctx: &egui::Context, dark: bool) {
    let done: Vec<_> = std::mem::take(&mut *loader().done.lock().unwrap());
    for (key, r) in done {
        match r {
            Some(img) => upload(app, ctx, key, img, dark),
            None => {
                app.map.tiles.insert(key, Tile::Failed(app.now));
            }
        }
    }
}

/// A great circle from a to b as screen polylines (split where it crosses the date line).
fn great_circle(a: (f64, f64), b: (f64, f64), v: &View) -> Vec<Vec<Pos2>> {
    let to_v = |(la, lo): (f64, f64)| {
        let (la, lo) = (la.to_radians(), lo.to_radians());
        [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
    };
    let (pa, pb) = (to_v(a), to_v(b));
    let dot = (pa[0] * pb[0] + pa[1] * pb[1] + pa[2] * pb[2]).clamp(-1.0, 1.0);
    let om = dot.acos();
    let steps = ((om.to_degrees() / 1.5).ceil() as usize).clamp(1, 240);
    let mut parts = vec![Vec::new()];
    let mut last_x: Option<f32> = None;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let (sa, sb) = if om < 1e-9 { (1.0 - t, t) } else { (((1.0 - t) * om).sin() / om.sin(), (t * om).sin() / om.sin()) };
        let q = [sa * pa[0] + sb * pb[0], sa * pa[1] + sb * pb[1], sa * pa[2] + sb * pb[2]];
        let la = q[2].atan2((q[0] * q[0] + q[1] * q[1]).sqrt()).to_degrees();
        let lo = q[1].atan2(q[0]).to_degrees();
        let s = v.ll_to_screen((la, lo));
        if let Some(lx) = last_x {
            if (s.x - lx).abs() as f64 > v.size * 0.5 {
                parts.push(Vec::new());
            }
        }
        last_x = Some(s.x);
        parts.last_mut().unwrap().push(s);
    }
    parts.retain(|p| p.len() > 1);
    parts
}

fn pin_shape(painter: &egui::Painter, at: Pos2, col: Color32) {
    let head = at - vec2(0.0, 20.0);
    painter.add(egui::Shape::convex_polygon(vec![at, head + vec2(-7.5, 4.0), head + vec2(7.5, 4.0)], col, Stroke::NONE));
    painter.circle_filled(at + vec2(0.0, 1.0), 3.0, Color32::from_black_alpha(60));
    painter.circle(head, 9.0, col, Stroke::new(2.0, Color32::WHITE));
    painter.circle_filled(head, 3.2, Color32::WHITE);
}

fn label(painter: &egui::Painter, p: &Palette, at: Pos2, text: &str, dark: bool) {
    let g = painter.layout_no_wrap(text.to_string(), semi(12.0), if dark { Color32::WHITE } else { p.g(0x1A) });
    let rr = Rect::from_center_size(at + vec2(0.0, g.size().y / 2.0), g.size() + vec2(12.0, 4.0));
    painter.rect_filled(rr, w::r(4), if dark { Color32::from_black_alpha(170) } else { Color32::from_white_alpha(225) });
    painter.galley(rr.min + vec2(6.0, 2.0), g, Color32::WHITE);
}

fn picks(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.take_pick("map:") else { return };
    let Some(at) = app.map.menu_at else { return };
    match id {
        "map:pin" => {
            let n = app.s.map.pins.len() + 1;
            app.s.map.pins.push(Pin { name: format!("Pin {n}"), lat: at.0, lon: at.1 });
        }
        "map:measure" => {
            app.map.measure = vec![at];
            app.map.measuring = true;
        }
        "map:copy" => app.copy(&geo::decimal(at.0, at.1)),
        "map:here" => {
            app.toast("Looking it up\u{2026}");
            app.map.here_slot = Some(net::spawn(move || {
                net::place_name(at.0, at.1).map(|(t, r)| if r.is_empty() { t } else { format!("{t}, {r}") }).ok_or_else(|| "Nothing found there".to_string())
            }));
        }
        "map:convert" => {
            app.s.convert.cat = super::convert::COORDS;
            app.s.convert.coord = geo::decimal(at.0, at.1);
            app.set_page(Page::Convert);
        }
        "map:unpin" => {
            if let Some(i) = app.map.menu_pin.take() {
                if i < app.s.map.pins.len() {
                    app.s.map.pins.remove(i);
                }
            }
        }
        _ => {}
    }
    ui.ctx().request_repaint();
}

fn results_in(app: &mut App) {
    if let Some(r) = net::take(&mut app.map.search_slot) {
        match r {
            Ok(list) if list.is_empty() => app.map.search_msg = "No places found".into(),
            Ok(list) => {
                app.map.search_msg.clear();
                app.map.results = list;
            }
            Err(e) => app.map.search_msg = e,
        }
    }
    if let Some(r) = net::take(&mut app.map.locate_slot) {
        match r {
            Ok((la, lo)) => {
                app.map.found = Some(Pin { name: "You are here".into(), lat: la, lon: lo });
                fly_to(app, (la, lo, 14.0), false);
            }
            Err(e) => app.toast(e),
        }
    }
    if let Some(r) = net::take(&mut app.map.here_slot) {
        match r {
            Ok(s) => app.toast(s),
            Err(e) => app.toast(e),
        }
    }
}

fn search_box(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect) {
    let sb = Rect::from_min_size(r.min + vec2(14.0, 14.0), vec2(320.0f32.min(r.width() - 90.0), 36.0));
    ui.painter().rect_filled(sb.translate(vec2(0.0, 2.0)).expand(1.0), w::r(6), Color32::from_black_alpha(45));
    ui.painter().rect_filled(sb, w::r(4), p.card);
    let id = Id::new("map-search");
    let resp = w::text_box_at(ui, p, sb, id, &mut app.map.search, "Search a place or paste coordinates");
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if resp.changed() {
        app.map.results.clear();
        app.map.search_msg.clear();
    }
    if enter {
        let q = app.map.search.trim().to_string();
        if let Some((la, lo)) = geo::parse(&q) {
            app.map.found = Some(Pin { name: geo::decimal(la, lo), lat: la, lon: lo });
            fly_to(app, (la, lo, app.s.map.zoom.max(13.0)), false);
        } else if q.chars().count() >= 2 {
            app.map.search_msg = "Searching\u{2026}".into();
            app.map.search_slot = Some(net::spawn(move || super::weather::search(q)));
        }
    }
    // results dropdown
    let mut y = sb.bottom() + 6.0;
    if !app.map.search_msg.is_empty() {
        let mr = Rect::from_min_size(pos2(sb.left(), y), vec2(sb.width(), 34.0));
        ui.painter().rect_filled(mr, w::r(6), p.card);
        ui.painter().rect_stroke(mr, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        ui.painter().text(pos2(mr.left() + 12.0, mr.center().y), Align2::LEFT_CENTER, &app.map.search_msg, font(13.0), p.text3);
        return;
    }
    if app.map.results.is_empty() {
        return;
    }
    let n = app.map.results.len().min(6);
    let lr = Rect::from_min_size(pos2(sb.left(), y), vec2(sb.width(), n as f32 * 44.0 + 8.0));
    ui.painter().rect_filled(lr.translate(vec2(0.0, 3.0)), w::r(8), Color32::from_black_alpha(45));
    ui.painter().rect_filled(lr, w::r(8), p.card);
    ui.painter().rect_stroke(lr, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    // block clicks to the map under the list
    ui.interact(lr, Id::new("map-res-bg"), Sense::click());
    y += 4.0;
    let mut go = None;
    for (i, pl) in app.map.results.iter().take(n).enumerate() {
        let rr = Rect::from_min_size(pos2(lr.left() + 4.0, y + i as f32 * 44.0), vec2(lr.width() - 8.0, 42.0));
        let rresp = ui.interact(rr, Id::new("map-res").with(i), Sense::click());
        if rresp.hovered() {
            ui.painter().rect_filled(rr, w::r(4), p.hover);
        }
        ui.painter().text(pos2(rr.left() + 12.0, rr.top() + 13.0), Align2::LEFT_CENTER, &pl.name, semi(13.0), p.text);
        ui.painter().text(pos2(rr.left() + 12.0, rr.top() + 30.0), Align2::LEFT_CENTER, w::elide(ui.painter(), &pl.region, font(12.0), rr.width() - 24.0), font(12.0), p.text3);
        if rresp.clicked() {
            go = Some(i);
        }
    }
    if let Some(i) = go {
        let pl = app.map.results[i].clone();
        app.map.found = Some(Pin { name: pl.name.clone(), lat: pl.lat, lon: pl.lon });
        app.map.results.clear();
        fly_to(app, (pl.lat, pl.lon, 12.0), false);
    }
}

fn side_buttons(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, v: &View, min_zoom: f64) {
    let x = r.right() - 14.0 - 38.0;
    let mut y = r.top() + 14.0;
    let mut btn = |ui: &mut Ui, id: &str, g: &str, tip: &str, on: bool, gap: f32| -> bool {
        let br = Rect::from_min_size(pos2(x, y), vec2(38.0, 38.0));
        y += 38.0 + gap;
        let resp = ui.interact(br, Id::new("map-btn").with(id), Sense::click());
        ui.painter().rect_filled(br.translate(vec2(0.0, 1.5)), w::r(6), Color32::from_black_alpha(40));
        let fill = if on { hue().gamma_multiply(0.9) } else if resp.hovered() { p.control_hover } else { p.card };
        ui.painter().rect_filled(br, w::r(6), fill);
        ui.painter().rect_stroke(br, w::r(6), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        ui.painter().text(br.center(), Align2::CENTER_CENTER, g, icon(15.0), if on { Color32::WHITE } else { p.text });
        let c = resp.clicked();
        resp.on_hover_text(tip);
        c
    };
    let zoom_in = btn(ui, "in", "\u{E710}", "Zoom in", false, 2.0);
    let zoom_out = btn(ui, "out", "\u{E738}", "Zoom out", false, 10.0);
    let me = btn(ui, "me", "\u{E81D}", "Where am I (Windows location)", app.map.locate_slot.is_some(), 2.0);
    let meas = btn(ui, "measure", "\u{ED5E}", "Measure: click points on the map", app.map.measuring, 2.0);
    let darkb = if p.dark { btn(ui, "dark", "\u{E708}", "Dark map", app.s.map.dark, 2.0) } else { false };
    let _ = v;
    if zoom_in || zoom_out {
        let z = (app.s.map.zoom + if zoom_in { 1.0 } else { -1.0 }).clamp(min_zoom, 19.0);
        fly_to(app, (app.s.map.lat, app.s.map.lon, z), false);
    }
    if me && app.map.locate_slot.is_none() {
        app.map.locate_slot = Some(net::spawn(net::locate));
    }
    if meas {
        app.map.measuring = !app.map.measuring;
        if app.map.measuring {
            app.map.measure.clear();
        }
    }
    if darkb {
        app.s.map.dark = !app.s.map.dark;
    }
}

/// Cursor coordinates + a scale bar, bottom left.
fn readout(app: &App, ui: &mut Ui, p: &Palette, r: Rect, v: &View, hover: Option<Pos2>, dark: bool) {
    let painter = ui.painter();
    // scale bar: a round distance about 90 px long
    let lat = app.s.map.lat.to_radians();
    let m_per_pt = lat.cos() * 2.0 * std::f64::consts::PI * 6_378_137.0 / v.size;
    let target = m_per_pt * 90.0;
    let mag = 10f64.powf(target.log10().floor());
    let nice = [1.0, 2.0, 5.0, 10.0].iter().map(|k| k * mag).filter(|d| *d <= target).last().unwrap_or(mag);
    let len = (nice / m_per_pt) as f32;
    let base = pos2(r.left() + 16.0, r.bottom() - 16.0);
    let txt = if hover.is_some() { hover.map(|h| v.to_ll(h)).map(|(a, b)| format!("{}   {}", geo::decimal(a, b), geo::dms(a, b))).unwrap_or_default() } else { String::new() };
    let tg = painter.layout_no_wrap(txt, font(12.0), p.text);
    let sl = if nice >= 1000.0 { format!("{} km", nice / 1000.0) } else { format!("{nice} m") };
    let sg = painter.layout_no_wrap(sl, font(11.0), p.text2);
    let wbox = (len + 14.0 + sg.size().x + 10.0).max(tg.size().x + 20.0);
    let hbox = if tg.size().x > 0.0 { 46.0 } else { 26.0 };
    let br = Rect::from_min_size(pos2(base.x - 6.0, base.y - hbox + 8.0), vec2(wbox, hbox));
    painter.rect_filled(br, w::r(6), if dark { Color32::from_black_alpha(150) } else { Color32::from_white_alpha(215) });
    let sy = br.bottom() - 10.0;
    let col = if dark { Color32::from_gray(0xE8) } else { p.g(0x30) };
    painter.line_segment([pos2(base.x + 4.0, sy), pos2(base.x + 4.0 + len, sy)], Stroke::new(2.0, col));
    for xx in [base.x + 4.0, base.x + 4.0 + len] {
        painter.line_segment([pos2(xx, sy - 5.0), pos2(xx, sy + 1.0)], Stroke::new(2.0, col));
    }
    painter.galley(pos2(base.x + 12.0 + len, sy - sg.size().y / 2.0 - 1.0), sg, col);
    if tg.size().x > 0.0 {
        painter.galley(pos2(br.left() + 10.0, br.top() + 6.0), tg, col);
    }
}

fn measure_bar(app: &mut App, ui: &mut Ui, p: &Palette, r: Rect, total: f64, pts: usize) {
    let text = if pts < 2 {
        "Click the map to add points".to_string()
    } else {
        format!("{}   \u{00B7}   {:.2} mi   \u{00B7}   {} points", geo::nice_m(total), total / 1609.344, pts)
    };
    let g = ui.painter().layout_no_wrap(text, semi(13.0), p.text);
    let bw = g.size().x + 24.0 + 80.0;
    let br = Rect::from_center_size(pos2(r.center().x, r.bottom() - 30.0), vec2(bw, 38.0));
    ui.painter().rect_filled(br.translate(vec2(0.0, 2.0)), w::r(8), Color32::from_black_alpha(50));
    ui.painter().rect_filled(br, w::r(8), p.card);
    ui.painter().rect_stroke(br, w::r(8), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
    ui.painter().text(pos2(br.left() + 10.0, br.center().y), Align2::LEFT_CENTER, "\u{ED5E}", icon(14.0), hue());
    ui.painter().galley(pos2(br.left() + 32.0, br.center().y - g.size().y / 2.0), g, p.text);
    let cr = Rect::from_min_size(pos2(br.right() - 66.0, br.top() + 5.0), vec2(60.0, 28.0));
    let resp = ui.interact(cr, Id::new("map-mclear"), Sense::click());
    w::paint_button(ui, p, cr, &resp, if pts > 0 { "Clear" } else { "Done" }, false, true);
    if resp.clicked() {
        app.map.measure.clear();
        app.map.measuring = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_round_trips() {
        for (la, lo) in [(0.0, 0.0), (48.8584, 2.2945), (-33.86, 151.21), (84.0, -179.9), (-84.0, 179.9)] {
            let (x, y) = world(la, lo);
            let (a, b) = unworld(x, y);
            assert!((a - la).abs() < 1e-9 && (b - lo).abs() < 1e-9, "{la},{lo} -> {a},{b}");
        }
        // tile maths: Paris at zoom 12 is tile 2074/1409 (the OSM wiki example area)
        let (x, y) = world(48.8584, 2.2945);
        assert_eq!(((x * 4096.0) as u32, (y * 4096.0) as u32), (2074, 1409));
    }

    #[test]
    fn dark_tiles_keep_hue() {
        // OSM water (170, 211, 223) stays blue-ish and goes dark; land goes near black; label text goes light
        let mut px = vec![170, 211, 223, 255, 242, 239, 233, 255, 40, 40, 40, 255];
        darken(&mut px);
        assert!(px[2] > px[0] && px[2] < 140, "water {:?}", &px[0..3]);
        assert!(px[4] < 50 && px[5] < 50, "land {:?}", &px[4..7]);
        assert!(px[8] > 180, "text {:?}", &px[8..11]);
    }
}
