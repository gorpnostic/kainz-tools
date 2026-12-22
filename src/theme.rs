//! Colours, fonts and glyphs. List colours come straight from the Windows visual-styles class Task Manager's list
//! uses ("TASKMANAGER" / "DarkMode::TaskManager", read out of uxtheme; see README), chrome colours are the WinUI 3
//! Fluent tokens, the accent is the user's own accent palette.

use egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

#[derive(Clone)]
pub struct Palette {
    pub dark: bool,
    pub window: Color32,
    pub content: Color32,
    pub content_border: Color32,
    pub list_bg: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub disabled: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_border: Color32,
    pub control_border_bottom: Color32,
    pub divider: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub on_accent: Color32,
    pub selection: Color32,
    pub selection_border: Color32,
    pub group_text: Color32,
    /// heat levels 0..=4 (very low .. very high), already blended over the list background
    pub heat: [Color32; 5],
    pub heat_text: [Color32; 5],
    pub heat_hover: Color32,
    pub row_hover: Color32,
    pub focus: Color32,
    pub col_tint: Color32,
    pub header_line: Color32,
    pub flyout: Color32,
    pub flyout_border: Color32,
    pub caption_close: Color32,
    pub chart_bg: Color32,
    pub cpu: Color32,
    pub mem: Color32,
    pub disk: Color32,
    pub net: Color32,
    pub gpu: Color32,
    pub efficiency: Color32,
    pub cpu_fill: Color32,
    pub mem_fill: Color32,
    pub disk_fill: Color32,
    pub net_fill: Color32,
    pub gpu_fill: Color32,
    /// graph frames are grey in Windows 11 Task Manager, not resource-coloured
    pub graph_border: Color32,
    pub mini_border: Color32,
    pub grid: Color32,
    pub side_sel: Color32,
    pub mini_bg: Color32,
    pub card: Color32,
    pub card_border: Color32,
    /// Kainz Code themes (Graphite, Slate, Forest, High contrast): (page colour, text colour). The Windows layout
    /// stays; every grey is re-toned between these two (see `g`).
    pub tone: Option<(Color32, Color32)>,
}

/// The looks on top of Windows' light / dark: Kainz Code's themes (design/kainz-code-kit/ds/themes.js), all dark.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Graphite,
    Slate,
    Forest,
    Contrast,
}

impl Look {
    /// (page, text, accent) from Kainz Code's theme list
    fn colors(self) -> (Color32, Color32, Color32) {
        match self {
            Look::Graphite => (hex(0x0C0C0D), hex(0xEDEDEE), hex(0xE8E8E8)),
            Look::Slate => (hex(0x161B22), hex(0xE2E8F0), hex(0x38BDF8)),
            Look::Forest => (hex(0x101814), hex(0xE2ECE4), hex(0x7BD389)),
            Look::Contrast => (hex(0x000000), hex(0xFFFFFF), hex(0xFFD23F)),
        }
    }
}

