//! voidtools Everything over its IPC (the same protocol the Everything SDK and es.exe use): find the
//! "EVERYTHING_TASKBAR_NOTIFICATION" window, send it an EVERYTHING_IPC_QUERY2 with WM_COPYDATA, and Everything
//! answers with WM_COPYDATA to our own (hidden) window. Results come straight from Everything's index, so a search
//! over every file on the PC takes milliseconds. Blocking: call from a worker thread.
//!
//! Find falls back to KainzTools' own index (sys::fileindex) when Everything isn't running.

use std::cell::RefCell;
use std::sync::atomic::Ordering;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const COPYDATA_QUERY2W: usize = 18;
const REPLY_ID: u32 = 0x4B54_4631; // "KTF1"
const REQ_NAME: u32 = 0x1;
const REQ_PATH: u32 = 0x2;
const REQ_SIZE: u32 = 0x10;
const REQ_DATE_MODIFIED: u32 = 0x40;
const ITEM_FOLDER: u32 = 0x1;
const ITEM_DRIVE: u32 = 0x2;

pub const MATCH_CASE: u32 = 0x1;
pub const WHOLE_WORD: u32 = 0x2;
pub const MATCH_PATH: u32 = 0x4;
pub const REGEX: u32 = 0x8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum SortBy {
    #[default]
    Name,
    Path,
    Size,
    Modified,
}

impl SortBy {
    /// EVERYTHING_SORT_* ids
    fn id(self, desc: bool) -> u32 {
        let base = match self {
            SortBy::Name => 1,
            SortBy::Path => 3,
            SortBy::Size => 5,
            SortBy::Modified => 13,
        };
        base + desc as u32
    }
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub name: String,
    /// the folder it's in
    pub path: String,
    /// bytes; -1 for folders (Everything doesn't size them unless indexed)
    pub size: i64,
    /// FILETIME (100 ns since 1601), 0 = unknown
    pub modified: u64,
    pub folder: bool,
}

impl Row {
    pub fn full(&self) -> String {
        if self.path.is_empty() {
            self.name.clone()
        } else if self.path.ends_with('\\') {
            format!("{}{}", self.path, self.name)
        } else {
            format!("{}\\{}", self.path, self.name)
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub total: u32,
    pub offset: u32,
    pub rows: Vec<Row>,
}

pub fn running() -> bool {
    unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), None).is_ok_and(|h| !h.0.is_null()) }
}

thread_local! {
    static REPLY: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn reply_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        let cds = &*(lp.0 as *const COPYDATASTRUCT);
        if cds.dwData == REPLY_ID as usize && !cds.lpData.is_null() {
            let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize).to_vec();
            REPLY.with(|r| *r.borrow_mut() = Some(bytes));
            return LRESULT(1);
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// One page of results. `search` uses Everything's own syntax (ext:, size:, folder:, wildcards...).
pub fn query(search: &str, flags: u32, sort: SortBy, desc: bool, offset: u32, max: u32) -> Result<Page, String> {
    unsafe {
        let ev = FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), None).map_err(|_| "Everything isn't running".to_string())?;
        if ev.0.is_null() {
            return Err("Everything isn't running".into());
        }
        let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        static REG: std::sync::Once = std::sync::Once::new();
        REG.call_once(|| {
            let wc = WNDCLASSW { lpfnWndProc: Some(reply_proc), hInstance: hinst.into(), lpszClassName: w!("KainzToolsFind"), ..Default::default() };
            RegisterClassW(&wc);
        });
        // a plain hidden popup (never shown): Everything replies with SendMessage, which needs a real window
        let me = CreateWindowExW(WS_EX_TOOLWINDOW, w!("KainzToolsFind"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None).map_err(|e| e.to_string())?;
        REPLY.with(|r| *r.borrow_mut() = None);

        // EVERYTHING_IPC_QUERY2 + the search text (UTF-16, null-terminated)
        let mut buf: Vec<u8> = Vec::new();
        for v in [me.0 as usize as u32, REPLY_ID, flags, offset, max, REQ_NAME | REQ_PATH | REQ_SIZE | REQ_DATE_MODIFIED, sort.id(desc)] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for u in search.encode_utf16().chain(std::iter::once(0)) {
            buf.extend_from_slice(&u.to_le_bytes());
        }
        let cds = COPYDATASTRUCT { dwData: COPYDATA_QUERY2W, cbData: buf.len() as u32, lpData: buf.as_ptr() as *mut _ };
        let ok = SendMessageW(ev, WM_COPYDATA, Some(WPARAM(me.0 as usize)), Some(LPARAM(&cds as *const _ as isize)));
        if ok.0 == 0 {
            let _ = DestroyWindow(me);
            return Err("Everything refused the query (is it the 1.4+ version?)".into());
        }
        // pump until the reply lands (Everything sends it from its own thread)
        let t0 = std::time::Instant::now();
        let mut msg = MSG::default();
        let bytes = loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if let Some(b) = REPLY.with(|r| r.borrow_mut().take()) {
                break Some(b);
            }
            if t0.elapsed().as_secs_f32() > 5.0 {
                break None;
            }
            let _ = MsgWaitForMultipleObjects(None, false, 20, QS_ALLINPUT);
        };
        let _ = DestroyWindow(me);
        parse(&bytes.ok_or("Everything didn't answer in 5 s")?)
    }
}

