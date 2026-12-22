//! Fluent (WinUI 3) controls drawn with egui: buttons, command-bar buttons, menu flyouts, dialogs, text boxes.

use crate::theme::{font, glyph, icon, semi, Palette};
use egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui,
};

pub fn r(v: u8) -> CornerRadius {
    CornerRadius::same(v)
}

/// Standard / accent button (32 tall, radius 4).
pub fn button(
    ui: &mut Ui,
    p: &Palette,
    text: &str,
    accent: bool,
    enabled: bool,
    min_w: f32,
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font(14.0), p.text);
    let w = (galley.size().x + 24.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, 32.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    paint_button(ui, p, rect, &resp, text, accent, enabled);
    resp
}

pub fn paint_button(
    ui: &Ui,
    p: &Palette,
    rect: Rect,
    resp: &Response,
    text: &str,
    accent: bool,
    enabled: bool,
) {
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let painter = ui.painter();
    if accent {
        let fill = if !enabled {
            p.disabled
        } else if pressed {
            p.accent.gamma_multiply(0.8)
        } else if hovered {
            p.accent.gamma_multiply(0.9)
        } else {
            p.accent
        };
        painter.rect_filled(rect, r(4), fill);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            font(14.0),
            if enabled { p.on_accent } else { p.text3 },
        );
    } else {
        let fill = if pressed {
            p.pressed
        } else if hovered {
            p.control_hover
        } else {
            p.control
        };
        painter.rect_filled(rect, r(4), fill);
        painter.rect_stroke(
            rect,
            r(4),
            Stroke::new(1.0, p.control_border),
            StrokeKind::Inside,
        );
        if !pressed {
            let b = Rect::from_min_max(
                pos2(rect.left() + 3.0, rect.bottom() - 1.0),
                pos2(rect.right() - 3.0, rect.bottom()),
            );
            painter.rect_filled(b, 0.0, p.control_border_bottom);
        }
        let col = if !enabled {
            p.disabled
        } else if pressed {
            p.text2
        } else {
            p.text
        };
        painter.text(rect.center(), Align2::CENTER_CENTER, text, font(14.0), col);
    }
}

/// Command-bar button: icon + label, transparent until hovered.
pub fn command(ui: &mut Ui, p: &Palette, glyph_s: &str, text: &str, enabled: bool, dropdown: bool) -> Response {
    // AppBarButton: 16 px icon, 12 px label (measured off the real command bar)
    let galley = ui.painter().layout_no_wrap(text.to_string(), font(12.0), if enabled { p.text } else { p.disabled });
    let mut w = galley.size().x + 20.0 + if glyph_s.is_empty() { 0.0 } else { 26.0 };
    if dropdown {
        w += 18.0;
    }
    if text.is_empty() {
        w = 40.0;
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    if hovered || pressed {
        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 2.0)), r(4), if pressed { p.pressed } else { p.hover });
    }
    let col = if enabled { p.text } else { p.disabled };
    if text.is_empty() {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph_s, icon(16.0), col);
        return resp;
    }
    let mut x = rect.left() + 10.0;
    if !glyph_s.is_empty() {
        ui.painter().text(pos2(x + 8.0, rect.center().y), Align2::CENTER_CENTER, glyph_s, icon(16.0), col);
        x += 26.0;
    }
    ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, col);
    if dropdown {
        ui.painter().text(pos2(rect.right() - 14.0, rect.center().y), Align2::CENTER_CENTER, glyph::CHEVRON_DOWN, icon(10.0), col);
    }
    resp
}

/// Thin vertical separator between command groups.
pub fn command_separator(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 36.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_center_size(rect.center(), vec2(1.0, 20.0)), 0.0, p.divider);
}

/// Subtle square icon button (hamburger etc.)
pub fn icon_button(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    id: Id,
    glyph_s: &str,
    size: f32,
) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    if resp.hovered() || resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            rect,
            r(4),
            if resp.is_pointer_button_down_on() {
                p.pressed
            } else {
                p.hover
            },
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph_s,
        icon(size),
        p.text,
    );
    resp
}

