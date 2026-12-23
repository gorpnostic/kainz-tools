// KainzTools: everyday tools (color picker, timers, stopwatch, calculators, compressor, converter, toolbox) in
// the KainzProcesses / Windows 11 look. CPU-rendered egui, opens in about a tenth of a second.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod app;
mod backend;
mod calc;
mod icon;
mod png;
mod raster;
mod script;
mod sys;
mod theme;
mod ui;

use app::{App, Cli, Page, Saved, ThemeMode};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows::Win32::System::Threading::CreateMutexW;

/// KTM_LOG=<file>: append startup timings (for measuring, never on by default).
pub fn log(msg: &str) {
    if let Some(p) = std::env::var_os("KTM_LOG") {
        use std::io::Write;
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let t = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f32() * 1000.0;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{t:8.1} ms  {msg}");
        }
    }
}

fn main() {
    log("main");
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    // an empty KT_DATA would mean "the current folder": empty is the same as not set
    for (k, v) in std::env::vars_os() {
        if v.is_empty() && k.to_string_lossy().starts_with("KT") {
            unsafe { std::env::remove_var(k) };
        }
    }
    let has = |k: &str| args.iter().any(|a| a == k);
    // the MCP server for AI apps: no window, talks to the running copy
    if has("--mcp") {
        ai::serve::mcp();
        return;
    }

    let mut cli = Cli { shot: get("--shot"), page: get("--page").and_then(|p| Page::from_name(&p)), demo: has("--demo"), mini: has("--mini"), tab: get("--tab").and_then(|v| v.parse().ok()),
        ruler: get("--ruler").and_then(|v| {
            let n: Vec<i32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (n.len() >= 2).then(|| (n[0], n[1], n.get(2).copied().unwrap_or(0).max(0) as usize))
        }), wait: get("--wait").and_then(|v| v.parse().ok()).unwrap_or(6), ..Default::default() };
    cli.search = get("--search");
    cli.ask = get("--ask").and_then(|v| v.parse().ok());
    cli.setup = get("--setup").and_then(|v| v.parse().ok());
    if let Some(s) = get("--input") {
        script::load(&s);
    }
    if let Some(t) = get("--theme") {
        cli.theme = Some(ThemeMode::from_slug(&t).unwrap_or(ThemeMode::Custom));
        if cli.theme == Some(ThemeMode::Custom) {
            cli.custom_theme = Some(t);
        }
    }
    let automated = cli.shot.is_some();
    // --overlay-test: real overlay windows parked off-screen, next to a running copy (dev only)
    cli.ovl_test = has("--overlay-test");
    let quiet = automated || cli.ovl_test;

    // single instance: a second launch shows the first one
    if !quiet {
        let name: Vec<u16> = "Local\\KainzTools.Instance\0".encode_utf16().collect();
        let m = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            for _ in 0..20 {
                if sys::hotkeys::ping_existing() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            return;
        }
        std::mem::forget(m);
    }

    let saved = Saved::load();
    let size = get("--size").and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))).unwrap_or((1240.0, 820.0));
    let px = icon::render(32);
    let mut vp = egui::ViewportBuilder::default()
        .with_title("KainzTools")
        .with_min_inner_size([520.0, 480.0])
        .with_decorations(false)
        .with_resizable(true)
        .with_drag_and_drop(true)
        .with_icon(egui::IconData { rgba: px, width: 32, height: 32 });
    if quiet {
        // screenshot runs: never take focus, stay off the taskbar and off the visible desktop
        vp = vp.with_inner_size([size.0, size.1]).with_active(false).with_taskbar(false).with_position([-(size.0 + 4000.0), 200.0]);
    } else if let Some([x, y, w, h]) = saved.window {
        vp = vp.with_inner_size([w, h]).with_position([x, y]).with_maximized(saved.maximized);
    } else {
        vp = vp.with_inner_size([size.0, size.1]);
        use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        let scale = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0;
        let (ww, wh) = ((r.right - r.left) as f32 / scale, (r.bottom - r.top) as f32 / scale);
        vp = vp.with_position([r.left as f32 / scale + (ww - size.0).max(0.0) / 2.0, r.top as f32 / scale + (wh - size.1).max(0.0) / 2.0]);
    }
    if saved.always_on_top && !quiet {
        vp = vp.with_always_on_top();
    }
    // Settings > Size; Auto is 1 on Windows and a guess under Wine (which always says 96 DPI)
    let zoom = if saved.ui_scale > 0 { saved.ui_scale as f32 / 100.0 } else if automated { 1.0 } else { sys::auto_zoom() };
    let hotkeys_on = saved.hotkeys && !quiet;
    let tray_on = saved.tray && !quiet;
    backend::run(
        vp,
        backend::Opts { headless: automated, minimized: has("--minimized") && !quiet, tray: saved.tray && !quiet, zoom },
        Box::new(move |ctx, window, proxy| {
            window_tweaks(window);
            let c1 = ctx.clone();
            sys::picker::set_wake(Box::new(move || c1.request_repaint()));
            let c2 = ctx.clone();
            sys::alarm::start(Box::new(move || c2.request_repaint()), quiet);
            // test copies only answer on a pipe of their own
            if !quiet || std::env::var_os("KT_PIPE").is_some() {
                let p3 = std::sync::Mutex::new(proxy.clone());
                ai::serve::start(Box::new(move || {
                    let _ = p3.lock().unwrap().send_event(backend::UserEvent::Ai);
                }));
            }
            if !quiet {
                let c3 = ctx.clone();
                sys::clipwatch::start(Box::new(move || c3.request_repaint()));
                let p2 = proxy.clone();
                sys::hotkeys::start(Box::new(move |id| {
                    let _ = proxy.send_event(backend::UserEvent::Hotkey(id));
                }), hotkeys_on);
                sys::tray::start(Box::new(move |cmd| {
                    let ev = match cmd {
                        sys::tray::OPEN => backend::UserEvent::Show,
                        sys::tray::PICK => backend::UserEvent::Hotkey(sys::hotkeys::PICK),
                        sys::tray::RULER => backend::UserEvent::Hotkey(sys::hotkeys::RULER),
                        sys::tray::QUIT => backend::UserEvent::Quit,
                        sys::tray::STOP_ALARM => backend::UserEvent::Hotkey(sys::hotkeys::STOP_ALARM),
                        _ => return,
                    };
                    let _ = p2.send_event(ev);
                }), tray_on);
            }
            log("window created");
            App::new(ctx, saved, cli)
        }),
    );
}

/// Rounded corners + dark frame from DWM; remember the HWND for flashing.
fn window_tweaks(window: &winit::window::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE};
    let Ok(h) = window.window_handle() else { return };
    let RawWindowHandle::Win32(w) = h.as_raw() else { return };
    let hwnd = HWND(w.hwnd.get() as *mut _);
    sys::set_main_hwnd(hwnd);
    unsafe {
        let round: u32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
        let dark: u32 = theme::system_dark() as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
    }
}
