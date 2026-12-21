//! KainzTools' own file index, so Find works without Everything: one walk of the fixed drives (several threads,
//! `FindFirstFileExW` with large fetches), kept in memory as packed records and saved to `findindex.bin` so the
//! next start is instant. Searches run over every name in parallel (a few ms per million files).
//!
//! It doesn't watch the disk: it rebuilds in the background when it's over 30 minutes old and Find is used, or
//! when asked. Junctions and symlinks are listed but not followed (AppData has a loop).

use super::everything::{Page, Row, SortBy};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};

const MAGIC: &[u8; 8] = b"KTFIDX03";
/// rebuild in the background when the index is older than this and Find is used
pub const STALE_MS: i64 = 30 * 60 * 1000;
const NO_PARENT: u32 = u32::MAX;

/// 24 bytes a file: size (48 bits), name length (15 bits) and the folder flag share one word.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Ent {
    bits: u64,
    /// FILETIME
    mtime: u64,
    name: u32,
    /// the folder it's in (index into `dirs`)
    dir: u32,
}

const SIZE_MASK: u64 = (1 << 48) - 1;

impl Ent {
    fn new(size: u64, mtime: u64, name: u32, dir: u32, len: usize, folder: bool) -> Ent {
        Ent { bits: size.min(SIZE_MASK) | (len.min(0x7FFF) as u64) << 48 | (folder as u64) << 63, mtime, name, dir }
    }
    fn size(&self) -> u64 {
        self.bits & SIZE_MASK
    }
    fn len(&self) -> usize {
        (self.bits >> 48 & 0x7FFF) as usize
    }
    fn folder(&self) -> bool {
        self.bits >> 63 != 0
    }
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Dir {
    parent: u32,
    name: u32,
    len: u16,
}

#[derive(Default)]
pub struct Index {
    names: Vec<u8>,
    ents: Vec<Ent>,
    dirs: Vec<Dir>,
    /// unix ms when the walk finished
    pub built: i64,
    pub roots: Vec<String>,
    /// each entry's place in A-Z name order (sorting by name is then a key sort)
    rank: Vec<u32>,
    /// each folder's place in A-Z full-path order, made on the first sort by path
    dir_rank: OnceLock<Vec<u32>>,
}

impl Index {
    pub fn len(&self) -> usize {
        self.ents.len()
    }
    fn name(&self, e: &Ent) -> &[u8] {
        &self.names[e.name as usize..e.name as usize + e.len()]
    }
    fn dir_name(&self, d: &Dir) -> &[u8] {
        &self.names[d.name as usize..d.name as usize + d.len as usize]
    }
    /// "C:\Users\me\Documents"
    pub fn dir_path(&self, id: u32) -> String {
        let mut parts = Vec::new();
        let mut d = id;
        while d != NO_PARENT && (d as usize) < self.dirs.len() {
            let r = &self.dirs[d as usize];
            parts.push(String::from_utf8_lossy(self.dir_name(r)).to_string());
            d = r.parent;
        }
        parts.reverse();
        let mut s = parts.join("\\");
        if parts.len() == 1 {
            s.push('\\');
        }
        s
    }
    fn dir_rank(&self) -> &[u32] {
        self.dir_rank.get_or_init(|| {
            let paths: Vec<String> = (0..self.dirs.len()).map(|d| self.dir_path(d as u32).to_lowercase()).collect();
            let mut order: Vec<u32> = (0..self.dirs.len() as u32).collect();
            order.sort_unstable_by(|a, b| paths[*a as usize].cmp(&paths[*b as usize]));
            let mut rank = vec![0u32; order.len()];
            for (r, d) in order.iter().enumerate() {
                rank[*d as usize] = r as u32;
            }
            rank
        })
    }
    /// A value per folder that its subfolders inherit: `own(d)` for the folder itself, OR-ed with its parents'.
    fn inherit(&self, own: impl Fn(u32) -> u64) -> Vec<u64> {
        const TODO: u64 = u64::MAX;
        let mut out = vec![TODO; self.dirs.len()];
        let mut chain = Vec::new();
        for d in 0..self.dirs.len() as u32 {
            let mut c = d;
            while c != NO_PARENT && out[c as usize] == TODO {
                chain.push(c);
                c = self.dirs[c as usize].parent;
            }
            let mut acc = if c == NO_PARENT { 0 } else { out[c as usize] };
            while let Some(x) = chain.pop() {
                acc |= own(x);
                out[x as usize] = acc;
            }
        }
        out
    }
    fn row(&self, i: u32) -> Row {
        let e = &self.ents[i as usize];
        Row { name: String::from_utf8_lossy(self.name(e)).to_string(), path: self.dir_path(e.dir), size: if e.folder() { -1 } else { e.size() as i64 }, modified: e.mtime, folder: e.folder() }
    }
    /// A-Z by name, ignoring ASCII case; done once per index on a background thread.
    fn make_rank(&mut self) {
        let mut order: Vec<u32> = (0..self.ents.len() as u32).collect();
        let key = |i: u32| self.name(&self.ents[i as usize]);
        order.sort_unstable_by(|a, b| cmp_ci(key(*a), key(*b)).then(a.cmp(b)));
        let mut rank = vec![0u32; order.len()];
        for (r, i) in order.iter().enumerate() {
            rank[*i as usize] = r as u32;
        }
        self.rank = rank;
    }
}

fn cmp_ci(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    a.iter().map(|c| c.to_ascii_lowercase()).cmp(b.iter().map(|c| c.to_ascii_lowercase()))
}

// ---------------------------------------------------------------- the shared index

fn slot() -> &'static RwLock<Option<Arc<Index>>> {
    static S: OnceLock<RwLock<Option<Arc<Index>>>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(None))
}
static SCANNING: AtomicBool = AtomicBool::new(false);
static LOADING: AtomicBool = AtomicBool::new(false);
static SEEN: AtomicU64 = AtomicU64::new(0);
/// bumps every time a new index goes live (searches re-run)
pub static GEN: AtomicU64 = AtomicU64::new(0);

