//! The window: title bar (with the tool search), navigation pane, page host, menus, toasts, saved state,
//! screenshot automation. The shell is KainzProcesses' (Windows 11 Task Manager look).

use crate::theme::{font, glyph, icon, semi, Palette};
use crate::ui::{self, widgets as w};
use egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Page {
    Home,
    Weather,
    Map,
    Clock,
    Color,
    Timer,
    Alarms,
    Stopwatch,
    Fitness,
    Calories,
    Overlays,
    Calc,
    Graph,
    Compress,
    Convert,
    Toolbox,
    Find,
    Input,
    Calendar,
    Clipboard,
    Hardware,
    Network,
    Speed,
    Disk,
    Apps,
    Auth,
    Profile,
    Settings,
}

impl Page {
    /// Home and Settings are always there; every other page can be hidden.
    pub fn hideable(self) -> bool {
        !matches!(self, Page::Home | Page::Profile | Page::Settings)
    }
    /// Home, then every group in order (the nav pane, Ctrl+1..9, search)
    pub const NAV: [Page; 26] = [Page::Home, Page::Weather, Page::Map, Page::Clock, Page::Calendar, Page::Alarms, Page::Timer, Page::Stopwatch, Page::Fitness, Page::Calories, Page::Find, Page::Clipboard, Page::Auth, Page::Calc, Page::Graph, Page::Convert, Page::Color, Page::Compress, Page::Toolbox, Page::Apps, Page::Disk, Page::Hardware, Page::Network, Page::Speed, Page::Input, Page::Overlays];
    pub const TOOLS: [Page; 23] = [Page::Map, Page::Calendar, Page::Alarms, Page::Timer, Page::Stopwatch, Page::Fitness, Page::Calories, Page::Find, Page::Clipboard, Page::Auth, Page::Calc, Page::Graph, Page::Convert, Page::Color, Page::Compress, Page::Toolbox, Page::Apps, Page::Disk, Page::Hardware, Page::Network, Page::Speed, Page::Input, Page::Overlays];
    /// The nav pane's groups (captions), in NAV order after Home.
    pub const GROUPS: [(&'static str, &'static [Page]); 4] = [
        ("Today", &[Page::Weather, Page::Map, Page::Clock, Page::Calendar, Page::Alarms, Page::Timer, Page::Stopwatch]),
        ("Health", &[Page::Fitness, Page::Calories]),
        ("Tools", &[Page::Find, Page::Clipboard, Page::Auth, Page::Calc, Page::Graph, Page::Convert, Page::Color, Page::Compress, Page::Toolbox]),
        ("PC", &[Page::Apps, Page::Disk, Page::Hardware, Page::Network, Page::Speed, Page::Input, Page::Overlays]),
    ];
    pub fn title(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Weather => "Weather",
            Page::Map => "Map",
            Page::Clock => "Time",
            Page::Color => "Color",
            Page::Timer => "Timers",
            Page::Alarms => "Alarms",
            Page::Fitness => "Fitness",
            Page::Calories => "Calories",
            Page::Overlays => "Overlays",
            Page::Stopwatch => "Stopwatch",
            Page::Calc => "Calculator",
            Page::Graph => "Graphing",
            Page::Compress => "Compressor",
            Page::Convert => "Converter",
            Page::Toolbox => "Toolbox",
            Page::Find => "Find",
            Page::Input => "Input test",
            Page::Calendar => "Calendar",
            Page::Clipboard => "Clipboard",
            Page::Hardware => "Hardware",
            Page::Network => "Network",
            Page::Speed => "Speed test",
            Page::Disk => "Disk analyzer",
            Page::Apps => "Apps",
            Page::Auth => "Authenticator",
            Page::Profile => "Profile",
            Page::Settings => "Settings",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            Page::Home => "Your dashboard",
            Page::Weather => "Now, hourly and 10 days, anywhere",
            Page::Map => "OpenStreetMap: search, pins, measure distances",
            Page::Clock => "Your time and clocks around the world",
            Page::Color => "Picker, palettes, gradients, contrast checks",
            Page::Timer => "Several countdowns at once, any sound",
            Page::Alarms => "Wake-ups, weekly and yearly alarms, any sound",
            Page::Fitness => "Workouts, sets, cardio, streaks, body weight",
            Page::Calories => "What you eat by meal, macros, a daily goal",
            Page::Overlays => "Tiny always-on-top widgets for your desktop",
            Page::Stopwatch => "Laps with best and worst split",
            Page::Calc => "Type or click, history, hex and binary",
            Page::Graph => "Plot functions, trace, find roots",
            Page::Compress => "Zip, shrink videos for Discord, compress images",
            Page::Convert => "Length, mass, temperature, data and more",
            Page::Toolbox => "Screen ruler, protractor, passwords, hashes, UUIDs",
            Page::Find => "Every file and folder on the PC as you type",
            Page::Input => "Key tester, mouse buttons, polling rate, double-click check",
            Page::Calendar => "Months, holidays, your events, days between dates",
            Page::Clipboard => "Everything you copy, pin the keepers, click to copy again",
            Page::Hardware => "CPU, GPU, memory and disks, live, with temperatures",
            Page::Network => "Download, upload, ping and which apps are online",
            Page::Speed => "How fast your internet really is, ping under load too",
            Page::Disk => "What fills your drives: list, grid, pie, treemap",
            Page::Apps => "Install, update and remove apps: Steam, Discord, Python and more",
            Page::Auth => "Two-factor sign-in codes, encrypted on this PC",
            Page::Profile => "You: birthday, body, goals, diet, routine, units",
            Page::Settings => "Theme, hotkeys, sound",
        }
    }
    pub fn keywords(self) -> &'static str {
        match self {
            Page::Color => "colour eyedropper hex rgb hsl palette pick gradient contrast wcag converter",
            Page::Weather => "forecast rain temperature sun wind city",
            Page::Map => "map maps world openstreetmap osm location gps coordinates latitude longitude distance measure pin place where",
            Page::Clock => "clock world time zone timezone offset utc city",
            Page::Timer => "countdown alarm pomodoro",
            Page::Alarms => "alarm clock wake up morning reminder daily weekly monthly yearly birthday snooze ring ringtone sound",
            Page::Fitness => "gym workout exercise lift lifting weights sets reps routine run running cardio rest timer streak body weight pr health training",
            Page::Overlays => "overlay overlays desktop widget float floating always on top tiny mini hud corner pin gadget sidebar",
            Page::Calories => "calorie counter food diet meal nutrition macros protein carbs fat water kcal health log tracker",
            Page::Stopwatch => "lap split time",
            Page::Calc => "math calc maths",
            Page::Graph => "plot function chart graphing calculator",
            Page::Compress => "zip unzip archive video discord ffmpeg image shrink",
            Page::Convert => "units length weight temperature",
            Page::Toolbox => "password hash sha md5 uuid guid base64 unix timestamp ruler measure pixels screen protractor angle degrees",
            Page::Find => "file finder search everything files folders locate",
            Page::Calendar => "calendar date month year holiday event birthday days between week number agenda schedule",
            Page::Input => "keyboard key tester mouse polling rate hz click double click scroll wheel rollover ghosting",
            Page::Clipboard => "clipboard history paste copy pin win+v snippets",
            Page::Hardware => "hardware monitor cpu gpu temperature temp ram memory disk usage clock fan power sensors specs",
            Page::Network => "network monitor internet speed bandwidth ping latency packet loss wifi ethernet ip address connections",
            Page::Speed => "speed test speedtest internet bandwidth download upload mbps ping latency jitter bufferbloat isp provider fast",
            Page::Disk => "disk analyzer space storage usage folder size treemap pie wiztree windirstat drive full",
            Page::Apps => "apps install uninstall update upgrade winget package manager software programs store steam discord epic ea python node obs chrome claude codex ninite",
            Page::Auth => "authenticator 2fa two factor two-step mfa totp hotp otp codes one-time password google authenticator proton aegis 2fas authy steam guard qr verification",
            Page::Profile => "me you account name birthday age height weight goal bmi diet allergies avoid sleep wake bedtime units metric imperial",
            Page::Settings => "options preferences theme hotkey",
            Page::Home => "dashboard start widgets customize board",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Page::Home => glyph::HOME,
            Page::Weather => "\u{E753}",
            Page::Map => ui::map::GLYPH,
            Page::Clock => "\u{E909}",
            Page::Color => glyph::EYEDROPPER,
            Page::Timer => glyph::CLOCK,
            Page::Alarms => ui::alarms::GLYPH,
            Page::Fitness => ui::fitness::GLYPH,
            Page::Calories => ui::calories::GLYPH,
            Page::Overlays => ui::overlays::GLYPH,
            Page::Stopwatch => glyph::STOPWATCH,
            Page::Calc => glyph::CALC,
            Page::Graph => glyph::CHART,
            Page::Compress => "\u{F012}",
            Page::Convert => glyph::SWAP,
            Page::Toolbox => glyph::WRENCH,
            Page::Find => glyph::SEARCH,
            Page::Input => glyph::KEYBOARD,
            Page::Calendar => glyph::CALENDAR,
            Page::Clipboard => "\u{E77F}",
            Page::Hardware => "\u{E950}",
            Page::Network => "\u{E701}",
            Page::Speed => ui::speed::G_SPEED,
            Page::Disk => "\u{EDA2}",
            Page::Apps => "\u{ECAA}",
            Page::Auth => ui::auth::GLYPH,
            Page::Profile => ui::profile::GLYPH,
            Page::Settings => glyph::SETTINGS,
        }
    }
    /// Each tool's own hue (home tiles, accents inside the tool).
    pub fn hue(self) -> Color32 {
        match self {
            Page::Color => Color32::from_rgb(0xE8, 0x6A, 0xC5),
            Page::Weather => Color32::from_rgb(0x4F, 0xB3, 0xF6),
            Page::Map => ui::map::hue(),
            Page::Clock => Color32::from_rgb(0x7A, 0x9B, 0xFF),
            Page::Timer => Color32::from_rgb(0xF2, 0xA3, 0x3A),
            Page::Alarms => Color32::from_rgb(0xF0, 0x6E, 0x5A),
            Page::Fitness => ui::fitness::hue(),
            Page::Profile => ui::profile::hue(),
            Page::Calories => ui::calories::hue(),
            Page::Overlays => ui::overlays::hue(),
            Page::Stopwatch => Color32::from_rgb(0x4C, 0xC2, 0xA0),
            Page::Calc => Color32::from_rgb(0x5B, 0x9B, 0xF5),
            Page::Graph => Color32::from_rgb(0x9C, 0x7B, 0xF2),
            Page::Compress => Color32::from_rgb(0xE5, 0x6B, 0x5D),
            Page::Convert => Color32::from_rgb(0x3F, 0xB8, 0xD8),
            Page::Toolbox => Color32::from_rgb(0xA8, 0xB4, 0x50),
            Page::Find => Color32::from_rgb(0xF2, 0xC1, 0x4E),
            Page::Input => Color32::from_rgb(0x5E, 0xC8, 0xC0),
            Page::Calendar => Color32::from_rgb(0xF0, 0x52, 0x5F),
            Page::Clipboard => Color32::from_rgb(0xB0, 0x8C, 0xF5),
            Page::Hardware => Color32::from_rgb(0x4F, 0xC9, 0x7E),
            Page::Network => Color32::from_rgb(0x5A, 0xA9, 0xF0),
            Page::Speed => Color32::from_rgb(0x38, 0xC8, 0xD8),
            Page::Disk => Color32::from_rgb(0xEE, 0x8A, 0x4C),
            Page::Apps => Color32::from_rgb(0x6C, 0x8C, 0xF5),
            Page::Auth => Color32::from_rgb(0x8B, 0x6C, 0xF0),
            _ => Color32::from_rgb(0x60, 0xCD, 0xFF),
        }
    }
    /// The hue for its icon straight on the window: deeper on light themes so yellow and lime stay readable.
    pub fn tint(self, p: &Palette) -> Color32 {
        match self {
            Page::Settings => p.text2,
            _ if p.dark => self.hue(),
            _ => crate::theme::mix(self.hue(), Color32::BLACK, 0.26),
        }
    }
    pub fn from_name(s: &str) -> Option<Page> {
        let s = s.to_ascii_lowercase();
        Page::NAV.iter().chain([Page::Profile, Page::Settings].iter()).copied().find(|p| p.slug() == s)
    }
    pub fn slug(self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::Weather => "weather",
            Page::Map => "map",
            Page::Clock => "time",
            Page::Color => "color",
            Page::Timer => "timer",
            Page::Alarms => "alarms",
            Page::Fitness => "fitness",
            Page::Calories => "calories",
            Page::Overlays => "overlays",
            Page::Stopwatch => "stopwatch",
            Page::Calc => "calc",
            Page::Graph => "graph",
            Page::Compress => "compress",
            Page::Convert => "convert",
            Page::Toolbox => "toolbox",
            Page::Find => "find",
            Page::Input => "input",
            Page::Calendar => "calendar",
            Page::Clipboard => "clipboard",
            Page::Hardware => "hardware",
            Page::Network => "network",
            Page::Speed => "speed",
            Page::Disk => "disk",
            Page::Apps => "apps",
            Page::Auth => "authenticator",
            Page::Profile => "profile",
            Page::Settings => "settings",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
    /// Kainz Code's themes on the Windows dark layout
    Graphite,
    Slate,
    Forest,
    Contrast,
    /// one of the user's themes from the themes folder (`Saved::custom_theme` says which)
    Custom,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 7] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark, ThemeMode::Graphite, ThemeMode::Slate, ThemeMode::Forest, ThemeMode::Contrast];
    pub fn name(self) -> &'static str {
        match self {
            ThemeMode::System => "Use system setting",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
            ThemeMode::Graphite => "Graphite",
            ThemeMode::Slate => "Slate",
            ThemeMode::Forest => "Forest",
            ThemeMode::Contrast => "High contrast",
            ThemeMode::Custom => "Custom",
        }
    }
    pub fn slug(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
            ThemeMode::Graphite => "graphite",
            ThemeMode::Slate => "slate",
            ThemeMode::Forest => "forest",
            ThemeMode::Contrast => "contrast",
            ThemeMode::Custom => "custom",
        }
    }
    pub fn from_slug(s: &str) -> Option<ThemeMode> {
        ThemeMode::ALL.iter().copied().find(|t| t.slug() == s || (s == "high-contrast" && *t == ThemeMode::Contrast))
    }
    /// The palette this mode draws with.
    pub fn palette(self) -> Palette {
        use crate::theme::Look;
        match self {
            ThemeMode::System => Palette::new(crate::theme::system_dark()),
            ThemeMode::Light => Palette::new(false),
            ThemeMode::Dark => Palette::new(true),
            ThemeMode::Graphite => Palette::look(Look::Graphite),
            ThemeMode::Slate => Palette::look(Look::Slate),
            ThemeMode::Forest => Palette::look(Look::Forest),
            ThemeMode::Contrast => Palette::look(Look::Contrast),
            ThemeMode::Custom => Palette::new(crate::theme::system_dark()),
        }
    }
}

