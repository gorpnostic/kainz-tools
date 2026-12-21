//! The Apps page's engine: a catalog of popular apps with their winget ids, what's installed (one `winget list`,
//! ~2 s), and a queue that installs / updates / uninstalls them one at a time with winget, no console window.
//! Every id in CATALOG was checked against the winget source (`catalog_ids_live` test).

use std::collections::HashMap;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub struct Def {
    pub id: &'static str,
    pub name: &'static str,
    pub cat: u8,
    pub what: &'static str,
    /// tile colour 0xRRGGBB
    pub color: u32,
}

pub const CATS: [&str; 11] = ["Browsers", "Communication", "Gaming", "Development", "AI tools", "Media", "Creative", "Productivity", "Utilities", "Security", "Runtimes"];
pub const CAT_GLYPHS: [&str; 11] = ["\u{E774}", "\u{E8BD}", "\u{E7FC}", "\u{E943}", "\u{E99A}", "\u{E8D6}", "\u{E790}", "\u{E8A5}", "\u{E90F}", "\u{EA18}", "\u{E74C}"];

const B: u8 = 0; // browsers
const C: u8 = 1; // communication
const G: u8 = 2; // gaming
const D: u8 = 3; // development
const A: u8 = 4; // AI
const M: u8 = 5; // media
const R: u8 = 6; // creative
const P: u8 = 7; // productivity
const U: u8 = 8; // utilities
const S: u8 = 9; // security
const T: u8 = 10; // runtimes

macro_rules! app {
    ($id:literal, $name:literal, $cat:expr, $what:literal, $col:literal) => {
        Def { id: $id, name: $name, cat: $cat, what: $what, color: $col }
    };
}

