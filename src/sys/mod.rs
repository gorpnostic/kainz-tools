//! Small Windows helpers: clipboard, sound, window flashing, randomness, file hashing, data folder, hotkeys.

pub mod alarm;
pub mod hotkeys;
pub mod otp;
pub mod tray;
pub mod jobs;
pub mod picker;
pub mod reg;

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::PCWSTR;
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

pub fn force_foreground() {
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    if let Some(h) = main_hwnd() {
        unsafe {
            let _ = SetForegroundWindow(h);
        }
    }
}

/// Flash the taskbar button until the window is focused (timer finished).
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

/// A soft bell arpeggio (E major, three bell partials each), rendered to a WAV in memory. `rounds` repeats.
fn chime_wav(volume: f32, rounds: usize) -> Vec<u8> {
    let sr = 44100usize;
    let notes = [659.25f32, 830.61, 987.77, 1318.5];
    let round_len = (sr as f32 * 1.35) as usize;
    let len = round_len * rounds + sr / 2;
    let mut buf = vec![0f32; len];
    for r in 0..rounds {
        for (i, f) in notes.iter().enumerate() {
            let start = r * round_len + i * (sr as f32 * 0.11) as usize;
            let dur = sr * 2;
            for n in 0..dur {
                let at = start + n;
                if at >= len {
                    break;
                }
                let t = n as f32 / sr as f32;
                let env = (1.0 - (-t * 400.0).exp()) * (-t * 3.2).exp();
                let w = 2.0 * std::f32::consts::PI * f * t;
                let s = w.sin() + 0.35 * (w * 2.01).sin() * (-t * 6.0).exp() + 0.12 * (w * 3.02).sin() * (-t * 9.0).exp();
                buf[at] += s * env * 0.22;
            }
        }
    }
    let vol = volume.clamp(0.0, 1.0);
    let data: Vec<i16> = buf.iter().map(|s| ((s * vol).tanh() * 30000.0) as i16).collect();
    let mut out = Vec::with_capacity(44 + data.len() * 2);
    let dl = (data.len() * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + dl).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(sr as u32).to_le_bytes());
    out.extend_from_slice(&(sr as u32 * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&dl.to_le_bytes());
    for s in data {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Play the timer chime (async). The buffer must outlive the sound, so the last one is kept in a static.
pub fn chime(volume: f32, rounds: usize) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY};
    static LAST: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
    let mut g = LAST.lock().unwrap();
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, Default::default());
    }
    *g = chime_wav(volume, rounds.max(1));
    unsafe {
        let _ = PlaySoundW(PCWSTR(g.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC);
    }
}

pub fn stop_sound() {
    use windows::Win32::Media::Audio::PlaySoundW;
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, Default::default());
    }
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
