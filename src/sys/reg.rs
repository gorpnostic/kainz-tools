//! Small registry helpers.

use super::{from_wide, wide};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
pub const HKLM: HKEY = HKEY_LOCAL_MACHINE;
pub const HKCU: HKEY = HKEY_CURRENT_USER;

pub fn reg_open(root: HKEY, path: &str) -> Option<HKEY> {
    let w = wide(path);
    let mut k = HKEY::default();
    (unsafe { RegOpenKeyExW(root, PCWSTR(w.as_ptr()), Some(0), KEY_READ, &mut k) } == ERROR_SUCCESS)
        .then_some(k)
}

pub fn reg_close(k: HKEY) {
    unsafe {
        let _ = RegCloseKey(k);
    }
}

fn reg_raw(k: HKEY, name: &str) -> Option<(u32, Vec<u8>)> {
    let w = wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    unsafe {
        if RegQueryValueExW(
            k,
            PCWSTR(w.as_ptr()),
            None,
            Some(&mut ty),
            None,
            Some(&mut len),
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let mut buf = vec![0u8; len as usize + 2];
        if RegQueryValueExW(
            k,
            PCWSTR(w.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        ) != ERROR_SUCCESS
        {
            return None;
        }
        buf.truncate(len as usize);
        Some((ty.0, buf))
    }
}

pub fn reg_string(k: HKEY, name: &str) -> Option<String> {
    let (ty, b) = reg_raw(k, name)?;
    if ty != REG_SZ.0 && ty != REG_EXPAND_SZ.0 && ty != REG_MULTI_SZ.0 {
        return None;
    }
    let w: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    Some(from_wide(&w))
}

pub fn reg_dword(k: HKEY, name: &str) -> Option<u32> {
    let (ty, b) = reg_raw(k, name)?;
    (ty == REG_DWORD.0 && b.len() >= 4).then(|| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn reg_binary(k: HKEY, name: &str) -> Option<Vec<u8>> {
    reg_raw(k, name).map(|(_, b)| b)
}

/// Create/open a key for writing.
pub fn reg_create(root: HKEY, path: &str) -> Option<HKEY> {
    let w = wide(path);
    let mut k = HKEY::default();
    (unsafe {
        RegCreateKeyExW(root, PCWSTR(w.as_ptr()), Some(0), PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut k, None)
    } == ERROR_SUCCESS)
        .then_some(k)
}

pub fn reg_set_string(k: HKEY, name: &str, val: &str) -> bool {
    let n = wide(name);
    let v = wide(val);
    let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
    unsafe { RegSetValueExW(k, PCWSTR(n.as_ptr()), Some(0), REG_SZ, Some(bytes)) == ERROR_SUCCESS }
}

pub fn reg_set_dword(k: HKEY, name: &str, val: u32) -> bool {
    let n = wide(name);
    unsafe { RegSetValueExW(k, PCWSTR(n.as_ptr()), Some(0), REG_DWORD, Some(&val.to_le_bytes())) == ERROR_SUCCESS }
}

pub fn reg_delete_value(k: HKEY, name: &str) -> bool {
    let n = wide(name);
    unsafe { RegDeleteValueW(k, PCWSTR(n.as_ptr())) == ERROR_SUCCESS }
}