pub fn current() -> Option<Arc<Index>> {
    slot().read().unwrap().clone()
}

pub struct Status {
    pub ready: bool,
    pub scanning: bool,
    /// files and folders seen by the running walk
    pub seen: u64,
    pub count: usize,
    pub built: i64,
}

pub fn status() -> Status {
    let cur = current();
    Status { ready: cur.is_some(), scanning: SCANNING.load(Ordering::Relaxed), seen: SEEN.load(Ordering::Relaxed), count: cur.as_ref().map_or(0, |i| i.len()), built: cur.as_ref().map_or(0, |i| i.built) }
}

fn cache_path() -> std::path::PathBuf {
    super::data_dir().join("findindex.bin")
}

/// What to index: drives (empty = every fixed drive) and whether to leave out developer/cache folders.
#[derive(Clone, Debug, PartialEq)]
pub struct Opts {
    pub drives: Vec<String>,
    pub skip_dev: bool,
}

impl Opts {
    fn sig(&self) -> Vec<String> {
        let mut r = roots_for(&self.drives);
        if !self.skip_dev {
            r.push("+dev".into());
        }
        r
    }
}

/// Make sure there's an index: load the saved one, rebuild it if it's missing, stale or for other drives.
/// Cheap to call every frame.
pub fn ensure(o: &Opts) {
    if !LOADING.swap(true, Ordering::Relaxed) {
        let o = o.clone();
        std::thread::spawn(move || {
            background_priority();
            if let Some(mut ix) = load(&cache_path()) {
                let stale = super::now_ms() - ix.built > STALE_MS || ix.roots != o.sig();
                ix.make_rank();
                *slot().write().unwrap() = Some(Arc::new(ix));
                GEN.fetch_add(1, Ordering::Relaxed);
                if stale {
                    rebuild(&o);
                }
            } else {
                rebuild(&o);
            }
        });
        return;
    }
    if let Some(ix) = current() {
        if (super::now_ms() - ix.built > STALE_MS || ix.roots != o.sig()) && !SCANNING.load(Ordering::Relaxed) {
            rebuild(o);
        }
    }
}

/// Walk the drives again in the background; the old index answers until the new one is ready.
pub fn rebuild(o: &Opts) {
    if SCANNING.swap(true, Ordering::Relaxed) {
        return;
    }
    let o = o.clone();
    std::thread::Builder::new()
        .name("fileindex".into())
        .spawn(move || {
            background_priority();
            SEEN.store(0, Ordering::Relaxed);
            let mut ix = scan(&roots_for(&o.drives), o.skip_dev, &SEEN);
            ix.roots = o.sig();
            let _ = save(&ix, &cache_path());
            ix.make_rank();
            *slot().write().unwrap() = Some(Arc::new(ix));
            GEN.fetch_add(1, Ordering::Relaxed);
            SCANNING.store(false, Ordering::Relaxed);
        })
        .ok();
}

fn background_priority() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

