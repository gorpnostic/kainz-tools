//! Clipboard history capture. A thread owns a message-only window registered with AddClipboardFormatListener;
//! every WM_CLIPBOARDUPDATE reads the new text, image or file list and queues it for the Clipboard page.
//!
//! Privacy: content an app marks as not-for-history is skipped, the same way Windows' own Win+V history does it:
//! "ExcludeClipboardContentFromMonitorProcessing" (password managers), "CanIncludeInClipboardHistory" = 0 and
//! "Clipboard Viewer Ignore". Nothing is captured while paused.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_CLIPBOARDUPDATE: u32 = 0x031D;
/// images bigger than this many pixels are not kept (a 8K screenshot is 33 M)
const MAX_PIXELS: usize = 40_000_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    Text(String),
    Image { w: usize, h: usize, rgba: Vec<u8> },
    Files(Vec<String>),
}

pub struct Captured {
    pub clip: Clip,
    /// the app that put it there ("chrome", "Code"), when Windows says
    pub source: String,
    pub at_ms: i64,
}

static QUEUE: Mutex<Vec<Captured>> = Mutex::new(Vec::new());
static PAUSED: AtomicBool = AtomicBool::new(false);
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn set_paused(on: bool) {
    PAUSED.store(on, Ordering::Relaxed);
}

/// Everything captured since the last call, oldest first.
pub fn take() -> Vec<Captured> {
    std::mem::take(&mut *QUEUE.lock().unwrap())
}