/// Everything that survives a restart (state.json in the data folder).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub theme: ThemeMode,
    /// file id (name without .json) in the themes folder when `theme` is Custom
    pub custom_theme: String,
    pub nav_open: bool,
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    pub always_on_top: bool,
    /// UI size in percent (Settings > Size, Ctrl+plus / Ctrl+minus); 0 is Auto
    pub ui_scale: u32,
    pub hotkeys: bool,
    pub copy_on_pick: bool,
    pub volume: f32,
    pub last_page: Page,
    pub color: ui::color::Saved,
    pub timers: Vec<ui::timer::Timer>,
    pub next_timer_id: u64,
    pub watch: ui::stopwatch::Watch,
    pub calc: ui::calc::Saved,
    pub graph: ui::graph::Saved,
    pub compress: ui::compress::Saved,
    pub convert: ui::convert::Saved,
    pub toolbox: ui::toolbox::Saved,
    pub weather: ui::weather::Saved,
    pub clock: ui::clock::Saved,
    pub find: ui::find::Saved,
    pub input: ui::input::Saved,
    pub calendar: ui::calendar::Saved,
    pub auth: ui::auth::Saved,
    pub alarms: ui::alarms::Saved,
    pub fitness: ui::fitness::Saved,
    pub calories: ui::calories::Saved,
    /// birthday, height, goal weight, diet: what Health, the calendar and Ask AI know about you
    pub profile: ui::profile::Saved,
    pub overlays: ui::overlays::Saved,
    pub rx: ui::rx::Saved,
    pub map: ui::map::Saved,
    /// nav groups folded shut (their captions)
    pub nav_folded: Vec<String>,
    pub clipboard: ui::clipboard::Saved,
    pub disk: ui::disk::Saved,
    pub speed: ui::speed::Saved,
    /// the Home dashboard: boards, widgets, backgrounds
    pub dash: ui::dash::Saved,
    /// the Ask AI bar: model, favorites
    pub ask: ui::ask::Saved,
    /// where the mini card sits (outer top-left, points)
    pub mini_pos: Option<[f32; 2]>,
    /// what the app calls you (greeting); empty = no name
    pub user_name: String,
    /// tools turned off in setup or Settings (page slugs): not in the nav, search or the tools widget
    pub hidden: Vec<String>,
    /// the first-run setup was finished or skipped
    pub setup_done: bool,
    /// icon in the notification area (sys::tray)
    pub tray: bool,
    /// the X button (and Alt+F4) hides the window to the tray instead of quitting
    pub close_to_tray: bool,
    /// the "still running in the tray" note was shown once
    pub tray_hint_done: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            theme: ThemeMode::System,
            custom_theme: String::new(),
            nav_open: true,
            window: None,
            maximized: false,
            always_on_top: false,
            ui_scale: 0,
            hotkeys: true,
            copy_on_pick: true,
            volume: 0.8,
            last_page: Page::Home,
            color: Default::default(),
            timers: Vec::new(),
            next_timer_id: 1,
            watch: Default::default(),
            calc: Default::default(),
            graph: Default::default(),
            compress: Default::default(),
            convert: Default::default(),
            toolbox: Default::default(),
            weather: Default::default(),
            clock: Default::default(),
            find: Default::default(),
            input: Default::default(),
            calendar: Default::default(),
            auth: Default::default(),
            alarms: Default::default(),
            fitness: Default::default(),
            calories: Default::default(),
            profile: Default::default(),
            overlays: Default::default(),
            rx: Default::default(),
            map: Default::default(),
            nav_folded: Vec::new(),
            clipboard: Default::default(),
            disk: Default::default(),
            speed: Default::default(),
            dash: Default::default(),
            ask: Default::default(),
            mini_pos: None,
            user_name: String::new(),
            hidden: Vec::new(),
            setup_done: false,
            tray: true,
            close_to_tray: true,
            tray_hint_done: false,
        }
    }
}