/// Fixed drives ("C:", "D:").
pub fn fixed_drives() -> Vec<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:", (b'A' + i) as char))
        .filter(|d| {
            let w: Vec<u16> = format!("{d}\\").encode_utf16().chain([0]).collect();
            unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == 3 } // DRIVE_FIXED
        })
        .collect()
}

/// The chosen drives that exist, or every fixed drive when none are chosen.
pub fn roots_for(chosen: &[String]) -> Vec<String> {
    let fixed = fixed_drives();
    let pick: Vec<String> = fixed.iter().filter(|d| chosen.iter().any(|c| c.eq_ignore_ascii_case(d))).cloned().collect();
    if pick.is_empty() {
        fixed
    } else {
        pick
    }
}

// ---------------------------------------------------------------- walking

/// What one walker thread collects; dir ids are (worker << 27) | local index until merged.
#[derive(Default)]
struct Shard {
    names: Vec<u8>,
    ents: Vec<Ent>,
    dirs: Vec<Dir>,
}

const SHIFT: u32 = 27;

struct Queue {
    todo: Mutex<(Vec<(u32, Vec<u16>)>, usize)>,
    cv: Condvar,
}

/// Folders not worth listing: huge, internal, or not readable anyway. `name` is the folder's own name.
fn skip(path: &[u16], name: &[u16], dev: bool) -> bool {
    let n = String::from_utf16_lossy(name).to_lowercase();
    if dev && matches!(n.as_str(), "node_modules" | ".git" | "__pycache__" | ".gradle" | ".pnpm-store" | ".svn" | ".hg") {
        return true;
    }
    if !matches!(n.as_str(), "winsxs" | "system volume information" | "$recycle.bin" | "installer" | "servicing" | "$windows.~ws" | "$windows.~bt") {
        return false;
    }
    let s = String::from_utf16_lossy(path).to_lowercase();
    let tail = s.get(2..).unwrap_or("");
    matches!(tail, "\\windows\\winsxs" | "\\system volume information" | "\\$recycle.bin" | "\\windows\\installer" | "\\windows\\servicing" | "\\$windows.~ws" | "\\$windows.~bt")
}