pub const CATALOG: &[Def] = &[
    // ---- browsers
    app!("Google.Chrome", "Chrome", B, "Google's browser", 0x4285F4),
    app!("Mozilla.Firefox", "Firefox", B, "Fast, private browser from Mozilla", 0xFF7139),
    app!("Brave.Brave", "Brave", B, "Chromium browser that blocks ads and trackers", 0xFB542B),
    app!("Opera.OperaGX", "Opera GX", B, "Browser built for gamers", 0xFA1E4E),
    app!("Opera.Opera", "Opera", B, "Browser with a built-in VPN", 0xFF1B2D),
    app!("Vivaldi.Vivaldi", "Vivaldi", B, "Browser you can change everything in", 0xEF3939),
    app!("Zen-Team.Zen-Browser", "Zen", B, "Calm Firefox-based browser", 0x5B5BD6),
    app!("LibreWolf.LibreWolf", "LibreWolf", B, "Firefox fork tuned for privacy", 0x00ACFF),
    app!("Microsoft.Edge", "Edge", B, "Microsoft's browser", 0x0C8CE9),
    // ---- communication
    app!("Discord.Discord", "Discord", C, "Voice, video and text chat", 0x5865F2),
    app!("SlackTechnologies.Slack", "Slack", C, "Team chat and channels", 0x4A154B),
    app!("Microsoft.Teams", "Teams", C, "Microsoft's meetings and chat", 0x5059C9),
    app!("Zoom.Zoom", "Zoom", C, "Video meetings", 0x0B5CFF),
    app!("Telegram.TelegramDesktop", "Telegram", C, "Fast messaging with big groups", 0x26A5E4),
    app!("OpenWhisperSystems.Signal", "Signal", C, "End-to-end encrypted messaging", 0x3A76F0),
    app!("TeamSpeakSystems.TeamSpeakClient", "TeamSpeak", C, "Low-latency voice for gaming", 0x2580C3),
    app!("Mumble.Mumble.Client", "Mumble", C, "Open source voice chat", 0x5E6E7E),
    app!("Element.Element", "Element", C, "Matrix chat, end-to-end encrypted", 0x0DBD8B),
    app!("Mozilla.Thunderbird", "Thunderbird", C, "Email, calendar and contacts", 0x0A84FF),
    // ---- gaming
    app!("Valve.Steam", "Steam", G, "The biggest PC game store", 0x1B2838),
    app!("EpicGames.EpicGamesLauncher", "Epic Games", G, "Epic's store, free games every week", 0x2A2A2A),
    app!("ElectronicArts.EADesktop", "EA app", G, "EA's games: Apex, FC, Battlefield", 0xFF4747),
    app!("Ubisoft.Connect", "Ubisoft Connect", G, "Ubisoft's launcher", 0x0070FF),
    app!("GOG.Galaxy", "GOG Galaxy", G, "DRM-free games, all launchers in one", 0x86328A),
    app!("Blizzard.BattleNet", "Battle.net", G, "Blizzard and Call of Duty games", 0x148EFF),
    app!("Playnite.Playnite", "Playnite", G, "One library for every launcher", 0x5A3FD0),
    app!("HeroicGamesLauncher.HeroicGamesLauncher", "Heroic", G, "Open source Epic, GOG and Amazon launcher", 0x6A3FD8),
    app!("ItchIo.Itch", "itch.io", G, "Indie games", 0xFA5C5C),
    app!("Mojang.MinecraftLauncher", "Minecraft Launcher", G, "Java and Bedrock editions", 0x62B47A),
    app!("PrismLauncher.PrismLauncher", "Prism Launcher", G, "Minecraft instances and mods", 0xDF6277),
    app!("Overwolf.CurseForge", "CurseForge", G, "Mods for Minecraft, WoW and more", 0xF16436),
    app!("Valve.SteamCMD", "SteamCMD", G, "Steam's command line, for game servers", 0x2A475E),
    app!("Parsec.Parsec", "Parsec", G, "Play on another PC with friends", 0x4F2EDC),
    app!("MoonlightGameStreamingProject.Moonlight", "Moonlight", G, "Stream games from your PC", 0x4D4D4D),
    app!("Nvidia.GeForceNow", "GeForce NOW", G, "NVIDIA cloud gaming", 0x76B900),
    app!("Guru3D.Afterburner", "MSI Afterburner", G, "GPU overclocking and in-game overlay", 0xD7141A),
    app!("Logitech.GHUB", "Logitech G HUB", G, "Logitech mice, keyboards and headsets", 0x00B8FC),
    app!("MedalB.V.Medal", "Medal", G, "Clip and share game moments", 0xF7B500),
    // ---- development
    app!("Git.Git", "Git", D, "Version control", 0xF05032),
    app!("GitHub.GitHubDesktop", "GitHub Desktop", D, "Git with a friendly window", 0x6E40C9),
    app!("GitHub.cli", "GitHub CLI", D, "GitHub from the terminal (gh)", 0x24292F),
    app!("Microsoft.VisualStudioCode", "VS Code", D, "Code editor", 0x007ACC),
    app!("Microsoft.WindowsTerminal", "Windows Terminal", D, "Tabs for PowerShell, cmd and WSL", 0x2D2D2D),
    app!("Microsoft.PowerShell", "PowerShell 7", D, "The modern PowerShell", 0x2671BE),
    app!("Python.Python.3.13", "Python 3.13", D, "Python language", 0x3776AB),
    app!("OpenJS.NodeJS.LTS", "Node.js LTS", D, "JavaScript runtime with npm", 0x5FA04E),
    app!("pnpm.pnpm", "pnpm", D, "Fast, disk-saving npm", 0xF69220),
    app!("Rustlang.Rustup", "Rust (rustup)", D, "Rust toolchain installer", 0xB7410E),
    app!("GoLang.Go", "Go", D, "Go language", 0x00ADD8),
    app!("EclipseAdoptium.Temurin.21.JDK", "Java 21 JDK", D, "Temurin OpenJDK 21", 0xE76F00),
    app!("Microsoft.DotNet.SDK.9", ".NET 9 SDK", D, "Build C# and .NET apps", 0x512BD4),
    app!("Kitware.CMake", "CMake", D, "C and C++ build tool", 0x064F8C),
    app!("Docker.DockerDesktop", "Docker Desktop", D, "Containers", 0x2496ED),
    app!("JetBrains.Toolbox", "JetBrains Toolbox", D, "IntelliJ, PyCharm, Rider and friends", 0x000000),
    app!("Notepad++.Notepad++", "Notepad++", D, "Light text and code editor", 0x90E59A),
    app!("SublimeHQ.SublimeText.4", "Sublime Text", D, "Fast text editor", 0xFF9800),
    app!("Neovim.Neovim", "Neovim", D, "Vim, modernized", 0x57A143),
    app!("Postman.Postman", "Postman", D, "Test and build APIs", 0xFF6C37),
    app!("GodotEngine.GodotEngine", "Godot", D, "Open source game engine", 0x478CBF),
    app!("Unity.UnityHub", "Unity Hub", D, "Unity game engine installs", 0x222C37),
    app!("WinSCP.WinSCP", "WinSCP", D, "SFTP and FTP file transfer", 0x2E6CB5),
    app!("PuTTY.PuTTY", "PuTTY", D, "SSH and serial terminal", 0x3E4D8C),
    // ---- AI
    app!("Anthropic.Claude", "Claude", A, "Anthropic's Claude for desktop", 0xD97757),
    app!("Anthropic.ClaudeCode", "Claude Code", A, "Claude coding agent in the terminal", 0xC15F3C),
    app!("OpenAI.Codex", "Codex CLI", A, "OpenAI's coding agent in the terminal", 0x10A37F),
    app!("Anysphere.Cursor", "Cursor", A, "AI code editor", 0x1E1E1E),
    app!("Ollama.Ollama", "Ollama", A, "Run AI models on your own PC", 0x3B3B3B),
    app!("ElementLabs.LMStudio", "LM Studio", A, "Download and chat with local models", 0x4F46E5),
    // ---- media
    app!("VideoLAN.VLC", "VLC", M, "Plays every video and audio file", 0xFF8800),
    app!("Spotify.Spotify", "Spotify", M, "Music and podcasts", 0x1DB954),
    app!("OBSProject.OBSStudio", "OBS Studio", M, "Record and stream", 0x302E31),
    app!("Audacity.Audacity", "Audacity", M, "Record and edit audio", 0x0000CC),
    app!("HandBrake.HandBrake", "HandBrake", M, "Convert and shrink videos", 0xB0281E),
    app!("clsid2.mpc-hc", "MPC-HC", M, "Light classic video player", 0x2B5797),
    app!("PeterPawlowski.foobar2000", "foobar2000", M, "Music player for big libraries", 0x5A5A5A),
    app!("XBMCFoundation.Kodi", "Kodi", M, "Media center for your TV", 0x17B2E7),
    app!("Plex.Plex", "Plex", M, "Stream your movies and shows", 0xE5A00D),
    app!("Stremio.Stremio", "Stremio", M, "Movies and series in one place", 0x7B5BF5),
    app!("yt-dlp.yt-dlp", "yt-dlp", M, "Download videos from the command line", 0xD62828),
    app!("Gyan.FFmpeg", "FFmpeg", M, "Convert any audio or video (command line)", 0x007808),
    // ---- creative
    app!("GIMP.GIMP.3", "GIMP", R, "Photo editing and painting", 0x5C5543),
    app!("KDE.Krita", "Krita", R, "Digital painting", 0x3BABFF),
    app!("dotPDN.PaintDotNet", "Paint.NET", R, "Simple, fast image editor", 0x2F6BD3),
    app!("BlenderFoundation.Blender", "Blender", R, "3D modeling, animation and rendering", 0xEA7600),
    app!("Inkscape.Inkscape", "Inkscape", R, "Vector drawing (SVG)", 0x000000),
    app!("Figma.Figma", "Figma", R, "Design and prototyping", 0xA259FF),
    app!("Meltytech.Shotcut", "Shotcut", R, "Free video editor", 0x1E6DB5),
    app!("KDE.Kdenlive", "Kdenlive", R, "Open source video editor", 0x527EB2),
    app!("Cockos.REAPER", "REAPER", R, "Music production (DAW)", 0x8A8A8A),
    app!("LMMS.LMMS", "LMMS", R, "Free music production", 0x27AB5F),
    app!("Musescore.Musescore", "MuseScore", R, "Write sheet music", 0x1A70B8),
    app!("Adobe.CreativeCloud", "Creative Cloud", R, "Photoshop, Premiere and the rest", 0xDA1F26),
    // ---- productivity
    app!("Notion.Notion", "Notion", P, "Notes, docs and wikis", 0x000000),
    app!("Obsidian.Obsidian", "Obsidian", P, "Notes in plain files, linked", 0x7C3AED),
    app!("TheDocumentFoundation.LibreOffice", "LibreOffice", P, "Free Word, Excel and PowerPoint", 0x18A303),
    app!("Logseq.Logseq", "Logseq", P, "Outliner and daily notes", 0x002B36),
    app!("Doist.Todoist", "Todoist", P, "To-do lists", 0xE44332),
    app!("Adobe.Acrobat.Reader.64-bit", "Acrobat Reader", P, "Read and sign PDFs", 0xEC1C24),
    app!("SumatraPDF.SumatraPDF", "SumatraPDF", P, "Tiny, fast PDF reader", 0xF2C744),
    app!("Google.GoogleDrive", "Google Drive", P, "Your Drive as a folder", 0x1FA463),
    app!("Dropbox.Dropbox", "Dropbox", P, "Cloud storage and sync", 0x0061FF),
    app!("Microsoft.OneDrive", "OneDrive", P, "Microsoft's cloud storage", 0x0364B8),
    // ---- utilities
    app!("7zip.7zip", "7-Zip", U, "Open and make zip, 7z and rar", 0x2E2E2E),
    app!("RARLab.WinRAR", "WinRAR", U, "The classic archiver", 0x8B1E7E),
    app!("voidtools.Everything", "Everything", U, "Instant file search", 0xF39C12),
    app!("Microsoft.PowerToys", "PowerToys", U, "FancyZones, Run, color picker and more", 0x4A4AD9),
    app!("ShareX.ShareX", "ShareX", U, "Screenshots, recordings, uploads", 0x2D8CEB),
    app!("Flow-Launcher.Flow-Launcher", "Flow Launcher", U, "Quick app and file launcher", 0x1E6FD9),
    app!("AutoHotkey.AutoHotkey", "AutoHotkey", U, "Keyboard macros and scripts", 0x334455),
    app!("CPUID.CPU-Z", "CPU-Z", U, "CPU, board and memory details", 0x5C2D91),
    app!("TechPowerUp.GPU-Z", "GPU-Z", U, "Graphics card details", 0x3C6E3C),
    app!("REALiX.HWiNFO", "HWiNFO", U, "Every sensor and temperature", 0x0063B1),
    app!("CrystalDewWorld.CrystalDiskInfo", "CrystalDiskInfo", U, "Drive health (SMART)", 0x3D85C6),
    app!("CrystalDewWorld.CrystalDiskMark", "CrystalDiskMark", U, "Drive speed test", 0x2E8B57),
    app!("AntibodySoftware.WizTree", "WizTree", U, "What fills your drive, fast", 0x6AA84F),
    app!("Rufus.Rufus", "Rufus", U, "Make bootable USB drives", 0x4A9B4A),
    app!("Ventoy.Ventoy", "Ventoy", U, "Many ISOs on one USB stick", 0x2C8EC6),
    app!("Balena.Etcher", "balenaEtcher", U, "Flash images to USB and SD", 0x7A3BD1),
    app!("Wagnardsoft.DisplayDriverUninstaller", "DDU", U, "Remove graphics drivers cleanly", 0x445566),
    app!("TechPowerUp.NVCleanstall", "NVCleanstall", U, "NVIDIA drivers without the extras", 0x76B900),
    app!("RevoUninstaller.RevoUninstaller", "Revo Uninstaller", U, "Uninstall and clean leftovers", 0xC0392B),
    app!("FilesCommunity.Files", "Files", U, "Modern file manager", 0x2F7CE6),
    app!("qBittorrent.qBittorrent", "qBittorrent", U, "Torrent client without ads", 0x2F67BA),
    app!("TeamViewer.TeamViewer", "TeamViewer", U, "Remote desktop and support", 0x0E8EE9),
    app!("AnyDesk.AnyDesk", "AnyDesk", U, "Fast remote desktop", 0xEF443B),
    app!("WiresharkFoundation.Wireshark", "Wireshark", U, "See network traffic", 0x1679A7),
    // ---- security
    app!("Bitwarden.Bitwarden", "Bitwarden", S, "Open source password manager", 0x175DDC),
    app!("AgileBits.1Password", "1Password", S, "Password manager", 0x1A8CFF),
    app!("KeePassXCTeam.KeePassXC", "KeePassXC", S, "Offline password manager", 0x6CAC4D),
    app!("Malwarebytes.Malwarebytes", "Malwarebytes", S, "Malware scanner", 0x0D3ECC),
    app!("Proton.ProtonVPN", "Proton VPN", S, "Free, no-logs VPN", 0x6D4AFF),
    app!("Tailscale.Tailscale", "Tailscale", S, "Private network between your devices", 0x242424),
    // ---- runtimes
    app!("Microsoft.VCRedist.2015+.x64", "Visual C++ 2015-2022", T, "Runtime most games and apps need", 0x68217A),
    app!("Microsoft.DotNet.DesktopRuntime.8", ".NET 8 Desktop Runtime", T, "Needed by many Windows apps", 0x512BD4),
    app!("Microsoft.DirectX", "DirectX (June 2010)", T, "Old DirectX parts older games need", 0x107C10),
    app!("Oracle.JavaRuntimeEnvironment", "Java 8 (JRE)", T, "For older Java apps", 0xE76F00),
    app!("Microsoft.XNARedist", "XNA Framework", T, "For older indie games (Terraria, Stardew)", 0x6B3FA0),
];

