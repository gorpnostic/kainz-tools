//! Links assets/app.ico into the exe as its icon (Explorer, taskbar pins, the Start menu shortcut).
//! No rc.exe or extra crates: the .ico is turned into a .res file here, and MSVC's link.exe takes .res files.

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows-msvc") {
        return;
    }
    let Ok(ico) = std::fs::read("assets/app.ico") else { return };
    let Some(res) = ico_to_res(&ico) else {
        println!("cargo:warning=assets/app.ico isn't a valid icon; the exe gets no icon");
        return;
    };
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app-icon.res");
    std::fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// One resource entry: header (type and name as ordinals) + data, both DWORD aligned.
fn entry(out: &mut Vec<u8>, ty: u16, id: u16, flags: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes()); // header size
    out.extend([0xFFFFu16, ty, 0xFFFF, id].iter().flat_map(|v| v.to_le_bytes()));
    out.extend(0u32.to_le_bytes()); // data version
    out.extend(flags.to_le_bytes());
    out.extend(0x0409u16.to_le_bytes()); // language
    out.extend(0u32.to_le_bytes()); // version
    out.extend(0u32.to_le_bytes()); // characteristics
    out.extend(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn ico_to_res(ico: &[u8]) -> Option<Vec<u8>> {
    if u16_at(ico, 2)? != 1 {
        return None;
    }
    let n = u16_at(ico, 4)? as usize;
    let mut res = Vec::new();
    // the empty entry every .res file starts with
    res.extend(0u32.to_le_bytes());
    res.extend(32u32.to_le_bytes());
    res.extend([0xFFFFu16, 0, 0xFFFF, 0].iter().flat_map(|v| v.to_le_bytes()));
    res.extend([0u8; 16]);
    let mut group = Vec::new();
    group.extend([0u16, 1, n as u16].iter().flat_map(|v| v.to_le_bytes()));
    for i in 0..n {
        let e = 6 + i * 16;
        let dir = ico.get(e..e + 16)?;
        let (len, off) = (u32_at(ico, e + 8)? as usize, u32_at(ico, e + 12)? as usize);
        let id = i as u16 + 1;
        entry(&mut res, 3, id, 0x1010, ico.get(off..off + len)?); // RT_ICON, moveable + discardable
        group.extend(&dir[..12]);
        group.extend(id.to_le_bytes());
    }
    entry(&mut res, 14, 1, 0x1030, &group); // RT_GROUP_ICON, id 1 (Explorer shows the first group)
    Some(res)
}
