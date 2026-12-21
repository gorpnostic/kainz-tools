//! Disk usage scanner for the Disk page. Every core walks folders off a shared stack with FindFirstFileExW
//! (basic info + large fetch, the fastest documented listing call); the tree fills in while it runs, so the page
//! shows sizes growing live. Everything doesn't index folder sizes by default, so this reads the disk itself.
//!
//! Kept per folder: total size and file count, its subfolders, its 40 biggest files and one "smaller files" sum.
//! Junctions / symlinked folders are skipped (AppData has a junction loop, and they'd count things twice).
//! Online-only cloud files (OneDrive placeholders) take no space here, so they count as 0. Hard links (WinSxS)
//! do count once per link, the way Explorer's folder properties count them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::*;

pub const BIG: usize = 40;
const NONE: u32 = u32::MAX;

pub struct Dir {
    pub name: Box<str>,
    pub parent: u32,
    /// everything below, bytes
    pub size: u64,
    /// files below
    pub files: u64,
    pub children: Vec<u32>,
    /// the biggest files right in this folder
    pub big: Vec<(Box<str>, u64)>,
    /// the rest of the files right in this folder
    pub rest_n: u32,
    pub rest_size: u64,
    pub denied: bool,
}

#[derive(Default)]
pub struct Tree {
    pub dirs: Vec<Dir>,
    /// extension (lowercase, "" for none) -> (bytes, files), for the whole scan
    pub exts: HashMap<Box<str>, (u64, u64)>,
}

impl Tree {
    pub fn path(&self, mut i: u32) -> String {
        let mut parts = Vec::new();
        while i != NONE {
            parts.push(&*self.dirs[i as usize].name);
            i = self.dirs[i as usize].parent;
        }
        parts.reverse();
        let mut s = String::new();
        for p in parts {
            if !s.is_empty() && !s.ends_with('\\') {
                s.push('\\');
            }
            s.push_str(p);
        }
        s
    }

    /// root .. i
    pub fn chain(&self, mut i: u32) -> Vec<u32> {
        let mut v = Vec::new();
        while i != NONE {
            v.push(i);
            i = self.dirs[i as usize].parent;
        }
        v.reverse();
        v
    }
}

pub struct Scan {
    pub root: String,
    pub tree: Mutex<Tree>,
    pub done: AtomicBool,
    pub cancel: AtomicBool,
    pub files: AtomicU64,
    pub folders: AtomicU64,
    pub bytes: AtomicU64,
    pub ms: AtomicU64,
    t0: Instant,
    queue: Mutex<Vec<(u32, String)>>,
    cv: Condvar,
    busy: AtomicUsize,
    live: AtomicUsize,
}

impl Scan {
    pub fn elapsed_ms(&self) -> u64 {
        if self.done.load(Ordering::Relaxed) {
            self.ms.load(Ordering::Relaxed)
        } else {
            self.t0.elapsed().as_millis() as u64
        }
    }
}

/// Start scanning `root` ("C:\" or any folder). `wake` is called now and then so the UI repaints.
pub fn start(root: &str, wake: Arc<dyn Fn() + Send + Sync>) -> Arc<Scan> {
    let root = if root.len() == 2 && root.ends_with(':') { format!("{root}\\") } else { root.trim_end_matches('\\').to_string() + if root.len() <= 3 { "\\" } else { "" } };
    let tree = Tree { dirs: vec![Dir { name: root.clone().into(), parent: NONE, size: 0, files: 0, children: Vec::new(), big: Vec::new(), rest_n: 0, rest_size: 0, denied: false }], exts: HashMap::new() };
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 16);
    let s = Arc::new(Scan {
        root: root.clone(),
        tree: Mutex::new(tree),
        done: AtomicBool::new(false),
        cancel: AtomicBool::new(false),
        files: AtomicU64::new(0),
        folders: AtomicU64::new(0),
        bytes: AtomicU64::new(0),
        ms: AtomicU64::new(0),
        t0: Instant::now(),
        queue: Mutex::new(vec![(0, root)]),
        cv: Condvar::new(),
        busy: AtomicUsize::new(0),
        live: AtomicUsize::new(n),
    });
    for k in 0..n {
        let s = s.clone();
        let wake = wake.clone();
        std::thread::Builder::new().name(format!("diskscan{k}")).spawn(move || worker(&s, &*wake)).ok();
    }
    s
}

struct Listing {
    dirs: Vec<String>,
    files: Vec<(String, u64)>,
    denied: bool,
}