pub fn scan(roots: &[String], skip_dev: bool, seen: &AtomicU64) -> Index {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    let mut root_shard = Shard::default();
    let mut todo = Vec::new();
    for r in roots {
        let id = root_shard.dirs.len() as u32;
        let off = root_shard.names.len() as u32;
        root_shard.names.extend(r.as_bytes());
        root_shard.dirs.push(Dir { parent: NO_PARENT, name: off, len: r.len() as u16 });
        todo.push((id, format!("{r}\\").encode_utf16().collect::<Vec<u16>>()));
    }
    let q = Arc::new(Queue { todo: Mutex::new((todo, 0)), cv: Condvar::new() });
    let shards: Vec<Shard> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|w| {
                let q = q.clone();
                s.spawn(move || {
                    background_priority();
                    walker(w as u32 + 1, &q, skip_dev, seen)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    merge(root_shard, shards, roots)
}

fn walker(me: u32, q: &Queue, skip_dev: bool, seen: &AtomicU64) -> Shard {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::*;
    let mut sh = Shard::default();
    loop {
        let job = {
            let mut g = q.todo.lock().unwrap();
            loop {
                if let Some(j) = g.0.pop() {
                    g.1 += 1;
                    break Some(j);
                }
                if g.1 == 0 {
                    break None;
                }
                g = q.cv.wait(g).unwrap();
            }
        };
        let Some((dir_id, path)) = job else {
            q.cv.notify_all();
            return sh;
        };
        let mut pat = path.clone();
        pat.extend("*".encode_utf16());
        pat.push(0);
        let mut found: Vec<(u32, Vec<u16>)> = Vec::new();
        unsafe {
            let mut fd = WIN32_FIND_DATAW::default();
            if let Ok(h) = FindFirstFileExW(PCWSTR(pat.as_ptr()), FindExInfoBasic, &mut fd as *mut _ as *mut _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) {
                loop {
                    let n = fd.cFileName.iter().position(|c| *c == 0).unwrap_or(fd.cFileName.len());
                    let wname = &fd.cFileName[..n];
                    let dot = wname == [b'.' as u16] || wname == [b'.' as u16, b'.' as u16];
                    if !dot {
                        let name = String::from_utf16_lossy(wname);
                        let off = sh.names.len() as u32;
                        sh.names.extend(name.as_bytes());
                        let len = name.len().min(0x7FFF);
                        let attr = fd.dwFileAttributes;
                        let is_dir = attr & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                        let mtime = (fd.ftLastWriteTime.dwHighDateTime as u64) << 32 | fd.ftLastWriteTime.dwLowDateTime as u64;
                        let size = (fd.nFileSizeHigh as u64) << 32 | fd.nFileSizeLow as u64;
                        sh.ents.push(Ent::new(size, mtime, off, dir_id, len, is_dir));
                        if is_dir && attr & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                            let mut child = path.clone();
                            child.extend_from_slice(wname);
                            if !skip(&child, wname, skip_dev) {
                                let local = sh.dirs.len() as u32;
                                sh.dirs.push(Dir { parent: dir_id, name: off, len: len as u16 });
                                child.push(b'\\' as u16);
                                found.push((me << SHIFT | local, child));
                            }
                        }
                    }
                    if FindNextFileW(h, &mut fd).is_err() {
                        break;
                    }
                }
                let _ = FindClose(h);
            }
        }
        seen.fetch_add(found.len() as u64 + 1, Ordering::Relaxed);
        let mut g = q.todo.lock().unwrap();
        g.0.extend(found);
        g.1 -= 1;
        q.cv.notify_all();
    }
}

/// Stitch the shards together: one names buffer, global dir ids.
fn merge(root: Shard, shards: Vec<Shard>, roots: &[String]) -> Index {
    // dir id bases: roots first, then each worker's dirs
    let mut base = vec![0u32; shards.len() + 1];
    let mut next = root.dirs.len() as u32;
    for (i, s) in shards.iter().enumerate() {
        base[i + 1] = next;
        next += s.dirs.len() as u32;
    }
    let map = |id: u32| -> u32 {
        if id == NO_PARENT {
            return NO_PARENT;
        }
        let w = (id >> SHIFT) as usize;
        base[w] + (id & ((1 << SHIFT) - 1))
    };
    let total_names: usize = root.names.len() + shards.iter().map(|s| s.names.len()).sum::<usize>();
    let mut ix = Index { names: Vec::with_capacity(total_names), ents: Vec::with_capacity(shards.iter().map(|s| s.ents.len()).sum()), dirs: Vec::with_capacity(next as usize), built: super::now_ms(), roots: roots.to_vec(), rank: Vec::new(), dir_rank: OnceLock::new() };
    ix.names.extend_from_slice(&root.names);
    ix.dirs.extend(root.dirs.iter().copied());
    for s in shards {
        let off = ix.names.len() as u32;
        ix.names.extend_from_slice(&s.names);
        ix.dirs.extend(s.dirs.iter().map(|d| Dir { parent: map(d.parent), name: d.name + off, len: d.len }));
        ix.ents.extend(s.ents.iter().map(|e| Ent { dir: map(e.dir), name: e.name + off, ..*e }));
    }
    ix
}

// ---------------------------------------------------------------- saving

/// The index goes into one deflated zip entry: file names shrink about 4x, and C: is often short on space.
fn save(ix: &Index, path: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    {
        let mut z = zip::ZipWriter::new(std::io::BufWriter::new(std::fs::File::create(&tmp)?));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1)).large_file(true);
        z.start_file("index.bin", opts).map_err(std::io::Error::other)?;
        let mut f = std::io::BufWriter::with_capacity(1 << 20, &mut z);
        f.write_all(MAGIC)?;
        f.write_all(&ix.built.to_le_bytes())?;
        let roots = ix.roots.join("|");
        f.write_all(&(roots.len() as u32).to_le_bytes())?;
        f.write_all(roots.as_bytes())?;
        for n in [ix.names.len(), ix.ents.len(), ix.dirs.len()] {
            f.write_all(&(n as u64).to_le_bytes())?;
        }
        f.write_all(&ix.names)?;
        for e in &ix.ents {
            f.write_all(&e.bits.to_le_bytes())?;
            f.write_all(&e.mtime.to_le_bytes())?;
            f.write_all(&e.name.to_le_bytes())?;
            f.write_all(&e.dir.to_le_bytes())?;
        }
        for d in &ix.dirs {
            f.write_all(&d.parent.to_le_bytes())?;
            f.write_all(&d.name.to_le_bytes())?;
            f.write_all(&d.len.to_le_bytes())?;
        }
        f.flush()?;
        drop(f);
        z.finish().map_err(std::io::Error::other)?;
    }
    std::fs::rename(&tmp, path)
}

