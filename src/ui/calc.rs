//! Calculator: type straight onto the page (no box to click) or use the keypad. Live preview of the result,
//! history, Deg/Rad, and hex / binary / octal of integer results. Scientific mode swaps in an 8-column keypad
//! (2nd for inverse trig and friends, hyperbolics, powers and roots, nCr / nPr, EE, rand) and memory keys.

use super::cards::{self, panel};
use super::widgets as w;
use crate::app::{App, Page};
use crate::calc;
use crate::theme::{font, glyph, icon, light, semi, Palette};
use egui::{self, pos2, vec2, Align2, Color32, Id, Rect, Sense, Ui};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub history: Vec<(String, String)>,
    pub deg: bool,
    pub ans: f64,
    /// Scientific keypad
    pub sci: bool,
    /// memory (MS / M+ / M-), kept across restarts like a real calculator
    pub mem: Option<f64>,
}

#[derive(Default)]
pub struct State {
    pub expr: String,
    /// the expr shows a finished result: typing a digit starts over, an operator continues
    pub done: bool,
    pub err: Option<String>,
    /// Scientific mode's 2nd key
    pub second: bool,
}

const KEYS: [[&str; 5]; 6] = [
    ["sin", "cos", "tan", "(", ")"],
    ["\u{221A}", "x\u{00B2}", "^", "C", "\u{232B}"],
    ["7", "8", "9", "\u{00F7}", "\u{03C0}"],
    ["4", "5", "6", "\u{00D7}", "e"],
    ["1", "2", "3", "\u{2212}", "!"],
    ["ans", "0", ".", "+", "="],
];

const SCI: [[&str; 8]; 6] = [
    ["2nd", "sin", "cos", "tan", "(", ")", "C", "\u{232B}"],
    ["x\u{00B2}", "sinh", "cosh", "tanh", "7", "8", "9", "\u{00F7}"],
    ["x\u{02B8}", "ln", "log", "log\u{2082}", "4", "5", "6", "\u{00D7}"],
    ["\u{221A}", "e\u{02E3}", "10\u{02E3}", "1/x", "1", "2", "3", "\u{2212}"],
    ["\u{221B}", "n!", "|x|", "nCr", "\u{00B1}", "0", ".", "+"],
    ["\u{03C0}", "e", "EE", "rand", "mod", "ans", "%", "="],
];

/// What a scientific key turns into with 2nd held (the label; `press` knows what each inserts).
fn second(k: &str) -> &str {
    match k {
        "sin" => "sin\u{207B}\u{00B9}",
        "cos" => "cos\u{207B}\u{00B9}",
        "tan" => "tan\u{207B}\u{00B9}",
        "sinh" => "sinh\u{207B}\u{00B9}",
        "cosh" => "cosh\u{207B}\u{00B9}",
        "tanh" => "tanh\u{207B}\u{00B9}",
        "x\u{00B2}" => "x\u{00B3}",
        "x\u{02B8}" => "\u{02B8}\u{221A}x",
        "e\u{02E3}" => "2\u{02E3}",
        "|x|" => "\u{230A}x\u{230B}",
        "nCr" => "nPr",
        other => other,
    }
}

fn pretty(s: &str) -> String {
    let mut s = s.replace('*', "\u{00D7}").replace('/', "\u{00F7}").replace("sqrt", "\u{221A}").replace("cbrt", "\u{221B}").replace("pi", "\u{03C0}");
    for f in ["sinh", "cosh", "tanh", "sin", "cos", "tan"] {
        s = s.replace(&format!("a{f}("), &format!("{f}\u{207B}\u{00B9}("));
    }
    s
}

/// Whole tokens Backspace takes at once, longest first ("asin(" before "sin(").
const TOKENS: [&str; 30] = [
    "asinh(", "acosh(", "atanh(", "floor(", "asin(", "acos(", "atan(", "sinh(", "cosh(", "tanh(", "sqrt(", "cbrt(", "log2(", " nCr ", " nPr ", " mod ", "^(-1)", "^(1/", "*10^", "10^(", "sin(", "cos(", "tan(", "log(", "abs(", "ln(", "e^(", "2^(", "ans", "pi",
];

/// +/-: flips the sign of the last number (a binary minus becomes plus and back, a leading minus goes away).
fn negate(e: &mut String) {
    let b = e.as_bytes();
    let mut i = b.len();
    while i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.') {
        i -= 1;
    }
    if i == b.len() {
        e.push('-');
        return;
    }
    let unary_at = |j: usize| j == 0 || b"+-*/^(, ".contains(&b[j - 1]);
    if i > 0 && b[i - 1] == b'-' {
        if unary_at(i - 1) {
            e.remove(i - 1);
        } else {
            e.replace_range(i - 1..i, "+");
        }
    } else if i > 0 && b[i - 1] == b'+' && !unary_at(i - 1) {
        e.replace_range(i - 1..i, "-");
    } else {
        e.insert(i, '-');
    }
}