impl Saved {
    pub fn load() -> Saved {
        let Some(text) = std::fs::read_to_string(crate::sys::data_dir().join("state.json")).ok() else { return Saved::default() };
        let mut s: Saved = serde_json::from_str(&text).unwrap_or_default();
        // people who used KainzTools before setup existed aren't sent through it
        if !text.contains("\"setup_done\"") {
            s.setup_done = true;
        }
        s
    }
}

#[derive(Default)]
pub struct Cli {
    pub shot: Option<String>,
    pub page: Option<Page>,
    pub theme: Option<ThemeMode>,
    /// --theme <id or path to a .json>: a custom theme for screenshot runs
    pub custom_theme: Option<String>,
    /// --search <text>: screenshot runs with the tool search typed in and open
    pub search: Option<String>,
    pub demo: bool,
    pub wait: u32,
    pub mini: bool,
    /// --tab N: Color page tab for screenshots
    pub tab: Option<usize>,
    /// --ruler x,y,mode: draw the screen ruler's overlay onto the screenshot
    pub ruler: Option<(i32, i32, usize)>,
    /// --setup N: open the setup wizard at step N (screenshots)
    pub setup: Option<usize>,
    /// --ask N: the Ask AI bar open (screenshots)
    pub ask: Option<usize>,
    /// --overlay-test: overlays open for real, off-screen (dev)
    pub ovl_test: bool,
}

pub struct App {
    pub pal: Palette,
    pub dark: bool,
    pub page: Page,
    pub s: Saved,
    last_saved_json: String,
    last_save_check: f64,
    pub search: String,
    search_sel: usize,
    pub menu: Option<w::Menu>,
    /// the id picked from the last menu, for the page that opened it
    pub menu_pick: Option<&'static str>,
    pub cli: Cli,
    pub quit_requested: bool,
    pub frame_ms: f32,
    pub maximized: bool,
    logo: Option<TextureHandle>,
    toast: Option<(String, f64)>,
    frames: u64,
    shot_state: u8,
    shot_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    last_geometry_save: f64,
    pub now: f64,
    page_frames: u32,
    /// when the current page was switched to (page fade-in)
    page_t0: f64,
    pub mini: bool,
    mini_h: f32,
    applied_aot: bool,
    /// the zoom we last saw: a change we didn't make is Ctrl+plus / minus, and gets saved
    pub zoom_seen: Option<f32>,
    pub color: ui::color::State,
    pub timer: ui::timer::State,
    pub calc: ui::calc::State,
    pub graph: ui::graph::State,
    pub compress: ui::compress::State,
    pub convert: ui::convert::State,
    pub toolbox: ui::toolbox::State,
    pub weather: ui::weather::State,
    pub clock: ui::clock::State,
    pub find: ui::find::State,
    pub input: ui::input::State,
    pub calendar: ui::calendar::State,
    pub clip: ui::clipboard::State,
    pub disk: ui::disk::State,
    pub speed: ui::speed::State,
    pub apps: ui::apps::State,
    pub auth: ui::auth::State,
    pub alarms: ui::alarms::State,
    pub fitness: ui::fitness::State,
    pub calories: ui::calories::State,
    pub profile: ui::profile::State,
    pub overlays: ui::overlays::State,
    pub rx: ui::rx::State,
    pub map: ui::map::State,
    pub ask: ui::ask::State,
    /// what AIs did, for undo
    pub ai: crate::ai::State,
    /// how far the nav list is scrolled (when it's taller than the window)
    pub nav_scroll: f32,
    pub sound_popup: Option<ui::sounds::Popup>,
    pub dash: ui::dash::State,
    /// custom themes in the themes folder
    pub themes: Vec<ui::themes::Entry>,
    /// the theme editor, when open (its colours show on the whole app)
    pub theme_edit: Option<ui::themes::Edit>,
    /// a custom theme waiting for "Delete?" to be confirmed
    pub theme_delete: Option<String>,
    /// the setup wizard, while it's open (first run, or Settings > Run setup again)
    pub setup: Option<ui::setup::State>,
}

impl App {
    pub fn new(ctx: &egui::Context, s: Saved, cli: Cli) -> App {
        crate::theme::install_fonts(ctx);
        let page = cli.page.unwrap_or(s.last_page);
        let mut app = App {
            pal: Palette::new(true),
            dark: true,
            page,
            maximized: s.maximized,
            last_saved_json: serde_json::to_string(&s).unwrap_or_default(),
            s,
            last_save_check: 0.0,
            search: String::new(),
            search_sel: 0,
            menu: None,
            menu_pick: None,
            cli,
            quit_requested: false,
            frame_ms: 0.0,
            logo: None,
            toast: None,
            frames: 0,
            shot_state: 0,
            shot_done: Default::default(),
            last_geometry_save: 0.0,
            now: 0.0,
            page_frames: 0,
            page_t0: -10.0,
            mini: false,
            mini_h: 0.0,
            applied_aot: false,
            zoom_seen: None,
            color: Default::default(),
            timer: Default::default(),
            calc: Default::default(),
            graph: Default::default(),
            compress: Default::default(),
            convert: Default::default(),
            toolbox: Default::default(),
            weather: Default::default(),
            clock: Default::default(),
            find: Default::default(),
            input: Default::default(),
            calendar: Default::default(),
            clip: Default::default(),
            disk: Default::default(),
            speed: Default::default(),
            apps: Default::default(),
            alarms: Default::default(),
            fitness: Default::default(),
            calories: Default::default(),
            profile: Default::default(),
            overlays: Default::default(),
            rx: Default::default(),
            map: Default::default(),
            ask: Default::default(),
            ai: Default::default(),
            nav_scroll: 0.0,
            sound_popup: None,
            auth: Default::default(),
            dash: Default::default(),
            themes: ui::themes::load_all(),
            theme_edit: None,
            theme_delete: None,
            setup: None,
        };
        if app.cli.demo || app.cli.shot.is_some() {
            crate::sys::apps::DRY_RUN.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if app.cli.demo {
            ui::demo::seed(&mut app);
        }
        // first run opens setup; screenshot runs only with --setup N
        if let Some(step) = app.cli.setup {
            app.setup = Some(ui::setup::State::new(&app, step));
        } else if !app.s.setup_done && app.cli.shot.is_none() {
            app.setup = Some(ui::setup::State::new(&app, 0));
        }
        if let Some(t) = app.cli.tab {
            // screenshot runs: the Color tab, or Weather's all-places view with --tab 1
            match app.page {
                Page::Weather => app.s.weather.view_all = t == 1,
                Page::Map => ui::map::demo(&mut app, t),
                Page::Convert => app.s.convert.cat = t.min(ui::convert::COORDS),
                Page::Input => app.s.input.tab = t.min(1),
                Page::Calendar => app.s.calendar.year_view = t == 1,
                Page::Settings => ui::themes::demo(&mut app, t),
                Page::Home => ui::dash::demo(&mut app, t),
                Page::Speed => ui::speed::demo(&mut app, t),
                Page::Apps => ui::apps::demo(&mut app, t),
                Page::Auth => ui::auth::demo(&mut app, t),
                Page::Alarms => ui::alarms::demo(&mut app, t),
                Page::Fitness => ui::fitness::demo(&mut app, t),
                Page::Calories => ui::calories::demo(&mut app, t),
                Page::Overlays => ui::overlays::demo(&mut app, t),
                Page::Calc => {
                    app.s.calc.sci = t == 1;
                    if t == 1 {
                        app.calc.expr = "sin(30)+5 nCr 2".into();
                        app.s.calc.deg = true;
                        app.s.calc.mem = Some(42.0);
                        app.calc.second = true;
                    }
                }
                _ => app.s.color.tab = t.min(4),
            }
        }
        if let Some(n) = app.cli.ask {
            ui::ask::demo(&mut app, ctx, n);
        }
        app.apply_theme(ctx);
        let px = crate::icon::render(64);
        app.logo = Some(ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([64, 64], &px), egui::TextureOptions::LINEAR));
        crate::sys::picker::COPY_ON_PICK.store(app.s.copy_on_pick, std::sync::atomic::Ordering::Relaxed);
        app.applied_aot = app.s.always_on_top;
        app
    }

