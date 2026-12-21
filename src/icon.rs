//! The app icon, drawn in code (same family as KainzProcesses: blue rounded tile, white marks). Four tiles, one
//! of them a circle and one tinted: "a box of tools".

fn rr(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, rad: f32) -> bool {
    if px < x0 || px > x1 || py < y0 || py > y1 {
        return false;
    }
    let rad = rad.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(0.0);
    let cx = px.clamp(x0 + rad, (x1 - rad).max(x0 + rad));
    let cy = py.clamp(y0 + rad, (y1 - rad).max(y0 + rad));
    (px - cx).powi(2) + (py - cy).powi(2) <= rad * rad
}

/// RGBA, `size` x `size`.
pub fn render(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    let pad = s * 0.06;
    let inner = s - pad * 2.0;
    let ss = 4;
    let cell = inner * 0.27;
    let gap = inner * 0.08;
    let x0 = pad + (inner - cell * 2.0 - gap) / 2.0;
    let y0 = x0;
    for y in 0..size {
        for x in 0..size {
            let (mut tile, mut mark, mut tint) = (0u32, 0u32, 0u32);
            for sy in 0..ss {
                for sx in 0..ss {
                    let px = x as f32 + (sx as f32 + 0.5) / ss as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / ss as f32;
                    if !rr(px, py, pad, pad, s - pad, s - pad, s * 0.22) {
                        continue;
                    }
                    tile += 1;
                    for (i, (cx, cy)) in [(0, 0), (1, 0), (0, 1), (1, 1)].iter().enumerate() {
                        let ax = x0 + *cx as f32 * (cell + gap);
                        let ay = y0 + *cy as f32 * (cell + gap);
                        let hit = if i == 1 {
                            let c = (ax + cell / 2.0, ay + cell / 2.0);
                            (px - c.0).powi(2) + (py - c.1).powi(2) <= (cell / 2.0).powi(2)
                        } else {
                            rr(px, py, ax, ay, ax + cell, ay + cell, cell * 0.28)
                        };
                        if hit {
                            mark += 1;
                            if i == 3 {
                                tint += 1;
                            }
                        }
                    }
                }
            }
            if tile == 0 {
                continue;
            }
            let tot = (ss * ss) as f32;
            let t = y as f32 / s;
            let bg = [0x3D as f32 + (0x14 as f32 - 0x3D as f32) * t, 0x8B as f32 + (0x52 as f32 - 0x8B as f32) * t, 0xFD as f32 + (0xC8 as f32 - 0xFD as f32) * t];
            let fm = mark as f32 / tot;
            let ft = if mark > 0 { tint as f32 / mark as f32 } else { 0.0 };
            // marks white, the bottom-right one warm amber
            let fg = [255.0 - 13.0 * ft, 255.0 - 72.0 * ft, 255.0 - 190.0 * ft];
            let i = ((y * size + x) * 4) as usize;
            for c in 0..3 {
                out[i + c] = (bg[c] * (1.0 - fm) + fg[c] * fm) as u8;
            }
            out[i + 3] = (tile as f32 / tot * 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// Writes assets/app.ico (16-256 px, PNG entries) from `render`; build.rs links it into the exe.
    /// `cargo test --release -- --ignored make_ico`
    #[test]
    #[ignore]
    fn make_ico() {
        let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
        let mut images = Vec::new();
        for s in sizes {
            let mut buf = Vec::new();
            {
                let mut enc = ::png::Encoder::new(&mut buf, s, s);
                enc.set_color(::png::ColorType::Rgba);
                enc.set_depth(::png::BitDepth::Eight);
                enc.set_compression(::png::Compression::High);
                enc.write_header().unwrap().write_image_data(&super::render(s)).unwrap();
            }
            images.push((s, buf));
        }
        let mut ico = Vec::new();
        ico.extend([0u16, 1, images.len() as u16].iter().flat_map(|v| v.to_le_bytes()));
        let mut off = 6 + 16 * images.len() as u32;
        for (s, b) in &images {
            let d = if *s >= 256 { 0 } else { *s as u8 };
            ico.extend([d, d, 0, 0]);
            ico.extend(1u16.to_le_bytes());
            ico.extend(32u16.to_le_bytes());
            ico.extend((b.len() as u32).to_le_bytes());
            ico.extend(off.to_le_bytes());
            off += b.len() as u32;
        }
        for (_, b) in &images {
            ico.extend(b);
        }
        std::fs::create_dir_all("assets").unwrap();
        std::fs::write("assets/app.ico", &ico).unwrap();
        println!("assets/app.ico: {} bytes", ico.len());
    }
}