/// Ready-made selections ("Packs" menu).
pub const PACKS: [(&str, &[&str]); 5] = [
    ("Gaming", &["Valve.Steam", "EpicGames.EpicGamesLauncher", "ElectronicArts.EADesktop", "Ubisoft.Connect", "GOG.Galaxy", "Blizzard.BattleNet", "Discord.Discord", "OBSProject.OBSStudio", "Guru3D.Afterburner"]),
    ("Developer", &["Git.Git", "GitHub.cli", "Microsoft.VisualStudioCode", "Microsoft.WindowsTerminal", "Microsoft.PowerShell", "Python.Python.3.13", "OpenJS.NodeJS.LTS", "Anthropic.ClaudeCode", "OpenAI.Codex"]),
    ("Creator", &["OBSProject.OBSStudio", "Meltytech.Shotcut", "Audacity.Audacity", "GIMP.GIMP.3", "KDE.Krita", "BlenderFoundation.Blender", "HandBrake.HandBrake"]),
    ("Everyday", &["Google.Chrome", "Discord.Discord", "Spotify.Spotify", "VideoLAN.VLC", "7zip.7zip", "TheDocumentFoundation.LibreOffice", "SumatraPDF.SumatraPDF"]),
    ("Game runtimes", &["Microsoft.VCRedist.2015+.x64", "Microsoft.DotNet.DesktopRuntime.8", "Microsoft.DirectX", "Microsoft.XNARedist"]),
];