pub fn start(wake: Box<dyn Fn() + Send + Sync>) {
    let _ = WAKE.set(wake);
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(|| unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else { return };
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: w!("KainzToolsClip"), ..Default::default() };
            RegisterClassW(&wc);
            let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("KainzToolsClip"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinst.into()), None) else {
                return;
            };
            if AddClipboardFormatListener(hwnd).is_err() {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if !PAUSED.load(Ordering::Relaxed) {
            if let Some(clip) = read(hwnd) {
                QUEUE.lock().unwrap().push(Captured { clip, source: owner_app(), at_ms: super::now_ms() });
                if let Some(f) = WAKE.get() {
                    f();
                }
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn fmt(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

fn available(f: u32) -> bool {
    f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok()
}

/// The bytes of one clipboard format (clipboard must be open).
unsafe fn bytes(f: u32) -> Option<Vec<u8>> {
    let h = GetClipboardData(f).ok()?;
    let g = HGLOBAL(h.0);
    let p = GlobalLock(g) as *const u8;
    if p.is_null() {
        return None;
    }
    let n = GlobalSize(g);
    let v = std::slice::from_raw_parts(p, n).to_vec();
    let _ = GlobalUnlock(g);
    Some(v)
}

unsafe fn read(hwnd: HWND) -> Option<Clip> {
    if available(fmt(w!("ExcludeClipboardContentFromMonitorProcessing"))) || available(fmt(w!("Clipboard Viewer Ignore"))) {
        return None;
    }
    let mut open = false;
    for _ in 0..10 {
        if OpenClipboard(Some(hwnd)).is_ok() {
            open = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if !open {
        return None;
    }
    let out = (|| {
        let can = fmt(w!("CanIncludeInClipboardHistory"));
        if available(can) {
            if let Some(b) = bytes(can) {
                if b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0 {
                    return None;
                }
            }
        }
        contents()
    })();
    let _ = CloseClipboard();
    out
}

/// What's on the clipboard right now, for paste buttons (no history rules: you asked for it).
pub fn read_now() -> Option<Clip> {
    unsafe {
        let mut open = false;
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                open = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if !open {
            return None;
        }
        let out = contents();
        let _ = CloseClipboard();
        out
    }
}

/// Files, else text, else a picture (the clipboard must be open).
unsafe fn contents() -> Option<Clip> {
    {
        if available(CF_HDROP.0 as u32) {
            let h = GetClipboardData(CF_HDROP.0 as u32).ok()?;
            let drop = HDROP(h.0);
            let n = DragQueryFileW(drop, u32::MAX, None);
            let mut files = Vec::new();
            for i in 0..n.min(500) {
                let len = DragQueryFileW(drop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(drop, i, Some(&mut buf));
                files.push(super::from_wide(&buf));
            }
            return (!files.is_empty()).then_some(Clip::Files(files));
        }
        if available(CF_UNICODETEXT.0 as u32) {
            let b = bytes(CF_UNICODETEXT.0 as u32)?;
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let s = super::from_wide(&u);
            return (!s.trim().is_empty()).then_some(Clip::Text(s));
        }
        if available(CF_DIB.0 as u32) {
            let b = bytes(CF_DIB.0 as u32)?;
            let (w, h, rgba) = dib_to_rgba(&b)?;
            return Some(Clip::Image { w, h, rgba });
        }
        None
    }
}

/// CF_DIB (BITMAPINFOHEADER + optional masks + pixels) to top-down RGBA. 24 and 32 bit only, which is what
/// screenshots, browsers and image editors put there.
pub fn dib_to_rgba(b: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let hsize = u32_at(0)? as usize;
    let w = u32_at(4)? as i32;
    let h = u32_at(8)? as i32;
    let bpp = u16::from_le_bytes([*b.get(14)?, *b.get(15)?]) as usize;
    let comp = u32_at(16)?;
    if w <= 0 || h == 0 || !(bpp == 24 || bpp == 32) || !(comp == 0 || comp == 3) {
        return None;
    }
    let (w, top_down, h) = (w as usize, h < 0, h.unsigned_abs() as usize);
    if w * h > MAX_PIXELS {
        return None;
    }
    // BI_BITFIELDS with the small header: three masks follow it
    let off = hsize + if comp == 3 && hsize == 40 { 12 } else { 0 };
    let stride = (w * bpp / 8).div_ceil(4) * 4;
    let px = b.get(off..off + stride * h)?;
    let mut out = vec![0u8; w * h * 4];
    let mut any_alpha = false;
    for y in 0..h {
        let src = &px[(if top_down { y } else { h - 1 - y }) * stride..];
        for x in 0..w {
            let s = &src[x * bpp / 8..];
            let d = &mut out[(y * w + x) * 4..(y * w + x) * 4 + 4];
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = if bpp == 32 { s[3] } else { 255 };
            any_alpha |= d[3] != 0;
        }
    }
    // most apps leave the alpha byte at 0 in a 32-bit DIB: that means opaque
    if !any_alpha {
        for a in out.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
    }
    Some((w, h, out))
}

/// The exe name (without .exe) of whoever owns the clipboard now.
fn owner_app() -> String {
    unsafe {
        let Ok(hwnd) = GetClipboardOwner() else { return String::new() };
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        exe_name(pid)
    }
}

/// pid -> exe name without ".exe", for every process, from one Toolhelp snapshot. Never opens a handle to another
/// process (games with anti-cheat, Apex included, must not be touched).
pub fn process_names() -> std::collections::HashMap<u32, String> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut map = std::collections::HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return map };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let name = super::from_wide(&e.szExeFile);
                let stem = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(&name).to_string();
                map.insert(e.th32ProcessID, stem);
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    map
}

pub fn exe_name(pid: u32) -> String {
    process_names().remove(&pid).unwrap_or_default()
}

#[allow(dead_code)]
fn _handle(_: HANDLE) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads whatever is on the clipboard now (never changes it) and prints only its kind and size.
    #[test]
    #[ignore]
    fn clip_read_live() {
        let c = unsafe { read(HWND::default()) };
        let what = match &c {
            Some(Clip::Text(t)) => format!("text, {} chars", t.chars().count()),
            Some(Clip::Image { w, h, .. }) => format!("image {w}x{h}"),
            Some(Clip::Files(f)) => format!("{} files", f.len()),
            None => "nothing readable (or marked private)".into(),
        };
        println!("clipboard: {what}, from {:?}", owner_app());
    }

    #[test]
    fn dib() {
        // 2 x 2, 24 bit, bottom-up: rows padded to 8 bytes
        let mut b = vec![0u8; 40];
        b[0] = 40;
        b[4] = 2;
        b[8] = 2;
        b[12] = 1;
        b[14] = 24;
        // bottom row: blue, green; top row: red, white
        b.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0]);
        b.extend_from_slice(&[0, 0, 255, 255, 255, 255, 0, 0]);
        let (w, h, px) = super::dib_to_rgba(&b).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&px[0..4], &[255, 0, 0, 255]);
        assert_eq!(&px[4..8], &[255, 255, 255, 255]);
        assert_eq!(&px[8..12], &[0, 0, 255, 255]);
        assert_eq!(&px[12..16], &[0, 255, 0, 255]);
    }
}
