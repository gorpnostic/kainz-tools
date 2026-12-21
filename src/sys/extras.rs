//! Optional extras some tools lean on, installed with winget when the user asks (setup or Settings > Extras):
//! FFmpeg (Converter's video/audio formats, media info) and voidtools Everything (instant Find, always current).
//! Plus the two Windows integrations: start with Windows (HKCU Run key) and a Start menu shortcut.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::sync::{Mutex, OnceLock};

pub struct Extra {
    pub id: &'static str,
    pub name: &'static str,
    pub what: &'static str,
    pub winget: &'static str,
    pub site: &'static str,
}

pub const EXTRAS: [Extra; 2] = [
    Extra { id: "ffmpeg", name: "FFmpeg", what: "Converter: video, audio and GIF formats. Without it only images convert", winget: "Gyan.FFmpeg.Essentials", site: "https://ffmpeg.org/download.html" },
    Extra { id: "everything", name: "Everything", what: "Find: instant search that's always up to date. Without it Find uses its own index", winget: "voidtools.Everything", site: "https://www.voidtools.com/" },
];

#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    Running,
    Done,
    Failed(String),
}

fn jobs() -> &'static Mutex<HashMap<&'static str, Install>> {
    static J: OnceLock<Mutex<HashMap<&'static str, Install>>> = OnceLock::new();
    J.get_or_init(Default::default)
}

pub fn install_state(id: &str) -> Option<Install> {
    jobs().lock().unwrap().get(id).cloned()
}

pub fn installed(id: &str) -> bool {
    match id {
        "ffmpeg" => super::find_ffmpeg("ffmpeg").is_some(),
        "everything" => crate::ui::find::everything_exe().is_some(),
        _ => false,
    }
}

pub fn winget() -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft").join("WindowsApps").join("winget.exe");
    p.exists().then_some(p)
}

/// `winget install` in the background, no window. Windows may still show a UAC prompt for Everything's installer.
pub fn install(id: &'static str) {
    let Some(x) = EXTRAS.iter().find(|x| x.id == id) else { return };
    let Some(wg) = winget() else {
        jobs().lock().unwrap().insert(id, Install::Failed("winget isn't available. Use the website instead".into()));
        return;
    };
    {
        let mut j = jobs().lock().unwrap();
        if j.get(id) == Some(&Install::Running) {
            return;
        }
        j.insert(id, Install::Running);
    }
    let pkg = x.winget;
    std::thread::spawn(move || {
        let out = std::process::Command::new(wg)
            .args(["install", "--id", pkg, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output();
        let st = match out {
            Ok(o) if o.status.success() || installed(id) => Install::Done,
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
                let line = text.lines().map(str::trim).filter(|l| !l.is_empty() && l.chars().any(|c| c.is_alphabetic())).last().unwrap_or("").to_string();
                Install::Failed(if line.is_empty() { format!("winget failed ({})", o.status.code().unwrap_or(-1)) } else { line })
            }
            Err(e) => Install::Failed(format!("Couldn't run winget ({e})")),
        };
        jobs().lock().unwrap().insert(id, st);
    });
}

// ---------------------------------------------------------------- start with Windows

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
}

pub fn starts_with_windows() -> bool {
    use super::reg::*;
    let Some(k) = reg_open(windows::Win32::System::Registry::HKEY_CURRENT_USER, RUN) else { return false };
    let v = reg_string(k, "KainzTools");
    reg_close(k);
    v.is_some_and(|v| v.to_lowercase().contains(&exe().to_lowercase()))
}

pub fn set_start_with_windows(on: bool) -> bool {
    use super::reg::*;
    let Some(k) = reg_create(windows::Win32::System::Registry::HKEY_CURRENT_USER, RUN) else { return false };
    let ok = if on { reg_set_string(k, "KainzTools", &format!("\"{}\" --minimized", exe())) } else { reg_delete_value(k, "KainzTools") || true };
    reg_close(k);
    ok
}

// ---------------------------------------------------------------- Start menu shortcut

fn shortcut_path() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Microsoft\\Windows\\Start Menu\\Programs\\KainzTools.lnk"))
}

pub fn has_shortcut() -> bool {
    shortcut_path().is_some_and(|p| p.exists())
}

pub fn set_shortcut(on: bool) -> bool {
    let Some(path) = shortcut_path() else { return false };
    if !on {
        return std::fs::remove_file(&path).is_ok() || !path.exists();
    }
    make_shortcut(&path, &exe())
}

fn make_shortcut(lnk: &std::path::Path, target: &str) -> bool {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(link): windows::core::Result<IShellLinkW> = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return false };
        let dir = std::path::Path::new(target).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        if link.SetPath(&HSTRING::from(target)).is_err() {
            return false;
        }
        let _ = link.SetWorkingDirectory(&HSTRING::from(dir));
        let _ = link.SetDescription(&HSTRING::from("KainzTools: a toolbox for Windows"));
        let Ok(pf) = link.cast::<IPersistFile>() else { return false };
        pf.Save(&HSTRING::from(lnk.to_string_lossy().to_string()), true).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Detection only: nothing gets installed. `cargo test --release -- --ignored extras_detect --nocapture`
    #[test]
    #[ignore]
    fn extras_detect() {
        println!("winget: {:?}", winget());
        for x in EXTRAS {
            println!("{}: installed={}", x.name, installed(x.id));
        }
        println!("ffmpeg at {:?}", crate::sys::find_ffmpeg("ffmpeg"));
        println!("starts with Windows: {}  shortcut: {}", starts_with_windows(), has_shortcut());
    }

    #[test]
    fn shortcut_file() {
        let p = std::env::temp_dir().join(format!("kt-link-{}.lnk", std::process::id()));
        assert!(make_shortcut(&p, &exe()));
        assert!(std::fs::metadata(&p).unwrap().len() > 100);
        let _ = std::fs::remove_file(&p);
    }
}