pub fn def(id: &str) -> Option<&'static Def> {
    CATALOG.iter().find(|d| d.id.eq_ignore_ascii_case(id))
}

/// One or two letters for the tile.
pub fn mono(d: &Def) -> String {
    let mut it = d.name.split([' ', '-', '.']).filter(|w| !w.is_empty() && !w.starts_with('('));
    let first = it.next().unwrap_or("?");
    // OBS, VLC, GOG, EA: short all-caps names stay whole
    if (2..=3).contains(&first.len()) && first.chars().all(|c| c.is_ascii_uppercase()) {
        return first.to_string();
    }
    let a = first.chars().next().unwrap_or('?');
    match it.next().and_then(|w| w.chars().next()) {
        Some(b) if b.is_alphabetic() && d.name.len() > 6 && b.is_uppercase() => format!("{}{}", a.to_ascii_uppercase(), b),
        _ => a.to_uppercase().to_string(),
    }
}

// ---------------------------------------------------------------- what's installed

#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub version: String,
    /// a newer version winget can update to
    pub update: Option<String>,
}

#[derive(Default)]
pub struct Scan {
    /// catalog id -> installed info
    pub apps: HashMap<&'static str, Installed>,
    pub busy: bool,
    pub done: bool,
    pub error: Option<String>,
}

