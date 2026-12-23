//! Small Windows helpers: clipboard, sound, window flashing, randomness, file hashing, data folder, hotkeys.

pub mod alarm;
pub mod hotkeys;
pub mod otp;
pub mod tray;
pub mod jobs;
pub mod picker;
pub mod reg;
pub mod sounds;

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HANDLE, HWND};

pub fn windir() -> String {
    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn from_wide(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// Tests that point KT_DATA somewhere take this first (the variable is process-wide; tests run in parallel).
#[cfg(test)]
pub static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// %LOCALAPPDATA%\KainzTools (KT_DATA overrides it for tests).
pub fn data_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("KT_DATA") {
        return d.into();
    }
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("KainzTools")
}

/// Wall-clock milliseconds since 1970. Timers and the stopwatch store absolute times, so they keep running
/// across a restart of the app.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

// ---------------------------------------------------------------- main window

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_main_hwnd(h: HWND) {
    MAIN_HWND.store(h.0 as isize, Ordering::Relaxed);
}

fn main_hwnd() -> Option<HWND> {
    let v = MAIN_HWND.load(Ordering::Relaxed);
    (v != 0).then(|| HWND(v as *mut _))
}

static SHOW_REQ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Running under Wine or Proton (Linux, macOS). Wine reports 96 DPI whatever the screen is, so the UI comes up
/// tiny on a HiDPI screen unless we scale it ourselves.
pub fn under_wine() -> bool {
    static W: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *W.get_or_init(|| unsafe {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        match GetModuleHandleW(windows::core::w!("ntdll.dll")) {
            Ok(h) => GetProcAddress(h, windows::core::s!("wine_get_version")).is_some(),
            Err(_) => false,
        }
    })
}

/// The UI zoom "Auto" means: 1 on Windows (it scales for DPI itself); under Wine at 96 DPI, a guess from the
/// screen's height (4K and 2880x1920 laptops at 2x, 1600p at 1.5x).
pub fn auto_zoom() -> f32 {
    if !under_wine() {
        return 1.0;
    }
    let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() };
    if dpi != 96 {
        return 1.0;
    }
    let h = unsafe { windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN) };
    if h >= 1900 {
        2.0
    } else if h >= 1550 {
        1.5
    } else {
        1.0
    }
}

/// Ask the window loop to bring the main window up (from an overlay's right-click).
pub fn request_show() {
    SHOW_REQ.store(true, Ordering::Relaxed);
}

pub fn take_show_request() -> bool {
    SHOW_REQ.swap(false, Ordering::Relaxed)
}

pub fn force_foreground() {
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    if let Some(h) = main_hwnd() {
        unsafe {
            let _ = SetForegroundWindow(h);
        }
    }
}

/// Flash the taskbar button until the window is focused (timer finished).
/// Opens Windows' voice typing (Win+H); it types into whatever has the focus.
pub fn voice_typing() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN};
    let key = |k: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    let h = VIRTUAL_KEY(b'H' as u16);
    let seq = [key(VK_LWIN, false), key(h, false), key(h, true), key(VK_LWIN, true)];
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn flash() {
    use windows::Win32::UI::WindowsAndMessaging::{FlashWindowEx, FLASHWINFO, FLASHW_ALL, FLASHW_TIMERNOFG};
    if let Some(h) = main_hwnd() {
        let fi = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd: h, dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG, uCount: 0, dwTimeout: 0 };
        unsafe {
            let _ = FlashWindowEx(&fi);
        }
    }
}

// ---------------------------------------------------------------- clipboard

/// Plain text to the clipboard (Win32 directly, so it also works while the window is minimised).
pub fn copy(text: &str) -> bool {
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    let w = wide(text);
    let bytes: Vec<u8> = w.iter().flat_map(|c| c.to_le_bytes()).collect();
    set_clipboard(CF_UNICODETEXT.0 as u32, &bytes)
}