pub fn checkbox(ui: &mut Ui, p: &Palette, on: &mut bool, label: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font(14.0), p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0 + galley.size().x, 32.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let bx = Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(20.0, 20.0));
    if *on {
        ui.painter().rect_filled(
            bx,
            r(4),
            if resp.hovered() {
                p.accent.gamma_multiply(0.9)
            } else {
                p.accent
            },
        );
        ui.painter().text(
            bx.center(),
            Align2::CENTER_CENTER,
            glyph::CHECK,
            icon(12.0),
            p.on_accent,
        );
    } else {
        ui.painter().rect_filled(
            bx,
            r(4),
            if resp.hovered() {
                p.control_hover
            } else {
                p.control
            },
        );
        ui.painter()
            .rect_stroke(bx, r(4), Stroke::new(1.0, p.text3), StrokeKind::Inside);
    }
    ui.painter().galley(
        pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
        galley,
        p.text,
    );
    resp
}

pub fn radio(ui: &mut Ui, p: &Palette, on: bool, label: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font(14.0), p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0 + galley.size().x, 32.0), Sense::click());
    let c = pos2(rect.left() + 10.0, rect.center().y);
    if on {
        ui.painter().circle_filled(c, 10.0, p.accent);
        ui.painter()
            .circle_filled(c, if resp.hovered() { 5.0 } else { 4.0 }, p.on_accent);
    } else {
        ui.painter().circle_filled(
            c,
            10.0,
            if resp.hovered() {
                p.control_hover
            } else {
                p.control
            },
        );
        ui.painter()
            .circle_stroke(c, 9.5, Stroke::new(1.0, p.text3));
    }
    ui.painter().galley(
        pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
        galley,
        p.text,
    );
    resp
}

/// Toggle switch (40x20)
pub fn toggle(ui: &mut Ui, p: &Palette, rect: Rect, id: Id, on: &mut bool) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let tr = Rect::from_center_size(rect.center(), vec2(40.0, 20.0));
    if *on {
        ui.painter().rect_filled(tr, r(10), p.accent);
        ui.painter().circle_filled(
            pos2(tr.right() - 10.0, tr.center().y),
            if resp.hovered() { 7.0 } else { 6.0 },
            p.on_accent,
        );
    } else {
        ui.painter().rect_filled(
            tr,
            r(10),
            if resp.hovered() {
                p.control_hover
            } else {
                p.control
            },
        );
        ui.painter()
            .rect_stroke(tr, r(10), Stroke::new(1.0, p.text2), StrokeKind::Inside);
        ui.painter().circle_filled(
            pos2(tr.left() + 10.0, tr.center().y),
            if resp.hovered() { 7.0 } else { 6.0 },
            p.text2,
        );
    }
    resp
}

/// Text box with the Fluent bottom accent line when focused. Returns the TextEdit response.
pub fn text_box(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &str,
    leading_glyph: Option<&str>,
) -> Response {
    text_box_ex(ui, p, rect, id, text, hint, leading_glyph, false, 14.0, 0.0)
}

/// `text_box` in its own child Ui, so it doesn't move the parent's layout cursor (for boxes inside a row that was
/// already allocated, like in dialogs that stack rows).
pub fn text_box_at(ui: &mut Ui, p: &Palette, rect: Rect, id: Id, text: &mut String, hint: &str) -> Response {
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(rect.expand(2.0)));
    text_box(&mut cu, p, rect, id, text, hint, None)
}