pub static GEN: AtomicU64 = AtomicU64::new(1);

/// Screenshot and demo runs: jobs are queued and drawn but winget never runs (nothing gets installed
/// or removed by a test click).
pub static DRY_RUN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn scan_state() -> &'static Mutex<Scan> {
    static S: OnceLock<Mutex<Scan>> = OnceLock::new();
    S.get_or_init(Default::default)
}

pub fn scan<R>(f: impl FnOnce(&Scan) -> R) -> R {
    f(&scan_state().lock().unwrap())
}

/// Screenshots: a made-up installed set.
pub fn demo_seed(installed: &[(&'static str, &str, Option<&str>)]) {
    let mut s = scan_state().lock().unwrap();
    s.apps = installed.iter().map(|(id, v, u)| (*id, Installed { version: v.to_string(), update: u.map(str::to_string) })).collect();
    s.done = true;
    s.busy = false;
}

fn winget_cmd(args: &[&str]) -> Option<std::process::Command> {
    let wg = super::extras::winget()?;
    let mut c = std::process::Command::new(wg);
    c.args(args).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    Some(c)
}

/// Rows of `winget list` that are catalog apps: (id, version, available update).
pub fn parse_list(text: &str) -> Vec<(&'static str, String, Option<String>)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.rsplit('\r').next().unwrap_or(line);
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some(i) = toks.iter().position(|t| def(t).is_some()) else { continue };
        let d = def(toks[i]).unwrap();
        let ver = toks.get(i + 1).map(|v| v.to_string()).unwrap_or_default();
        // like `winget upgrade`: no update offered when the installed version can't be read ("Unknown", "< 2.0")
        let known = ver.chars().next().is_some_and(|c| c.is_ascii_digit());
        let up = toks.get(i + 2).filter(|v| known && v.chars().next().is_some_and(|c| c.is_ascii_digit())).map(|v| v.to_string());
        if !out.iter().any(|(id, _, _): &(&str, String, Option<String>)| *id == d.id) {
            out.push((d.id, ver, up));
        }
    }
    out
}

/// Re-reads what's installed in the background (no-op while a scan runs).
pub fn refresh() {
    if DRY_RUN.load(Ordering::Relaxed) {
        return;
    }
    {
        let mut s = scan_state().lock().unwrap();
        if s.busy {
            return;
        }
        s.busy = true;
    }
    GEN.fetch_add(1, Ordering::Relaxed);
    std::thread::spawn(|| {
        let res = winget_cmd(&["list", "--source", "winget", "--accept-source-agreements", "--disable-interactivity"]).ok_or_else(|| "winget isn't available".to_string()).and_then(|mut c| c.output().map_err(|e| format!("Couldn't run winget ({e})")));
        let mut s = scan_state().lock().unwrap();
        match res {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout);
                s.apps = parse_list(&text).into_iter().map(|(id, v, u)| (id, Installed { version: v, update: u })).collect();
                s.error = None;
            }
            Err(e) => s.error = Some(e),
        }
        s.busy = false;
        s.done = true;
        GEN.fetch_add(1, Ordering::Relaxed);
    });
}