    /// A tool is shown unless it was hidden in setup or Settings.
    pub fn shown(&self, pg: Page) -> bool {
        !pg.hideable() || !self.s.hidden.iter().any(|h| h == pg.slug())
    }
    /// The nav list without hidden tools.
    pub fn nav_pages(&self) -> Vec<Page> {
        Page::NAV.iter().copied().filter(|pg| self.shown(*pg)).collect()
    }
    /// The tools (no Home/Weather/Time) without hidden ones.
    pub fn tool_pages(&self) -> Vec<Page> {
        Page::TOOLS.iter().copied().filter(|pg| self.shown(*pg)).collect()
    }
    pub fn set_shown(&mut self, pg: Page, on: bool) {
        self.s.hidden.retain(|h| h != pg.slug());
        if !on && pg.hideable() {
            self.s.hidden.push(pg.slug().to_string());
        }
    }

    pub fn logo(&self) -> Option<TextureHandle> {
        self.logo.clone()
    }

    /// Mini mode on/off: a small always-on-top card with timers + stopwatch, or back to the full window.
    pub fn set_mini(&mut self, ctx: &egui::Context, on: bool) {
        use egui::{ViewportCommand as V, WindowLevel};
        if on == self.mini {
            return;
        }
        self.menu = None;
        if on {
            let outer = ctx.input(|i| i.viewport().outer_rect);
            if self.maximized {
                ctx.send_viewport_cmd(V::Maximized(false));
            }
            self.mini = true;
            self.mini_h = ui::mini::height(self);
            ctx.send_viewport_cmd(V::WindowLevel(WindowLevel::AlwaysOnTop));
            ctx.send_viewport_cmd(V::InnerSize(vec2(ui::mini::WIDTH, self.mini_h)));
            // first time: the top-right corner of where the full window was
            let pos = self.s.mini_pos.map(|p| pos2(p[0], p[1])).or_else(|| outer.map(|o| pos2(o.right() - ui::mini::WIDTH - 16.0, o.top() + 16.0)));
            if let Some(pp) = pos {
                ctx.send_viewport_cmd(V::OuterPosition(pp));
            }
        } else {
            self.mini = false;
            ctx.send_viewport_cmd(V::WindowLevel(if self.s.always_on_top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal }));
            if let Some([x, y, wd, ht]) = self.s.window {
                ctx.send_viewport_cmd(V::InnerSize(vec2(wd, ht)));
                ctx.send_viewport_cmd(V::OuterPosition(pos2(x, y)));
            } else {
                ctx.send_viewport_cmd(V::InnerSize(vec2(1240.0, 820.0)));
            }
            if self.s.maximized {
                ctx.send_viewport_cmd(V::Maximized(true));
            }
            self.page_t0 = self.now;
        }
    }

    pub fn reload_themes(&mut self) {
        self.themes = ui::themes::load_all();
    }

    /// The palette to draw with: the open theme editor, else the chosen theme (a custom one that has gone missing
    /// falls back to the system theme).
    fn current_palette(&self) -> Palette {
        if let Some(e) = &self.theme_edit {
            return e.palette();
        }
        match self.cli.theme.unwrap_or(self.s.theme) {
            ThemeMode::Custom => {
                let id = self.cli.custom_theme.as_deref().unwrap_or(&self.s.custom_theme);
                self.themes
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.pal.clone())
                    .or_else(|| ui::themes::load_file(std::path::Path::new(id)).map(|s| s.palette()))
                    .unwrap_or_else(|| Palette::new(crate::theme::system_dark()))
            }
            t => t.palette(),
        }
    }

    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        self.pal = self.current_palette();
        let dark = self.pal.dark;
        self.dark = dark;
        let mut style = (*ctx.global_style()).clone();
        style.visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        style.visuals.selection.bg_fill = self.pal.accent.gamma_multiply(0.5);
        style.visuals.text_cursor.stroke = Stroke::new(1.0, self.pal.text);
        style.visuals.window_fill = self.pal.flyout;
        style.visuals.panel_fill = self.pal.window;
        style.interaction.tooltip_delay = 0.4;
        style.spacing.item_spacing = vec2(0.0, 0.0);
        style.spacing.scroll.floating = true;
        ctx.set_global_style(style);
    }

    /// True on the first frame after switching to this page (auto-focus etc.).
    pub fn frames_on_page_is_first(&self) -> bool {
        self.page_frames <= 1
    }

    pub fn set_page(&mut self, p: Page) {
        if p != self.page {
            self.page_frames = 0;
            self.page_t0 = self.now;
        }
        self.page = p;
        self.menu = None;
        if !matches!(p, Page::Profile | Page::Settings) {
            self.s.last_page = p;
        }
    }

    pub fn open_menu(&mut self, ctx: &egui::Context, pos: egui::Pos2, items: Vec<w::MenuItem>) {
        let t = ctx.input(|i| i.time);
        self.menu = Some(w::Menu { pos, items, open_sub: None, open_sub2: None, opened_at: t });
    }

    /// The menu pick for ids starting with `prefix` (consumed).
    pub fn take_pick(&mut self, prefix: &str) -> Option<&'static str> {
        match self.menu_pick {
            Some(id) if id.starts_with(prefix) => self.menu_pick.take(),
            _ => None,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.now));
    }

    /// Copy + a toast saying what was copied.
    pub fn copy(&mut self, text: &str) {
        crate::sys::copy(text);
        let shown: String = if text.chars().count() > 48 { format!("{}...", text.chars().take(46).collect::<String>()) } else { text.to_string() };
        self.toast(format!("Copied {shown}"));
    }

    fn auth_empty(&self) -> bool {
        crate::sys::otp::entries().is_empty()
    }

    pub fn on_hotkey(&mut self, id: i32) {
        if id == crate::sys::hotkeys::PICK {
            crate::sys::picker::start();
        }
        if id == crate::sys::hotkeys::RULER {
            self.ruler();
        }
        if id == crate::sys::hotkeys::STOP_ALARM {
            ui::alarms::dismiss_all(self);
        }
        if id == crate::sys::hotkeys::ASK && self.setup.is_none() && !self.mini {
            ui::ask::open(self);
        }
    }

    /// Open (or close) the screen ruler.
    pub fn ruler(&mut self) {
        let a = self.pal.accent;
        crate::sys::ruler::toggle([a.r(), a.g(), a.b()]);
    }

    /// Open the screen ruler straight in its Angle (protractor) mode.
    pub fn protractor(&mut self) {
        let a = self.pal.accent;
        crate::sys::ruler::open_mode([a.r(), a.g(), a.b()], 4);
    }

    /// Should closing the window hide it to the tray rather than quit?
    pub fn closes_to_tray(&self) -> bool {
        self.s.tray && self.s.close_to_tray && crate::sys::tray::shown() && !self.cli.demo && self.cli.shot.is_none()
    }

    /// The window just went to the tray: save now (the process may be ended at sign-out without on_exit), and say
    /// where it went the first time.
    pub fn on_hide(&mut self) {
        crate::sys::picker::cancel();
        if !self.s.tray_hint_done {
            self.s.tray_hint_done = true;
            crate::sys::tray::hint();
        }
        self.save_now();
    }

    pub fn on_exit(&mut self) {
        crate::sys::picker::cancel();
        self.save_now();
    }

    pub fn save_now(&mut self) {
        if self.cli.demo || self.cli.shot.is_some() {
            return;
        }
        let d = crate::sys::data_dir();
        let _ = std::fs::create_dir_all(&d);
        if let Ok(s) = serde_json::to_string_pretty(&self.s) {
            let tmp = d.join("state.json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, d.join("state.json"));
            }
        }
    }

    /// Once a second: write state.json if anything changed.
    fn autosave(&mut self) {
        if self.now - self.last_save_check < 1.0 {
            return;
        }
        self.last_save_check = self.now;
        if let Ok(j) = serde_json::to_string(&self.s) {
            if j != self.last_saved_json {
                self.last_saved_json = j;
                self.save_now();
            }
        }
    }
}

const TITLE_H: f32 = 48.0;
pub const NAV_OPEN_W: f32 = 220.0;
pub const NAV_CLOSED_W: f32 = 48.0;