fn press(app: &mut App, key: &str) {
    let st = &mut app.calc;
    st.err = None;
    // these carry on from a finished result instead of starting over
    let is_op = |k: &str| k.starts_with(['+', '-', '*', '/', '^', '!', '%', ')']) || matches!(k, "mod" | " mod " | " nCr " | " nPr ");
    match key {
        "C" => {
            st.expr.clear();
            st.done = false;
        }
        "\u{232B}" | "back" => {
            if st.done {
                st.expr.clear();
                st.done = false;
            } else {
                // whole function names go at once
                let mut removed = false;
                for f in TOKENS {
                    if st.expr.ends_with(f) {
                        let n = st.expr.len() - f.len();
                        st.expr.truncate(n);
                        removed = true;
                        break;
                    }
                }
                if !removed {
                    st.expr.pop();
                }
            }
        }
        "=" => evaluate(app),
        "2nd" => st.second = !st.second,
        "\u{00B1}" => {
            if st.expr.is_empty() {
                st.expr = calc::plain(app.s.calc.ans);
            }
            st.done = false;
            negate(&mut st.expr);
        }
        "MC" => app.s.calc.mem = None,
        "MR" => {
            if let Some(m) = app.s.calc.mem {
                let v = calc::plain(m);
                let v = if m < 0.0 { format!("({v})") } else { v };
                if st.done {
                    st.expr.clear();
                    st.done = false;
                }
                st.expr.push_str(&v);
            }
        }
        "MS" | "M+" | "M\u{2212}" => {
            if let Some(v) = preview(app) {
                let m = app.s.calc.mem.unwrap_or(0.0);
                app.s.calc.mem = Some(match key {
                    "MS" => v,
                    "M+" => m + v,
                    _ => m - v,
                });
            }
        }
        k => {
            let ins = match k {
                "\u{00F7}" => "/",
                "\u{00D7}" => "*",
                "\u{2212}" => "-",
                "\u{221A}" => "sqrt(",
                "x\u{00B2}" => "^2",
                "\u{03C0}" => "pi",
                "sin" => "sin(",
                "cos" => "cos(",
                "tan" => "tan(",
                "sinh" => "sinh(",
                "cosh" => "cosh(",
                "tanh" => "tanh(",
                "sin\u{207B}\u{00B9}" => "asin(",
                "cos\u{207B}\u{00B9}" => "acos(",
                "tan\u{207B}\u{00B9}" => "atan(",
                "sinh\u{207B}\u{00B9}" => "asinh(",
                "cosh\u{207B}\u{00B9}" => "acosh(",
                "tanh\u{207B}\u{00B9}" => "atanh(",
                "ln" => "ln(",
                "log" => "log(",
                "log\u{2082}" => "log2(",
                "x\u{00B3}" => "^3",
                "x\u{02B8}" => "^",
                "\u{02B8}\u{221A}x" => "^(1/",
                "\u{221B}" => "cbrt(",
                "e\u{02E3}" => "e^(",
                "2\u{02E3}" => "2^(",
                "10\u{02E3}" => "10^(",
                "1/x" => "^(-1)",
                "n!" => "!",
                "|x|" => "abs(",
                "\u{230A}x\u{230B}" => "floor(",
                "nCr" => " nCr ",
                "nPr" => " nPr ",
                "mod" => " mod ",
                "EE" => "*10^",
                other => other,
            };
            let rand;
            let ins = if ins == "rand" {
                let b = crate::sys::random_bytes(8);
                let n = u64::from_le_bytes(b.try_into().unwrap_or([0; 8])) >> 11;
                rand = format!("{:.9}", n as f64 / (1u64 << 53) as f64);
                rand.as_str()
            } else {
                ins
            };
            // 2nd is a one-shot, like on a real calculator
            if st.second && k != "2nd" {
                st.second = false;
            }
            if st.done {
                // after "=": an operator continues from the result, anything else starts fresh
                if !(is_op(ins) || ins.starts_with('^')) {
                    st.expr.clear();
                }
                st.done = false;
            }
            st.expr.push_str(ins);
        }
    }
}

