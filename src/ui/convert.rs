//! Unit converter: pick a category, type a value, see it in the unit you want and in every other unit.

use super::cards::{self, panel};
use super::widgets::{self as w, MenuItem};
use crate::app::{App, Page};
use crate::calc;
use crate::theme::{font, glyph, icon, light, semi};
use egui::{self, pos2, vec2, Align2, Id, Rect, Sense, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub cat: usize,
    pub from: [usize; 10],
    pub to: [usize; 10],
    pub value: String,
    /// Coordinates tab: the point, and an optional second point for distance
    pub coord: String,
    pub coord2: String,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { cat: 0, from: [4, 3, 0, 3, 0, 2, 0, 0, 1, 0], to: [8, 2, 1, 2, 1, 3, 1, 2, 0, 1], value: "1".into(), coord: "48.8584, 2.2945".into(), coord2: "51.5007, -0.1246".into() }
    }
}

/// The Coordinates category (not a unit list: its own screen)
pub const COORDS: usize = 10;

#[derive(Default)]
pub struct State;

pub struct Unit {
    pub name: &'static str,
    pub sym: &'static str,
    /// value in base units for 1 of this
    pub f: f64,
}

const fn u(name: &'static str, sym: &'static str, f: f64) -> Unit {
    Unit { name, sym, f }
}

pub const CATS: [(&str, &str); 11] = [
    ("Length", "\u{ED5E}"),
    ("Mass", "\u{E7B8}"),
    ("Temperature", glyph::THERMO),
    ("Data", "\u{EDA2}"),
    ("Speed", "\u{EC4A}"),
    ("Time", glyph::CLOCK),
    ("Area", "\u{E81E}"),
    ("Volume", "\u{E7E7}"),
    ("Energy", "\u{E945}"),
    ("Angle", "\u{E7AD}"),
    ("Coordinates", "\u{E81D}"),
];

