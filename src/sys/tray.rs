//! The notification-area (tray) icon. A thread owns a hidden tool window that receives the icon's clicks: left
//! click opens KainzTools, right click shows a small menu (open, pick a color, ruler, quit). Explorer restarts are
//! handled (TaskbarCreated re-adds the icon), and the menu follows the Windows light/dark setting.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Menu commands, handed to the sink.
pub const OPEN: u32 = 1;
pub const PICK: u32 = 2;
pub const RULER: u32 = 3;
pub const QUIT: u32 = 4;
/// stop the alarm that's ringing (only in the menu while one rings)
pub const STOP_ALARM: u32 = 5;

const WM_TRAY: u32 = WM_APP + 10;
const WM_SET: u32 = WM_APP + 11;
const WM_HINT: u32 = WM_APP + 12;
const ID: u32 = 1;
/// NIN_SELECT | NINF_KEY (Enter/Space on the icon); not exported by the windows crate
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

static SINK: OnceLock<Box<dyn Fn(u32) + Send + Sync>> = OnceLock::new();
static HOST: AtomicIsize = AtomicIsize::new(0);
static SHOWN: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
static RINGING: AtomicBool = AtomicBool::new(false);
/// the next note to show (alarm / reminder), title + text
static NOTE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

/// An alarm is ringing: the menu gets "Stop the alarm" on top.
pub fn set_ringing(on: bool) {
    RINGING.store(on, Ordering::Relaxed);
}

/// A notification from the tray icon (an alarm went off). Clicking it opens KainzTools.
pub fn note(title: &str, text: &str) {
    *NOTE.lock().unwrap() = Some((title.to_string(), text.to_string()));
    if let Some(h) = host() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_HINT, WPARAM(1), LPARAM(0));
        }
    }
}

/// Is the icon in the tray right now?
pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

pub fn start(sink: Box<dyn Fn(u32) + Send + Sync>, enabled: bool) {
    let _ = SINK.set(sink);
    WANTED.store(enabled, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("tray".into())
        .spawn(move || unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else { return };
            dark_menus();
            let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: w!("KainzToolsTray"), ..Default::default() };
            RegisterClassW(&wc);
            // a real (never shown) top-level window, not message-only: those miss the TaskbarCreated broadcast and
            // can't own a popup menu
            let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("KainzToolsTray"), w!("KainzTools tray"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None) else {
                return;
            };
            HOST.store(hwnd.0 as isize, Ordering::Relaxed);
            if enabled {
                add(hwnd);
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

fn host() -> Option<HWND> {
    let h = HOST.load(Ordering::Relaxed);
    (h != 0).then(|| HWND(h as *mut _))
}

/// Settings toggle: add or remove the icon.
pub fn set_enabled(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
    if let Some(h) = host() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_SET, WPARAM(on as usize), LPARAM(0));
        }
    }
}

/// One-time note after the first close-to-tray, so the app doesn't seem to vanish.
pub fn hint() {
    if let Some(h) = host() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_HINT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Take the icon away before the process ends (otherwise a dead icon lingers until the mouse passes over it).
pub fn shutdown() {
    if let Some(h) = host() {
        unsafe {
            let _ = SendMessageTimeoutW(h, WM_SET, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        }
    }
}

fn wide<const N: usize>(s: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (i, c) in s.encode_utf16().take(N - 1).enumerate() {
        out[i] = c;
    }
    out
}

unsafe fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: ID, ..Default::default() }
}

unsafe fn icon() -> HICON {
    static ICON: AtomicIsize = AtomicIsize::new(0);
    let cached = ICON.load(Ordering::Relaxed);
    if cached != 0 {
        return HICON(cached as *mut _);
    }
    let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
    let hinst = GetModuleHandleW(None).ok();
    // the exe's own icon (build.rs links assets/app.ico as resource 1), at the tray's size
    let h = LoadImageW(hinst.map(Into::into), PCWSTR(1 as *const u16), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
        .map(|h| HICON(h.0))
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default();
    ICON.store(h.0 as isize, Ordering::Relaxed);
    h
}

unsafe fn add(hwnd: HWND) {
    let mut d = data(hwnd);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = icon();
    d.szTip = wide("KainzTools");
    let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    if Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        SHOWN.store(true, Ordering::Relaxed);
    }
}