/// A Windows grey level, re-toned. Dark: 0x20 (Windows' window colour) becomes the theme's page colour, lighter
/// greys move toward its text, darker ones toward black. Light: 0xF3 becomes the page colour, lighter greys move
/// toward white (cards), darker ones toward the text. So cards, controls and keys keep Windows' steps.
fn tone_gray(dark: bool, bg: Color32, text: Color32, v: u8) -> Color32 {
    let v = v as f32;
    if dark {
        if v >= 32.0 {
            mix(bg, text, (v - 32.0) / (255.0 - 32.0))
        } else {
            mix(bg, Color32::BLACK, (32.0 - v) / 32.0)
        }
    } else if v >= 243.0 {
        mix(bg, Color32::WHITE, (v - 243.0) / 12.0 * 0.85)
    } else {
        mix(bg, text, ((243.0 - v) / (243.0 - 26.0)).min(1.0))
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
}

pub fn lum(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn white(a: f32) -> Color32 {
    Color32::from_white_alpha((a * 255.0).round() as u8)
}

fn black(a: f32) -> Color32 {
    Color32::from_black_alpha((a * 255.0).round() as u8)
}

/// Windows accent palette (Settings > Personalization > Colors), 8 RGBA entries: Light3..Dark3.
pub fn accent_palette() -> Option<[Color32; 7]> {
    use crate::sys::reg::{reg_binary, reg_close, reg_open, HKCU};
    let k = reg_open(
        HKCU,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent",
    )?;
    let b = reg_binary(k, "AccentPalette");
    reg_close(k);
    let b = b?;
    if b.len() < 28 {
        return None;
    }
    let c = |i: usize| Color32::from_rgb(b[i * 4], b[i * 4 + 1], b[i * 4 + 2]);
    Some([c(0), c(1), c(2), c(3), c(4), c(5), c(6)])
}

pub fn system_dark() -> bool {
    use crate::sys::reg::{reg_close, reg_dword, reg_open, HKCU};
    let Some(k) = reg_open(
        HKCU,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
    ) else {
        return true;
    };
    let v = reg_dword(k, "AppsUseLightTheme");
    reg_close(k);
    v.map_or(true, |v| v == 0)
}

impl Palette {
    /// A grey from Windows' scale (`0x2B`), in this theme's tone. Plain grey in Windows light / dark.
    pub fn g(&self, v: u8) -> Color32 {
        match self.tone {
            Some((bg, text)) => tone_gray(self.dark, bg, text, v),
            None => Color32::from_gray(v),
        }
    }

    /// Windows dark, re-toned to one of Kainz Code's themes: same layout, controls and spacing, its colours.
    pub fn look(look: Look) -> Palette {
        let (bg, text, accent) = look.colors();
        let mut p = Palette::custom(true, bg, text, accent, 0.0);
        if look == Look::Contrast {
            // black, white and bright edges: every border and secondary text turned up
            p.window = hex(0x000000);
            p.content = hex(0x000000);
            p.card = hex(0x0D0D0D);
            p.card_border = hex(0x5A5A5A);
            p.content_border = hex(0x5A5A5A);
            p.divider = hex(0x5A5A5A);
            p.flyout = hex(0x0D0D0D);
            p.flyout_border = hex(0x8A8A8A);
            p.text2 = hex(0xD0D0D0);
            p.text3 = hex(0xA8A8A8);
            p.disabled = hex(0x7A7A7A);
            p.hover = white(0.15);
            p.pressed = white(0.10);
            p.control = white(0.08);
            p.control_hover = white(0.14);
            p.control_border = hex(0x8A8A8A);
            p.control_border_bottom = hex(0xC0C0C0);
            p.side_sel = hex(0x262626);
            p.focus = hex(0xFFFFFF);
        }
        p
    }

    /// A theme from three colours (the custom theme editor and Kainz Code's looks): Windows dark or light, every grey
    /// re-toned between `bg` and `text`, `accent` for selection and buttons. `borders` 0..1 turns card, control and
    /// divider edges up toward the text colour.
    pub fn custom(dark: bool, bg: Color32, text: Color32, accent: Color32, borders: f32) -> Palette {
        let mut p = Palette::new(dark);
        let g = |v: u8| tone_gray(dark, bg, text, v);
        p.tone = Some((bg, text));
        p.text = text;
        p.group_text = text;
        p.accent = accent;
        p.selection_border = accent;
        if dark {
            p.window = g(0x20);
            p.content = g(0x27);
            p.list_bg = g(0x19);
            p.card = g(0x2B);
            p.card_border = g(0x1D);
            p.flyout = g(0x2C);
            p.chart_bg = g(0x19);
            p.row_hover = g(0x27);
            p.side_sel = g(0x27);
            p.mini_bg = g(0x29);
            p.grid = g(0x22);
            p.graph_border = g(0x66);
            p.mini_border = g(0x6C);
            p.text2 = with_alpha(text, 0.786);
            p.text3 = with_alpha(text, 0.544);
            p.disabled = with_alpha(text, 0.363);
            p.focus = mix(text, bg, 0.12);
            p.accent_text = mix(accent, Color32::WHITE, 0.3);
            p.on_accent = if lum(accent) > 0.35 { hex(0x0A0A0A) } else { Color32::WHITE };
            p.selection = mix(bg, accent, 0.28);
        } else {
            p.window = g(0xF3);
            p.content = g(0xF9);
            p.list_bg = g(0xFF);
            p.card = g(0xFB);
            p.card_border = g(0xE4);
            p.divider = g(0xEA);
            p.flyout = g(0xF9);
            p.chart_bg = g(0xFF);
            p.row_hover = g(0xF0);
            p.side_sel = g(0xF7);
            p.mini_bg = g(0xFF);
            p.grid = g(0xEF);
            p.header_line = g(0xF3);
            p.graph_border = g(0x8C);
            p.mini_border = g(0x89);
            p.text2 = with_alpha(text, 0.68);
            p.text3 = with_alpha(text, 0.5);
            p.disabled = with_alpha(text, 0.4);
            p.hover = with_alpha(text, 0.045);
            p.pressed = with_alpha(text, 0.03);
            p.control = with_alpha(g(0xFF), 0.7);
            p.control_hover = with_alpha(g(0xFD), 0.5);
            p.control_border = with_alpha(text, 0.07);
            p.control_border_bottom = with_alpha(text, 0.18);
            p.content_border = with_alpha(text, 0.06);
            p.flyout_border = with_alpha(text, 0.07);
            p.focus = text;
            p.accent_text = mix(accent, Color32::BLACK, 0.25);
            p.on_accent = if lum(accent) > 0.45 { hex(0x0A0A0A) } else { Color32::WHITE };
            p.selection = mix(g(0xFF), accent, 0.2);
            p.selection_border = mix(accent, Color32::WHITE, 0.35);
            p.heat_text = [text; 5];
        }
        p.heat = [0.12, 0.24, 0.38, 0.52, 0.68].map(|t| mix(p.list_bg, accent, t));
        let b = borders.clamp(0.0, 1.0);
        if b > 0.0 {
            p.card_border = mix(p.card_border, text, b * 0.32);
            p.divider = mix(g(if dark { 0x2B } else { 0xEA }), text, 0.06 + b * 0.3);
            let up = |c: Color32, k: f32| with_alpha(text, (c.a() as f32 / 255.0 + b * k).min(1.0));
            p.control_border = up(p.control_border, 0.3);
            p.control_border_bottom = up(p.control_border_bottom, 0.35);
            p.content_border = up(p.content_border, 0.25);
            p.flyout_border = up(p.flyout_border, 0.35);
        }
        p
    }

    pub fn new(dark: bool) -> Palette {
        let acc = accent_palette();
        // [light3, light2, light1, base, dark1, dark2, dark3]
        let accent = match acc {
            Some(a) => {
                if dark {
                    a[1]
                } else {
                    a[4]
                }
            }
            None => {
                if dark {
                    hex(0x60CDFF)
                } else {
                    hex(0x005FB8)
                }
            }
        };
        let accent_text = match acc {
            Some(a) => {
                if dark {
                    a[0]
                } else {
                    a[5]
                }
            }
            None => {
                if dark {
                    hex(0x99EBFF)
                } else {
                    hex(0x003E92)
                }
            }
        };
        if dark {
            Palette {
                dark,
                window: hex(0x202020),
                content: hex(0x272727),
                content_border: black(0.1),
                list_bg: hex(0x191919),
                text: hex(0xFFFFFF),
                text2: white(0.786),
                text3: white(0.544),
                disabled: white(0.363),
                hover: white(0.061),
                pressed: white(0.042),
                control: white(0.061),
                control_hover: white(0.084),
                control_border: white(0.07),
                control_border_bottom: white(0.163),
                divider: white(0.0837),
                accent,
                accent_text,
                on_accent: hex(0x000000),
                selection: hex(0x00225C),
                selection_border: hex(0x5C9EFA),
                group_text: hex(0xFFFFFF),
                heat: {
                    let bg = hex(0x191919);
                    let (d1, d2) = match acc {
                        Some(a) => (a[4], a[5]),
                        None => (hex(0x0067C0), hex(0x003E92)),
                    };
                    [mix(bg, d2, 0.31), mix(bg, d2, 0.70), mix(bg, d2, 0.92), d2, d1]
                },
                heat_text: [hex(0xFFFFFF); 5],
                heat_hover: white(0.04),
                row_hover: hex(0x272727),
                focus: hex(0xDBDBDB),
                col_tint: white(0.012),
                header_line: white(0.03),
                flyout: hex(0x2C2C2C),
                flyout_border: black(0.2),
                caption_close: hex(0xC42B1C),
                chart_bg: hex(0x191919),
                cpu: hex(0x2F97BA),
                mem: hex(0x518ADA),
                disk: hex(0x7CB919),
                net: hex(0xD3587D),
                gpu: hex(0xC861DA),
                efficiency: hex(0x65CB5A),
                cpu_fill: hex(0x0F313B),
                mem_fill: hex(0x19273E),
                disk_fill: hex(0x253808),
                net_fill: hex(0x3F1A25),
                gpu_fill: hex(0x3C1D41),
                graph_border: hex(0x666666),
                mini_border: hex(0x6C6C6C),
                grid: hex(0x222222),
                side_sel: hex(0x272727),
                mini_bg: hex(0x292929),
                card: hex(0x2B2B2B),
                card_border: hex(0x1D1D1D),
                tone: None,
            }
        } else {
            Palette {
                dark,
                window: hex(0xEFF4F9),
                content: hex(0xF9F9F9),
                content_border: black(0.0578),
                list_bg: hex(0xFFFFFF),
                text: black(0.896),
                text2: black(0.606),
                text3: black(0.446),
                disabled: black(0.361),
                hover: black(0.037),
                pressed: black(0.024),
                control: white(0.7),
                control_hover: Color32::from_rgba_unmultiplied(249, 249, 249, 128),
                control_border: black(0.0578),
                control_border_bottom: black(0.1622),
                divider: hex(0xEDEDED),
                accent,
                accent_text,
                on_accent: hex(0xFFFFFF),
                selection: hex(0xCCE8FF),
                selection_border: hex(0x99D1FF),
                group_text: black(0.896),
                heat: {
                    // measured: accent Light2 at 23% / 55% / 88% over white
                    let bg = hex(0xFFFFFF);
                    let (l1, l2) = match acc {
                        Some(a) => (a[2], a[1]),
                        None => (hex(0x0091F8), hex(0x4CC2FF)),
                    };
                    [mix(bg, l2, 0.23), mix(bg, l2, 0.55), mix(bg, l2, 0.88), l2, l1]
                },
                heat_text: [black(0.896), black(0.896), black(0.896), black(0.896), black(0.896)],
                heat_hover: black(0.04),
                row_hover: hex(0xF3F3F3),
                focus: hex(0x1A1A1A),
                col_tint: black(0.016),
                header_line: hex(0xEFF4F9),
                flyout: hex(0xF9F9F9),
                flyout_border: black(0.0578),
                caption_close: hex(0xC42B1C),
                chart_bg: hex(0xFFFFFF),
                cpu: hex(0x2184A3),
                mem: hex(0x3277E3),
                disk: hex(0x5C8A14),
                net: hex(0xC5295D),
                gpu: hex(0x8E31F2),
                efficiency: hex(0x0F7B0F),
                cpu_fill: hex(0xC3ECFA),
                mem_fill: hex(0xC9E1FF),
                disk_fill: hex(0xDCE8C8),
                net_fill: hex(0xF6D3DF),
                gpu_fill: hex(0xE8D6FD),
                graph_border: hex(0x8C8C8C),
                mini_border: hex(0x898989),
                grid: hex(0xF2F2F2),
                side_sel: hex(0xF6F6F6),
                mini_bg: hex(0xFFFFFF),
                card: hex(0xFAFCFD),
                card_border: hex(0xE4E9EC),
                tone: None,
            }
        }
    }

    pub fn unused(&self) {}
}

// ---------------------------------------------------------------- fonts

pub const REGULAR: &str = "segoe";
pub const SEMI: &str = "segoe-semi";
pub const BOLD: &str = "segoe-bold";
pub const ICONS: &str = "fluent";
pub const LIGHT: &str = "segoe-light";
/// Microsoft Sans Serif: what Kainz's NohBoard style draws its key legends in

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = format!("{}\\Fonts", crate::sys::windir());
    let mut add = |key: &str, files: &[&str]| -> bool {
        for f in files {
            if let Ok(b) = std::fs::read(format!("{dir}\\{f}")) {
                fonts
                    .font_data
                    .insert(key.into(), Arc::new(FontData::from_owned(b)));
                return true;
            }
        }
        false
    };
    let has_reg = add(REGULAR, &["segoeui.ttf"]);
    let has_semi = add(SEMI, &["seguisb.ttf", "segoeuib.ttf"]);
    let has_bold = add(BOLD, &["segoeuib.ttf", "seguisb.ttf"]);
    let has_icons = add(ICONS, &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let has_sym = add("segoe-symbol", &["seguisym.ttf"]);
    let has_light = add(LIGHT, &["segoeuisl.ttf", "segoeuil.ttf"]);
    let fallback: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut fam = |first: &str, ok: bool| -> Vec<String> {
        let mut v = Vec::new();
        if ok {
            v.push(first.to_string());
        }
        if has_reg && first != REGULAR {
            v.push(REGULAR.into());
        }
        if has_sym {
            v.push("segoe-symbol".into());
        }
        if has_icons {
            v.push(ICONS.into());
        }
        v.extend(fallback.iter().cloned());
        v
    };
    let reg = fam(REGULAR, has_reg);
    let semi = fam(SEMI, has_semi);
    let bold = fam(BOLD, has_bold);
    fonts.families.insert(FontFamily::Proportional, reg);
    fonts.families.insert(FontFamily::Name(SEMI.into()), semi);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    let light = fam(LIGHT, has_light);
    fonts.families.insert(FontFamily::Name(LIGHT.into()), light);
    let mut icons = Vec::new();
    if has_icons {
        icons.push(ICONS.to_string());
    }
    icons.extend(fallback);
    fonts.families.insert(FontFamily::Name(ICONS.into()), icons);
    ctx.set_fonts(fonts);
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMI.into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}
/// Segoe UI Semilight: the big clock / timer / result digits
pub fn light(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(LIGHT.into()))
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

/// Segoe Fluent Icons code points
pub mod glyph {
    pub const HAMBURGER: &str = "\u{E700}";
    pub const SEARCH: &str = "\u{E721}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const CHEVRON_UP: &str = "\u{E70E}";
    pub const CHEVRON_RIGHT: &str = "\u{E76C}";
    pub const CHEVRON_DOWN_SMALL: &str = "\u{E96E}";
    pub const CHEVRON_UP_SMALL: &str = "\u{E96D}";
    pub const CHEVRON_RIGHT_SMALL: &str = "\u{E970}";
    pub const MORE: &str = "\u{E712}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const PROCESSES: &str = "\u{ECAA}";
    pub const PERFORMANCE: &str = "\u{E9D9}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const STARTUP: &str = "\u{EC4A}";
    pub const USERS: &str = "\u{E716}";
    pub const DETAILS: &str = "\u{E8FD}";
    pub const SERVICES: &str = "\u{EA86}";
    pub const RUN_TASK: &str = "\u{EFDA}";
    pub const END_TASK: &str = "\u{E733}";
    pub const EFFICIENCY: &str = "\u{EC0A}";
    pub const MIN: &str = "\u{E921}";
    pub const MAX: &str = "\u{E922}";
    pub const RESTORE: &str = "\u{E923}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const PAUSE: &str = "\u{E769}";
    pub const CHECK: &str = "\u{E73E}";
    pub const COPY: &str = "\u{E8C8}";
    pub const START: &str = "\u{E768}";
    pub const STOP: &str = "\u{E71A}";
    pub const RESTART: &str = "\u{E72C}";
    pub const OPEN_SERVICES: &str = "\u{E8A7}";
    pub const PROPERTIES: &str = "\u{E946}";
    pub const FOLDER: &str = "\u{E838}";
    pub const WEB: &str = "\u{E774}";
    pub const DISABLE: &str = "\u{E733}";
    pub const ENABLE: &str = "\u{E73E}";
    pub const DISCONNECT: &str = "\u{E8CD}";
    pub const SIGN_OUT: &str = "\u{F3B1}";
    pub const MANAGE: &str = "\u{E8FA}";
    pub const DELETE: &str = "\u{E74D}";
    pub const DISMISS: &str = "\u{E894}";
    pub const STAR: &str = "\u{E734}";
    pub const STAR_FILL: &str = "\u{E735}";
    pub const RULES: &str = "\u{E71C}";
    pub const PROBALANCE: &str = "\u{E9E9}";
    pub const POWER: &str = "\u{E945}";
    /// Taskbar
    pub const TRAY: &str = "\u{E7C4}";
    /// BackToWindow
    pub const CLOSE_TRAY: &str = "\u{E73F}";
    pub const LOG: &str = "\u{E81C}";
    pub const GAME: &str = "\u{E7FC}";
    pub const ADD: &str = "\u{E710}";
    pub const PLAY: &str = "\u{E768}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const MEMORY: &str = "\u{EEA0}";
    pub const TIMER: &str = "\u{E916}";
    pub const LEAF: &str = "\u{EC0A}";
    pub const DOWN: &str = "\u{E74B}";
    pub const IMPORT: &str = "\u{E8B5}";
    pub const EDIT: &str = "\u{E70F}";
    pub const BATTERY: &str = "\u{E83F}";
    pub const SPEED: &str = "\u{EC4A}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const PRESETS: &str = "\u{E8F1}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const GPU: &str = "\u{E7F4}";
    pub const HOME: &str = "\u{E80F}";
    pub const EYEDROPPER: &str = "\u{EF3C}";
    pub const PALETTE: &str = "\u{E790}";
    pub const CLOCK: &str = "\u{E917}";
    pub const STOPWATCH: &str = "\u{E916}";
    pub const BELL: &str = "\u{EA8F}";
    pub const CALC: &str = "\u{E8EF}";
    pub const CHART: &str = "\u{E9D2}";
    pub const ARCHIVE: &str = "\u{E7B8}";
    pub const SWAP: &str = "\u{E8AB}";
    pub const WRENCH: &str = "\u{E90F}";
    pub const KEY: &str = "\u{E8D7}";
    pub const LOCK: &str = "\u{E72E}";
    pub const CODE: &str = "\u{E943}";
    pub const VIDEO: &str = "\u{E714}";
    pub const IMAGE: &str = "\u{E91B}";
    pub const FOLDER_PLAIN: &str = "\u{E8B7}";
    pub const OPEN_FOLDER: &str = "\u{E8DA}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const UPLOAD: &str = "\u{E7B5}";
    pub const SPARKLE: &str = "\u{F4A5}";
    pub const THERMO: &str = "\u{E9CA}";
    pub const BULB: &str = "\u{EA80}";
    pub const FLAG: &str = "\u{E7C1}";
    pub const RESET: &str = "\u{E7A7}";
    pub const BACK: &str = "\u{E750}";
    pub const TAG: &str = "\u{E8EC}";
    pub const CALENDAR: &str = "\u{E787}";
    pub const SLIDERS: &str = "\u{E9E9}";
    pub const ZOOM_FIT: &str = "\u{E9A6}";
    pub const EYE: &str = "\u{E7B3}";
    pub const EYE_OFF: &str = "\u{ED1A}";
    pub const PIN: &str = "\u{E718}";
    pub const BACK_TO_WINDOW: &str = "\u{E73F}";
}

/// Heat level 0..=4 for a value, per column (thresholds fitted to a real Task Manager screenshot: 0.8% GPU and 0.4%
/// CPU are level 0, 1.4% CPU is level 1; 295 MB of 64 GB is 0, 741 MB is 1; 1.3 MB/s disk is 0).
pub mod heat {
    fn lvl(v: f32, t: [f32; 4]) -> usize {
        t.iter().position(|&x| v < x).unwrap_or(4)
    }
    pub fn cpu(pct: f32) -> usize {
        lvl(pct, [1.0, 15.0, 30.0, 60.0])
    }
    pub fn gpu(pct: f32) -> usize {
        lvl(pct, [1.0, 15.0, 30.0, 60.0])
    }
    /// share of physical memory, %
    pub fn mem(pct: f32) -> usize {
        lvl(pct, [0.75, 10.0, 20.0, 40.0])
    }
    pub fn disk(bytes_ps: f64) -> usize {
        lvl((bytes_ps / 1048576.0) as f32, [5.0, 20.0, 50.0, 100.0])
    }
    pub fn net(bytes_ps: f64) -> usize {
        lvl((bytes_ps * 8.0 / 1e6) as f32, [1.0, 10.0, 50.0, 100.0])
    }
    /// Power usage: an energy estimate from CPU + GPU + disk, the five words Task Manager shows.
    pub fn power(cpu: f32, gpu: f32, disk_bps: f64) -> usize {
        let score = cpu + gpu * 1.5 + (disk_bps / 1048576.0) as f32 * 0.2;
        lvl(score, [1.0, 2.0, 3.0, 10.0])
    }
    pub const POWER: [&str; 5] = ["Very low", "Low", "Moderate", "High", "Very high"];
}
