//! Screen colour picker. No overlay over the desktop (that would tint what we read): low-level mouse and
//! keyboard hooks swallow the click / keys while picking, and a small layered "bubble" window follows the cursor
//! with a zoomed view of the pixels and the hex value. Everything runs on the UI thread (hooks are called from
//! its message loop, which winit pumps).
//!
//! Click / Enter / Space = pick, Esc / right-click = cancel, arrows nudge the cursor 1 px (Shift: 10 px),
//! wheel = zoom, M = drop a ruler anchor (the bubble then shows width / height / distance to it; M again clears).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::*;

const PAD: i32 = 10; // shadow margin
const PW: i32 = 148; // panel
const PH: i32 = 200;
const BW: i32 = PW + PAD * 2;
const BH: i32 = PH + PAD * 2;
const GRID: i32 = 132;
const MAXN: i32 = 33;
const ZOOMS: [i32; 6] = [7, 9, 11, 15, 21, 33];
const WM_END: u32 = WM_APP + 7;
const MARK: i32 = 23; // anchor marker window
const VK_M: u16 = 0x4D;

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// colour under the cursor right now, 0x00RRGGBB
static LIVE: AtomicU32 = AtomicU32::new(0);
/// copy the hex to the clipboard on pick
pub static COPY_ON_PICK: AtomicBool = AtomicBool::new(true);
/// finished picks: Some(rgb) or None (cancelled)
static RESULTS: Mutex<Vec<Option<[u8; 3]>>> = Mutex::new(Vec::new());
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

struct St {
    bubble: HWND,
    mhook: HHOOK,
    khook: HHOOK,
    zoom: usize,
    cap_dc: HDC,
    cap_bmp: HBITMAP,
    cap_bits: *mut u32,
    bub_dc: HDC,
    bub_bmp: HBITMAP,
    bub_bits: *mut u32,
    font: HFONT,
    picked: Option<[u8; 3]>,
    ending: bool,
    anchor: Option<POINT>,
    mark: HWND,
}

thread_local! {
    static ST: RefCell<Option<St>> = const { RefCell::new(None) };
}

pub fn set_wake(f: Box<dyn Fn() + Send + Sync>) {
    let _ = WAKE.set(f);
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn live() -> [u8; 3] {
    let v = LIVE.load(Ordering::Relaxed);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

pub fn take_results() -> Vec<Option<[u8; 3]>> {
    std::mem::take(&mut *RESULTS.lock().unwrap())
}

fn wake() {
    if let Some(f) = WAKE.get() {
        f();
    }
}

fn dib(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u32)> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let b = unsafe { CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    Some((b, bits as *mut u32))
}

/// Start picking (UI thread only). No-op if already picking.
pub fn start() {
    if active() {
        return;
    }
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        static REG: std::sync::Once = std::sync::Once::new();
        REG.call_once(|| {
            let wc = WNDCLASSW { lpfnWndProc: Some(bubble_proc), hInstance: hinst.into(), lpszClassName: w!("KainzToolsPicker"), ..Default::default() };
            RegisterClassW(&wc);
        });
        let Ok(bubble) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("KainzToolsPicker"),
            w!(""),
            WS_POPUP,
            0,
            0,
            BW,
            BH,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return;
        };
        let screen = GetDC(None);
        let cap_dc = CreateCompatibleDC(Some(screen));
        let bub_dc = CreateCompatibleDC(Some(screen));
        ReleaseDC(None, screen);
        let (Some((cap_bmp, cap_bits)), Some((bub_bmp, bub_bits))) = (dib(cap_dc, MAXN, MAXN), dib(bub_dc, BW, BH)) else {
            let _ = DestroyWindow(bubble);
            return;
        };
        SelectObject(cap_dc, cap_bmp.into());
        SelectObject(bub_dc, bub_bmp.into());
        let font = CreateFontW(-14, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, (DEFAULT_PITCH.0 as u32).into(), w!("Segoe UI"));
        let mhook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(hinst.into()), 0).unwrap_or_default();
        let khook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), Some(hinst.into()), 0).unwrap_or_default();
        ACTIVE.store(true, Ordering::Relaxed);
        ST.with(|s| {
            *s.borrow_mut() = Some(St { bubble, mhook, khook, zoom: 2, cap_dc, cap_bmp, cap_bits, bub_dc, bub_bmp, bub_bits, font, picked: None, ending: false, anchor: None, mark: HWND::default() });
        });
        update();
        let _ = ShowWindow(bubble, SW_SHOWNOACTIVATE);
        SetTimer(Some(bubble), 1, 16, None);
    }
}