unsafe fn remove(hwnd: HWND) {
    let d = data(hwnd);
    let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    SHOWN.store(false, Ordering::Relaxed);
}

unsafe fn balloon(hwnd: HWND, alarm: bool) {
    if !SHOWN.load(Ordering::Relaxed) {
        return;
    }
    let mut d = data(hwnd);
    d.uFlags = NIF_INFO;
    match NOTE.lock().unwrap().take().filter(|_| alarm) {
        Some((title, text)) => {
            d.szInfoTitle = wide(&title);
            d.szInfo = wide(&text);
        }
        None if alarm => return,
        None => {
            d.szInfoTitle = wide("KainzTools is still running");
            d.szInfo = wide("Hotkeys and timers keep working. Click the tray icon to open it, right-click to quit.");
        }
    }
    // our own sound is already playing; quiet hours (Focus assist) are respected for the first-close note only
    d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND | if alarm { NOTIFY_ICON_INFOTIP_FLAGS(0) } else { NIIF_RESPECT_QUIET_TIME };
    d.hBalloonIcon = icon();
    let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
}

/// Popup menus follow the Windows app theme (uxtheme's SetPreferredAppMode(AllowDark), ordinal 135: undocumented
/// but what Explorer, Terminal and Notepad++ use). Missing on old builds: menus just stay light.
unsafe fn dark_menus() {
    let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else { return };
    if let Some(f) = GetProcAddress(ux, PCSTR(135 as *const u8)) {
        let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
        set(1);
    }
    if let Some(f) = GetProcAddress(ux, PCSTR(136 as *const u8)) {
        let flush: unsafe extern "system" fn() = std::mem::transmute(f);
        flush();
    }
}

unsafe fn menu(hwnd: HWND, x: i32, y: i32) {
    let Ok(m) = CreatePopupMenu() else { return };
    let item = |id: u32, text: PCWSTR| {
        let _ = AppendMenuW(m, MF_STRING, id as usize, text);
    };
    if RINGING.load(Ordering::Relaxed) {
        item(STOP_ALARM, w!("Stop the alarm"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    }
    item(OPEN, w!("Open KainzTools"));
    let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    item(PICK, w!("Pick a color\tCtrl+Alt+C"));
    item(RULER, w!("Measure the screen\tCtrl+Alt+R"));
    let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    item(QUIT, w!("Quit"));
    let _ = SetMenuDefaultItem(m, OPEN, 0);
    // the documented dance: be foreground so the menu closes when you click elsewhere, then nudge the window
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RIGHTALIGN, x, y, None, hwnd, None);
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(m);
    if cmd.0 > 0 {
        send(cmd.0 as u32);
    }
}

fn send(cmd: u32) {
    if let Some(s) = SINK.get() {
        s(cmd);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            // NOTIFYICON_VERSION_4: the event is in LOWORD(lParam), the anchor point in wParam
            let ev = (lp.0 & 0xFFFF) as u32;
            let (x, y) = ((wp.0 & 0xFFFF) as i16 as i32, ((wp.0 >> 16) & 0xFFFF) as i16 as i32);
            match ev {
                NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => send(OPEN),
                WM_CONTEXTMENU => {
                    let mut pt = POINT { x, y };
                    if x == 0 && y == 0 {
                        let _ = GetCursorPos(&mut pt);
                    }
                    menu(hwnd, pt.x, pt.y);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_SET => {
            if wp.0 != 0 {
                add(hwnd);
            } else {
                remove(hwnd);
            }
            LRESULT(0)
        }
        WM_HINT => {
            balloon(hwnd, wp.0 == 1);
            LRESULT(0)
        }
        WM_COMMAND => {
            // lets a test (or another tool) run a menu command without opening the menu
            send((wp.0 & 0xFFFF) as u32);
            LRESULT(0)
        }
        _ if Some(&msg) == TASKBAR_CREATED.get() => {
            if WANTED.load(Ordering::Relaxed) {
                add(hwnd);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