impl App {
    pub fn ui(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        self.frames += 1;
        self.page_frames += 1;
        self.now = ctx.input(|i| i.time);
        if self.frames == 1 {
            crate::log("first frame");
        }
        let screen = ctx.content_rect();
        let p = self.pal.clone();
        root.painter().rect_filled(screen, 0.0, p.window);

        // background work every frame: picker results, timer alarms
        ui::color::pump(self);
        ui::timer::tick(self);
        ui::alarms::tick(self);
        ui::fitness::pump(self);
        ui::profile::pump(self);
        ui::dash::actions::pump(self);
        ui::weather::pump(self);
        ui::clock::pump(self);
        ui::clipboard::pump(self);
        ui::overlays::run(self, &ctx);
        ui::ask::pump(self);
        crate::sys::input::set_capture(self.page == Page::Input && !self.mini);
        if self.frames == 1 && self.cli.mini {
            self.set_mini(&ctx, true);
        }
        // Ctrl+plus / minus / 0 (egui's own zoom keys): remember the size
        let z = ctx.zoom_factor();
        match self.zoom_seen {
            Some(old) if (old - z).abs() > 0.001 && self.cli.shot.is_none() => {
                self.zoom_seen = Some(z);
                self.s.ui_scale = (z * 100.0).round() as u32;
                self.toast(format!("Size {}%", self.s.ui_scale));
            }
            None => self.zoom_seen = Some(z),
            _ => {}
        }
        // the Settings toggle applies live
        if self.s.always_on_top != self.applied_aot && !self.mini {
            self.applied_aot = self.s.always_on_top;
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.s.always_on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
        }

        if self.mini {
            let h = ui::mini::height(self);
            if (h - self.mini_h).abs() > 0.5 {
                self.mini_h = h;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(ui::mini::WIDTH, h)));
            }
            ui::mini::show(self, root, screen);
            self.keys(&ctx);
            self.automation(&ctx);
            self.remember_geometry(&ctx);
            self.schedule_repaint(&ctx);
            self.autosave();
            return;
        }

        let nav_w = if self.s.nav_open && screen.width() >= 760.0 { NAV_OPEN_W } else { NAV_CLOSED_W };
        let title = Rect::from_min_size(screen.min, vec2(screen.width(), TITLE_H));
        let nav = Rect::from_min_max(pos2(screen.left(), title.bottom()), pos2(screen.left() + nav_w, screen.bottom()));
        let content = Rect::from_min_max(pos2(nav.right(), title.bottom()), screen.max);

        if self.setup.is_some() {
            let area = Rect::from_min_max(pos2(screen.left(), title.bottom()), screen.max);
            ui::speed::pump(self);
            ui::setup::show(self, root, area);
            self.title_bar(root, title);
            self.menu_pick = None;
            if let Some(mut menu) = self.menu.take() {
                let (picked, close) = w::show_menu(&ctx, &p, &mut menu);
                if picked.is_some() {
                    self.menu_pick = picked;
                    ctx.request_repaint();
                }
                if !close && self.menu.is_none() {
                    self.menu = Some(menu);
                }
            }
            self.draw_toast(&ctx, area);
            self.resize_edges(root, screen);
            self.automation(&ctx);
            self.remember_geometry(&ctx);
            if ui::setup::busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            self.autosave();
            return;
        }

        self.nav_pane(root, nav);

        // page switch: a quick fade + 10 px rise (180 ms, ease-out cubic)
        let t = (((self.now - self.page_t0) / 0.18) as f32).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - t).powi(3);
        if t < 1.0 {
            ctx.request_repaint();
        }
        let full = content;
        let content = content.translate(vec2(0.0, 10.0 * (1.0 - e)));
        // a theme file dropped anywhere is added to the themes folder (other files go on to the page)
        let themes_dropped = ctx.input_mut(|i| {
            let mut out = Vec::new();
            i.raw.dropped_files.retain(|f| {
                let path = f.path();
                let is = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) && ui::themes::load_file(path).is_some();
                if is {
                    out.push(path.to_path_buf());
                }
                !is
            });
            out
        });
        for path in themes_dropped {
            match ui::themes::import(&path) {
                Ok(name) => self.toast(format!("Added the \u{201C}{name}\u{201D} theme. Pick it in Settings")),
                Err(e) => self.toast(e),
            }
            self.reload_themes();
        }
        let mut cui = root.new_child(egui::UiBuilder::new().max_rect(content).layout(egui::Layout::top_down(egui::Align::Min)));
        cui.set_clip_rect(full);
        cui.multiply_opacity(e);
        // a speed test keeps going (and gets filed) wherever you are
        ui::speed::pump(self);
        ui::calendar::pump(self);
        ui::apps::pump(self);
        match self.page {
            Page::Home => ui::dash::show(self, &mut cui, content),
            Page::Weather => ui::weather::show(self, &mut cui, content),
            Page::Map => ui::map::show(self, &mut cui, content),
            Page::Clock => ui::clock::show(self, &mut cui, content),
            Page::Color => ui::color::show(self, &mut cui, content),
            Page::Timer => ui::timer::show(self, &mut cui, content),
            Page::Alarms => ui::alarms::show(self, &mut cui, content),
            Page::Fitness => ui::fitness::show(self, &mut cui, content),
            Page::Calories => ui::calories::show(self, &mut cui, content),
            Page::Overlays => ui::overlays::show(self, &mut cui, content),
            Page::Stopwatch => ui::stopwatch::show(self, &mut cui, content),
            Page::Calc => ui::calc::show(self, &mut cui, content),
            Page::Graph => ui::graph::show(self, &mut cui, content),
            Page::Compress => ui::compress::show(self, &mut cui, content),
            Page::Convert => ui::convert::show(self, &mut cui, content),
            Page::Toolbox => ui::toolbox::show(self, &mut cui, content),
            Page::Find => ui::find::show(self, &mut cui, content),
            Page::Input => ui::input::show(self, &mut cui, content),
            Page::Calendar => ui::calendar::show(self, &mut cui, content),
            Page::Clipboard => ui::clipboard::show(self, &mut cui, content),
            Page::Hardware => ui::hardware::show(self, &mut cui, content),
            Page::Network => ui::network::show(self, &mut cui, content),
            Page::Speed => ui::speed::show(self, &mut cui, content),
            Page::Disk => ui::disk::show(self, &mut cui, content),
            Page::Apps => ui::apps::show(self, &mut cui, content),
            Page::Auth => ui::auth::show(self, &mut cui, content),
            Page::Profile => ui::profile::show(self, &mut cui, content),
            Page::Settings => ui::settings::show(self, &mut cui, content),
        }
        // title bar last so its search results flyout sits above the page
        self.title_bar(root, title);

        // ---- overlays
        ui::ask::show(self, &ctx, full);
        ui::alarms::banner(self, &ctx, full);
        ui::sounds::show(self, &ctx);
        self.menu_pick = None;
        if let Some(mut menu) = self.menu.take() {
            let (picked, close) = w::show_menu(&ctx, &p, &mut menu);
            if picked.is_some() {
                self.menu_pick = picked;
                ctx.request_repaint();
            }
            if !close && self.menu.is_none() {
                self.menu = Some(menu);
            }
        }
        self.draw_toast(&ctx, content);
        self.resize_edges(root, screen);
        self.keys(&ctx);
        self.automation(&ctx);
        self.remember_geometry(&ctx);
        self.schedule_repaint(&ctx);
        self.autosave();
    }

    /// Only repaint as often as something on screen actually moves.
    fn schedule_repaint(&mut self, ctx: &egui::Context) {
        use std::time::Duration;
        let watch_running = self.s.watch.running();
        let timers_running = self.s.timers.iter().any(|t| t.running());
        let busy = self.compress.busy() || self.toolbox.busy() || self.weather.busy() || self.clock.busy() || self.calendar.busy() || (self.page == Page::Disk && self.disk.busy()) || (self.page == Page::Find && self.find.busy()) || self.speed.busy() || self.speed.moving() || ui::apps::busy() || crate::sys::picker::active() || ui::dash::actions::running();
        let ms = match self.page {
            _ if self.mini && watch_running => 50,
            _ if self.mini && timers_running => 250,
            _ if self.mini && self.s.timers.iter().any(|t| t.ringing) => 250,
            _ if self.mini => 0,
            Page::Stopwatch if watch_running => 33,
            Page::Speed if self.speed.busy() || self.speed.moving() => 16, // the gauge needle
            Page::Apps if crate::sys::apps::working() => 33, // the install progress bars
            Page::Auth if !self.auth_empty() => 100, // the countdown rings
            Page::Timer if timers_running => 50,
            _ if ui::alarms::ringing(self) => 50, // the banner's pulse
            Page::Fitness if ui::fitness::resting(self) => 100, // the rest ring
            _ if ui::fitness::resting(self) => 250, // the chime when rest is over
            _ if ui::fitness::active(self) => 1000 - (crate::sys::now_ms() % 1000) as u64 + 5, // the workout clock + nav badge
            Page::Alarms => 15_000,
            Page::Home if watch_running => 100,
            _ if busy => 100,
            Page::Home if timers_running => 250,
            _ if self.s.timers.iter().any(|t| t.ringing) => 500,
            Page::Home => 1000 - (crate::sys::now_ms() % 1000) as u64 + 5, // clocks tick on the second
            Page::Weather => 30_000, // "updated N min ago" + the 15-min refresh
            Page::Clock => 1000 - (crate::sys::now_ms() % 1000) as u64 + 5, // tick on the second
            Page::Hardware | Page::Network => 1000, // live numbers, sampled once a second
            _ if timers_running || watch_running => 1000,
            _ => 60_000, // keeps the weather refresh ticking when idle
        };
        if let Some(ms) = ui::ask::repaint_ms(self) {
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
        if self.toast.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if ms > 0 {
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context, content: Rect) {
        let Some((text, t0)) = self.toast.clone() else { return };
        let age = (self.now - t0) as f32;
        if age > 2.2 {
            self.toast = None;
            return;
        }
        let a = (age / 0.12).min(1.0).min(((2.2 - age) / 0.25).max(0.0));
        let p = &self.pal;
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::new("toast")));
        let g = painter.layout_no_wrap(text, font(14.0), p.text);
        let wdt = g.size().x + 56.0;
        let y = content.bottom() - 28.0 - 8.0 * (1.0 - a);
        let r = Rect::from_center_size(pos2(content.center().x, y - 20.0), vec2(wdt, 40.0));
        for i in 1..=5 {
            painter.rect_filled(r.expand(i as f32).translate(vec2(0.0, i as f32 * 0.6)), w::r(8 + i), Color32::from_black_alpha((14.0 * a) as u8));
        }
        painter.rect_filled(r, w::r(8), p.flyout.gamma_multiply(a));
        painter.rect_stroke(r, w::r(8), Stroke::new(1.0, p.flyout_border.gamma_multiply(a)), StrokeKind::Inside);
        painter.circle_filled(pos2(r.left() + 20.0, r.center().y), 9.0, p.accent.gamma_multiply(a));
        painter.text(pos2(r.left() + 20.0, r.center().y), Align2::CENTER_CENTER, glyph::CHECK, icon(10.0), p.on_accent.gamma_multiply(a));
        painter.galley(pos2(r.left() + 38.0, r.center().y - g.size().y / 2.0), g, p.text.gamma_multiply(a));
    }

    fn title_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = self.pal.clone();
        let ctx = ui.ctx().clone();
        let drag = ui.interact(rect, Id::new("titlebar"), Sense::click_and_drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            self.toggle_max(&ctx);
        }
        if let Some(t) = self.logo.clone() {
            let ir = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(16.0, 16.0));
            ui.painter().image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        ui.painter().text(pos2(rect.left() + 48.0, rect.center().y), Align2::LEFT_CENTER, "KainzTools", font(12.0), if focused { p.text } else { p.text3 });

        // the tool search and mini mode don't apply while setup is open
        if self.setup.is_none() {
            self.title_search(ui, rect, &ctx, &p);
        }

        // caption buttons
        let bw = 46.0;
        let names = [glyph::MIN, if self.maximized { glyph::RESTORE } else { glyph::MAX }, glyph::CLOSE];
        for (i, g) in names.iter().enumerate() {
            let br = Rect::from_min_size(pos2(rect.right() - bw * (3 - i) as f32, rect.top()), vec2(bw, 32.0));
            let r = ui.interact(br, Id::new("caption").with(i), Sense::click());
            let close = i == 2;
            let (bg, fg) = if r.hovered() || r.is_pointer_button_down_on() {
                if close {
                    (p.caption_close, Color32::WHITE)
                } else {
                    (if r.is_pointer_button_down_on() { p.pressed } else { p.hover }, p.text)
                }
            } else {
                (Color32::TRANSPARENT, if focused { p.text } else { p.text3 })
            };
            let shape_r = if close && !self.maximized { CornerRadius { ne: 8, ..Default::default() } } else { CornerRadius::ZERO };
            ui.painter().rect_filled(br, shape_r, bg);
            ui.painter().text(br.center(), Align2::CENTER_CENTER, *g, icon(10.0), fg);
            if r.clicked() {
                match i {
                    0 => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    1 => self.toggle_max(&ctx),
                    _ => self.quit_requested = true,
                }
            }
        }
    }

    fn title_search(&mut self, ui: &mut egui::Ui, rect: Rect, ctx: &egui::Context, p: &Palette) {
        let ctx = ctx.clone();
        let p = p.clone();
        // ---- tool search (Ctrl+K): a flyout of matches, Enter opens the first
        let sw = (rect.width() - 2.0 * 230.0).clamp(150.0, 420.0);
        let sr = Rect::from_center_size(pos2(rect.center().x, rect.center().y - 1.0), vec2(sw, 32.0));
        let sid = Id::new("search");
        let resp = w::text_box(ui, &p, sr, sid, &mut self.search, "Search tools  (Ctrl+K)", Some(glyph::SEARCH));
        if self.frames <= 2 {
            if let Some(q) = self.cli.search.clone() {
                self.search = q;
                resp.request_focus();
            }
        }
        if self.page != Page::Input && ctx.input(|i| i.modifiers.ctrl && (i.key_pressed(egui::Key::K) || i.key_pressed(egui::Key::F))) {
            resp.request_focus();
        }
        // has_focus() also needs the window focused; off-screen screenshot runs never are
        let has_focus = resp.has_focus() || (self.cli.shot.is_some() && ctx.memory(|m| m.has_focus(sid)));
        if resp.changed() {
            self.search_sel = 0;
        }
        if !self.search.trim().is_empty() {
            let q = self.search.trim().to_lowercase();
            // best first: title starts with it, a word of the title / keywords starts with it, then anywhere
            let rank = |pg: &Page| -> Option<u8> {
                let t = pg.title().to_lowercase();
                let words = format!("{t} {}", pg.keywords());
                if t.starts_with(&q) {
                    Some(0)
                } else if words.split_whitespace().any(|w| w.starts_with(&q)) {
                    Some(1)
                } else if words.contains(&q) || pg.blurb().to_lowercase().contains(&q) {
                    Some(2)
                } else {
                    None
                }
            };
            let mut ranked: Vec<(u8, Page)> = Page::NAV.iter().chain([Page::Profile, Page::Settings].iter()).filter(|pg| self.shown(**pg)).filter_map(|pg| rank(pg).map(|r| (r, *pg))).collect();
            ranked.sort_by_key(|(r, _)| *r);
            let hits: Vec<Page> = ranked.into_iter().take(8).map(|(_, pg)| pg).collect();
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                self.search_sel = (self.search_sel + 1).min(hits.len());
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                self.search_sel = self.search_sel.saturating_sub(1);
            }
            let enter = resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
            let mut go = None;
            let mut ask = enter && self.search_sel >= hits.len();
            if enter {
                go = hits.get(self.search_sel).copied();
            }
            if has_focus || enter {
                let fr = Rect::from_min_size(pos2(sr.left(), sr.bottom() + 4.0), vec2(sr.width(), 8.0 + 48.0 * (hits.len() + 1) as f32));
                // background and rows in one area: a separate layer for the background was ordered above the
                // rows, so the flyout showed up empty
                egui::Area::new(Id::new("search-hits")).fade_in(false).order(egui::Order::Tooltip).fixed_pos(fr.min).show(&ctx, |aui| {
                    let painter = aui.painter().clone().with_clip_rect(ctx.content_rect());
                    for i in 1..=6 {
                        painter.rect_filled(fr.expand(i as f32).translate(vec2(0.0, i as f32 * 0.6)), w::r(8 + i as u8), Color32::from_black_alpha(if p.dark { 14 } else { 6 }));
                    }
                    painter.rect_filled(fr, w::r(8), p.flyout);
                    painter.rect_stroke(fr, w::r(8), Stroke::new(1.0, p.flyout_border), StrokeKind::Inside);
                    aui.allocate_rect(fr, Sense::hover());
                    {
                        // whatever you typed can also be a question
                        let ir = Rect::from_min_size(pos2(fr.left() + 4.0, fr.top() + 4.0 + 48.0 * hits.len() as f32), vec2(fr.width() - 8.0, 46.0));
                        let r = aui.interact(ir, Id::new("hit-ask"), Sense::click());
                        if r.hovered() || self.search_sel >= hits.len() {
                            aui.painter().rect_filled(ir, w::r(4), p.hover);
                        }
                        aui.painter().circle_filled(pos2(ir.left() + 22.0, ir.center().y), 14.0, p.accent.gamma_multiply(0.22));
                        ui::ask::sparkle(aui.painter(), pos2(ir.left() + 22.0, ir.center().y), 7.0, p.accent);
                        let q = w::elide(aui.painter(), self.search.trim(), font(12.0), ir.width() - 64.0);
                        aui.painter().text(pos2(ir.left() + 46.0, ir.center().y - 8.0), Align2::LEFT_CENTER, "Ask AI", font(14.0), p.text);
                        aui.painter().text(pos2(ir.left() + 46.0, ir.center().y + 10.0), Align2::LEFT_CENTER, q, font(12.0), p.text2);
                        ask |= r.clicked();
                    }
                    for (i, pg) in hits.iter().enumerate() {
                        let ir = Rect::from_min_size(pos2(fr.left() + 4.0, fr.top() + 4.0 + 48.0 * i as f32), vec2(fr.width() - 8.0, 46.0));
                        let r = aui.interact(ir, Id::new("hit").with(i), Sense::click());
                        if r.hovered() || i == self.search_sel {
                            aui.painter().rect_filled(ir, w::r(4), p.hover);
                        }
                        aui.painter().circle_filled(pos2(ir.left() + 22.0, ir.center().y), 14.0, pg.hue().gamma_multiply(0.22));
                        aui.painter().text(pos2(ir.left() + 22.0, ir.center().y), Align2::CENTER_CENTER, pg.glyph(), icon(14.0), pg.hue());
                        aui.painter().text(pos2(ir.left() + 46.0, ir.center().y - 8.0), Align2::LEFT_CENTER, pg.title(), font(14.0), p.text);
                        aui.painter().text(pos2(ir.left() + 46.0, ir.center().y + 10.0), Align2::LEFT_CENTER, pg.blurb(), font(12.0), p.text2);
                        if r.clicked() {
                            go = Some(*pg);
                        }
                    }
                });
            }
            if ask {
                let q = std::mem::take(&mut self.search);
                ctx.memory_mut(|m| m.surrender_focus(sid));
                ui::ask::ask(self, &ctx, &q);
            } else if let Some(pg) = go {
                self.set_page(pg);
                self.search.clear();
                ctx.memory_mut(|m| m.surrender_focus(sid));
            }
        }

        // Ask AI, right of the search (just the star when it's tight)
        let room = rect.right() - 46.0 * 3.0 - 48.0 - sr.right();
        let bw = if room >= 92.0 { 84.0 } else { 34.0 };
        ui::ask::button(self, ui, Rect::from_min_size(pos2(sr.right() + 6.0, sr.top()), vec2(bw, 32.0)));
        if self.page != Page::Input && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::J)) {
            ui::ask::toggle(self);
        }

        // mini mode
        let pr = Rect::from_min_size(pos2(rect.right() - 46.0 * 3.0 - 44.0, rect.top()), vec2(40.0, 32.0));
        if w::icon_button(ui, &p, pr, Id::new("to-mini"), glyph::PIN, 12.0).on_hover_text("Mini mode: timers on top of everything (Ctrl+M)").clicked() {
            self.set_mini(&ctx, true);
        }
    }

    fn toggle_max(&mut self, ctx: &egui::Context) {
        self.maximized = !self.maximized;
        self.s.maximized = self.maximized;
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(self.maximized));
    }

    fn nav_pane(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = self.pal.clone();
        let open = rect.width() > NAV_CLOSED_W + 1.0;
        let hb = Rect::from_min_size(pos2(rect.left() + 4.0, rect.top() + 2.0), vec2(40.0, 36.0));
        if w::icon_button(ui, &p, hb, Id::new("hamburger"), glyph::HAMBURGER, 16.0).clicked() {
            self.s.nav_open = !self.s.nav_open;
        }
        let mut clicked = None;
        // you, beside the menu button (folded: the first row of the list)
        if open {
            let r = Rect::from_min_max(pos2(hb.right() + 4.0, hb.top()), pos2(rect.right() - 4.0, hb.bottom()));
            if self.nav_me(ui, &p, r, true) {
                clicked = Some(Page::Profile);
            }
        }
        let mut sel_y = None;
        // the list: Home, a divider, then the groups under small captions (foldable); Settings sits apart at the
        // bottom. It scrolls when it doesn't fit.
        let list = Rect::from_min_max(pos2(rect.left(), rect.top() + 42.0), pos2(rect.right(), rect.bottom() - 58.0));
        enum Row {
            Me,
            Item(Page),
            Divider,
            Caption(&'static str, bool),
        }
        let mut rows = if open { Vec::new() } else { vec![Row::Me] };
        rows.extend([Row::Item(Page::Home), Row::Divider]);
        for (name, pages) in Page::GROUPS {
            let shown: Vec<Page> = pages.iter().copied().filter(|pg| self.shown(*pg)).collect();
            if shown.is_empty() {
                continue;
            }
            let folded = open && self.s.nav_folded.iter().any(|f| f == name);
            rows.push(if open { Row::Caption(name, folded) } else { Row::Divider });
            for pg in shown {
                // a folded group still shows the page you're on
                if !folded || pg == self.page {
                    rows.push(Row::Item(pg));
                }
            }
        }
        let row_h = |r: &Row| match r {
            Row::Item(_) | Row::Me => 36.0,
            Row::Divider => 13.0,
            Row::Caption(..) => 30.0,
        };
        let total: f32 = rows.iter().map(row_h).sum();
        let max_scroll = (total - list.height()).max(0.0);
        if max_scroll > 0.0 && ui.rect_contains_pointer(list) {
            self.nav_scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.nav_scroll = self.nav_scroll.clamp(0.0, max_scroll);
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        lui.set_clip_rect(list.intersect(ui.clip_rect()));
        let mut y = list.top() - self.nav_scroll;
        let mut fold = None;
        for row in &rows {
            let h = row_h(row);
            match row {
                Row::Me => {
                    let r = Rect::from_min_size(pos2(rect.left() + 4.0, y + 1.0), vec2(40.0, 34.0));
                    if self.page == Page::Profile {
                        sel_y = Some(r.center().y);
                    }
                    if self.nav_me(&mut lui, &p, r, false) {
                        clicked = Some(Page::Profile);
                    }
                }
                Row::Item(pg) => {
                    let ir = Rect::from_min_size(pos2(rect.left() + 4.0, y + 1.0), vec2(rect.width() - 8.0, 34.0));
                    if self.page == *pg {
                        sel_y = Some(ir.center().y);
                    }
                    if y + h > list.top() && y < list.bottom() && nav_item(&mut lui, &p, *pg, ir, self.page == *pg, open, self.nav_badge(*pg)) {
                        clicked = Some(*pg);
                    }
                }
                Row::Divider => {
                    lui.painter().rect_filled(Rect::from_min_size(pos2(rect.left() + 16.0, y + 6.0), vec2((rect.width() - 32.0).max(16.0), 1.0)), 0.0, p.divider);
                }
                Row::Caption(name, folded) => {
                    let cr = Rect::from_min_size(pos2(rect.left() + 4.0, y + 4.0), vec2(rect.width() - 8.0, 24.0));
                    let resp = lui.interact(cr, Id::new("nav-group").with(*name), Sense::click());
                    let col = if resp.hovered() { p.text } else { p.text3 };
                    lui.painter().text(pos2(cr.left() + 12.0, cr.center().y + 2.0), Align2::LEFT_CENTER, *name, semi(12.0), col);
                    if resp.hovered() || *folded {
                        let g = if *folded { glyph::CHEVRON_RIGHT_SMALL } else { glyph::CHEVRON_DOWN_SMALL };
                        lui.painter().text(pos2(cr.right() - 14.0, cr.center().y + 2.0), Align2::CENTER_CENTER, g, icon(9.0), col);
                    }
                    if resp.on_hover_text(if *folded { "Show this group" } else { "Fold this group" }).clicked() {
                        fold = Some(name.to_string());
                    }
                }
            }
            y += h;
        }
        if let Some(name) = fold {
            if self.s.nav_folded.contains(&name) {
                self.s.nav_folded.retain(|f| *f != name);
            } else {
                self.s.nav_folded.push(name);
            }
        }
        // fades where the list is cut off
        let bg = p.window;
        if self.nav_scroll > 0.5 {
            fade(ui.painter(), Rect::from_min_size(list.min, vec2(list.width(), 18.0)), bg, true);
        }
        if self.nav_scroll < max_scroll - 0.5 {
            fade(ui.painter(), Rect::from_min_max(pos2(list.left(), list.bottom() - 18.0), list.max), bg, false);
        }
        // Settings, apart from the tools
        if open {
            ui.painter().rect_filled(Rect::from_min_size(pos2(rect.left() + 16.0, rect.bottom() - 52.0), vec2(rect.width() - 32.0, 1.0)), 0.0, p.divider);
        }
        let sr = Rect::from_min_size(pos2(rect.left() + 4.0, rect.bottom() - 44.0), vec2(rect.width() - 8.0, 36.0));
        if nav_item(ui, &p, Page::Settings, sr, self.page == Page::Settings, open, None) {
            clicked = Some(Page::Settings);
        }
        // the pill hides while its row is scrolled out of view
        let sel_y = sel_y.filter(|y| *y > list.top() + 8.0 && *y < list.bottom() - 8.0).or(if self.page == Page::Settings { None } else { Some(f32::NAN) });
        // the selection pill slides between items (Win11 style), stretching a little on the way
        let target = sel_y.unwrap_or(sr.center().y);
        let ctx = ui.ctx().clone();
        if target.is_finite() {
            let cy = ctx.animate_value_with_time(Id::new("nav-ind"), target, 0.16);
            let stretch = ((cy - target).abs() / 40.0).min(1.0) * 10.0;
            let ind = Rect::from_center_size(pos2(rect.left() + 5.5, cy), vec2(3.0, 16.0 + stretch));
            let clip = if self.page == Page::Settings { rect } else { list };
            ui.painter().with_clip_rect(clip.union(Rect::from_center_size(sr.center(), vec2(rect.width(), 1.0)))).rect_filled(ind, w::r(2), p.accent);
        }
        if let Some(pg) = clicked {
            self.set_page(pg);
        }
    }

    /// Your picture and name, a door to the Profile page.
    fn nav_me(&self, ui: &mut egui::Ui, p: &Palette, r: Rect, open: bool) -> bool {
        let resp = ui.interact(r, Id::new("nav-me"), Sense::click());
        if resp.hovered() || self.page == Page::Profile {
            ui.painter().rect_filled(r, w::r(4), p.hover);
        }
        let name = self.s.user_name.trim();
        ui::profile::avatar(ui.painter(), p, pos2(if open { r.left() + 18.0 } else { r.center().x }, r.center().y), 11.0, name);
        if open {
            let t = w::elide(ui.painter(), if name.is_empty() { "Your profile" } else { name }, font(14.0), r.width() - 48.0);
            ui.painter().text(pos2(r.left() + 38.0, r.center().y - 1.0), Align2::LEFT_CENTER, t, font(14.0), p.text);
        }
        resp.on_hover_text("Your profile").clicked()
    }

    /// Live text on the right of a nav item (a running timer, the stopwatch).
    fn nav_badge(&self, pg: Page) -> Option<String> {
        let now = crate::sys::now_ms();
        match pg {
            Page::Timer => {
                if self.s.timers.iter().any(|t| t.ringing) {
                    return Some("Done".into());
                }
                let next = self.s.timers.iter().filter(|t| t.running()).map(|t| t.left_ms(now)).min()?;
                Some(ui::timer::fmt_short(next))
            }
            Page::Alarms if ui::alarms::ringing(self) => Some("Ringing".into()),
            Page::Fitness => ui::fitness::badge(self),
            Page::Stopwatch if self.s.watch.running() => Some(ui::stopwatch::fmt_short(self.s.watch.elapsed(now))),
            _ => None,
        }
    }

    fn resize_edges(&mut self, ui: &mut egui::Ui, screen: Rect) {
        if self.maximized {
            return;
        }
        let ctx = ui.ctx().clone();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let m = 5.0;
        let (l, r, t, b) = (pos.x - screen.left() < m, screen.right() - pos.x < m, pos.y - screen.top() < m, screen.bottom() - pos.y < m);
        use egui::viewport::ResizeDirection as D;
        let dir = match (l, r, t, b) {
            (true, _, true, _) => Some(D::NorthWest),
            (_, true, true, _) => Some(D::NorthEast),
            (true, _, _, true) => Some(D::SouthWest),
            (_, true, _, true) => Some(D::SouthEast),
            (true, _, _, _) => Some(D::West),
            (_, true, _, _) => Some(D::East),
            (_, _, true, _) => Some(D::North),
            (_, _, _, true) => Some(D::South),
            _ => None,
        };
        if let Some(d) = dir {
            ctx.set_cursor_icon(match d {
                D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
                D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
                D::West | D::East => egui::CursorIcon::ResizeHorizontal,
                _ => egui::CursorIcon::ResizeVertical,
            });
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        // the key tester wants every key to itself
        if self.page == Page::Input && !self.mini {
            return;
        }
        // Ctrl+1..9: jump to a tool; Ctrl+Tab cycles
        let typing = ctx.memory(|m| m.focused().is_some());
        let mut go = None;
        let nav = self.nav_pages();
        ctx.input(|i| {
            if i.modifiers.ctrl {
                // the model picker has Ctrl+1..9 while it's open
                let nums = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9];
                for (k, pg) in nums.iter().zip(nav.iter()) {
                    if i.key_pressed(*k) {
                        go = Some(*pg);
                    }
                }
                if i.key_pressed(egui::Key::Tab) {
                    let idx = nav.iter().position(|p| *p == self.page).map(|x| (x + if i.modifiers.shift { nav.len() - 1 } else { 1 }) % nav.len()).unwrap_or(0);
                    go = Some(nav[idx]);
                }
            }
        });
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::M)) {
            self.set_mini(ctx, !self.mini);
            return;
        }
        if self.mini {
            return;
        }
        if let Some(pg) = go {
            self.set_page(pg);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !typing && self.menu.is_none() {
            self.search.clear();
        }
    }

    fn remember_geometry(&mut self, ctx: &egui::Context) {
        if self.now - self.last_geometry_save < 1.0 || self.cli.shot.is_some() {
            return;
        }
        self.last_geometry_save = self.now;
        let (outer, maxed) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().maximized));
        if self.mini {
            if let Some(o) = outer {
                if o.left() > -10000.0 {
                    self.s.mini_pos = Some([o.left(), o.top()]);
                }
            }
            return;
        }
        if let Some(m) = maxed {
            self.maximized = m;
            self.s.maximized = m;
        }
        if let (Some(o), false) = (outer, self.maximized) {
            if o.width() > 300.0 && o.left() > -10000.0 {
                self.s.window = Some([o.left(), o.top(), o.width(), o.height()]);
            }
        }
    }

    /// --shot: render a few frames, screenshot our own frame buffer (nothing touches the desktop), exit.
    fn automation(&mut self, ctx: &egui::Context) {
        let Some(path) = self.cli.shot.clone() else { return };
        let ruler = self.cli.ruler;
        let acc = [self.pal.accent.r(), self.pal.accent.g(), self.pal.accent.b()];
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        match self.shot_state {
            0 => {
                if self.frames as u32 > self.cli.wait.max(6) && !crate::script::pending() {
                    self.shot_state = 1;
                }
            }
            1..=3 => self.shot_state += 1,
            4 => {
                let done = self.shot_done.clone();
                ctx.request_screenshot(move |img| {
                    let mut px = img.as_raw().to_vec();
                    if let Some((x, y, m)) = ruler {
                        crate::sys::ruler::overlay_rgba(&mut px, img.size[0], img.size[1], (x, y), m, acc);
                    }
                    crate::png::write(&path, img.size[0], img.size[1], &px);
                    done.store(true, std::sync::atomic::Ordering::SeqCst);
                });
                self.shot_state = 5;
            }
            _ => {
                if self.shot_done.load(std::sync::atomic::Ordering::SeqCst) {
                    std::process::exit(0);
                }
            }
        }
    }
}