fn load(path: &std::path::Path) -> Option<Index> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
    let mut entry = z.by_name("index.bin").ok()?;
    let mut b = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut b).ok()?;
    let mut o = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(o..o + n)?;
        o += n;
        Some(s)
    };
    if take(8)? != MAGIC {
        return None;
    }
    let u64_ = |s: &[u8]| u64::from_le_bytes(s.try_into().unwrap());
    let built = u64_(take(8)?) as i64;
    let rl = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    let roots: Vec<String> = String::from_utf8_lossy(take(rl)?).split('|').filter(|s| !s.is_empty()).map(String::from).collect();
    let (nn, ne, nd) = (u64_(take(8)?) as usize, u64_(take(8)?) as usize, u64_(take(8)?) as usize);
    let names = take(nn)?.to_vec();
    let eb = take(ne.checked_mul(24)?)?;
    let ents = eb.chunks_exact(24).map(|c| Ent { bits: u64_(&c[0..8]), mtime: u64_(&c[8..16]), name: u32::from_le_bytes(c[16..20].try_into().unwrap()), dir: u32::from_le_bytes(c[20..24].try_into().unwrap()) }).collect();
    let db = take(nd.checked_mul(10)?)?;
    let dirs = db.chunks_exact(10).map(|c| Dir { parent: u32::from_le_bytes(c[0..4].try_into().unwrap()), name: u32::from_le_bytes(c[4..8].try_into().unwrap()), len: u16::from_le_bytes(c[8..10].try_into().unwrap()) }).collect();
    let ix = Index { names, ents, dirs, built, roots, rank: Vec::new(), dir_rank: OnceLock::new() };
    // a damaged file must not index out of bounds later
    let ok = ix.ents.iter().all(|e| (e.name as usize + e.len()) <= ix.names.len() && (e.dir as usize) < ix.dirs.len()) && ix.dirs.iter().all(|d| (d.parent == NO_PARENT || (d.parent as usize) < ix.dirs.len()) && (d.name as usize + d.len as usize) <= ix.names.len());
    ok.then_some(ix)
}

// ---------------------------------------------------------------- searching

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    All,
    Files,
    Folders,
    /// lower-case extensions without the dot
    Exts(Vec<String>),
}