fn parse(b: &[u8]) -> Result<Page, String> {
    let u32_at = |o: usize| -> Option<u32> { b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])) };
    let u64_at = |o: usize| -> Option<u64> { b.get(o..o + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap())) };
    let bad = || "Couldn't read Everything's answer".to_string();
    let (total, num, offset, req) = (u32_at(0).ok_or_else(bad)?, u32_at(4).ok_or_else(bad)?, u32_at(8).ok_or_else(bad)?, u32_at(12).ok_or_else(bad)?);
    let mut rows = Vec::with_capacity(num as usize);
    for i in 0..num as usize {
        let item = 20 + i * 8;
        let (flags, mut o) = (u32_at(item).ok_or_else(bad)?, u32_at(item + 4).ok_or_else(bad)? as usize);
        let mut string = |o: &mut usize| -> Option<String> {
            let len = u32_at(*o)? as usize;
            let s = b.get(*o + 4..*o + 4 + len * 2)?;
            *o += 4 + (len + 1) * 2;
            Some(String::from_utf16_lossy(&s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
        };
        let mut row = Row { folder: flags & (ITEM_FOLDER | ITEM_DRIVE) != 0, size: -1, ..Default::default() };
        if req & REQ_NAME != 0 {
            row.name = string(&mut o).ok_or_else(bad)?;
        }
        if req & REQ_PATH != 0 {
            row.path = string(&mut o).ok_or_else(bad)?;
        }
        if req & REQ_SIZE != 0 {
            let v = u64_at(o).ok_or_else(bad)? as i64;
            o += 8;
            row.size = if row.folder && v == -1 { -1 } else { v };
        }
        if req & REQ_DATE_MODIFIED != 0 {
            row.modified = u64_at(o).ok_or_else(bad)?;
        }
        if row.folder && row.size < 0 {
            row.size = -1;
        }
        rows.push(row);
    }
    Ok(Page { total, offset, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs Everything running: `cargo test --release -- --ignored everything --nocapture`
    #[test]
    #[ignore]
    fn everything_live() {
        assert!(running(), "Everything isn't running");
        let t = std::time::Instant::now();
        let p = query("notepad.exe", 0, SortBy::Name, false, 0, 20).unwrap();
        println!("{} hits in {:.1} ms", p.total, t.elapsed().as_secs_f64() * 1000.0);
        for r in p.rows.iter().take(5) {
            println!("  {}  {} bytes  folder={}  ft={}", r.full(), r.size, r.folder, r.modified);
        }
        assert!(p.total >= 1);
        assert!(p.rows.iter().any(|r| r.name.eq_ignore_ascii_case("notepad.exe") && r.size > 0 && r.modified > 0));
        let all = query("", 0, SortBy::Name, false, 0, 1).unwrap();
        println!("indexed: {}", all.total);
        let sorted = query("ext:exe", 0, SortBy::Size, true, 0, 5).unwrap();
        assert!(sorted.rows.windows(2).all(|w| w[0].size >= w[1].size), "size sort");
        let paged = query("ext:exe", 0, SortBy::Name, false, 3, 2).unwrap();
        assert_eq!(paged.offset, 3);
    }
}