/// A gradient from `bg` to transparent over `r` (top: solid at the top edge).
fn fade(painter: &egui::Painter, r: Rect, bg: Color32, top: bool) {
    let clear = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 0);
    let (a, b) = if top { (bg, clear) } else { (clear, bg) };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.left_top(), a);
    mesh.colored_vertex(r.right_top(), a);
    mesh.colored_vertex(r.right_bottom(), b);
    mesh.colored_vertex(r.left_bottom(), b);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

fn nav_item(ui: &mut egui::Ui, p: &Palette, pg: Page, rect: Rect, selected: bool, open: bool, badge: Option<String>) -> bool {
    let rect = if open { rect } else { Rect::from_min_size(rect.min, vec2(40.0, rect.height())) };
    let resp = ui.interact(rect, Id::new("nav").with(pg.slug()), Sense::click());
    let painter = ui.painter();
    if selected || resp.hovered() {
        let fill = if selected && resp.hovered() {
            p.hover.gamma_multiply(1.4)
        } else if selected {
            p.hover
        } else if resp.is_pointer_button_down_on() {
            p.pressed
        } else {
            p.hover.gamma_multiply(0.7)
        };
        painter.rect_filled(rect, w::r(4), fill);
    }
    painter.text(pos2(rect.left() + 20.0, rect.center().y), Align2::CENTER_CENTER, pg.glyph(), icon(16.0), pg.tint(p));
    if open {
        painter.text(pos2(rect.left() + 44.0, rect.center().y - 1.0), Align2::LEFT_CENTER, pg.title(), font(14.0), p.text);
        if let Some(b) = &badge {
            let g = painter.layout_no_wrap(b.clone(), semi(11.0), p.on_accent);
            let br = Rect::from_min_size(pos2(rect.right() - 10.0 - g.size().x - 14.0, rect.center().y - 10.0), vec2(g.size().x + 14.0, 20.0));
            painter.rect_filled(br, w::r(10), p.accent);
            painter.galley(pos2(br.left() + 7.0, br.center().y - g.size().y / 2.0), g, p.on_accent);
        }
    } else if badge.is_some() {
        painter.circle_filled(pos2(rect.right() - 8.0, rect.top() + 9.0), 4.0, p.accent);
    }
    let resp = if !open { resp.on_hover_text(pg.title()) } else { resp };
    resp.clicked()
}