/// Extensions behind Find's filter chips (the same groups as Everything's doc:, pic:, ... macros).
pub fn kind_for(filter_macro: &str) -> Kind {
    let e = |l: &[&str]| Kind::Exts(l.iter().map(|s| s.to_string()).collect());
    match filter_macro {
        "folder:" => Kind::Folders,
        "file:" => Kind::Files,
        "doc:" => e(&["c", "chm", "cpp", "csv", "cxx", "doc", "docm", "docx", "dot", "dotm", "dotx", "h", "hpp", "htm", "html", "hxx", "ini", "java", "lua", "md", "mht", "mhtml", "odt", "pdf", "potx", "potm", "ppam", "ppsm", "ppsx", "pps", "ppt", "pptm", "pptx", "rtf", "sldm", "sldx", "thmx", "txt", "vsd", "wpd", "wps", "wri", "xlam", "xls", "xlsb", "xlsm", "xlsx", "xltm", "xltx", "xml"]),
        "pic:" => e(&["ani", "bmp", "gif", "ico", "jpe", "jpeg", "jpg", "pcx", "png", "psd", "tga", "tif", "tiff", "webp", "wmf", "heic", "avif", "svg"]),
        "audio:" => e(&["aac", "ac3", "aif", "aifc", "aiff", "au", "cda", "dts", "fla", "flac", "it", "m1a", "m2a", "m3u", "m4a", "mid", "midi", "mka", "mod", "mp2", "mp3", "mpa", "ogg", "opus", "ra", "rmi", "spc", "snd", "umx", "voc", "wav", "wma", "xm"]),
        "video:" => e(&["3g2", "3gp", "3gp2", "3gpp", "amr", "amv", "asf", "avi", "bdmv", "bik", "d2v", "divx", "drc", "dsa", "dsm", "dss", "dsv", "evo", "f4v", "flc", "fli", "flic", "flv", "hdmov", "ifo", "ivf", "m1v", "m2p", "m2t", "m2ts", "m2v", "m4b", "m4p", "m4v", "mkv", "mp2v", "mp4", "mp4v", "mpe", "mpeg", "mpg", "mpls", "mpv2", "mpv4", "mov", "mts", "ogm", "ogv", "pss", "pva", "qt", "ram", "ratdvd", "rm", "rmm", "rmvb", "roq", "rpm", "smil", "smk", "swf", "tp", "tpr", "ts", "vob", "vp6", "webm", "wm", "wmp", "wmv"]),
        "zip:" => e(&["7z", "ace", "arj", "bz2", "cab", "gz", "gzip", "jar", "r00", "r01", "r02", "r03", "r04", "r05", "r06", "r07", "r08", "r09", "r10", "r11", "r12", "r13", "r14", "r15", "r16", "r17", "r18", "r19", "r20", "r21", "r22", "r23", "r24", "r25", "r26", "r27", "r28", "r29", "rar", "tar", "tgz", "z", "zip", "xz", "zst"]),
        "exe:" => e(&["bat", "cmd", "exe", "msi", "msp", "scr", "lnk", "appx", "msix"]),
        _ => Kind::All,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    /// words that must all appear (lower-case unless `case`)
    pub words: Vec<String>,
    pub case: bool,
    pub whole: bool,
    /// a word may match the folder path instead of the name
    pub path: bool,
    pub kind: Kind,
    /// the "recent" view: modified after this FILETIME, inside one of these folders (lower-case)
    pub recent: Option<(u64, Vec<String>)>,
}

impl Query {
    /// Words from the box; `ext:png` (or `ext:png;jpg`) narrows to extensions, `*.png` too.
    pub fn parse(text: &str, kind: Kind, case: bool, whole: bool, path: bool) -> Query {
        let mut q = Query { case, whole, path, kind, ..Default::default() };
        for t in text.split_whitespace() {
            let t = t.trim_matches('"');
            if let Some(e) = t.strip_prefix("ext:") {
                q.kind = Kind::Exts(e.split([';', ',']).filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect());
            } else if let Some(e) = t.strip_prefix("*.").filter(|e| !e.contains(['*', '?'])) {
                q.kind = Kind::Exts(vec![e.to_lowercase()]);
            } else if !t.trim_matches('*').is_empty() {
                // "*report*" means the same as "report" here
                let t = t.trim_matches('*');
                q.words.push(if case { t.to_string() } else { t.to_lowercase() });
            }
        }
        q
    }
}

/// Find `w` in `hay`, ASCII case-insensitive unless `case` (non-ASCII letters must match exactly).
fn find(hay: &[u8], w: &[u8], case: bool, whole: bool) -> bool {
    if w.is_empty() {
        return true;
    }
    if w.len() > hay.len() {
        return false;
    }
    let first = w[0];
    'outer: for i in 0..=hay.len() - w.len() {
        let h0 = if case { hay[i] } else { hay[i].to_ascii_lowercase() };
        if h0 != first {
            continue;
        }
        for j in 1..w.len() {
            let h = if case { hay[i + j] } else { hay[i + j].to_ascii_lowercase() };
            if h != w[j] {
                continue 'outer;
            }
        }
        if whole {
            let before = i == 0 || !hay[i - 1].is_ascii_alphanumeric();
            let after = i + w.len() == hay.len() || !hay[i + w.len()].is_ascii_alphanumeric();
            if !(before && after) {
                continue;
            }
        }
        return true;
    }
    false
}

fn ext_of(name: &[u8]) -> Option<&[u8]> {
    let dot = name.iter().rposition(|c| *c == b'.')?;
    (dot > 0 && dot + 1 < name.len()).then(|| &name[dot + 1..])
}