/// Selects everything in a text box (call after drawing it).
pub fn select_all(ctx: &egui::Context, id: Id, text: &str) {
    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
        let n = text.chars().count();
        st.cursor.set_char_range(Some(egui::text_selection::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
        st.store(ctx, id);
    }
}

/// A number in a text box: shows `v` while not focused and keeps what's typed while focused (so "1." or ""
/// don't get rewritten mid-typing). Empty reads as 0, which shows as the hint. Returns true when `v` changed.
pub fn num_box(ui: &mut Ui, p: &Palette, rect: Rect, id: Id, v: &mut f32, decimals: usize, hint: &str) -> bool {
    let key = id.with("num-text");
    let focused = ui.memory(|m| m.has_focus(id));
    let mut s = if focused { ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| fmt_num(*v, decimals)) } else { fmt_num(*v, decimals) };
    let resp = text_box_at(ui, p, rect, id, &mut s, hint);
    let mut changed = false;
    if resp.changed() {
        let t = s.trim().replace(',', ".");
        if t.is_empty() {
            changed = *v != 0.0;
            *v = 0.0;
        } else if let Ok(x) = t.parse::<f32>() {
            if x.is_finite() && x >= 0.0 {
                changed = *v != x;
                *v = x;
            }
        }
    }
    if resp.gained_focus() {
        select_all(ui.ctx(), id, &s);
    }
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(key, s));
    } else {
        ui.data_mut(|d| d.remove::<String>(key));
    }
    changed
}

/// 12.50 -> "12.5", 3.0 -> "3", 0 -> "" (with `decimals` at most).
/// Cuts `text` to fit `max_w` px in `font`, ending in an ellipsis.
pub fn elide(painter: &egui::Painter, text: &str, font: egui::FontId, max_w: f32) -> String {
    let width = |s: &str| painter.layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let s: String = chars[..mid].iter().collect::<String>() + "\u{2026}";
        if width(&s) <= max_w { lo = mid } else { hi = mid - 1 }
    }
    chars[..lo].iter().collect::<String>().trim_end_matches([' ', ',', '\u{00B7}']).to_string() + "\u{2026}"
}

pub fn fmt_num(v: f32, decimals: usize) -> String {
    if v == 0.0 {
        return String::new();
    }
    let s = format!("{:.*}", decimals, v);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// `text_box_at` with its own font size and room kept free on the right (the alarm editor's time box).
pub fn text_box_sized(ui: &mut Ui, p: &Palette, rect: Rect, id: Id, text: &mut String, hint: &str, size: f32, pad_right: f32) -> Response {
    let mut cu = ui.new_child(egui::UiBuilder::new().max_rect(rect.expand(2.0)));
    text_box_ex(&mut cu, p, rect, id, text, hint, None, false, size, pad_right)
}

/// A text box that shows dots instead of what's typed (API keys, secrets).
pub fn secret_box(ui: &mut Ui, p: &Palette, rect: Rect, id: Id, text: &mut String, hint: &str) -> Response {
    text_box_ex(ui, p, rect, id, text, hint, None, true, 14.0, 0.0)
}

#[allow(clippy::too_many_arguments)]
fn text_box_ex(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &str,
    leading_glyph: Option<&str>,
    password: bool,
    size: f32,
    pad_right: f32,
) -> Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if focused {
        if p.dark {
            p.g(0x1F)
        } else {
            Color32::WHITE
        }
    } else if hovered {
        p.control_hover
    } else {
        p.control
    };
    ui.painter().rect_filled(rect, r(4), fill);
    ui.painter().rect_stroke(
        rect,
        r(4),
        Stroke::new(1.0, p.control_border),
        StrokeKind::Inside,
    );
    let line = Rect::from_min_max(
        pos2(
            rect.left() + 1.0,
            rect.bottom() - if focused { 2.0 } else { 1.0 },
        ),
        pos2(rect.right() - 1.0, rect.bottom()),
    );
    ui.painter().rect_filled(
        line,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 4,
            se: 4,
        },
        if focused {
            p.accent
        } else {
            p.control_border_bottom
        },
    );
    let mut inner = rect.shrink2(vec2(11.0, 0.0));
    inner.max.x -= pad_right;
    if let Some(g) = leading_glyph {
        ui.painter().text(
            pos2(rect.left() + 18.0, rect.center().y),
            Align2::CENTER_CENTER,
            g,
            icon(14.0),
            p.text2,
        );
        inner.min.x += 22.0;
    }
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .password(password)
        .frame(egui::Frame::NONE)
        .font(font(size))
        .text_color(p.text)
        .hint_text(egui::RichText::new(hint).color(p.text2).font(font(size)))
        .vertical_align(egui::Align::Center)
        .desired_width(inner.width());
    ui.put(inner, te)
}