fn list(path: &str) -> Listing {
    let mut out = Listing { dirs: Vec::new(), files: Vec::new(), denied: false };
    let pat: Vec<u16> = format!("\\\\?\\{}\\*", path.trim_end_matches('\\')).encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut fd = WIN32_FIND_DATAW::default();
        let h = match FindFirstFileExW(PCWSTR(pat.as_ptr()), FindExInfoBasic, &mut fd as *mut _ as *mut _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) {
            Ok(h) => h,
            Err(_) => {
                out.denied = true;
                return out;
            }
        };
        loop {
            let len = fd.cFileName.iter().position(|&c| c == 0).unwrap_or(fd.cFileName.len());
            let name = &fd.cFileName[..len];
            let attr = fd.dwFileAttributes;
            let dot = name == [46] || name == [46, 46];
            if !dot {
                let reparse = attr & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0;
                if attr & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
                    if !reparse {
                        out.dirs.push(String::from_utf16_lossy(name));
                    }
                } else {
                    // online-only cloud files (OneDrive "available when online") take no space here
                    let cloud = attr & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_OFFLINE.0) != 0;
                    let size = if cloud { 0 } else { (fd.nFileSizeHigh as u64) << 32 | fd.nFileSizeLow as u64 };
                    out.files.push((String::from_utf16_lossy(name), size));
                }
            }
            if FindNextFileW(h, &mut fd).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    out
}

fn worker(s: &Scan, wake: &(dyn Fn() + Send + Sync)) {
    // background mode: low CPU and disk priority, so a scan never makes a game hitch
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
    let mut last_wake = Instant::now();
    loop {
        let job = {
            let mut q = s.queue.lock().unwrap();
            loop {
                if s.cancel.load(Ordering::Relaxed) {
                    break None;
                }
                if let Some(j) = q.pop() {
                    s.busy.fetch_add(1, Ordering::SeqCst);
                    break Some(j);
                }
                if s.busy.load(Ordering::SeqCst) == 0 {
                    break None;
                }
                q = s.cv.wait(q).unwrap();
            }
        };
        let Some((idx, path)) = job else {
            s.cv.notify_all();
            if s.live.fetch_sub(1, Ordering::SeqCst) == 1 {
                s.ms.store(s.t0.elapsed().as_millis() as u64, Ordering::Relaxed);
                s.done.store(true, Ordering::Relaxed);
                wake();
            }
            return;
        };
        let l = list(&path);
        let mut files = l.files;
        let own: u64 = files.iter().map(|f| f.1).sum();
        let nfiles = files.len() as u64;
        let mut exts: HashMap<String, (u64, u64)> = HashMap::new();
        for (n, sz) in &files {
            let e = match n.rfind('.') {
                Some(i) if i > 0 && n.len() - i <= 12 => n[i + 1..].to_ascii_lowercase(),
                _ => String::new(),
            };
            let x = exts.entry(e).or_default();
            x.0 += sz;
            x.1 += 1;
        }
        files.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        let rest: Vec<(String, u64)> = if files.len() > BIG { files.split_off(BIG) } else { Vec::new() };
        let mut jobs = Vec::with_capacity(l.dirs.len());
        {
            let mut t = s.tree.lock().unwrap();
            let base = t.dirs.len() as u32;
            for (k, d) in l.dirs.iter().enumerate() {
                t.dirs.push(Dir { name: d.as_str().into(), parent: idx, size: 0, files: 0, children: Vec::new(), big: Vec::new(), rest_n: 0, rest_size: 0, denied: false });
                jobs.push((base + k as u32, format!("{}\\{}", path.trim_end_matches('\\'), d)));
            }
            let me = &mut t.dirs[idx as usize];
            me.children = (base..base + l.dirs.len() as u32).collect();
            me.big = files.into_iter().map(|(n, z)| (n.into_boxed_str(), z)).collect();
            me.rest_n = rest.len() as u32;
            me.rest_size = rest.iter().map(|f| f.1).sum();
            me.denied = l.denied;
            let mut i = idx;
            while i != NONE {
                let d = &mut t.dirs[i as usize];
                d.size += own;
                d.files += nfiles;
                i = d.parent;
            }
            for (e, (b, n)) in exts {
                let x = t.exts.entry(e.into_boxed_str()).or_default();
                x.0 += b;
                x.1 += n;
            }
        }
        s.files.fetch_add(nfiles, Ordering::Relaxed);
        s.folders.fetch_add(1, Ordering::Relaxed);
        s.bytes.fetch_add(own, Ordering::Relaxed);
        {
            let mut q = s.queue.lock().unwrap();
            q.extend(jobs);
            s.busy.fetch_sub(1, Ordering::SeqCst);
        }
        s.cv.notify_all();
        if last_wake.elapsed().as_millis() > 100 {
            last_wake = Instant::now();
            wake();
        }
    }
}