impl Index {
    /// Every match, sorted. Runs on all cores.
    pub fn search(&self, q: &Query, sort: SortBy, desc: bool) -> Vec<u32> {
        let words: Vec<&[u8]> = q.words.iter().map(|w| w.as_bytes()).collect();
        // which words each folder's path holds (a bit per word), when the path counts
        let dir_bits: Option<Vec<u64>> = (q.path && !words.is_empty()).then(|| {
            self.inherit(|d| {
                let n = self.dir_name(&self.dirs[d as usize]);
                words.iter().take(64).enumerate().fold(0u64, |m, (i, w)| if find(n, w, q.case, q.whole) { m | 1 << i } else { m })
            })
        });
        // the recent view: folders inside one of the given ones
        let in_recent: Option<Vec<u64>> = q.recent.as_ref().map(|(_, roots)| {
            let tops: Vec<u32> = (0..self.dirs.len() as u32)
                .filter(|d| {
                    let n = self.dir_name(&self.dirs[*d as usize]);
                    roots.iter().any(|r| r.rsplit('\\').next().is_some_and(|last| n.eq_ignore_ascii_case(last.as_bytes())) && self.dir_path(*d).eq_ignore_ascii_case(r))
                })
                .collect();
            self.inherit(|d| tops.contains(&d) as u64)
        });
        let exts: Vec<&[u8]> = match &q.kind {
            Kind::Exts(v) => v.iter().map(|s| s.as_bytes()).collect(),
            _ => Vec::new(),
        };
        let test = |i: usize| -> bool {
            let e = &self.ents[i];
            let dir = e.folder();
            match &q.kind {
                Kind::Folders if !dir => return false,
                Kind::Files if dir => return false,
                Kind::Exts(_) => {
                    if dir {
                        return false;
                    }
                    match ext_of(self.name(e)) {
                        Some(x) if exts.iter().any(|w| x.eq_ignore_ascii_case(w)) => {}
                        _ => return false,
                    }
                }
                _ => {}
            }
            if let Some((after, _)) = &q.recent {
                if dir || e.mtime < *after || in_recent.as_ref().unwrap()[e.dir as usize] == 0 || self.name(e).eq_ignore_ascii_case(b"desktop.ini") {
                    return false;
                }
            }
            let name = self.name(e);
            words.iter().enumerate().all(|(wi, w)| find(name, w, q.case, q.whole) || dir_bits.as_ref().is_some_and(|b| wi < 64 && b[e.dir as usize] & (1 << wi) != 0))
        };
        let n = self.ents.len();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
        let chunk = n.div_ceil(threads).max(1);
        let mut hits: Vec<u32> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..threads).map(|t| s.spawn(move || (t * chunk..((t + 1) * chunk).min(n)).filter(|i| test(*i)).map(|i| i as u32).collect::<Vec<u32>>())).collect();
            hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        });
        self.sort(&mut hits, sort, desc);
        hits
    }

    fn name_key(&self, i: u32) -> u64 {
        match self.rank.get(i as usize) {
            Some(r) => *r as u64,
            None => i as u64,
        }
    }

    fn sort(&self, hits: &mut [u32], sort: SortBy, desc: bool) {
        match sort {
            SortBy::Name if self.rank.is_empty() => hits.sort_unstable_by(|a, b| cmp_ci(self.name(&self.ents[*a as usize]), self.name(&self.ents[*b as usize]))),
            SortBy::Name => hits.sort_unstable_by_key(|i| self.rank[*i as usize]),
            SortBy::Path => {
                let dr = self.dir_rank();
                hits.sort_unstable_by_key(|i| (dr[self.ents[*i as usize].dir as usize], self.name_key(*i)));
            }
            SortBy::Size => hits.sort_unstable_by_key(|i| {
                let e = &self.ents[*i as usize];
                (if e.folder() { 0 } else { e.size() }, self.name_key(*i))
            }),
            SortBy::Modified => hits.sort_unstable_by_key(|i| (self.ents[*i as usize].mtime, self.name_key(*i))),
        }
        if desc {
            hits.reverse();
        }
    }
}

/// The last search's hits, so scrolling asks for pages without searching again.
fn last() -> &'static Mutex<Option<(String, u64, Arc<Vec<u32>>)>> {
    static L: OnceLock<Mutex<Option<(String, u64, Arc<Vec<u32>>)>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(None))
}