// ---------------------------------------------------------------- the queue

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Install,
    Update,
    Uninstall,
}

impl Op {
    pub fn doing(self) -> &'static str {
        match self {
            Op::Install => "Installing",
            Op::Update => "Updating",
            Op::Uninstall => "Uninstalling",
        }
    }
    pub fn done(self) -> &'static str {
        match self {
            Op::Install => "installed",
            Op::Update => "updated",
            Op::Uninstall => "uninstalled",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum JobState {
    Queued,
    /// phase text ("Downloading"), progress 0..1 when winget prints one
    Running(String, Option<f32>),
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: &'static str,
    pub op: Op,
    pub state: JobState,
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    worker: bool,
}

fn queue() -> &'static Mutex<Queue> {
    static Q: OnceLock<Mutex<Queue>> = OnceLock::new();
    Q.get_or_init(Default::default)
}

pub fn jobs() -> Vec<Job> {
    queue().lock().unwrap().jobs.clone()
}

pub fn job(id: &str) -> Option<Job> {
    queue().lock().unwrap().jobs.iter().rev().find(|j| j.id == id).cloned()
}

/// Something is queued or running.
pub fn working() -> bool {
    queue().lock().unwrap().jobs.iter().any(|j| matches!(j.state, JobState::Queued | JobState::Running(..)))
}

/// Forget finished and failed jobs (keeps queued + running).
pub fn clear_finished() {
    queue().lock().unwrap().jobs.retain(|j| matches!(j.state, JobState::Queued | JobState::Running(..)));
    GEN.fetch_add(1, Ordering::Relaxed);
}

/// Drop everything still waiting (the running one finishes: stopping an installer halfway breaks apps).
pub fn cancel_queued() {
    queue().lock().unwrap().jobs.retain(|j| j.state != JobState::Queued);
    GEN.fetch_add(1, Ordering::Relaxed);
}

/// Screenshots: put jobs in the list without running anything.
pub fn demo_jobs(js: Vec<Job>) {
    queue().lock().unwrap().jobs = js;
}

