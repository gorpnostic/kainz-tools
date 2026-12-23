//! Pictures for the dashboard. Decoding goes through WIC (Windows Imaging Component), so anything Windows can
//! open works: PNG, JPEG, GIF (first frame), BMP, TIFF, ICO, and WebP / HEIC / AVIF when their Store codecs are
//! installed. Imported files are copied into `<data>\dashboard\images`, named by their content hash, so the
//! dashboard keeps working when the original is moved or deleted (and the same picture twice is one file).

use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};

pub const EXTS: [&str; 13] = ["png", "jpg", "jpeg", "jfif", "gif", "bmp", "webp", "tif", "tiff", "ico", "heic", "avif", "jxr"];

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn dir() -> PathBuf {
    super::data_dir().join("dashboard").join("images")
}

pub fn path_of(id: &str) -> PathBuf {
    dir().join(id)
}

/// Decode to straight (not premultiplied) RGBA, scaled down so the longest side is at most `max_side`.
pub fn decode(path: &Path, max_side: u32) -> Result<(usize, usize, Vec<u8>), String> {
    decode_frame(path, max_side, false)
}

/// Like `decode`, but from the biggest frame (an .ico holds 16 px to 256 px versions; frame 0 is often the smallest).
pub fn decode_largest(path: &Path, max_side: u32) -> Result<(usize, usize, Vec<u8>), String> {
    decode_frame(path, max_side, true)
}

fn decode_frame(path: &Path, max_side: u32, largest: bool) -> Result<(usize, usize, Vec<u8>), String> {
    unsafe {
        // fine if COM is already up on this thread (any mode)
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        let w: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let dec = f.CreateDecoderFromFilename(PCWSTR(w.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(|_| "Windows can't open this kind of picture".to_string())?;
        let mut pick = 0;
        if largest {
            let mut best = 0u64;
            for i in 0..dec.GetFrameCount().unwrap_or(1) {
                let Ok(fr) = dec.GetFrame(i) else { continue };
                let (mut w, mut h) = (0u32, 0u32);
                if fr.GetSize(&mut w, &mut h).is_ok() && (w as u64 * h as u64) > best {
                    best = w as u64 * h as u64;
                    pick = i;
                }
            }
        }
        let frame = dec.GetFrame(pick).map_err(|e| e.message())?;
        let (mut iw, mut ih) = (0u32, 0u32);
        frame.GetSize(&mut iw, &mut ih).map_err(|e| e.message())?;
        if iw == 0 || ih == 0 {
            return Err("The picture is empty".into());
        }
        let s = (max_side as f32 / iw.max(ih) as f32).min(1.0);
        let (ow, oh) = (((iw as f32 * s).round() as u32).max(1), ((ih as f32 * s).round() as u32).max(1));
        let src: IWICBitmapSource = if (ow, oh) != (iw, ih) {
            let sc = f.CreateBitmapScaler().map_err(|e| e.message())?;
            sc.Initialize(&frame, ow, oh, WICBitmapInterpolationModeHighQualityCubic).map_err(|e| e.message())?;
            windows::core::Interface::cast(&sc).map_err(|e: windows::core::Error| e.message())?
        } else {
            windows::core::Interface::cast(&frame).map_err(|e: windows::core::Error| e.message())?
        };
        let conv = f.CreateFormatConverter().map_err(|e| e.message())?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(|e| e.message())?;
        let mut px = vec![0u8; ow as usize * oh as usize * 4];
        conv.CopyPixels(std::ptr::null(), ow * 4, &mut px).map_err(|e| e.message())?;
        Ok((ow as usize, oh as usize, px))
    }
}

/// Copy a picture into the dashboard's images folder (after checking it opens). Returns its id (file name).
pub fn import(src: &Path) -> Result<String, String> {
    let bytes = std::fs::read(src).map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
    decode(src, 64)?;
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("img").to_ascii_lowercase();
    // FNV-1a over the bytes: same picture, same file
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in &bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    let id = format!("{h:016x}.{ext}");
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let dst = d.join(&id);
    if !dst.exists() {
        std::fs::write(&dst, &bytes).map_err(|e| format!("Couldn't save the copy: {e}"))?;
    }
    Ok(id)
}

/// Every imported picture, newest first.
pub fn all() -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir()) else { return Vec::new() };
    let mut v: Vec<(std::time::SystemTime, String)> = rd
        .flatten()
        .filter(|e| is_image(&e.path()))
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.file_name().to_string_lossy().to_string()))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// Halve with a 2x2 box filter until the longest side is under `min_side`: the sampler has no mipmaps, so a
/// picture drawn small reads from a level near its size instead of shimmering.
pub fn mips(w: usize, h: usize, px: Vec<u8>, min_side: usize) -> Vec<(usize, usize, Vec<u8>)> {
    let mut out = vec![(w, h, px)];
    loop {
        let (w, h, px) = out.last().unwrap();
        let (w, h) = (*w, *h);
        if w.max(h) <= min_side || w < 2 || h < 2 {
            break;
        }
        let (nw, nh) = (w / 2, h / 2);
        let mut n = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for k in 0..4 {
                    let at = |xx: usize, yy: usize| px[(yy * w + xx) * 4 + k] as u32;
                    n[(y * nw + x) * 4 + k] = ((at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1) + 2) / 4) as u8;
                }
            }
        }
        out.push((nw, nh, n));
    }
    out
}

/// A few box-blur passes on a small image (the background's "blur": a tiny picture stretched with bilinear).
pub fn soften(w: usize, h: usize, px: &[u8], passes: usize) -> Vec<u8> {
    let mut a = px.to_vec();
    let mut b = a.clone();
    for _ in 0..passes {
        for y in 0..h {
            for x in 0..w {
                for k in 0..4 {
                    let mut s = 0u32;
                    let mut n = 0u32;
                    for dy in -1i32..=1 {
                        for dx in -1i32..=1 {
                            let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                            if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h {
                                s += a[(yy as usize * w + xx as usize) * 4 + k] as u32;
                                n += 1;
                            }
                        }
                    }
                    b[(y * w + x) * 4 + k] = (s / n) as u8;
                }
            }
        }
        std::mem::swap(&mut a, &mut b);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_chain() {
        let m = mips(1000, 500, vec![100; 1000 * 500 * 4], 64);
        assert_eq!((m[1].0, m[1].1), (500, 250));
        assert!(m.last().unwrap().0 <= 64);
        assert_eq!(m.last().unwrap().2[0], 100);
    }

    /// Imports a PNG the test writes (KT_DATA points at a temp folder): copied, named by hash, decodable.
    #[test]
    fn import_copies() {
        let _env = crate::sys::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("kt-img-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        std::env::set_var("KT_DATA", tmp.join("data"));
        let src = tmp.join("pic.png");
        let px: Vec<u8> = (0..32 * 16).flat_map(|i| [(i % 32 * 8) as u8, 80, 200, 255]).collect();
        assert!(crate::png::write_rgba(&src, 32, 16, &px));
        let id = import(&src).unwrap();
        let id2 = import(&src).unwrap();
        assert_eq!(id, id2, "same picture, same file");
        std::fs::remove_file(&src).unwrap();
        let (w, h, out) = decode(&path_of(&id), 4096).unwrap();
        assert_eq!((w, h), (32, 16), "the copy still opens with the original gone");
        assert_eq!(&out[..4], &px[..4]);
        assert_eq!(all(), vec![id]);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