/// One page of results for Find. `key` identifies the search (same key = same hits, only another page).
pub fn query_page(key: &str, q: &Query, sort: SortBy, desc: bool, offset: u32, max: u32) -> Result<Page, String> {
    let ix = current().ok_or("The file index is still being built")?;
    let gen = GEN.load(Ordering::Relaxed);
    let hits = {
        let cached = last().lock().unwrap().clone();
        match cached {
            Some((k, g, h)) if k == key && g == gen => h,
            _ => {
                let h = Arc::new(ix.search(q, sort, desc));
                *last().lock().unwrap() = Some((key.to_string(), gen, h.clone()));
                h
            }
        }
    };
    let rows = hits.iter().skip(offset as usize).take(max as usize).map(|i| ix.row(*i)).collect();
    Ok(Page { total: hits.len().min(u32::MAX as usize) as u32, offset, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("kt-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for p in ["a/notes", "a/photos/2024", "b"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        for (p, n) in [("a/notes/Todo.txt", 10), ("a/notes/shopping list.md", 20), ("a/photos/2024/beach.PNG", 3000), ("a/photos/2024/dog.jpg", 2000), ("b/setup.exe", 50), ("b/readme.txt", 5)] {
            std::fs::write(d.join(p), vec![b'x'; n]).unwrap();
        }
        d
    }

    #[test]
    fn index_search_save_load() {
        let d = tree();
        let root = d.to_string_lossy().trim_end_matches('\\').to_string();
        let mut ix = scan(&[root.clone()], true, &AtomicU64::new(0));
        ix.make_rank();
        // 6 files + 5 folders (a, notes, photos, 2024, b)
        assert_eq!(ix.len(), 11);
        let names = |hits: &[u32]| hits.iter().map(|i| ix.row(*i).name).collect::<Vec<_>>();
        let q = |t: &str, k: Kind| Query::parse(t, k, false, false, false);
        assert_eq!(names(&ix.search(&q("txt", Kind::All), SortBy::Name, false)), ["readme.txt", "Todo.txt"]);
        assert_eq!(names(&ix.search(&q("", kind_for("pic:")), SortBy::Size, true)), ["beach.PNG", "dog.jpg"]);
        assert_eq!(names(&ix.search(&q("ext:exe", Kind::All), SortBy::Name, false)), ["setup.exe"]);
        assert_eq!(names(&ix.search(&q("", Kind::Folders), SortBy::Name, false)), ["2024", "a", "b", "notes", "photos"]);
        // two words, both must match; case-insensitive
        assert_eq!(names(&ix.search(&q("LIST shop", Kind::All), SortBy::Name, false)), ["shopping list.md"]);
        // path matching: "photos" finds what's inside the folder too
        let pq = Query::parse("photos dog", Kind::All, false, false, true);
        assert_eq!(names(&ix.search(&pq, SortBy::Name, false)), ["dog.jpg"]);
        // whole words
        let wq = Query::parse("list", Kind::All, false, true, false);
        assert_eq!(names(&ix.search(&wq, SortBy::Name, false)), ["shopping list.md"]);
        let wq = Query::parse("shop", Kind::All, false, true, false);
        assert!(ix.search(&wq, SortBy::Name, false).is_empty());
        // full paths come back right
        let hit = ix.search(&q("dog", Kind::All), SortBy::Name, false)[0];
        assert_eq!(ix.row(hit).full(), format!("{root}\\a\\photos\\2024\\dog.jpg"));
        // save + load round trip
        let f = d.join("ix.bin");
        save(&ix, &f).unwrap();
        let mut back = load(&f).unwrap();
        back.make_rank();
        assert_eq!(back.len(), ix.len());
        assert_eq!(back.roots, vec![root.clone()]);
        let hit = back.search(&q("dog", Kind::All), SortBy::Name, false)[0];
        assert_eq!(back.row(hit).full(), format!("{root}\\a\\photos\\2024\\dog.jpg"));
        assert_eq!(back.row(hit).size, 2000);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Walk the real C: drive and time a few searches: `cargo test --release -- --ignored index_live --nocapture`
    #[test]
    #[ignore]
    fn index_live() {
        let t = std::time::Instant::now();
        let mut ix = scan(&["C:".to_string()], std::env::var("KT_DEV").is_err(), &AtomicU64::new(0));
        println!("C: {} entries, {} dirs, {} MB names, in {:.1} s", ix.len(), ix.dirs.len(), ix.names.len() / 1_000_000, t.elapsed().as_secs_f64());
        let t = std::time::Instant::now();
        ix.make_rank();
        println!("  name rank in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        for (s, path, sort) in [("notepad.exe", false, SortBy::Name), ("readme", false, SortBy::Name), ("ext:dll", false, SortBy::Name), ("", false, SortBy::Name), ("", false, SortBy::Path), ("windows notepad", true, SortBy::Name)] {
            let t = std::time::Instant::now();
            let n = ix.search(&Query::parse(s, Kind::All, false, false, path), sort, false).len();
            println!("  {s:?} path:{path} {sort:?}: {n} hits in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        }
        let up = std::env::var("USERPROFILE").unwrap();
        let mut rq = Query::parse("", Kind::Files, false, false, false);
        rq.recent = Some((0, ["Desktop", "Documents", "Downloads"].iter().map(|d| format!("{up}\\{d}")).collect()));
        let t = std::time::Instant::now();
        let n = ix.search(&rq, SortBy::Modified, true).len();
        println!("  recent view: {n} hits in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        // KT_INDEX_OUT=<data dir>\findindex.bin leaves a ready index there (for screenshots)
        if let Ok(out) = std::env::var("KT_INDEX_OUT") {
            ix.roots = vec!["C:".into()];
            save(&ix, std::path::Path::new(&out)).unwrap();
        }
        let f = std::env::temp_dir().join("kt-index-live.bin");
        let t = std::time::Instant::now();
        save(&ix, &f).unwrap();
        let size = std::fs::metadata(&f).unwrap().len();
        let t2 = std::time::Instant::now();
        let back = load(&f).unwrap();
        println!("  saved {} MB in {:.0} ms, loaded in {:.0} ms ({} entries)", size / 1_000_000, (t2 - t).as_secs_f64() * 1000.0, t2.elapsed().as_secs_f64() * 1000.0, back.len());
        let _ = std::fs::remove_file(&f);
    }
}