pub fn enqueue(items: &[(&'static str, Op)]) {
    let start = {
        let mut q = queue().lock().unwrap();
        // a new batch replaces the finished list
        if !q.jobs.iter().any(|j| matches!(j.state, JobState::Queued | JobState::Running(..))) {
            q.jobs.clear();
        }
        for &(id, op) in items {
            if !q.jobs.iter().any(|j| j.id == id && matches!(j.state, JobState::Queued | JobState::Running(..))) {
                q.jobs.push(Job { id, op, state: JobState::Queued });
            }
        }
        let s = !q.worker && !DRY_RUN.load(Ordering::Relaxed);
        q.worker |= s;
        s
    };
    GEN.fetch_add(1, Ordering::Relaxed);
    if start {
        std::thread::spawn(worker);
    }
}

fn set_state(id: &str, st: JobState) {
    let mut q = queue().lock().unwrap();
    if let Some(j) = q.jobs.iter_mut().find(|j| j.id == id && matches!(j.state, JobState::Queued | JobState::Running(..))) {
        j.state = st;
    }
    drop(q);
    GEN.fetch_add(1, Ordering::Relaxed);
}

fn worker() {
    loop {
        let next = {
            let mut q = queue().lock().unwrap();
            match q.jobs.iter().find(|j| j.state == JobState::Queued).cloned() {
                Some(j) => Some(j),
                None => {
                    q.worker = false;
                    None
                }
            }
        };
        let Some(j) = next else { break };
        set_state(j.id, JobState::Running("Starting".into(), None));
        let st = run(&j);
        if st == JobState::Done {
            let mut s = scan_state().lock().unwrap();
            match j.op {
                Op::Uninstall => {
                    s.apps.remove(j.id);
                }
                Op::Install | Op::Update => {
                    let e = s.apps.entry(j.id).or_default();
                    if let Some(u) = e.update.take() {
                        e.version = u;
                    }
                }
            }
        }
        set_state(j.id, st);
    }
    // read the real versions back once the batch is through
    refresh();
}

/// Phase and progress from one line of winget's output.
pub fn phase(line: &str) -> Option<(String, Option<f32>)> {
    let l = line.trim();
    if l.is_empty() {
        return None;
    }
    // "██████▒▒▒  12.0 MB / 50.3 MB" or "███  45%"
    if let Some((a, b)) = l.rsplit_once(" / ") {
        let num = |s: &str, last: bool| -> Option<f64> {
            let toks: Vec<&str> = s.split_whitespace().collect();
            let (n, u) = if last { (toks.first()?, toks.get(1)?) } else { (toks.get(toks.len().checked_sub(2)?)?, toks.last()?) };
            let k = match *u {
                "B" => 1.0,
                "KB" => 1e3,
                "MB" => 1e6,
                "GB" => 1e9,
                _ => return None,
            };
            Some(n.parse::<f64>().ok()? * k)
        };
        if let (Some(x), Some(y)) = (num(a, false), num(b, true)) {
            if y > 0.0 {
                return Some(("Downloading".into(), Some((x / y).clamp(0.0, 1.0) as f32)));
            }
        }
    }
    if let Some(pct) = l.strip_suffix('%').and_then(|s| s.split_whitespace().last()).and_then(|n| n.parse::<f32>().ok()) {
        return Some(("Working".into(), Some(pct / 100.0)));
    }
    let lower = l.to_lowercase();
    let p = if lower.starts_with("downloading") {
        "Downloading"
    } else if lower.contains("verified installer hash") {
        "Verifying"
    } else if lower.contains("starting package install") {
        "Installing"
    } else if lower.contains("starting package uninstall") {
        "Uninstalling"
    } else if lower.contains("waiting") {
        "Waiting for another install"
    } else {
        return None;
    };
    Some((p.into(), None))
}

fn run(j: &Job) -> JobState {
    let id = j.id;
    let args: Vec<&str> = match j.op {
        Op::Install => vec!["install", "--id", id, "-e", "--source", "winget", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"],
        Op::Update => vec!["upgrade", "--id", id, "-e", "--source", "winget", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"],
        Op::Uninstall => vec!["uninstall", "--id", id, "-e", "--source", "winget", "--silent", "--accept-source-agreements", "--disable-interactivity"],
    };
    let Some(mut cmd) = winget_cmd(&args) else { return JobState::Failed("winget isn't available on this PC".into()) };
    let mut child = match cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return JobState::Failed(format!("Couldn't run winget ({e})")),
    };
    // stream stdout: winget redraws progress with \r, so split on both
    let mut all = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        let mut buf = [0u8; 4096];
        let mut line = Vec::new();
        while let Ok(n) = out.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &b in &buf[..n] {
                if b == b'\r' || b == b'\n' {
                    if let Some((ph, f)) = phase(&String::from_utf8_lossy(&line)) {
                        set_state(id, JobState::Running(ph, f));
                    }
                    line.clear();
                } else {
                    line.push(b);
                }
            }
            all.extend_from_slice(&buf[..n]);
        }
    }
    let mut err = Vec::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_end(&mut err);
    }
    let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
    let text = String::from_utf8_lossy(&all).to_string() + &String::from_utf8_lossy(&err);
    outcome(code, &text)
}