// ---------------------------------------------------------------- menu flyout

#[derive(Clone)]
pub enum MenuItem {
    Action {
        id: &'static str,
        label: String,
        glyph: &'static str,
        enabled: bool,
        checked: Option<bool>,
    },
    Sub {
        label: String,
        glyph: &'static str,
        items: Vec<MenuItem>,
    },
    Sep,
}

impl MenuItem {
    pub fn act(id: &'static str, label: impl Into<String>, glyph: &'static str) -> MenuItem {
        MenuItem::Action {
            id,
            label: label.into(),
            glyph,
            enabled: true,
            checked: None,
        }
    }
    pub fn act_if(
        id: &'static str,
        label: impl Into<String>,
        glyph: &'static str,
        enabled: bool,
    ) -> MenuItem {
        MenuItem::Action {
            id,
            label: label.into(),
            glyph,
            enabled,
            checked: None,
        }
    }
    pub fn check(id: &'static str, label: impl Into<String>, on: bool) -> MenuItem {
        MenuItem::Action {
            id,
            label: label.into(),
            glyph: "",
            enabled: true,
            checked: Some(on),
        }
    }
}

pub struct Menu {
    pub pos: Pos2,
    pub items: Vec<MenuItem>,
    pub open_sub: Option<usize>,
    pub open_sub2: Option<usize>,
    pub opened_at: f64,
}

const ITEM_H_FULL: f32 = 32.0;

thread_local! {
    /// item height for the menu being drawn: 32 px like Windows 11, squeezed when a long menu (the process menu
    /// has ~30 items) wouldn't fit in the window
    static ITEM_HEIGHT: std::cell::Cell<f32> = const { std::cell::Cell::new(ITEM_H_FULL) };
}

#[allow(non_snake_case)]
fn ITEM_H() -> f32 {
    ITEM_HEIGHT.with(|c| c.get())
}

fn menu_size(ui: &Ui, items: &[MenuItem]) -> egui::Vec2 {
    let mut w: f32 = 160.0;
    let mut h = 8.0;
    let any_icon = items.iter().any(|i| matches!(i, MenuItem::Action { glyph, checked, .. } if !glyph.is_empty() || checked.is_some()) || matches!(i, MenuItem::Sub { glyph, .. } if !glyph.is_empty()));
    for it in items {
        match it {
            MenuItem::Sep => h += 9.0,
            MenuItem::Action { label, .. } | MenuItem::Sub { label, .. } => {
                let tw = ui
                    .painter()
                    .layout_no_wrap(label.clone(), font(14.0), Color32::WHITE)
                    .size()
                    .x;
                w = w.max(tw + if any_icon { 56.0 } else { 24.0 } + 40.0);
                h += ITEM_H() + 2.0;
            }
        }
    }
    vec2(w, h)
}