/// Page title (Settings-style, 20 px semibold) + optional right-aligned commands. Returns the body rect.
pub fn page_title(ui: &mut egui::Ui, p: &Palette, content: Rect, title: &str, sub: &str) -> Rect {
    ui.painter().text(pos2(content.left() + 28.0, content.top() + 30.0), Align2::LEFT_CENTER, title, semi(24.0), p.text);
    if !sub.is_empty() {
        let tw = ui.painter().layout_no_wrap(title.to_string(), semi(24.0), p.text).size().x;
        ui.painter().text(pos2(content.left() + 28.0 + tw + 14.0, content.top() + 33.0), Align2::LEFT_CENTER, sub, font(13.0), p.text3);
    }
    Rect::from_min_max(pos2(content.left() + 28.0, content.top() + 64.0), pos2(content.right() - 28.0, content.bottom() - 20.0))
}

#[cfg(test)]
mod tests {
    /// A real state.json still parses after a change to Saved (load() falls back to defaults silently, which
    /// would reset every setting): `KT_STATE=<copy of state.json> cargo test --release -- --ignored state_parses`
    #[test]
    #[ignore]
    fn state_parses() {
        let path = std::env::var("KT_STATE").expect("set KT_STATE to a state.json");
        let text = std::fs::read_to_string(path).unwrap();
        if let Err(e) = serde_json::from_str::<super::Saved>(&text) {
            panic!("state.json no longer parses: {e}");
        }
    }
}