/// Turns winget's exit code and output into a result with a readable reason.
pub fn outcome(code: i32, text: &str) -> JobState {
    let ok_text = text.lines().any(|l| l.trim_start().starts_with("Successfully installed") || l.trim_start().starts_with("Successfully uninstalled"));
    match code as u32 {
        0 => return JobState::Done,
        0x8A15002B => return JobState::Done, // no newer version: it's already up to date
        _ if ok_text => return JobState::Done,
        _ => {}
    }
    let lower = text.to_lowercase();
    let why = if lower.contains("1223") || lower.contains("cancelled by the user") || lower.contains("canceled by the user") {
        "Cancelled at the admin prompt".to_string()
    } else if lower.contains("no installed package found") {
        "Not installed (or not installed through a known installer)".to_string()
    } else if lower.contains("no package found matching") || code as u32 == 0x8A150011 {
        "winget doesn't know this app any more".to_string()
    } else if code as u32 == 0x8A150014 {
        "Not installed (or not installed through a known installer)".to_string()
    } else if lower.contains("in progress") || lower.contains("another installation") {
        "Another install was running. Try again in a minute".to_string()
    } else if lower.contains("restart") || lower.contains("reboot") {
        "Done, but Windows needs a restart to finish".to_string()
    } else {
        let line = text.lines().map(|l| l.rsplit('\r').next().unwrap_or(l).trim()).filter(|l| l.chars().filter(|c| c.is_alphabetic()).count() > 6 && !l.contains('\u{2588}')).last().unwrap_or("").to_string();
        if line.is_empty() { format!("winget failed (code 0x{:08X})", code as u32) } else { line }
    };
    JobState::Failed(why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_sane() {
        let mut seen = std::collections::HashSet::new();
        for d in CATALOG {
            assert!(seen.insert(d.id.to_lowercase()), "duplicate {}", d.id);
            assert!((d.cat as usize) < CATS.len());
            assert!(!d.what.is_empty() && d.what.len() < 60, "{} blurb", d.id);
        }
        for (_, ids) in PACKS {
            for id in ids {
                assert!(def(id).is_some(), "pack app {id} not in catalog");
            }
        }
        assert!(CATALOG.len() >= 120);
    }

    #[test]
    fn list_parsing() {
        let t = "Name                Id                     Version     Available\r\nBattle.net Blizzard.BattleNet Unknown 2.0.0.4232\r\n--------------------------------------------------\r\nbalenaEtcher        Balena.Etcher          2.1.6       2.1.12\r\nSteam               Valve.Steam            2.10.91.91  \r\nSome Thing          Foo.Bar                1.0\r\nMSYS2 Discord.Discord 1.0.9 1.0.10\r\n";
        let mut r = parse_list(t);
        assert_eq!(r.len(), 4);
        assert_eq!(r.remove(0), ("Blizzard.BattleNet", "Unknown".to_string(), None));
        assert_eq!(r[0], ("Balena.Etcher", "2.1.6".to_string(), Some("2.1.12".to_string())));
        assert_eq!(r[1], ("Valve.Steam", "2.10.91.91".to_string(), None));
        assert_eq!(r[2].0, "Discord.Discord");
    }

    #[test]
    fn phases_and_outcomes() {
        assert_eq!(phase("  \u{2588}\u{2588}\u{2588}\u{2592}\u{2592}  12.0 MB / 48.0 MB"), Some(("Downloading".into(), Some(0.25))));
        assert_eq!(phase("  \u{2588}\u{2588}  45%"), Some(("Working".into(), Some(0.45))));
        assert_eq!(phase("Starting package install..."), Some(("Installing".into(), None)));
        assert_eq!(phase("Found Discord [Discord.Discord] Version 1.0"), None);
        assert_eq!(outcome(0, ""), JobState::Done);
        assert_eq!(outcome(0x8A15002Bu32 as i32, ""), JobState::Done);
        assert_eq!(outcome(1, "Installer failed with exit code: 1223"), JobState::Failed("Cancelled at the admin prompt".into()));
        assert!(matches!(outcome(5, "Found X\nInstaller hash does not match; this cannot be overridden when running as admin"), JobState::Failed(s) if s.starts_with("Installer hash")));
        assert_eq!(mono(def("Valve.Steam").unwrap()), "S");
        assert_eq!(mono(def("EpicGames.EpicGamesLauncher").unwrap()), "EG");
        assert_eq!(mono(def("OBSProject.OBSStudio").unwrap()), "OBS");
    }

    /// Real winget, nothing changes: lists what's installed, then "installs" an id that doesn't exist so the
    /// streaming + error path runs end to end. `cargo test --release -- --ignored apps_live --nocapture`
    #[test]
    #[ignore]
    fn apps_live() {
        let t0 = std::time::Instant::now();
        let o = winget_cmd(&["list", "--source", "winget", "--accept-source-agreements", "--disable-interactivity"]).unwrap().output().unwrap();
        let found = parse_list(&String::from_utf8_lossy(&o.stdout));
        println!("winget list: {:.1}s, {} catalog apps installed, {} with updates", t0.elapsed().as_secs_f32(), found.len(), found.iter().filter(|f| f.2.is_some()).count());
        for (id, v, u) in found.iter().take(8) {
            println!("  {id} {v} {}", u.as_deref().unwrap_or(""));
        }
        let t1 = std::time::Instant::now();
        let st = run(&Job { id: "KainzTools.NoSuchPackage", op: Op::Install, state: JobState::Queued });
        println!("fake install: {:?} in {:.1}s", st, t1.elapsed().as_secs_f32());
        assert!(matches!(st, JobState::Failed(_)));
    }

    /// Checks every catalog id still exists in the winget source (network, ~3 min). Installs nothing.
    /// `cargo test --release -- --ignored catalog_ids_live --nocapture`
    #[test]
    #[ignore]
    fn catalog_ids_live() {
        let mut bad = Vec::new();
        for d in CATALOG {
            let o = winget_cmd(&["search", "--id", d.id, "-e", "--source", "winget", "--accept-source-agreements", "--disable-interactivity"]).unwrap().output().unwrap();
            let t = String::from_utf8_lossy(&o.stdout);
            if !t.lines().any(|l| l.split_whitespace().any(|w| w.eq_ignore_ascii_case(d.id))) {
                println!("MISSING {}", d.id);
                bad.push(d.id);
            }
        }
        println!("{} of {} ids found", CATALOG.len() - bad.len(), CATALOG.len());
        assert!(bad.is_empty(), "{bad:?}");
    }
}