/// Put an RGBA image on the clipboard (CF_DIB, 32-bit bottom-up), pastes into Discord, Paint, Photoshop.
pub fn copy_image(w: usize, h: usize, rgba: &[u8]) -> bool {
    use windows::Win32::System::Ole::CF_DIB;
    let mut d = Vec::with_capacity(40 + w * h * 4);
    for v in [40u32, w as u32, h as u32] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    d.extend_from_slice(&1u16.to_le_bytes()); // planes
    d.extend_from_slice(&32u16.to_le_bytes()); // bpp
    for v in [0u32, (w * h * 4) as u32, 2835, 2835, 0, 0] {
        d.extend_from_slice(&v.to_le_bytes()); // BI_RGB, size, 72 dpi, palette
    }
    for y in (0..h).rev() {
        for x in 0..w {
            let i = (y * w + x) * 4;
            d.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], 255]);
        }
    }
    set_clipboard(CF_DIB.0 as u32, &d)
}

/// Files to the clipboard (CF_HDROP), so Explorer, Discord and the like paste them.
pub fn copy_files(paths: &[String]) -> bool {
    use windows::Win32::System::Ole::CF_HDROP;
    // DROPFILES: offset of the list, a point, fNC, fWide; then the UTF-16 paths, each null-terminated, plus one more null
    let mut d = Vec::new();
    for v in [20u32, 0, 0, 0, 1] {
        d.extend_from_slice(&v.to_le_bytes());
    }
    for p in paths {
        for u in p.encode_utf16().chain(std::iter::once(0)) {
            d.extend_from_slice(&u.to_le_bytes());
        }
    }
    d.extend_from_slice(&[0, 0]);
    set_clipboard(CF_HDROP.0 as u32, &d)
}

/// Copy text that shouldn't be remembered (2FA codes, setup links): Windows' clipboard history (Win+V), the cloud
/// clipboard and clipboard managers, our own Clipboard page included, skip it.
pub fn copy_private(text: &str) -> bool {
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    let w = wide(text);
    let bytes: Vec<u8> = w.iter().flat_map(|c| c.to_le_bytes()).collect();
    let fmt = |name: windows::core::PCWSTR| unsafe { RegisterClipboardFormatW(name) };
    let no = 0u32.to_le_bytes().to_vec();
    set_clipboard_many(&[
        (CF_UNICODETEXT.0 as u32, bytes),
        (fmt(windows::core::w!("ExcludeClipboardContentFromMonitorProcessing")), vec![0]),
        (fmt(windows::core::w!("CanIncludeInClipboardHistory")), no.clone()),
        (fmt(windows::core::w!("CanUploadToCloudClipboard")), no),
    ])
}

fn set_clipboard(format: u32, bytes: &[u8]) -> bool {
    set_clipboard_many(&[(format, bytes.to_vec())])
}

fn set_clipboard_many(items: &[(u32, Vec<u8>)]) -> bool {
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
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
            return false;
        }
        let _ = EmptyClipboard();
        let mut ok = true;
        for (format, bytes) in items {
            if *format == 0 {
                continue;
            }
            ok &= (|| {
                let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).ok()?;
                let p = GlobalLock(h) as *mut u8;
                if p.is_null() {
                    return None;
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
                let _ = GlobalUnlock(h);
                SetClipboardData(*format, Some(HANDLE(h.0))).ok()
            })()
            .is_some();
        }
        let _ = CloseClipboard();
        ok
    }
}

// ---------------------------------------------------------------- sound

/// Stop whatever sound is playing (sounds.rs).
pub fn stop_sound() {
    sounds::stop();
}

// ---------------------------------------------------------------- randomness + hashing

/// Cryptographic random bytes (BCryptGenRandom).
pub fn random_bytes(n: usize) -> Vec<u8> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut b = vec![0u8; n];
    unsafe {
        let _ = BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    }
    b
}

/// Uniform random number below `n` (rejection sampling, no modulo bias).
pub fn random_below(n: u32) -> u32 {
    if n <= 1 {
        return 0;
    }
    let zone = u32::MAX - (u32::MAX % n);
    loop {
        let b = random_bytes(4);
        let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if v < zone {
            return v % n;
        }
    }
}

pub const HASHES: [&str; 4] = ["MD5", "SHA-1", "SHA-256", "SHA-512"];

