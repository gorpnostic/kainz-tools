//! Thin PDH wrapper (the performance counters Task Manager reads). Copied from KainzProcesses (rust\kainz-processes).

use super::{from_wide, wide};
use windows::core::PCWSTR;
use windows::Win32::System::Performance::*;

const PDH_FMT_NOCAP100: u32 = 0x8000;
const PDH_MORE_DATA: u32 = 0x800007D2;

pub struct Query {
    q: PDH_HQUERY,
    ok: bool,
}

#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

unsafe impl Send for Query {}
unsafe impl Send for Counter {}

impl Query {
    pub fn new() -> Query {
        let mut q = PDH_HQUERY::default();
        let ok = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut q) } == 0;
        Query { q, ok }
    }

    pub fn add(&mut self, path: &str) -> Option<Counter> {
        if !self.ok {
            return None;
        }
        let w = wide(path);
        let mut c = PDH_HCOUNTER::default();
        let st = unsafe { PdhAddEnglishCounterW(self.q, PCWSTR(w.as_ptr()), 0, &mut c) };
        (st == 0).then_some(Counter(c))
    }

    pub fn collect(&self) -> bool {
        self.ok && unsafe { PdhCollectQueryData(self.q) } == 0
    }

    pub fn value(&self, c: Counter) -> Option<f64> {
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let st = unsafe {
            PdhGetFormattedCounterValue(
                c.0,
                PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100),
                None,
                &mut v,
            )
        };
        if st != 0 || (v.CStatus != 0 && v.CStatus != 1) {
            return None;
        }
        Some(unsafe { v.Anonymous.doubleValue })
    }

    /// All instances of a wildcard counter: (instance name, value)
    pub fn array(&self, c: Counter, out: &mut Vec<(String, f64)>, buf: &mut Vec<u64>) {
        out.clear();
        unsafe {
            let mut size = 0u32;
            let mut count = 0u32;
            let st = PdhGetFormattedCounterArrayW(
                c.0,
                PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100),
                &mut size,
                &mut count,
                None,
            );
            if st != PDH_MORE_DATA || size == 0 {
                return;
            }
            buf.resize((size as usize).div_ceil(8) + 1, 0);
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(
                c.0,
                PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100),
                &mut size,
                &mut count,
                Some(items),
            ) != 0
            {
                return;
            }
            for i in 0..count as usize {
                let it = &*items.add(i);
                if it.FmtValue.CStatus != 0 && it.FmtValue.CStatus != 1 {
                    continue;
                }
                let name = from_wide(std::slice::from_raw_parts(
                    it.szName.0,
                    256.min(wcslen(it.szName.0)),
                ));
                out.push((name, it.FmtValue.Anonymous.doubleValue));
            }
        }
    }
}

unsafe fn wcslen(p: *const u16) -> usize {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    n
}

impl Drop for Query {
    fn drop(&mut self) {
        if self.ok {
            unsafe {
                PdhCloseQuery(self.q);
            }
        }
    }
}