#[derive(Clone, Debug)]
pub struct Drive {
    pub root: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

/// Fixed and removable drives with their size and free space.
pub fn drives() -> Vec<Drive> {
    let mut out = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let root = format!("{}:\\", (b'A' + i as u8) as char);
            let w: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            let kind = GetDriveTypeW(PCWSTR(w.as_ptr()));
            // 2 removable, 3 fixed
            if kind != 2 && kind != 3 {
                continue;
            }
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), None, Some(&mut total), Some(&mut free)).is_err() || total == 0 {
                continue;
            }
            let mut label = [0u16; 128];
            let _ = GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut label), None, None, None, None);
            let label = super::from_wide(&label);
            out.push(Drive { root, label, total, free, removable: kind == 2 });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// Scans a folder for real. `KT_SCAN=C:\ cargo test --release -- --ignored diskscan --nocapture`
    #[test]
    #[ignore]
    fn diskscan_live() {
        let root = std::env::var("KT_SCAN").unwrap_or_else(|_| std::env::var("USERPROFILE").unwrap());
        let s = super::start(&root, std::sync::Arc::new(|| {}));
        while !s.done.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let t = s.tree.lock().unwrap();
        println!("{}: {} files, {} folders, {} in {} ms", s.root, s.files.load(std::sync::atomic::Ordering::Relaxed), s.folders.load(std::sync::atomic::Ordering::Relaxed), super::super::human_size(t.dirs[0].size), s.elapsed_ms());
        let mut kids: Vec<_> = t.dirs[0].children.iter().map(|&c| (&t.dirs[c as usize].name, t.dirs[c as usize].size)).collect();
        kids.sort_by(|a, b| b.1.cmp(&a.1));
        for (n, z) in kids.iter().take(8) {
            println!("  {:>10}  {n}", super::super::human_size(*z));
        }
        assert_eq!(t.dirs[0].size, s.bytes.load(std::sync::atomic::Ordering::Relaxed));
        for d in super::drives() {
            println!("drive {} '{}' {} free of {}", d.root, d.label, super::super::human_size(d.free), super::super::human_size(d.total));
        }
    }
}