pub fn units(cat: usize) -> &'static [Unit] {
    // a degree of latitude: the mean meridian degree on WGS84; a degree of longitude: at the equator (it shrinks with cos(latitude))
    static LENGTH: [Unit; 13] = [u("Millimetre", "mm", 0.001), u("Centimetre", "cm", 0.01), u("Metre", "m", 1.0), u("Kilometre", "km", 1000.0), u("Inch", "in", 0.0254), u("Foot", "ft", 0.3048), u("Yard", "yd", 0.9144), u("Mile", "mi", 1609.344), u("Nautical mile", "nmi", 1852.0), u("Minecraft block", "block", 1.0), u("Hammer unit", "hu", 0.01905), u("Degree of latitude", "\u{00B0} lat", 111_132.954), u("Degree of longitude (equator)", "\u{00B0} lon", 111_319.491)];
    static MASS: [Unit; 7] = [u("Milligram", "mg", 1e-6), u("Gram", "g", 0.001), u("Kilogram", "kg", 1.0), u("Pound", "lb", 0.453_592_37), u("Ounce", "oz", 0.028_349_523_125), u("Stone", "st", 6.350_293_18), u("Tonne", "t", 1000.0)];
    static TEMP: [Unit; 3] = [u("Celsius", "\u{00B0}C", 0.0), u("Fahrenheit", "\u{00B0}F", 1.0), u("Kelvin", "K", 2.0)];
    static DATA: [Unit; 9] = [u("Bit", "b", 0.125), u("Byte", "B", 1.0), u("Kilobyte", "KB", 1e3), u("Megabyte", "MB", 1e6), u("Gigabyte", "GB", 1e9), u("Terabyte", "TB", 1e12), u("Kibibyte", "KiB", 1024.0), u("Mebibyte", "MiB", 1_048_576.0), u("Gibibyte", "GiB", 1_073_741_824.0)];
    static SPEED: [Unit; 6] = [u("Kilometres per hour", "km/h", 1.0 / 3.6), u("Metres per second", "m/s", 1.0), u("Miles per hour", "mph", 0.447_04), u("Knot", "kn", 0.514_444), u("Feet per second", "ft/s", 0.3048), u("Mach", "Ma", 343.0)];
    static TIME: [Unit; 8] = [u("Millisecond", "ms", 0.001), u("Second", "s", 1.0), u("Minute", "min", 60.0), u("Hour", "h", 3600.0), u("Day", "d", 86400.0), u("Week", "wk", 604_800.0), u("Year", "yr", 31_557_600.0), u("Game tick (20/s)", "tick", 0.05)];
    static AREA: [Unit; 7] = [u("Square metre", "m\u{00B2}", 1.0), u("Square kilometre", "km\u{00B2}", 1e6), u("Hectare", "ha", 1e4), u("Square foot", "ft\u{00B2}", 0.092_903_04), u("Acre", "ac", 4046.856_422_4), u("Square mile", "mi\u{00B2}", 2_589_988.110_336), u("Square inch", "in\u{00B2}", 0.000_645_16)];
    static VOLUME: [Unit; 8] = [u("Millilitre", "ml", 0.001), u("Litre", "l", 1.0), u("Cubic metre", "m\u{00B3}", 1000.0), u("Teaspoon", "tsp", 0.004_928_92), u("Tablespoon", "tbsp", 0.014_786_8), u("Cup (US)", "cup", 0.236_588), u("Gallon (US)", "gal", 3.785_411_784), u("Fluid ounce (US)", "fl oz", 0.029_573_53)];
    static ENERGY: [Unit; 6] = [u("Joule", "J", 1.0), u("Kilojoule", "kJ", 1000.0), u("Calorie", "cal", 4.184), u("Kilocalorie", "kcal", 4184.0), u("Watt hour", "Wh", 3600.0), u("Kilowatt hour", "kWh", 3.6e6)];
    static ANGLE: [Unit; 4] = [u("Degree", "\u{00B0}", 1.0), u("Radian", "rad", 57.295_779_513_082_32), u("Gradian", "gon", 0.9), u("Turn", "tr", 360.0)];
    match cat {
        0 => &LENGTH,
        1 => &MASS,
        2 => &TEMP,
        3 => &DATA,
        4 => &SPEED,
        5 => &TIME,
        6 => &AREA,
        7 => &VOLUME,
        8 => &ENERGY,
        _ => &ANGLE,
    }
}