/// MD5, SHA-1, SHA-256 and SHA-512 of a file in one read pass (Windows CNG). `progress` gets 0..1000.
pub fn hash_file(path: &std::path::Path, progress: &std::sync::atomic::AtomicU32, cancel: &std::sync::atomic::AtomicBool) -> Result<[String; 4], String> {
    use std::io::Read;
    use windows::Win32::Security::Cryptography::*;
    let ids = [BCRYPT_MD5_ALGORITHM, BCRYPT_SHA1_ALGORITHM, BCRYPT_SHA256_ALGORITHM, BCRYPT_SHA512_ALGORITHM];
    let lens = [16usize, 20, 32, 64];
    let total = std::fs::metadata(path).map_err(|e| e.to_string())?.len().max(1);
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    unsafe {
        let mut algs = Vec::new();
        let mut hs = Vec::new();
        for id in ids {
            let mut a = BCRYPT_ALG_HANDLE::default();
            if BCryptOpenAlgorithmProvider(&mut a, id, None, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).is_err() {
                return Err("Windows crypto provider unavailable".into());
            }
            let mut h = BCRYPT_HASH_HANDLE::default();
            if BCryptCreateHash(a, &mut h, None, None, 0).is_err() {
                return Err("couldn't create hash".into());
            }
            algs.push(a);
            hs.push(h);
        }
        let mut buf = vec![0u8; 1 << 20];
        let mut done = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let n = f.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            for h in &hs {
                let _ = BCryptHashData(*h, &buf[..n], 0);
            }
            done += n as u64;
            progress.store((done * 1000 / total) as u32, Ordering::Relaxed);
        }
        let mut out: [String; 4] = Default::default();
        for i in 0..4 {
            let mut d = vec![0u8; lens[i]];
            let _ = BCryptFinishHash(hs[i], &mut d, 0);
            out[i] = d.iter().map(|b| format!("{b:02x}")).collect();
            let _ = BCryptDestroyHash(hs[i]);
            let _ = BCryptCloseAlgorithmProvider(algs[i], 0);
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------- files

/// Explorer with the file selected.
pub fn reveal(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
}

/// Where `ffmpeg.exe` / `ffprobe.exe` is: C:\ffmpeg\bin, winget's links and package folders, then PATH.
pub fn find_ffmpeg(name: &str) -> Option<String> {
    let exe = format!("{name}.exe");
    let mut c = vec![std::path::PathBuf::from("C:\\ffmpeg\\bin").join(&exe)];
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        let wg = std::path::PathBuf::from(l).join("Microsoft").join("WinGet");
        c.push(wg.join("Links").join(&exe));
        // winget's Gyan.FFmpeg packages unpack to Packages\Gyan.FFmpeg*\ffmpeg-<ver>\bin
        for pkg in std::fs::read_dir(wg.join("Packages")).into_iter().flatten().flatten() {
            if pkg.file_name().to_string_lossy().to_lowercase().starts_with("gyan.ffmpeg") {
                for sub in std::fs::read_dir(pkg.path()).into_iter().flatten().flatten() {
                    c.push(sub.path().join("bin").join(&exe));
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        c.extend(std::env::split_paths(&path).map(|d| d.join(&exe)));
    }
    c.into_iter().find(|p| p.is_file()).map(|p| p.to_string_lossy().to_string())
}

pub fn ffmpeg() -> String {
    find_ffmpeg("ffmpeg").unwrap_or_else(|| "ffmpeg".into())
}

pub fn ffprobe() -> String {
    find_ffmpeg("ffprobe").unwrap_or_else(|| "ffprobe".into())
}

/// `dir\stem.ext`, or `stem (2).ext` ... if that's taken.
pub fn unique_path(dir: &std::path::Path, stem: &str, ext: &str) -> std::path::PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut i = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({i}).{ext}"));
        i += 1;
    }
    p
}

pub fn human_size(b: u64) -> String {
    let f = b as f64;
    if b < 1024 {
        format!("{b} B")
    } else if f < 1024.0 * 1024.0 {
        format!("{:.1} KB", f / 1024.0)
    } else if f < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", f / 1048576.0)
    } else if f < 1024.0 * 1073741824.0 {
        format!("{:.2} GB", f / 1073741824.0)
    } else {
        format!("{:.2} TB", f / 1099511627776.0)
    }
}
pub mod clipwatch;
pub mod diskscan;
pub mod monitor;
pub mod pdh;
pub mod image;
pub mod everything;
pub mod input;
pub mod ruler;
pub mod shell;
pub mod net;
pub mod speedtest;
pub mod fileindex;
pub mod calsync;
pub mod extras;
pub mod apps;
pub mod update;