/// Draws a menu (up to two levels of submenus); returns Some(action id) when an item is clicked, and whether the
/// menu should close.
pub fn show_menu(
    ctx: &egui::Context,
    p: &Palette,
    menu: &mut Menu,
) -> (Option<&'static str>, bool) {
    let mut picked = None;
    let mut close = false;
    let screen = ctx.content_rect();
    {
        let n = menu.items.iter().filter(|i| !matches!(i, MenuItem::Sep)).count() as f32;
        let seps = menu.items.len() as f32 - n;
        let room = screen.height() - 16.0 - 8.0 - seps * 9.0;
        let h = if n * (ITEM_H_FULL + 2.0) > room { (room / n - 2.0).clamp(22.0, ITEM_H_FULL).floor() } else { ITEM_H_FULL };
        ITEM_HEIGHT.with(|c| c.set(h));
    }
    let mut rects: Vec<Rect> = Vec::new();
    let (pk, sub_req, r0) = menu_panel(ctx, p, Id::new("menu0"), menu.pos, &menu.items, menu.open_sub, screen);
    rects.push(r0);
    if pk.is_some() {
        picked = pk;
    }
    if let Some(s) = sub_req {
        if s != menu.open_sub {
            menu.open_sub2 = None;
        }
        menu.open_sub = s;
    }
    if let Some(si) = menu.open_sub {
        if let Some(MenuItem::Sub { items, .. }) = menu.items.get(si) {
            let y = r0.top() + 4.0 + item_offset(&menu.items, si);
            let (pk, sub2, r1) = menu_panel(ctx, p, Id::new("menu1").with(si), pos2(r0.right() - 4.0, y - 4.0), items, menu.open_sub2, screen);
            rects.push(r1);
            if pk.is_some() {
                picked = pk;
            }
            if let Some(s2) = sub2 {
                menu.open_sub2 = s2;
            }
            if let Some(s2) = menu.open_sub2 {
                if let Some(MenuItem::Sub { items: items2, .. }) = items.get(s2) {
                    let y2 = r1.top() + 4.0 + item_offset(items, s2);
                    let (pk, _, r2) = menu_panel(ctx, p, Id::new("menu2").with((si, s2)), pos2(r1.right() - 4.0, y2 - 4.0), items2, None, screen);
                    rects.push(r2);
                    if pk.is_some() {
                        picked = pk;
                    }
                }
            }
        }
    }
    if picked.is_some() {
        close = true;
    }
    let now = ctx.input(|i| i.time);
    let clicked_outside = ctx.input(|i| {
        (i.pointer.any_pressed())
            && i.pointer
                .interact_pos()
                .map_or(false, |pp| !rects.iter().any(|r| r.contains(pp)))
    });
    if clicked_outside && now - menu.opened_at > 0.05 {
        close = true;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    (picked, close)
}

fn item_offset(items: &[MenuItem], idx: usize) -> f32 {
    items[..idx]
        .iter()
        .map(|i| {
            if matches!(i, MenuItem::Sep) {
                9.0
            } else {
                ITEM_H() + 2.0
            }
        })
        .sum()
}

fn menu_panel(
    ctx: &egui::Context,
    p: &Palette,
    id: Id,
    pos: Pos2,
    items: &[MenuItem],
    open_sub: Option<usize>,
    screen: Rect,
) -> (Option<&'static str>, Option<Option<usize>>, Rect) {
    let mut picked = None;
    let mut sub_req = None;
    let size = {
        let mut s = vec2(160.0, 100.0);
        ctx.memory(|m| {
            if let Some(v) = m.data.get_temp::<egui::Vec2>(id.with("size")) {
                s = v;
            }
        });
        s
    };
    let mut pos = pos;
    if pos.x + size.x > screen.right() - 4.0 {
        pos.x = (screen.right() - 4.0 - size.x).max(screen.left());
    }
    if pos.y + size.y > screen.bottom() - 4.0 {
        pos.y = (screen.bottom() - 4.0 - size.y).max(screen.top());
    }
    let area = egui::Area::new(id).fade_in(false).order(egui::Order::Debug).fixed_pos(pos).show(ctx, |ui| {
        let sz = menu_size(ui, items);
        ui.ctx().memory_mut(|m| m.data.insert_temp(id.with("size"), sz));
        let (rect, _) = ui.allocate_exact_size(sz, Sense::hover());
        let painter = ui.painter();
        // shadow
        for i in 1..=6 {
            let f = i as f32;
            painter.rect_filled(rect.expand(f).translate(vec2(0.0, f * 0.6)), r(8 + i as u8), Color32::from_black_alpha(if p.dark { 14 } else { 6 }));
        }
        painter.rect_filled(rect, r(8), p.flyout);
        painter.rect_stroke(rect, r(8), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
        let any_icon = items.iter().any(|i| matches!(i, MenuItem::Action { glyph, checked, .. } if !glyph.is_empty() || checked.is_some()));
        let mut y = rect.top() + 4.0;
        for (i, it) in items.iter().enumerate() {
            match it {
                MenuItem::Sep => {
                    painter.rect_filled(Rect::from_min_size(pos2(rect.left(), y + 4.0), vec2(rect.width(), 1.0)), 0.0, p.divider);
                    y += 9.0;
                }
                MenuItem::Action { id: aid, label, glyph: g, enabled, checked } => {
                    let ir = Rect::from_min_size(pos2(rect.left() + 4.0, y + 1.0), vec2(rect.width() - 8.0, ITEM_H()));
                    let resp = ui.interact(ir, id.with(i), if *enabled { Sense::click() } else { Sense::hover() });
                    if *enabled && resp.hovered() {
                        ui.painter().rect_filled(ir, r(4), p.hover);
                        if open_sub.is_some() {
                            sub_req = Some(None);
                        }
                    }
                    let col = if *enabled { p.text } else { p.disabled };
                    let mut tx = ir.left() + 12.0;
                    if any_icon {
                        if let Some(c) = checked {
                            if *c {
                                ui.painter().text(pos2(ir.left() + 20.0, ir.center().y), Align2::CENTER_CENTER, glyph::CHECK, icon(14.0), col);
                            }
                        } else if !g.is_empty() {
                            ui.painter().text(pos2(ir.left() + 20.0, ir.center().y), Align2::CENTER_CENTER, *g, icon(16.0), col);
                        }
                        tx = ir.left() + 44.0;
                    }
                    ui.painter().text(pos2(tx, ir.center().y - 1.0), Align2::LEFT_CENTER, label, font(14.0), col);
                    if *enabled && resp.clicked() {
                        picked = Some(*aid);
                    }
                    y += ITEM_H() + 2.0;
                }
                MenuItem::Sub { label, glyph: g, .. } => {
                    let ir = Rect::from_min_size(pos2(rect.left() + 4.0, y + 1.0), vec2(rect.width() - 8.0, ITEM_H()));
                    let resp = ui.interact(ir, id.with(i), Sense::click());
                    if resp.hovered() || open_sub == Some(i) {
                        ui.painter().rect_filled(ir, r(4), p.hover);
                    }
                    if resp.hovered() || resp.clicked() {
                        sub_req = Some(Some(i));
                    }
                    let tx = if any_icon { ir.left() + 44.0 } else { ir.left() + 12.0 };
                    if any_icon && !g.is_empty() {
                        ui.painter().text(pos2(ir.left() + 20.0, ir.center().y), Align2::CENTER_CENTER, *g, icon(16.0), p.text);
                    }
                    ui.painter().text(pos2(tx, ir.center().y - 1.0), Align2::LEFT_CENTER, label, font(14.0), p.text);
                    ui.painter().text(pos2(ir.right() - 14.0, ir.center().y), Align2::CENTER_CENTER, glyph::CHEVRON_RIGHT, icon(12.0), p.text2);
                    y += ITEM_H() + 2.0;
                }
            }
        }
        rect
    });
    let _ = size;
    (picked, sub_req, area.inner)
}

// ---------------------------------------------------------------- content dialog

/// Draws the dim overlay + centred dialog box and returns the inner Ui area via the closure.
pub fn dialog<R>(
    ctx: &egui::Context,
    p: &Palette,
    title: &str,
    width: f32,
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let screen = ctx.content_rect();
    // smoke layer: dims everything and swallows clicks behind the dialog
    let dim = egui::LayerId::new(egui::Order::Foreground, Id::new("dlg-smoke"));
    ctx.layer_painter(dim).rect_filled(screen, 0.0, Color32::from_black_alpha(if p.dark { 77 } else { 50 }));
    egui::Area::new(Id::new("dlg-overlay")).fade_in(false).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.set_min_size(screen.size());
        ui.interact(screen, Id::new("dlg-block"), Sense::click_and_drag());
    });
    egui::Area::new(Id::new("dlg")).fade_in(false)
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let bg = if p.dark {
                p.g(0x2B)
            } else {
                Color32::WHITE
            };
            let frame = egui::Frame::new()
                .fill(bg)
                .corner_radius(r(8))
                .stroke(Stroke::new(1.0, p.flyout_border))
                .inner_margin(egui::Margin::same(0))
                .shadow(egui::Shadow {
                    offset: [0, 16],
                    blur: 48,
                    spread: 0,
                    color: Color32::from_black_alpha(90),
                });
            frame
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.add_space(24.0);
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.label(egui::RichText::new(title).font(semi(20.0)).color(p.text));
                    });
                    ui.add_space(12.0);
                    body(ui)
                })
                .inner
        })
        .inner
}