/// A finished, made-up scan of "C:\" for screenshot runs (--demo).
pub fn demo() -> Arc<Scan> {
    const G: u64 = 1 << 30;
    const M: u64 = 1 << 20;
    let mut t = Tree::default();
    let node = |t: &mut Tree, parent: u32, name: &str, files: &[(&str, u64)], rest: (u32, u64)| -> u32 {
        let i = t.dirs.len() as u32;
        t.dirs.push(Dir {
            name: name.into(),
            parent,
            size: files.iter().map(|f| f.1).sum::<u64>() + rest.1,
            files: files.len() as u64 + rest.0 as u64,
            children: Vec::new(),
            big: files.iter().map(|(n, s)| (Box::<str>::from(*n), *s)).collect(),
            rest_n: rest.0,
            rest_size: rest.1,
            denied: false,
        });
        if parent != NONE {
            t.dirs[parent as usize].children.push(i);
        }
        i
    };
    let root = node(&mut t, NONE, "C:\\", &[("pagefile.sys", 17 * G), ("hiberfil.sys", 12 * G + 800 * M), ("swapfile.sys", 256 * M)], (3, 2 * M));
    let users = node(&mut t, root, "Users", &[], (1, 1024));
    let me = node(&mut t, users, "Kainz", &[("NTUSER.DAT", 18 * M)], (40, 30 * M));
    let vids = node(&mut t, me, "Videos", &[("ranked-session-4k.mp4", 41 * G), ("trailer-final.mov", 22 * G + 300 * M), ("montage-v3.mp4", 9 * G)], (218, 61 * G));
    node(&mut t, vids, "Captures", &[("Apex 2026-12-19 21-14.mp4", 6 * G), ("Apex 2026-12-18 23-02.mp4", 5 * G)], (140, 38 * G));
    let appdata = node(&mut t, me, "AppData", &[], (0, 0));
    node(&mut t, appdata, "Local", &[], (52_000, 41 * G));
    node(&mut t, appdata, "Roaming", &[], (18_000, 9 * G));
    node(&mut t, me, "Downloads", &[("ubuntu-24.04-desktop-amd64.iso", 5 * G + 800 * M), ("blender-5.2.1-windows-x64.msi", 380 * M)], (311, 24 * G));
    node(&mut t, me, "Documents", &[], (2_100, 11 * G));
    node(&mut t, me, "Pictures", &[], (9_400, 7 * G + 200 * M));
    node(&mut t, me, "Music", &[], (1_200, 6 * G + 100 * M));
    node(&mut t, users, "Public", &[], (12, 40 * M));
    let pfx86 = node(&mut t, root, "Program Files (x86)", &[], (0, 0));
    let steam = node(&mut t, pfx86, "Steam", &[("steam.exe", 4 * M)], (900, 2 * G));
    let apps = node(&mut t, steam, "steamapps", &[], (40, 10 * M));
    let common = node(&mut t, apps, "common", &[], (0, 0));
    for (name, size) in [("Apex Legends", 78 * G), ("Counter-Strike 2", 58 * G), ("Baldur's Gate 3", 129 * G), ("Teardown", 6 * G), ("Hades II", 11 * G)] {
        node(&mut t, common, name, &[], (3_000, size));
    }
    node(&mut t, pfx86, "Microsoft", &[], (4_000, 3 * G));
    let pf = node(&mut t, root, "Program Files", &[], (0, 0));
    for (name, size) in [("NVIDIA Corporation", 3 * G), ("Blender Foundation", 1 * G + 400 * M), ("Microsoft Office", 4 * G + 100 * M), ("Adobe", 9 * G), ("Docker", 3 * G + 500 * M), ("WindowsApps", 21 * G)] {
        node(&mut t, pf, name, &[], (6_000, size));
    }
    let win = node(&mut t, root, "Windows", &[("explorer.exe", 5 * M)], (80, 300 * M));
    node(&mut t, win, "WinSxS", &[], (90_000, 12 * G));
    node(&mut t, win, "System32", &[], (21_000, 6 * G + 400 * M));
    node(&mut t, win, "Installer", &[], (900, 4 * G));
    node(&mut t, win, "SysWOW64", &[], (8_000, 1 * G + 600 * M));
    let code = node(&mut t, root, "Code", &[], (12, 400_000));
    for (name, size) in [("games", 61 * G), ("apex", 48 * G), ("minecraft", 37 * G), ("rust", 22 * G), ("apps", 18 * G), ("audio", 14 * G), ("ai", 31 * G)] {
        node(&mut t, code, name, &[], (120_000, size));
    }
    node(&mut t, root, "ProgramData", &[], (30_000, 18 * G));
    // sizes and file counts roll up (children always come after their parent)
    for i in (1..t.dirs.len()).rev() {
        let (s, f, par) = (t.dirs[i].size, t.dirs[i].files, t.dirs[i].parent as usize);
        t.dirs[par].size += s;
        t.dirs[par].files += f;
    }
    for (e, b, n) in [("mp4", 182 * G, 900), ("pak", 141 * G, 2_400), ("vpk", 52 * G, 1_100), ("dll", 31 * G, 61_000), ("sys", 30 * G, 900), ("mov", 22 * G, 14), ("rpak", 21 * G, 300), ("exe", 12 * G, 8_000), ("png", 9 * G, 120_000), ("iso", 6 * G, 2), ("wav", 5 * G, 3_000), ("rs", 1 * G, 40_000), ("", 4 * G, 30_000), ("json", 2 * G, 90_000), ("jpg", 3 * G, 22_000)] {
        t.exts.insert(e.into(), (b, n));
    }
    let (files, folders, bytes) = (t.dirs[0].files, t.dirs.len() as u64, t.dirs[0].size);
    Arc::new(Scan {
        root: "C:\\".into(),
        tree: Mutex::new(t),
        done: AtomicBool::new(true),
        cancel: AtomicBool::new(false),
        files: AtomicU64::new(files),
        folders: AtomicU64::new(folders),
        bytes: AtomicU64::new(bytes),
        ms: AtomicU64::new(6_820),
        t0: Instant::now(),
        queue: Mutex::new(Vec::new()),
        cv: Condvar::new(),
        busy: AtomicUsize::new(0),
        live: AtomicUsize::new(0),
    })
}