pub fn convert(cat: usize, v: f64, from: usize, to: usize) -> f64 {
    let us = units(cat);
    if cat == 2 {
        // temperature: through Kelvin
        let k = match from {
            0 => v + 273.15,
            1 => (v - 32.0) * 5.0 / 9.0 + 273.15,
            _ => v,
        };
        return match to {
            0 => k - 273.15,
            1 => (k - 273.15) * 9.0 / 5.0 + 32.0,
            _ => k,
        };
    }
    v * us[from].f / us[to].f
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let hue = Page::Convert.hue();
    let body = crate::app::page_title(ui, &p, content, "Converter", "");
    if let Some(id) = app.take_pick("cv:") {
        let parts: Vec<&str> = id.split(':').collect();
        if let (Some(which), Some(i)) = (parts.get(1), parts.get(2).and_then(|v| v.parse::<usize>().ok())) {
            let c = app.s.convert.cat;
            let slot = if *which == "from" { app.s.convert.from.get_mut(c) } else { app.s.convert.to.get_mut(c) };
            if let Some(s) = slot {
                *s = i;
            }
        }
    }

    // ---- categories as a pill row
    let mut x = body.left();
    let mut y = body.top();
    for (i, (name, g)) in CATS.iter().enumerate() {
        let tg = ui.painter().layout_no_wrap(name.to_string(), font(13.0), p.text);
        let cw = tg.size().x + 46.0;
        if x + cw > body.right() {
            x = body.left();
            y += 40.0;
        }
        let r = Rect::from_min_size(pos2(x, y), vec2(cw, 32.0));
        let resp = ui.interact(r, Id::new("cvcat").with(i), Sense::click());
        let on = app.s.convert.cat == i;
        ui.painter().rect_filled(r, w::r(16), if on { hue.gamma_multiply(0.22) } else if resp.hovered() { p.hover } else { p.control });
        ui.painter().rect_stroke(r, w::r(16), egui::Stroke::new(1.0, if on { hue.gamma_multiply(0.7) } else { p.control_border }), egui::StrokeKind::Inside);
        ui.painter().text(pos2(r.left() + 18.0, r.center().y), Align2::CENTER_CENTER, *g, icon(13.0), if on { hue } else { p.text2 });
        ui.painter().galley(pos2(r.left() + 32.0, r.center().y - tg.size().y / 2.0), tg, p.text);
        if resp.clicked() {
            app.s.convert.cat = i;
        }
        x += cw + 8.0;
    }
    let cat = app.s.convert.cat.min(COORDS);
    if cat == COORDS {
        coords(app, ui, &p, Rect::from_min_max(pos2(body.left(), y + 52.0), body.max));
        return;
    }
    let us = units(cat);
    let from = app.s.convert.from[cat].min(us.len() - 1);
    let to = app.s.convert.to[cat].min(us.len() - 1);
    let v = calc::parse(&app.s.convert.value).ok().filter(|n| !calc::uses_x(n)).map(|n| calc::eval(&n, 0.0, 0.0, false)).filter(|v| v.is_finite());

    // ---- the main conversion
    let main = Rect::from_min_size(pos2(body.left(), y + 52.0), vec2(body.width(), 150.0));
    panel(ui, &p, main);
    let half = (main.width() - 80.0) / 2.0;
    let l = Rect::from_min_size(main.min + vec2(20.0, 18.0), vec2(half - 20.0, 114.0));
    let r = Rect::from_min_size(pos2(main.center().x + 40.0, main.top() + 18.0), vec2(half - 20.0, 114.0));
    // from: an input (you can type maths: 5*12, 1/3)
    ui.painter().text(l.min, Align2::LEFT_TOP, "From", semi(12.0), p.text3);
    let ib = Rect::from_min_size(pos2(l.left(), l.top() + 24.0), vec2(l.width(), 44.0));
    let resp = big_input(ui, &p, ib, Id::new("cvin"), &mut app.s.convert.value);
    if app.cli.shot.is_none() && app.frames_on_page_is_first() {
        resp.request_focus();
    }
    let cb = Rect::from_min_size(pos2(l.left(), l.bottom() - 34.0), vec2(l.width(), 34.0));
    let items: Vec<MenuItem> = us.iter().enumerate().map(|(i, un)| MenuItem::check(w::sid(format!("cv:from:{i}")), format!("{}  ({})", un.name, un.sym), i == from)).collect();
    if w::combo_box(ui, &p, cb, Id::new("cvfrom"), &format!("{}  ({})", us[from].name, us[from].sym), true).clicked() {
        app.open_menu(ui.ctx(), cb.left_bottom(), items);
    }
    // swap
    let sw = Rect::from_center_size(pos2(main.center().x, main.center().y), vec2(44.0, 44.0));
    let sresp = ui.interact(sw, Id::new("cvswap"), Sense::click());
    ui.painter().circle_filled(sw.center(), 21.0, if sresp.hovered() { hue.gamma_multiply(0.3) } else { hue.gamma_multiply(0.16) });
    ui.painter().text(sw.center(), Align2::CENTER_CENTER, glyph::SWAP, icon(16.0), hue);
    if sresp.clicked() {
        app.s.convert.from[cat] = to;
        app.s.convert.to[cat] = from;
        if let Some(v) = v {
            app.s.convert.value = calc::plain(convert(cat, v, from, to));
        }
    }
    // to: the result
    ui.painter().text(r.min, Align2::LEFT_TOP, "To", semi(12.0), p.text3);
    let res = v.map(|v| convert(cat, v, from, to));
    let shown = res.map(calc::fmt).unwrap_or_else(|| "\u{2014}".into());
    let rr = Rect::from_min_size(pos2(r.left(), r.top() + 24.0), vec2(r.width(), 44.0));
    let rresp = ui.interact(rr, Id::new("cvres"), Sense::click());
    if rresp.hovered() {
        ui.painter().rect_filled(rr, w::r(4), p.hover);
    }
    let clip = ui.painter().with_clip_rect(rr);
    clip.text(pos2(rr.left() + 10.0, rr.center().y), Align2::LEFT_CENTER, &shown, light(30.0), p.text);
    if rresp.clicked() {
        if let Some(x) = res {
            app.copy(&calc::plain(x));
        }
    }
    rresp.on_hover_text("Click to copy");
    let cb2 = Rect::from_min_size(pos2(r.left(), r.bottom() - 34.0), vec2(r.width(), 34.0));
    let items2: Vec<MenuItem> = us.iter().enumerate().map(|(i, un)| MenuItem::check(w::sid(format!("cv:to:{i}")), format!("{}  ({})", un.name, un.sym), i == to)).collect();
    if w::combo_box(ui, &p, cb2, Id::new("cvto"), &format!("{}  ({})", us[to].name, us[to].sym), true).clicked() {
        app.open_menu(ui.ctx(), cb2.left_bottom(), items2);
    }

    // ---- every unit
    let all = Rect::from_min_max(pos2(body.left(), main.bottom() + 16.0), body.max);
    if all.height() < 80.0 {
        return;
    }
    panel(ui, &p, all);
    cards::caption(ui, &p, all.min + vec2(18.0, 14.0), &format!("{} {} is", app.s.convert.value.trim(), us[from].sym));
    let cols = if all.width() > 700.0 { 2 } else { 1 };
    let cw = (all.width() - 24.0 - 12.0 * (cols as f32 - 1.0)) / cols as f32;
    let mut copy = None;
    for (i, un) in us.iter().enumerate() {
        let rr = Rect::from_min_size(pos2(all.left() + 12.0 + (i % cols) as f32 * (cw + 12.0), all.top() + 40.0 + (i / cols) as f32 * 38.0), vec2(cw, 36.0));
        if rr.bottom() > all.bottom() - 6.0 {
            break;
        }
        let val = v.map(|v| convert(cat, v, from, i));
        let resp = ui.interact(rr, Id::new("cvall").with(i), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rr, w::r(4), p.hover);
        }
        let mark = i == to;
        ui.painter().text(pos2(rr.left() + 12.0, rr.center().y), Align2::LEFT_CENTER, un.name, font(13.0), if mark { hue } else { p.text2 });
        ui.painter().text(pos2(rr.right() - 12.0, rr.center().y), Align2::RIGHT_CENTER, format!("{} {}", val.map(calc::fmt).unwrap_or_default(), un.sym), if mark { semi(14.0) } else { font(14.0) }, p.text);
        if resp.clicked() {
            if let Some(x) = val {
                copy = Some(calc::plain(x));
            }
        }
    }
    if let Some(c) = copy {
        app.copy(&c);
    }
}