/// The grey button strip at the bottom of a content dialog. Returns the index of the clicked button.
pub fn dialog_buttons(
    ui: &mut Ui,
    p: &Palette,
    labels: &[(&str, bool)],
    enabled_primary: bool,
) -> Option<usize> {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 80.0), Sense::hover());
    let strip = if p.dark {
        p.g(0x20)
    } else {
        p.g(0xF3)
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 8,
            se: 8,
        },
        strip,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), 1.0)),
        0.0,
        p.divider,
    );
    let n = labels.len() as f32;
    let bw = (rect.width() - 48.0 - 8.0 * (n - 1.0)) / n;
    let mut out = None;
    for (i, (label, accent)) in labels.iter().enumerate() {
        let br = Rect::from_min_size(
            pos2(
                rect.left() + 24.0 + i as f32 * (bw + 8.0),
                rect.top() + 24.0,
            ),
            vec2(bw, 32.0),
        );
        let en = !*accent || enabled_primary;
        let resp = ui.interact(
            br,
            Id::new("dlgbtn").with(i),
            if en { Sense::click() } else { Sense::hover() },
        );
        paint_button(ui, p, br, &resp, label, *accent, en);
        if resp.clicked() {
            out = Some(i);
        }
    }
    out
}


// ---------------------------------------------------------------- extras for KainzProcesses