/// Cancel from the app (e.g. the window closes).
pub fn cancel() {
    finish(false);
}

fn finish(pick: bool) {
    ST.with(|s| {
        let mut g = s.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        if st.ending {
            return;
        }
        st.ending = true;
        if pick {
            st.picked = Some(live());
        }
        unsafe {
            let _ = PostMessageW(Some(st.bubble), WM_END, WPARAM(0), LPARAM(0));
        }
    });
}

fn teardown() {
    let st = ST.with(|s| s.borrow_mut().take());
    let Some(st) = st else { return };
    unsafe {
        let _ = UnhookWindowsHookEx(st.mhook);
        let _ = UnhookWindowsHookEx(st.khook);
        let _ = KillTimer(Some(st.bubble), 1);
        let _ = DestroyWindow(st.bubble);
        if !st.mark.is_invalid() {
            let _ = DestroyWindow(st.mark);
        }
        let _ = DeleteDC(st.cap_dc);
        let _ = DeleteDC(st.bub_dc);
        let _ = DeleteObject(st.cap_bmp.into());
        let _ = DeleteObject(st.bub_bmp.into());
        let _ = DeleteObject(st.font.into());
    }
    if let Some(c) = st.picked {
        if COPY_ON_PICK.load(Ordering::Relaxed) {
            super::copy(&format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]));
        }
    }
    RESULTS.lock().unwrap().push(st.picked);
    ACTIVE.store(false, Ordering::Relaxed);
    wake();
}