/// Coordinates: paste a point in any format, see it in every format; a second point gives distance and bearing.
fn coords(app: &mut App, ui: &mut Ui, p: &crate::theme::Palette, area: Rect) {
    use super::geo;
    let hue = Page::Convert.hue();
    let bad = egui::Color32::from_rgb(0xFF, 0x99, 0xA4);
    let a = geo::parse(&app.s.convert.coord);
    let b = geo::parse(&app.s.convert.coord2);

    // ---- the two inputs
    let main = Rect::from_min_size(area.min, vec2(area.width(), 150.0));
    panel(ui, p, main);
    let half = (main.width() - 80.0) / 2.0;
    let l = Rect::from_min_size(main.min + vec2(20.0, 18.0), vec2(half - 20.0, 114.0));
    let r = Rect::from_min_size(pos2(main.center().x + 40.0, main.top() + 18.0), vec2(half - 20.0, 114.0));
    let mut copy = None;
    let focus_first = app.cli.shot.is_none() && app.frames_on_page_is_first();
    for (side, rect, label, hint) in [(0, l, "Point", "48.8584, 2.2945"), (1, r, "Second point (for distance)", "optional")] {
        ui.painter().text(rect.min, Align2::LEFT_TOP, label, semi(12.0), p.text3);
        let ib = Rect::from_min_size(pos2(rect.left(), rect.top() + 24.0), vec2(rect.width(), 44.0));
        let txt = if side == 0 { &mut app.s.convert.coord } else { &mut app.s.convert.coord2 };
        let resp = big_input(ui, p, ib, Id::new("cvco").with(side), txt);
        if side == 0 && focus_first {
            resp.request_focus();
        }
        if txt.is_empty() {
            ui.painter().text(pos2(ib.left() + 12.0, ib.center().y), Align2::LEFT_CENTER, hint, light(26.0), p.text3);
        }
        let parsed = if side == 0 { a } else { b };
        let empty = txt.trim().is_empty();
        let (line, col) = match parsed {
            Some((la, lo)) => (format!("{:.5}\u{00B0} {}   {:.5}\u{00B0} {}", la.abs(), if la < 0.0 { 'S' } else { 'N' }, lo.abs(), if lo < 0.0 { 'W' } else { 'E' }), p.text2),
            None if empty => ("Decimal, degrees-minutes-seconds, or a Google Maps link".into(), p.text3),
            None => ("Can't read that as latitude, longitude".into(), bad),
        };
        ui.painter().text(pos2(rect.left() + 2.0, rect.bottom() - 16.0), Align2::LEFT_CENTER, line, font(13.0), col);
    }
    // swap the two points
    let sw = Rect::from_center_size(main.center(), vec2(44.0, 44.0));
    let sresp = ui.interact(sw, Id::new("cvcoswap"), Sense::click());
    ui.painter().circle_filled(sw.center(), 21.0, if sresp.hovered() { hue.gamma_multiply(0.3) } else { hue.gamma_multiply(0.16) });
    ui.painter().text(sw.center(), Align2::CENTER_CENTER, glyph::SWAP, icon(16.0), hue);
    if sresp.clicked() {
        let c = &mut app.s.convert;
        std::mem::swap(&mut c.coord, &mut c.coord2);
    }

    // ---- every format + the trip
    let all = Rect::from_min_max(pos2(area.left(), main.bottom() + 16.0), area.max);
    if all.height() < 80.0 {
        return;
    }
    panel(ui, p, all);
    let cols = if all.width() > 700.0 { 2 } else { 1 };
    let cw = (all.width() - 24.0 - 12.0 * (cols as f32 - 1.0)) / cols as f32;
    let col_x = |c: usize| all.left() + 12.0 + c as f32 * (cw + 12.0);
    let mut row = |ui: &mut Ui, c: usize, i: usize, name: &str, val: String, strong: bool| {
        let rr = Rect::from_min_size(pos2(col_x(c), all.top() + 40.0 + i as f32 * 38.0), vec2(cw, 36.0));
        if rr.bottom() > all.bottom() - 6.0 {
            return;
        }
        let resp = ui.interact(rr, Id::new("cvco-row").with(c).with(i), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rr, w::r(4), p.hover);
        }
        ui.painter().text(pos2(rr.left() + 12.0, rr.center().y), Align2::LEFT_CENTER, name, font(13.0), if strong { hue } else { p.text2 });
        let vg = ui.painter().layout_no_wrap(val.clone(), if strong { semi(14.0) } else { font(14.0) }, p.text);
        let max_w = rr.width() - 170.0;
        let val_s = if vg.size().x > max_w { w::elide(ui.painter(), &val, font(14.0), max_w) } else { val.clone() };
        ui.painter().text(pos2(rr.right() - 12.0, rr.center().y), Align2::RIGHT_CENTER, val_s, if strong { semi(14.0) } else { font(14.0) }, p.text);
        if resp.clicked() {
            copy = Some(val);
        }
        resp.on_hover_text("Click to copy");
    };
    match a {
        None => {
            cards::caption(ui, p, all.min + vec2(18.0, 14.0), "Every format");
            ui.painter().text(pos2(all.left() + 24.0, all.top() + 58.0), Align2::LEFT_CENTER, "Type or paste a point above: 48.8584, 2.2945  or  48\u{00B0}51'30\"N 2\u{00B0}17'40\"E", font(13.0), p.text3);
        }
        Some((la, lo)) => {
            cards::caption(ui, p, all.min + vec2(18.0, 14.0), "The point in every format");
            row(ui, 0, 0, "Decimal degrees", geo::decimal(la, lo), true);
            row(ui, 0, 1, "Degrees, minutes, seconds", geo::dms(la, lo), false);
            row(ui, 0, 2, "Degrees, decimal minutes", geo::ddm(la, lo), false);
            row(ui, 0, 3, "UTM", geo::utm_text(la, lo), false);
            row(ui, 0, 4, "Plus code", geo::plus_code(la, lo), false);
            row(ui, 0, 5, "Opposite side of Earth", geo::decimal(-la, if lo > 0.0 { lo - 180.0 } else { lo + 180.0 }), false);
            let c2 = (cols - 1).min(1);
            let i0 = if cols == 2 { 0 } else { 7 };
            if cols == 2 {
                cards::caption(ui, p, pos2(col_x(1) + 6.0, all.top() + 14.0), "To the second point");
            }
            match b {
                Some(bp) => {
                    let (d, brg) = geo::distance((la, lo), bp);
                    // metre-accurate on the WGS84 ellipsoid, so show it to the metre
                    row(ui, c2, i0, "Distance", if d < 1000.0 { format!("{d:.1} m") } else { format!("{:.3} km", d / 1000.0) }, true);
                    row(ui, c2, i0 + 1, "Miles", format!("{:.3} mi", d / 1609.344), false);
                    row(ui, c2, i0 + 2, "Nautical miles", format!("{:.3} nmi", d / 1852.0), false);
                    row(ui, c2, i0 + 3, "Heading out", format!("{brg:.2}\u{00B0} {}", geo::compass(brg)), false);
                    let (mla, mlo) = geo::midpoint((la, lo), bp);
                    row(ui, c2, i0 + 4, "Halfway point", geo::decimal(mla, mlo), false);
                    // a straight flight at 900 km/h, for a feel of the distance
                    let h = d / 1000.0 / 900.0;
                    row(ui, c2, i0 + 5, "Flight at 900 km/h", if h < 1.0 { format!("{:.0} min", h * 60.0) } else { format!("{}h {:02}m", h.floor(), ((h - h.floor()) * 60.0).round() as u32 % 60) }, false);
                }
                None if cols == 2 => {
                    ui.painter().text(pos2(col_x(1) + 12.0, all.top() + 58.0), Align2::LEFT_CENTER, "Add a second point for distance and heading", font(13.0), p.text3);
                }
                None => {}
            }
            // open both on the map
            let br = Rect::from_min_size(pos2(all.right() - 140.0, all.top() + 8.0), vec2(128.0, 30.0));
            let bresp = ui.interact(br, Id::new("cvco-map"), Sense::click());
            w::paint_button(ui, p, br, &bresp, "Show on map", false, true);
            if bresp.clicked() {
                super::map::focus(app, (la, lo), b);
            }
        }
    }
    if let Some(c) = copy {
        app.copy(&c);
    }
}

/// A large, frameless-looking input (bottom line only).
fn big_input(ui: &mut Ui, p: &crate::theme::Palette, r: Rect, id: Id, text: &mut String) -> egui::Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let hov = ui.rect_contains_pointer(r);
    ui.painter().rect_filled(r, w::r(4), if focused { if p.dark { p.g(0x1F) } else { egui::Color32::WHITE } } else if hov { p.control_hover } else { p.control });
    let line = Rect::from_min_max(pos2(r.left() + 1.0, r.bottom() - if focused { 2.0 } else { 1.0 }), pos2(r.right() - 1.0, r.bottom()));
    ui.painter().rect_filled(line, 0.0, if focused { p.accent } else { p.control_border_bottom });
    let te = egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).font(light(28.0)).text_color(p.text).vertical_align(egui::Align::Center).desired_width(r.width() - 20.0);
    ui.put(r.shrink2(vec2(10.0, 0.0)), te)
}