/// Intern a dynamic menu id (power plan GUIDs etc.); the set stays tiny.
pub fn sid(s: String) -> &'static str {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static SET: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut g = SET.lock().unwrap();
    let set = g.get_or_insert_with(HashSet::new);
    if let Some(v) = set.get(s.as_str()) {
        return v;
    }
    let v: &'static str = Box::leak(s.into_boxed_str());
    set.insert(v);
    v
}

/// Disabled caption row inside a menu ("Set now", "Always").
pub fn menu_caption(label: &str) -> MenuItem {
    MenuItem::Action { id: "noop", label: label.into(), glyph: "", enabled: false, checked: None }
}

/// - value + stepper (Fluent NumberBox with spin buttons). Returns true when changed.
#[allow(clippy::too_many_arguments)]
pub fn stepper(ui: &mut Ui, p: &Palette, rect: Rect, id: Id, v: &mut f32, step: f32, min: f32, max: f32, unit: &str) -> bool {
    let before = *v;
    ui.painter().rect_filled(rect, r(4), p.control);
    ui.painter().rect_stroke(rect, r(4), Stroke::new(1.0, p.control_border), StrokeKind::Inside);
    ui.painter().rect_filled(Rect::from_min_max(pos2(rect.left() + 1.0, rect.bottom() - 1.0), pos2(rect.right() - 1.0, rect.bottom())), 0.0, p.control_border_bottom);
    let bw = 30.0;
    let minus = Rect::from_min_size(rect.min, vec2(bw, rect.height()));
    let plus = Rect::from_min_size(pos2(rect.right() - bw, rect.top()), vec2(bw, rect.height()));
    for (i, (br, g)) in [(minus, "\u{E738}"), (plus, "\u{E710}")].iter().enumerate() {
        let resp = ui.interact(*br, id.with(i), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(br.shrink(3.0), r(3), p.hover);
        }
        ui.painter().text(br.center(), Align2::CENTER_CENTER, *g, icon(10.0), p.text2);
        if resp.clicked() {
            let s = if ui.input(|i| i.modifiers.shift) { step * 10.0 } else { step };
            *v = if i == 0 { *v - s } else { *v + s };
        }
    }
    // scroll wheel over the box nudges it
    let body = ui.interact(rect.shrink2(vec2(bw, 0.0)), id.with("b"), Sense::hover());
    if body.hovered() {
        let d = ui.input(|i| i.smooth_scroll_delta.y);
        if d.abs() > 0.5 {
            *v += step * d.signum();
        }
    }
    *v = (((*v - min) / step).round() * step + min).clamp(min, max);
    let txt = if step < 1.0 { format!("{:.1}{unit}", v) } else { format!("{:.0}{unit}", v) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, txt, font(13.0), p.text);
    (*v - before).abs() > 1e-6
}