/// Read the pixels around the cursor, redraw the bubble, move it next to the cursor.
fn update() {
    ST.with(|s| {
        let g = s.borrow();
        let Some(st) = g.as_ref() else { return };
        if st.ending {
            return;
        }
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let n = ZOOMS[st.zoom];
            let screen = GetDC(None);
            // clear first: off-screen areas stay black
            std::ptr::write_bytes(st.cap_bits, 0, (MAXN * MAXN) as usize);
            let _ = BitBlt(st.cap_dc, 0, 0, n, n, Some(screen), pt.x - n / 2, pt.y - n / 2, SRCCOPY);
            let _ = GdiFlush();
            let cap = std::slice::from_raw_parts(st.cap_bits, (MAXN * MAXN) as usize);
            let px = |x: i32, y: i32| cap[(y * MAXN + x) as usize] & 0xFFFFFF;
            let c = px(n / 2, n / 2);
            LIVE.store(c, Ordering::Relaxed);

            // ---- bubble pixels (opaque BGRA first; alpha mask applied after GDI text)
            let buf = std::slice::from_raw_parts_mut(st.bub_bits, (BW * BH) as usize);
            let bg = 0x2B2B2Bu32;
            buf.fill(bg);
            let cell = (GRID / n).max(3);
            let gw = cell * n;
            let ox = PAD + (PW - gw) / 2;
            let oy = PAD + 8 + (GRID - gw) / 2;
            for j in 0..n {
                for i in 0..n {
                    let col = px(i, j);
                    for yy in 0..cell {
                        let row = ((oy + j * cell + yy) * BW) as usize;
                        for xx in 0..cell {
                            let edge = cell >= 7 && (xx == 0 || yy == 0);
                            let v = if edge { shade(col, 0.82) } else { col };
                            buf[row + (ox + i * cell + xx) as usize] = v;
                        }
                    }
                }
            }
            // centre cell: black + white double outline
            let cx = ox + (n / 2) * cell;
            let cy = oy + (n / 2) * cell;
            outline(buf, cx - 2, cy - 2, cell + 4, cell + 4, 0x000000);
            outline(buf, cx - 1, cy - 1, cell + 2, cell + 2, 0xFFFFFF);
            // swatch + hex
            let sy = PAD + PH - 54;
            for y in 0..18 {
                for x in 0..18 {
                    let border = x == 0 || y == 0 || x == 17 || y == 17;
                    buf[((sy + y) * BW + PAD + 12 + x) as usize] = if border { 0x5A5A5A } else { c };
                }
            }
            let hex = format!("#{:02X}{:02X}{:02X}", (c >> 16) & 255, (c >> 8) & 255, c & 255);
            let txt: Vec<u16> = hex.encode_utf16().collect();
            SelectObject(st.bub_dc, st.font.into());
            SetBkMode(st.bub_dc, TRANSPARENT);
            SetTextColor(st.bub_dc, COLORREF(0xFFFFFF));
            let _ = TextOutW(st.bub_dc, PAD + 38, sy - 1, &txt);
            let zoom_txt: Vec<u16> = format!("{n}\u{00D7}").encode_utf16().collect();
            SetTextColor(st.bub_dc, COLORREF(0x9A9A9A));
            let _ = TextOutW(st.bub_dc, PAD + PW - 34, sy - 1, &zoom_txt);
            // ruler row
            let (rtxt, rcol) = match st.anchor {
                Some(a) => {
                    let (dx, dy) = ((pt.x - a.x).abs() + 1, (pt.y - a.y).abs() + 1);
                    let d = (((pt.x - a.x) as f32).powi(2) + ((pt.y - a.y) as f32).powi(2)).sqrt();
                    (format!("{dx} \u{00D7} {dy}  \u{00B7}  {d:.0} px"), COLORREF(0xFFCD60)) // BGR: #60CDFF
                }
                None => ("M  measure".to_string(), COLORREF(0x8A8A8A)),
            };
            for x in 12..PW - 12 {
                buf[((PAD + PH - 30) * BW + PAD + x) as usize] = 0x3A3A3A;
            }
            let rt: Vec<u16> = rtxt.encode_utf16().collect();
            SetTextColor(st.bub_dc, rcol);
            let _ = TextOutW(st.bub_dc, PAD + 12, PAD + PH - 25, &rt);
            let _ = GdiFlush();
            // alpha: rounded panel + soft shadow, premultiplied
            for y in 0..BH {
                for x in 0..BW {
                    let i = (y * BW + x) as usize;
                    let d = rr_dist(x as f32 + 0.5, y as f32 + 0.5, PAD as f32, PAD as f32, (PAD + PW) as f32, (PAD + PH) as f32, 10.0);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    let border = (1.0 - (d + 1.0).abs()).clamp(0.0, 1.0) * cov;
                    let shadow = if d > 0.0 { (1.0 - d / PAD as f32).clamp(0.0, 1.0).powi(2) * 0.45 } else { 0.0 };
                    let mut col = buf[i] & 0xFFFFFF;
                    if border > 0.0 {
                        col = mix(col, 0x4A4A4A, border);
                    }
                    let a = cov + shadow * (1.0 - cov);
                    let r = (((col >> 16) & 255) as f32 * cov) as u32;
                    let g2 = (((col >> 8) & 255) as f32 * cov) as u32;
                    let b = ((col & 255) as f32 * cov) as u32;
                    buf[i] = ((a * 255.0) as u32) << 24 | r << 16 | g2 << 8 | b;
                }
            }
            // position: below-right of the cursor, flipped at the monitor's edges
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            let m: RECT = mi.rcMonitor;
            let mut x = pt.x + 18;
            let mut y = pt.y + 18;
            if x + BW > m.right {
                x = pt.x - 18 - BW;
            }
            if y + BH > m.bottom {
                y = pt.y - 18 - BH;
            }
            let dst = POINT { x, y };
            let size = SIZE { cx: BW, cy: BH };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(st.bubble, Some(screen), Some(&dst), Some(&size), Some(st.bub_dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(None, screen);
        }
    });
    wake();
}

fn shade(c: u32, f: f32) -> u32 {
    let r = (((c >> 16) & 255) as f32 * f) as u32;
    let g = (((c >> 8) & 255) as f32 * f) as u32;
    let b = ((c & 255) as f32 * f) as u32;
    r << 16 | g << 8 | b
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let x = ((a >> s) & 255) as f32;
        let y = ((b >> s) & 255) as f32;
        ((x + (y - x) * t) as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

fn outline(buf: &mut [u32], x: i32, y: i32, w: i32, h: i32, c: u32) {
    for i in 0..w {
        for yy in [y, y + h - 1] {
            if (0..BH).contains(&yy) && (0..BW).contains(&(x + i)) {
                buf[(yy * BW + x + i) as usize] = c;
            }
        }
    }
    for j in 0..h {
        for xx in [x, x + w - 1] {
            if (0..BH).contains(&(y + j)) && (0..BW).contains(&xx) {
                buf[((y + j) * BW + xx) as usize] = c;
            }
        }
    }
}

/// Signed distance to a rounded rectangle (negative inside).
fn rr_dist(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let cx = (x0 + x1) / 2.0;
    let cy = (y0 + y1) / 2.0;
    let hx = (x1 - x0) / 2.0 - r;
    let hy = (y1 - y0) / 2.0 - r;
    let qx = (px - cx).abs() - hx;
    let qy = (py - cy).abs() - hy;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// M: drop the ruler anchor at the cursor (or clear it). A small crosshair window marks the spot.
fn toggle_anchor() {
    ST.with(|s| {
        let mut g = s.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        unsafe {
            if st.anchor.take().is_some() {
                let _ = ShowWindow(st.mark, SW_HIDE);
                return;
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            st.anchor = Some(pt);
            if st.mark.is_invalid() {
                let Ok(hinst) = GetModuleHandleW(None) else { return };
                st.mark = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("KainzToolsPicker"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    MARK,
                    MARK,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                )
                .unwrap_or_default();
            }
            // crosshair: accent arms with a dark outline, open centre so the anchor pixel stays visible
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            if let Some((bmp, bits)) = dib(dc, MARK, MARK) {
                let old = SelectObject(dc, bmp.into());
                let buf = std::slice::from_raw_parts_mut(bits, (MARK * MARK) as usize);
                let c = MARK / 2;
                for y in 0..MARK {
                    for x in 0..MARK {
                        let (ax, ay) = ((x - c).abs(), (y - c).abs());
                        let arm = (ax == 0 && ay >= 3) || (ay == 0 && ax >= 3);
                        let edge = !arm && ((ax <= 1 && ay >= 2) || (ay <= 1 && ax >= 2));
                        buf[(y * MARK + x) as usize] = if arm { 0xFF60CDFF } else if edge { 0xC0000000 } else { 0 };
                    }
                }
                let dst = POINT { x: pt.x - c, y: pt.y - c };
                let size = SIZE { cx: MARK, cy: MARK };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let _ = UpdateLayeredWindow(st.mark, Some(screen), Some(&dst), Some(&size), Some(dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                SelectObject(dc, old);
                let _ = DeleteObject(bmp.into());
            }
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            let _ = ShowWindow(st.mark, SW_SHOWNOACTIVATE);
        }
    });
    update();
}

fn zoom(delta: i16) {
    ST.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            if delta > 0 && st.zoom > 0 {
                st.zoom -= 1;
            } else if delta < 0 && st.zoom + 1 < ZOOMS.len() {
                st.zoom += 1;
            }
        }
    });
    update();
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && active() {
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        match wp.0 as u32 {
            WM_LBUTTONDOWN => {
                finish(true);
                return LRESULT(1);
            }
            WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                finish(false);
                return LRESULT(1);
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => return LRESULT(1),
            WM_MOUSEWHEEL => {
                zoom((m.mouseData >> 16) as i16);
                return LRESULT(1);
            }
            _ => {}
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

unsafe extern "system" fn key_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && active() {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let vk = k.vkCode as u16;
        let handled = [VK_ESCAPE.0, VK_RETURN.0, VK_SPACE.0, VK_LEFT.0, VK_RIGHT.0, VK_UP.0, VK_DOWN.0, VK_M].contains(&vk);
        if handled {
            if down {
                if vk == VK_M {
                    // ignore auto-repeat: only the first press toggles
                    if k.flags.0 & 0x80 == 0 && !M_HELD.swap(true, Ordering::Relaxed) {
                        toggle_anchor();
                    }
                } else if vk == VK_ESCAPE.0 {
                    finish(false);
                } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                    finish(true);
                } else {
                    let step = if GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 { 10 } else { 1 };
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    match vk {
                        v if v == VK_LEFT.0 => pt.x -= step,
                        v if v == VK_RIGHT.0 => pt.x += step,
                        v if v == VK_UP.0 => pt.y -= step,
                        _ => pt.y += step,
                    }
                    let _ = SetCursorPos(pt.x, pt.y);
                    update();
                }
            }
            if !down && vk == VK_M {
                M_HELD.store(false, Ordering::Relaxed);
            }
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

static M_HELD: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn bubble_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            update();
            LRESULT(0)
        }
        WM_END => {
            teardown();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