fn evaluate(app: &mut App) {
    let e = app.calc.expr.trim().to_string();
    if e.is_empty() {
        return;
    }
    match calc::parse(&e) {
        Ok(n) if calc::uses_x(&n) => app.calc.err = Some("x only works in Graphing".into()),
        Ok(n) => {
            let v = calc::eval(&n, 0.0, app.s.calc.ans, app.s.calc.deg);
            if v.is_nan() {
                app.calc.err = Some("Not a number".into());
                return;
            }
            app.s.calc.history.insert(0, (pretty(&e), calc::fmt(v)));
            app.s.calc.history.truncate(60);
            app.s.calc.ans = v;
            app.calc.expr = calc::plain(v);
            app.calc.done = true;
        }
        Err(m) => app.calc.err = Some(m),
    }
}

fn preview(app: &App) -> Option<f64> {
    let n = calc::parse(&app.calc.expr).ok()?;
    if calc::uses_x(&n) {
        return None;
    }
    let v = calc::eval(&n, 0.0, app.s.calc.ans, app.s.calc.deg);
    v.is_finite().then_some(v)
}

pub fn show(app: &mut App, ui: &mut Ui, content: Rect) {
    let p = app.pal.clone();
    let body = crate::app::page_title(ui, &p, content, "Calculator", "Just type. Enter = equals, Esc clears");

    // keyboard: straight onto the page when no text box has focus
    if ui.ctx().memory(|m| m.focused().is_none()) && app.menu.is_none() {
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Text(t) => {
                    for ch in t.chars() {
                        match ch {
                            '=' => press(app, "="),
                            c if c.is_ascii_alphanumeric() || "+-*/^().,!%_ ".contains(c) => {
                                let s = if c == ',' { ".".to_string() } else { c.to_string() };
                                if s != " " {
                                    press(app, &s);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                egui::Event::Paste(t) => {
                    let clean: String = t.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
                    press(app, &clean);
                }
                egui::Event::Copy => {
                    let v = preview(app).map(calc::plain).unwrap_or_else(|| app.calc.expr.clone());
                    app.copy(&v);
                }
                egui::Event::Key { key, pressed: true, .. } => match key {
                    egui::Key::Enter => press(app, "="),
                    egui::Key::Backspace => press(app, "back"),
                    egui::Key::Escape | egui::Key::Delete => press(app, "C"),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    let sci = app.s.calc.sci;
    let hist_w = if sci {
        if body.width() > 880.0 { (body.width() * 0.29).min(340.0) } else { 0.0 }
    } else if body.width() > 760.0 {
        (body.width() * 0.36).min(380.0)
    } else {
        0.0
    };
    let main = Rect::from_min_max(body.min, pos2(body.right() - hist_w - if hist_w > 0.0 { 20.0 } else { 0.0 }, body.bottom()));

    // ---- display
    let disp = Rect::from_min_size(main.min, vec2(main.width(), if sci { 132.0 } else { 150.0 }));
    panel(ui, &p, disp);
    let pv = preview(app);
    let expr_txt = if app.calc.expr.is_empty() { "0".to_string() } else { pretty(&app.calc.expr) };
    let painter = ui.painter().with_clip_rect(disp.shrink(12.0));
    if app.calc.done {
        // result big, the expression it came from small above
        if let Some((e, _)) = app.s.calc.history.first() {
            painter.text(pos2(disp.right() - 22.0, disp.top() + 28.0), Align2::RIGHT_CENTER, format!("{e} ="), font(15.0), p.text2);
        }
        let shown = pv.map(calc::fmt).unwrap_or(expr_txt);
        let size = fit_size(ui, &shown, disp.width() - 44.0, 54.0);
        painter.text(pos2(disp.right() - 22.0, disp.top() + 84.0), Align2::RIGHT_CENTER, shown, light(size), p.text);
    } else {
        let size = fit_size(ui, &expr_txt, disp.width() - 44.0, 46.0);
        painter.text(pos2(disp.right() - 22.0, disp.top() + 58.0), Align2::RIGHT_CENTER, &expr_txt, light(size), p.text);
        // blinking caret after the expression
        let tw = ui.painter().layout_no_wrap(expr_txt.clone(), light(size), p.text).size().x;
        let _ = tw;
        if let Some(e) = &app.calc.err {
            painter.text(pos2(disp.right() - 22.0, disp.top() + 104.0), Align2::RIGHT_CENTER, e, font(14.0), Color32::from_rgb(0xFF, 0x99, 0xA4));
        } else if let Some(v) = pv {
            painter.text(pos2(disp.right() - 22.0, disp.top() + 104.0), Align2::RIGHT_CENTER, format!("= {}", calc::fmt(v)), font(18.0), p.text2);
        }
    }
    // integer result: hex / bin / oct
    if let Some(v) = pv {
        if v.fract() == 0.0 && v.abs() < 9.0e15 {
            let i = v as i64;
            let bits = if i < 0 { format!("{:b}", i as u64) } else { format!("{:b}", i) };
            let bin = bits.as_bytes().rchunks(4).rev().map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(" ");
            let items = [("HEX", format!("{:X}", i)), ("BIN", bin), ("OCT", format!("{:o}", i))];
            let mut x = disp.left() + 18.0;
            let y = disp.bottom() - 22.0;
            for (k, (label, val)) in items.iter().enumerate() {
                let shown: String = if val.len() > 28 { format!("...{}", &val[val.len() - 26..]) } else { val.clone() };
                let g = ui.painter().layout_no_wrap(shown.clone(), font(12.0), p.text2);
                let r = Rect::from_min_size(pos2(x, y - 11.0), vec2(g.size().x + 44.0, 22.0));
                if r.right() > disp.right() - 12.0 {
                    break;
                }
                let resp = ui.interact(r, Id::new("radix").with(k), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, w::r(4), p.hover);
                }
                ui.painter().text(pos2(r.left() + 6.0, y), Align2::LEFT_CENTER, *label, semi(11.0), p.text3);
                ui.painter().galley(pos2(r.left() + 38.0, y - g.size().y / 2.0), g, p.text2);
                if resp.clicked() {
                    app.copy(val);
                }
                x = r.right() + 10.0;
            }
        }
    }

    // ---- keypad
    let kp = Rect::from_min_max(pos2(main.left(), disp.bottom() + 16.0), main.max);
    // Standard / Scientific, Deg / Rad, then memory keys (scientific) or ans
    let mode = Rect::from_min_size(kp.min, vec2(200.0, 30.0));
    if let Some(i) = cards::segmented(ui, &p, mode, Id::new("calcmode"), &["Standard", "Scientific"], sci as usize) {
        app.s.calc.sci = i == 1;
        app.calc.second = false;
    }
    let seg = Rect::from_min_size(pos2(kp.right() - 120.0, kp.top()), vec2(120.0, 30.0));
    if let Some(i) = cards::segmented(ui, &p, seg, Id::new("degrad"), &["Rad", "Deg"], app.s.calc.deg as usize) {
        app.s.calc.deg = i == 1;
    }
    let room = seg.left() - mode.right() - 24.0;
    if sci && room >= 5.0 * 40.0 {
        let mw = ((room - 4.0 * 4.0) / 5.0).min(48.0);
        let mut x = mode.right() + 12.0;
        for k in ["MC", "MR", "M+", "M\u{2212}", "MS"] {
            let r = Rect::from_min_size(pos2(x, kp.top()), vec2(mw, 30.0));
            let off = matches!(k, "MC" | "MR") && app.s.calc.mem.is_none();
            if mem_key(ui, &p, r, k, off) {
                press(app, k);
            }
            x += mw + 4.0;
        }
        if let Some(m) = app.s.calc.mem {
            let t = format!("M = {}", calc::fmt(m));
            ui.painter().text(pos2(disp.left() + 18.0, disp.top() + 22.0), Align2::LEFT_CENTER, t, font(12.0), p.text3);
        }
    } else if room > 80.0 {
        ui.painter().text(pos2(mode.right() + 14.0, kp.top() + 15.0), Align2::LEFT_CENTER, format!("ans = {}", calc::fmt(app.s.calc.ans)), font(12.0), p.text3);
    }
    let grid = Rect::from_min_max(pos2(kp.left(), kp.top() + 42.0), kp.max);
    let gap = if sci { 5.0 } else { 6.0 };
    let cols = if sci { 8 } else { 5 };
    let kw = (grid.width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let kh = ((grid.height() - gap * 5.0) / 6.0).clamp(34.0, 64.0);
    let at = |r: usize, c: usize| Rect::from_min_size(pos2(grid.left() + c as f32 * (kw + gap), grid.top() + r as f32 * (kh + gap)), vec2(kw, kh));
    if sci {
        let snd = app.calc.second;
        for (r, row) in SCI.iter().enumerate() {
            for (c, k) in row.iter().enumerate() {
                let label = if snd { second(k) } else { k };
                if key(ui, &p, at(r, c), label, *k == "2nd" && snd) {
                    press(app, label);
                }
            }
        }
    } else {
        for (r, row) in KEYS.iter().enumerate() {
            for (c, k) in row.iter().enumerate() {
                if key(ui, &p, at(r, c), k, false) {
                    press(app, k);
                }
            }
        }
    }

    // ---- history
    if hist_w > 0.0 {
        let hr = Rect::from_min_max(pos2(body.right() - hist_w, body.top()), body.max);
        panel(ui, &p, hr);
        cards::caption(ui, &p, hr.min + vec2(18.0, 16.0), "History");
        if !app.s.calc.history.is_empty() {
            let cb = Rect::from_min_size(pos2(hr.right() - 44.0, hr.top() + 8.0), vec2(34.0, 30.0));
            if cards::tool_button(ui, &p, cb, Id::new("hclear"), glyph::DELETE, "Clear history") {
                app.s.calc.history.clear();
            }
        }
        let area = Rect::from_min_max(pos2(hr.left() + 6.0, hr.top() + 46.0), pos2(hr.right() - 6.0, hr.bottom() - 6.0));
        if app.s.calc.history.is_empty() {
            ui.painter().text(area.center(), Align2::CENTER_CENTER, "Results show up here", font(13.0), p.text3);
        }
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        cui.set_clip_rect(area);
        let mut use_v = None;
        egui::ScrollArea::vertical().id_salt("chist").auto_shrink([false, false]).show(&mut cui, |ui| {
            for (i, (e, v)) in app.s.calc.history.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(area.width(), 62.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, w::r(4), p.hover);
                }
                let clip = ui.painter().with_clip_rect(r.shrink(4.0));
                clip.text(pos2(r.right() - 12.0, r.top() + 18.0), Align2::RIGHT_CENTER, format!("{e} ="), font(13.0), p.text2);
                clip.text(pos2(r.right() - 12.0, r.top() + 42.0), Align2::RIGHT_CENTER, v, semi(20.0), p.text);
                if resp.clicked() {
                    use_v = Some(v.replace(',', ""));
                }
                resp.on_hover_text("Click to use this result");
                let _ = i;
            }
        });
        if let Some(v) = use_v {
            if app.calc.done {
                app.calc.expr.clear();
                app.calc.done = false;
            }
            app.calc.expr.push_str(&v);
        }
    }
    let _ = (icon(1.0), Page::Calc);
}

fn fit_size(ui: &Ui, s: &str, w: f32, max: f32) -> f32 {
    let g = ui.painter().layout_no_wrap(s.to_string(), light(max), Color32::WHITE);
    if g.size().x <= w {
        max
    } else {
        (max * w / g.size().x).max(18.0)
    }
}

/// The small memory keys above the scientific keypad.
fn mem_key(ui: &mut Ui, p: &Palette, r: Rect, k: &str, off: bool) -> bool {
    let resp = ui.interact(r, Id::new("mkey").with(k), Sense::click());
    if resp.hovered() && !off {
        ui.painter().rect_filled(r, w::r(4), p.hover);
    }
    ui.painter().text(r.center(), Align2::CENTER_CENTER, k, semi(12.0), if off { p.text3 } else { p.text2 });
    resp.clicked() && !off
}

fn key(ui: &mut Ui, p: &Palette, r: Rect, k: &str, on: bool) -> bool {
    let resp = ui.interact(r, Id::new("key").with(k), Sense::click());
    let digit = k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) || k == ".";
    let eq = k == "=";
    let hov = resp.hovered();
    let down = resp.is_pointer_button_down_on();
    let fill = if on {
        p.accent.gamma_multiply(if hov { 0.45 } else { 0.35 })
    } else if eq {
        if down {
            p.accent.gamma_multiply(0.8)
        } else if hov {
            p.accent.gamma_multiply(0.9)
        } else {
            p.accent
        }
    } else if digit {
        let base = if p.dark { p.g(0x3B) } else { Color32::WHITE };
        if down {
            p.pressed
        } else if hov {
            base.gamma_multiply(0.92)
        } else {
            base
        }
    } else if down {
        p.pressed
    } else if hov {
        p.control_hover
    } else {
        p.control
    };
    ui.painter().rect_filled(r, w::r(6), fill);
    ui.painter().rect_stroke(r, w::r(6), egui::Stroke::new(1.0, p.control_border), egui::StrokeKind::Inside);
    let col = if eq { p.on_accent } else { p.text };
    let n = k.chars().count();
    let f = if digit { semi(if r.width() < 70.0 { 18.0 } else { 20.0 }) } else if n > 4 { font(14.0) } else if n > 2 && k != "\u{232B}" { font(15.0) } else { font(18.0) };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, k, f, col);
    resp.clicked()
}
