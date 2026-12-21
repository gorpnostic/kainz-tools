//! Shell bits for the file finder: open a file with its default app, and the real Windows small icon for a file
//! type (SHGetFileInfo with USEFILEATTRIBUTES, so nothing is read from disk) as RGBA pixels.

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::UI::Shell::{ShellExecuteW, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO, SW_SHOWNORMAL};

/// Open with the default app (a folder opens in Explorer).
pub fn open(path: &str) -> bool {
    let p = super::wide(path);
    let verb = super::wide("open");
    let h = unsafe { ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    h.0 as isize > 32
}

/// (size, RGBA) of the shell icon for files named like `name` (only the extension matters), or the folder icon.
/// `large` = the 32 px icon (crisper on high-DPI screens).
pub fn type_icon(name: &str, folder: bool, large: bool) -> Option<(usize, Vec<u8>)> {
    unsafe {
        let n = super::wide(if folder { "folder" } else { name });
        let mut info = SHFILEINFOW::default();
        let attr = if folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        let flags = SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | if large { SHGFI_LARGEICON } else { SHGFI_SMALLICON };
        let ok = SHGetFileInfoW(PCWSTR(n.as_ptr()), attr, Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, flags);
        if ok == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let out = icon_rgba(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        out
    }
}

unsafe fn icon_rgba(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<(usize, Vec<u8>)> {
    let mut ii = ICONINFO::default();
    GetIconInfo(icon, &mut ii).ok()?;
    let mut bm = BITMAP::default();
    let got = GetObjectW(ii.hbmColor.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
    let (w, h) = (bm.bmWidth.max(0) as usize, bm.bmHeight.max(0) as usize);
    let mut out = None;
    if got != 0 && w > 0 && w == h && w <= 256 {
        let dc = CreateCompatibleDC(None);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut px = vec![0u8; w * h * 4];
        if GetDIBits(dc, ii.hbmColor, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS) != 0 {
            // old icons have no alpha: take it from the AND mask
            if px.chunks_exact(4).all(|c| c[3] == 0) {
                let mut mask = vec![0u8; w * h * 4];
                if GetDIBits(dc, ii.hbmMask, 0, h as u32, Some(mask.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS) != 0 {
                    for (c, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                        c[3] = if m[0] == 0 { 255 } else { 0 };
                    }
                }
            }
            for c in px.chunks_exact_mut(4) {
                c.swap(0, 2);
            }
            out = Some((w, px));
        }
        let _ = DeleteDC(dc);
    }
    let _ = DeleteObject(ii.hbmColor.into());
    let _ = DeleteObject(ii.hbmMask.into());
    out
}