/// Pivot tabs (text + accent underline under the selected one). Returns the clicked index.
pub fn pivot(ui: &mut Ui, p: &Palette, pos: Pos2, labels: &[&str], sel: usize, id: Id) -> Option<usize> {
    let mut x = pos.x;
    let mut out = None;
    for (i, l) in labels.iter().enumerate() {
        let on = i == sel;
        let f = if on { semi(14.0) } else { font(14.0) };
        let g = ui.painter().layout_no_wrap(l.to_string(), f.clone(), p.text);
        let rr = Rect::from_min_size(pos2(x, pos.y), vec2(g.size().x + 24.0, 36.0));
        let resp = ui.interact(rr, id.with(i), Sense::click());
        if resp.hovered() && !on {
            ui.painter().rect_filled(rr.shrink2(vec2(2.0, 4.0)), r(4), p.hover);
        }
        ui.painter().text(rr.center() - vec2(0.0, 1.0), Align2::CENTER_CENTER, *l, f, if on || resp.hovered() { p.text } else { p.text2 });
        if on {
            ui.painter().rect_filled(Rect::from_center_size(pos2(rr.center().x, rr.bottom() - 2.0), vec2(16.0, 3.0)), r(2), p.accent);
        }
        if resp.clicked() {
            out = Some(i);
        }
        x = rr.right() + 2.0;
    }
    out
}

/// Small rounded label ("High", "Restrained"...). Returns its width.
pub fn chip(painter: &egui::Painter, p: &Palette, pos: Pos2, text: &str, fill: Color32, fg: Color32) -> f32 {
    let g = painter.layout_no_wrap(text.to_string(), font(11.0), fg);
    let rr = Rect::from_min_size(pos2(pos.x, pos.y - 9.0), vec2(g.size().x + 12.0, 18.0));
    painter.rect_filled(rr, r(9), fill);
    painter.galley(pos2(rr.left() + 6.0, rr.center().y - g.size().y / 2.0), g, fg);
    let _ = p;
    rr.width()
}

/// Dropdown button (Fluent ComboBox look) in `br`; returns the response (caller opens a menu on click).
pub fn combo_box(ui: &mut Ui, p: &Palette, br: Rect, id: Id, value: &str, enabled: bool) -> Response {
    let resp = ui.interact(br, id, if enabled { Sense::click() } else { Sense::hover() });
    paint_button(ui, p, br, &resp, "", false, enabled);
    let clip = ui.painter().with_clip_rect(br.shrink2(vec2(8.0, 0.0)));
    clip.text(pos2(br.left() + 12.0, br.center().y - 1.0), Align2::LEFT_CENTER, value, font(14.0), if enabled { p.text } else { p.disabled });
    ui.painter().text(pos2(br.right() - 16.0, br.center().y), Align2::CENTER_CENTER, glyph::CHEVRON_DOWN, icon(10.0), p.text2);
    resp
}
