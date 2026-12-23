//! Global hotkeys + single-instance ping. A thread owns a message-only window ("KainzToolsHost"): RegisterHotKey
//! sends WM_HOTKEY there, and a second launch finds it and posts WM_APP so the first copy shows itself.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ctrl+Alt+C: pick a colour from anywhere
pub const PICK: i32 = 1;
/// Ctrl+Alt+T: show KainzTools
pub const SHOW: i32 = 2;
/// Ctrl+Alt+R: screen ruler
pub const RULER: i32 = 3;
/// Ctrl+Alt+A: show KainzTools with the Ask AI bar open
pub const ASK: i32 = 4;
/// not a key: the tray menu's "Stop the alarm" arrives this way
pub const STOP_ALARM: i32 = 100;

const WM_SHOW: u32 = WM_APP + 1;
const WM_SET: u32 = WM_APP + 2;

static SINK: OnceLock<Box<dyn Fn(i32) + Send + Sync>> = OnceLock::new();
static HOST: AtomicIsize = AtomicIsize::new(0);
static FAILED: AtomicBool = AtomicBool::new(false);

/// True if a hotkey couldn't be registered (another app owns it).
pub fn failed() -> bool {
    FAILED.load(Ordering::Relaxed)
}

pub fn start(sink: Box<dyn Fn(i32) + Send + Sync>, enabled: bool) {
    let _ = SINK.set(sink);
    std::thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else { return };
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: w!("KainzToolsHost"), ..Default::default() };
            RegisterClassW(&wc);
            let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("KainzToolsHost"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinst.into()), None) else {
                return;
            };
            HOST.store(hwnd.0 as isize, Ordering::Relaxed);
            set(hwnd, enabled);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

unsafe fn set(hwnd: HWND, on: bool) {
    let _ = UnregisterHotKey(Some(hwnd), PICK);
    let _ = UnregisterHotKey(Some(hwnd), SHOW);
    let _ = UnregisterHotKey(Some(hwnd), RULER);
    let _ = UnregisterHotKey(Some(hwnd), ASK);
    FAILED.store(false, Ordering::Relaxed);
    if on {
        let m = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let a = RegisterHotKey(Some(hwnd), PICK, m, 'C' as u32).is_ok();
        let b = RegisterHotKey(Some(hwnd), SHOW, m, 'T' as u32).is_ok();
        let c = RegisterHotKey(Some(hwnd), RULER, m, 'R' as u32).is_ok();
        let d = RegisterHotKey(Some(hwnd), ASK, m, 'A' as u32).is_ok();
        FAILED.store(!(a && b && c && d), Ordering::Relaxed);
    }
}

/// Settings toggle: (un)register from the hotkey thread.
pub fn set_enabled(on: bool) {
    let h = HOST.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_SET, WPARAM(on as usize), LPARAM(0));
        }
    }
}

/// Second launch: ask the running copy to show itself. True if one answered.
pub fn ping_existing() -> bool {
    unsafe {
        let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), None, w!("KainzToolsHost"), None) else { return false };
        if h.0.is_null() {
            return false;
        }
        let _ = AllowSetForegroundWindow(u32::MAX);
        PostMessageW(Some(h), WM_SHOW, WPARAM(0), LPARAM(0)).is_ok()
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            if let Some(s) = SINK.get() {
                s(wp.0 as i32);
            }
            LRESULT(0)
        }
        WM_SHOW => {
            if let Some(s) = SINK.get() {
                s(SHOW);
            }
            LRESULT(0)
        }
        WM_SET => {
            set(hwnd, wp.0 != 0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
