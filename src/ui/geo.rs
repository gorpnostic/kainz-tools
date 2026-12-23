//! Coordinates: read them in any common format, write them in every format, and measure between two.
//! Shared by the Converter's Coordinates tab and the Map page. Pure maths, no UI.

/// WGS84 ellipsoid (what GPS, Google Maps and OpenStreetMap use).
const WGS_A: f64 = 6_378_137.0;
const WGS_F: f64 = 1.0 / 298.257_223_563;

/// Read a coordinate pair from what people paste: "48.8584, 2.2945", "48°51'30.2"N 2°17'40.2"E",
/// "N 48 51.503 E 2 17.670", "-33.86 151.21", a geo: URI or a Google Maps link with "@lat,lon".
/// Returns (latitude, longitude) in degrees.
pub fn parse(s: &str) -> Option<(f64, f64)> {
    let mut s = s.trim().to_string();
    // links: take what follows "@" (Google Maps) or "geo:" / "q=" / "ll="
    for key in ["@", "geo:", "q=", "ll=", "query="] {
        if let Some(i) = s.find(key) {
            let rest = &s[i + key.len()..];
            if rest.trim_start().starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+') {
                s = rest.split(|c| c == '&' || c == '/' || c == 'z' || c == ';').next().unwrap_or("").to_string();
                // Google adds ",15z" / ",17.5z": keep only the first two numbers
                let parts: Vec<&str> = s.split(',').collect();
                if parts.len() > 2 {
                    s = parts[..2].join(",");
                }
                break;
            }
        }
    }
    // tokens: numbers and hemisphere letters, everything else is a separator
    #[derive(Debug, PartialEq)]
    enum T {
        N(f64),
        H(char),
        Comma,
    }
    let mut toks = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_ascii_digit() || ((c == '-' || c == '+' || c == '.') && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '.')) {
            let st = i;
            i += 1;
            while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                i += 1;
            }
            toks.push(T::N(cs[st..i].iter().collect::<String>().parse().ok()?));
            continue;
        }
        let u = c.to_ascii_uppercase();
        if matches!(u, 'N' | 'S' | 'E' | 'W') && !cs.get(i + 1).is_some_and(|d| d.is_ascii_alphabetic()) && !(i > 0 && cs[i - 1].is_ascii_alphabetic()) {
            toks.push(T::H(u));
        } else if c == ',' || c == ';' {
            toks.push(T::Comma);
        } else if c.is_alphabetic() {
            return None;
        }
        i += 1;
    }
    // split into the two halves
    let (a, b): (Vec<&T>, Vec<&T>) = if let Some(ci) = toks.iter().position(|t| *t == T::Comma) {
        (toks[..ci].iter().collect(), toks[ci + 1..].iter().filter(|t| **t != T::Comma).collect())
    } else if let Some(hi) = toks.iter().position(|t| matches!(t, T::H(_))) {
        if hi > 0 {
            // suffix style: 48 51 30 N 2 17 40 E
            (toks[..=hi].iter().collect(), toks[hi + 1..].iter().collect())
        } else {
            // prefix style: N 48 51.5 E 2 17.6
            let next = toks.iter().skip(1).position(|t| matches!(t, T::H(_)))? + 1;
            (toks[..next].iter().collect(), toks[next..].iter().collect())
        }
    } else {
        let n = toks.len();
        if n % 2 != 0 || n == 0 || n > 6 {
            return None;
        }
        (toks[..n / 2].iter().collect(), toks[n / 2..].iter().collect())
    };
    fn half(t: &[&T]) -> Option<(f64, Option<char>)> {
        let nums: Vec<f64> = t.iter().filter_map(|t| if let T::N(v) = t { Some(*v) } else { None }).collect();
        let hemi = t.iter().find_map(|t| if let T::H(c) = t { Some(*c) } else { None });
        if nums.is_empty() || nums.len() > 3 {
            return None;
        }
        let neg = nums[0] < 0.0 || (nums[0] == 0.0 && t.iter().any(|t| matches!(t, T::N(v) if v.is_sign_negative())));
        let mut v = nums[0].abs();
        if let Some(m) = nums.get(1) {
            if *m >= 60.0 || *m < 0.0 {
                return None;
            }
            v += m / 60.0;
        }
        if let Some(s) = nums.get(2) {
            if *s >= 60.0 || *s < 0.0 {
                return None;
            }
            v += s / 3600.0;
        }
        let neg = neg ^ matches!(hemi, Some('S') | Some('W'));
        Some((if neg { -v } else { v }, hemi))
    }
    let (mut lat, ha) = half(&a)?;
    let (mut lon, hb) = half(&b)?;
    if matches!(ha, Some('E') | Some('W')) || matches!(hb, Some('N') | Some('S')) {
        std::mem::swap(&mut lat, &mut lon);
    }
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

/// "48.858400, 2.294500" (6 decimals is about 10 cm)
pub fn decimal(lat: f64, lon: f64) -> String {
    format!("{lat:.6}, {lon:.6}")
}

fn split_dms(v: f64, dec: usize) -> (u32, u32, f64) {
    // round first so 59.99996" never shows as 60.0"
    let scale = 10f64.powi(dec as i32);
    let total = (v.abs() * 3600.0 * scale).round() / scale;
    let d = (total / 3600.0).floor();
    let m = ((total - d * 3600.0) / 60.0).floor();
    let s = total - d * 3600.0 - m * 60.0;
    (d as u32, m as u32, s.max(0.0))
}

/// 48°51′30.24″N 2°17′40.20″E
pub fn dms(lat: f64, lon: f64) -> String {
    let one = |v: f64, pos: char, neg: char| {
        let (d, m, s) = split_dms(v, 2);
        format!("{d}\u{00B0}{m:02}\u{2032}{s:05.2}\u{2033}{}", if v < 0.0 { neg } else { pos })
    };
    format!("{} {}", one(lat, 'N', 'S'), one(lon, 'E', 'W'))
}

/// 48°51.5040′N 2°17.6700′E
pub fn ddm(lat: f64, lon: f64) -> String {
    let one = |v: f64, pos: char, neg: char| {
        let total = (v.abs() * 60.0 * 10_000.0).round() / 10_000.0;
        let d = (total / 60.0).floor();
        let m = total - d * 60.0;
        format!("{}\u{00B0}{:07.4}\u{2032}{}", d as u32, m, if v < 0.0 { neg } else { pos })
    };
    format!("{} {}", one(lat, 'N', 'S'), one(lon, 'E', 'W'))
}

/// UTM zone, latitude band, easting and northing in metres (Krüger series, sub-millimetre).
/// None near the poles (above 84°N / below 80°S use UPS instead).
pub fn utm(lat: f64, lon: f64) -> Option<(u32, char, f64, f64)> {
    if !(-80.0..=84.0).contains(&lat) {
        return None;
    }
    let lon = ((lon + 180.0).rem_euclid(360.0)) - 180.0;
    let mut zone = (((lon + 180.0) / 6.0).floor() as u32 + 1).min(60);
    // Norway and Svalbard exceptions
    if (56.0..64.0).contains(&lat) && (3.0..12.0).contains(&lon) {
        zone = 32;
    }
    if (72.0..=84.0).contains(&lat) {
        zone = match lon {
            l if (0.0..9.0).contains(&l) => 31,
            l if (9.0..21.0).contains(&l) => 33,
            l if (21.0..33.0).contains(&l) => 35,
            l if (33.0..42.0).contains(&l) => 37,
            _ => zone,
        };
    }
    let bands: Vec<char> = "CDEFGHJKLMNPQRSTUVWXX".chars().collect();
    let band = bands[(((lat + 80.0) / 8.0).floor() as usize).min(20)];
    let n = WGS_F / (2.0 - WGS_F);
    let big_a = WGS_A / (1.0 + n) * (1.0 + n * n / 4.0 + n.powi(4) / 64.0);
    let al = [n / 2.0 - 2.0 * n * n / 3.0 + 5.0 * n.powi(3) / 16.0, 13.0 * n * n / 48.0 - 3.0 * n.powi(3) / 5.0, 61.0 * n.powi(3) / 240.0];
    let phi = lat.to_radians();
    let dl = (lon - (zone as f64 * 6.0 - 183.0)).to_radians();
    let k = 2.0 * n.sqrt() / (1.0 + n);
    let t = (phi.sin().atanh() - k * (k * phi.sin()).atanh()).sinh();
    let xi = (t / dl.cos()).atan();
    let eta = (dl.sin() / (1.0 + t * t).sqrt()).atanh();
    let (mut e, mut nn) = (eta, xi);
    for (j, a) in al.iter().enumerate() {
        let j2 = 2.0 * (j + 1) as f64;
        e += a * (j2 * xi).cos() * (j2 * eta).sinh();
        nn += a * (j2 * xi).sin() * (j2 * eta).cosh();
    }
    let k0 = 0.9996;
    let east = 500_000.0 + k0 * big_a * e;
    let north = k0 * big_a * nn + if lat < 0.0 { 10_000_000.0 } else { 0.0 };
    Some((zone, band, east, north))
}

pub fn utm_text(lat: f64, lon: f64) -> String {
    match utm(lat, lon) {
        Some((z, b, e, n)) => format!("{z}{b} {:.0} {:.0}", e.floor(), n.floor()),
        None => "Polar area (UPS, not UTM)".into(),
    }
}

/// Open Location Code ("plus code"), 10 digits: a box about 14 m across. Google Maps accepts these.
pub fn plus_code(lat: f64, lon: f64) -> String {
    const AL: &[u8] = b"23456789CFGHJMPQRVWX";
    let lat = lat.clamp(-90.0, 90.0);
    let mut la = ((lat + 90.0) * 8000.0).floor() as i64;
    la = la.min(180 * 8000 - 1);
    let mut lo = ((lon + 180.0).rem_euclid(360.0) * 8000.0).floor() as i64;
    let mut digits = [0u8; 10];
    for i in (0..5).rev() {
        digits[i * 2] = AL[(la % 20) as usize];
        digits[i * 2 + 1] = AL[(lo % 20) as usize];
        la /= 20;
        lo /= 20;
    }
    let s = String::from_utf8_lossy(&digits).to_string();
    format!("{}+{}", &s[..8], &s[8..])
}

/// Distance in metres and initial bearing in degrees (0 = north, clockwise), on the WGS84 ellipsoid
/// (Vincenty's inverse formula, accurate to a millimetre). Falls back to a sphere for near-antipodal points.
pub fn distance(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    vincenty(a, b).unwrap_or_else(|| haversine(a, b))
}

fn haversine(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let r = 6_371_008.8;
    let (p1, p2) = (a.0.to_radians(), b.0.to_radians());
    let dp = p2 - p1;
    let dl = (b.1 - a.1).to_radians();
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    let d = 2.0 * r * h.sqrt().min(1.0).asin();
    let brg = (dl.sin() * p2.cos()).atan2(p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos());
    (d, brg.to_degrees().rem_euclid(360.0))
}

fn vincenty(a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
    let bb = WGS_A * (1.0 - WGS_F);
    let f = WGS_F;
    let l = (b.1 - a.1).to_radians();
    let u1 = ((1.0 - f) * a.0.to_radians().tan()).atan();
    let u2 = ((1.0 - f) * b.0.to_radians().tan()).atan();
    let (su1, cu1) = u1.sin_cos();
    let (su2, cu2) = u2.sin_cos();
    let mut lam = l;
    for _ in 0..200 {
        let (sl, cl) = lam.sin_cos();
        let ss = ((cu2 * sl).powi(2) + (cu1 * su2 - su1 * cu2 * cl).powi(2)).sqrt();
        if ss == 0.0 {
            return Some((0.0, 0.0));
        }
        let cs = su1 * su2 + cu1 * cu2 * cl;
        let sig = ss.atan2(cs);
        let sa = cu1 * cu2 * sl / ss;
        let c2a = 1.0 - sa * sa;
        let c2sm = if c2a != 0.0 { cs - 2.0 * su1 * su2 / c2a } else { 0.0 };
        let c = f / 16.0 * c2a * (4.0 + f * (4.0 - 3.0 * c2a));
        let prev = lam;
        lam = l + (1.0 - c) * f * sa * (sig + c * ss * (c2sm + c * cs * (-1.0 + 2.0 * c2sm * c2sm)));
        if (lam - prev).abs() < 1e-12 {
            let u2_ = c2a * (WGS_A * WGS_A - bb * bb) / (bb * bb);
            let aa = 1.0 + u2_ / 16384.0 * (4096.0 + u2_ * (-768.0 + u2_ * (320.0 - 175.0 * u2_)));
            let bk = u2_ / 1024.0 * (256.0 + u2_ * (-128.0 + u2_ * (74.0 - 47.0 * u2_)));
            let ds = bk * ss * (c2sm + bk / 4.0 * (cs * (-1.0 + 2.0 * c2sm * c2sm) - bk / 6.0 * c2sm * (-3.0 + 4.0 * ss * ss) * (-3.0 + 4.0 * c2sm * c2sm)));
            let s = bb * aa * (sig - ds);
            let (sl, cl) = lam.sin_cos();
            let brg = (cu2 * sl).atan2(cu1 * su2 - su1 * cu2 * cl);
            return Some((s, brg.to_degrees().rem_euclid(360.0)));
        }
    }
    None
}

/// Halfway along the great circle.
pub fn midpoint(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (p1, p2) = (a.0.to_radians(), b.0.to_radians());
    let (l1, dl) = (a.1.to_radians(), (b.1 - a.1).to_radians());
    let bx = p2.cos() * dl.cos();
    let by = p2.cos() * dl.sin();
    let p = (p1.sin() + p2.sin()).atan2(((p1.cos() + bx).powi(2) + by * by).sqrt());
    let l = l1 + by.atan2(p1.cos() + bx);
    (p.to_degrees(), (l.to_degrees() + 540.0).rem_euclid(360.0) - 180.0)
}

/// "NW", "SSE": 16-point compass name for a bearing.
pub fn compass(deg: f64) -> &'static str {
    const P: [&str; 16] = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];
    P[((deg.rem_euclid(360.0) / 22.5 + 0.5).floor() as usize) % 16]
}

/// A distance in metres, readable: "820 m", "12.4 km", "8,912 km".
pub fn nice_m(m: f64) -> String {
    if m < 1000.0 {
        format!("{m:.0} m")
    } else if m < 100_000.0 {
        format!("{:.2} km", m / 1000.0)
    } else {
        let s = ((m / 1000.0).round() as i64).to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out + " km"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn parses_every_format() {
        let want = (48.8584, 2.2945);
        let ok = |s: &str| {
            let (la, lo) = parse(s).unwrap_or_else(|| panic!("no parse: {s}"));
            assert!(near(la, want.0, 1e-4) && near(lo, want.1, 1e-4), "{s} -> {la},{lo}");
        };
        ok("48.8584, 2.2945");
        ok("48.8584 2.2945");
        ok("48.8584N 2.2945E");
        ok("2.2945 E, 48.8584 N");
        ok("48°51'30.24\"N 2°17'40.2\"E");
        ok("48° 51′ 30.24″ N, 2° 17′ 40.20″ E");
        ok("N 48 51.504 E 2 17.670");
        ok("48 51.504 N 2 17.670 E");
        ok("https://www.google.com/maps/@48.8584,2.2945,17z");
        ok("geo:48.8584,2.2945");
        let (la, lo) = parse("-33.8568, 151.2153").unwrap();
        assert!(near(la, -33.8568, 1e-9) && near(lo, 151.2153, 1e-9));
        let (la, lo) = parse("33°51'24.5\"S 151°12'55.1\"E").unwrap();
        assert!(la < 0.0 && lo > 0.0);
        let (_, lo) = parse("40.7, 74.0 W").unwrap();
        assert!(near(lo, -74.0, 1e-9));
        assert!(parse("hello").is_none());
        assert!(parse("95, 10").is_none());
        assert!(parse("48 61 0 N 2 0 0 E").is_none());
    }

    #[test]
    fn formats_round_trip() {
        let (la, lo) = (48.858_4, 2.294_5);
        assert_eq!(dms(la, lo), "48\u{00B0}51\u{2032}30.24\u{2033}N 2\u{00B0}17\u{2032}40.20\u{2033}E");
        assert_eq!(ddm(la, lo), "48\u{00B0}51.5040\u{2032}N 2\u{00B0}17.6700\u{2032}E");
        for s in [dms(la, lo), ddm(la, lo), decimal(la, lo), dms(-la, -lo)] {
            let (a, b) = parse(&s).unwrap();
            assert!(near(a.abs(), la, 1e-5) && near(b.abs(), lo, 1e-5), "{s}");
        }
        // no 60" from rounding
        assert!(!dms(10.999_999_9, 0.0).contains("60.00"));
    }

    #[test]
    fn utm_and_plus_code() {
        // reference values from Snyder's USGS series (an independent formula family), to 1 cm
        let (z, b, e, n) = utm(48.858_4, 2.294_5).unwrap();
        assert_eq!((z, b), (31, 'U'));
        assert!(near(e, 448_252.001, 0.01) && near(n, 5_411_954.910, 0.01), "{e} {n}");
        let (z, b, e, n) = utm(-33.856_8, 151.215_3).unwrap();
        assert_eq!((z, b), (56, 'H'));
        assert!(near(e, 334_900.570, 0.01) && near(n, 6_252_288.753, 0.01), "{e} {n}");
        assert!(utm(85.0, 0.0).is_none());
        assert_eq!(utm(60.0, 5.0).unwrap().0, 32); // Norway exception
        assert_eq!(plus_code(48.858_4, 2.294_5), "8FW4V75V+9R");
    }

    #[test]
    fn vincenty_matches_the_textbook_example() {
        // Flinders Peak -> Buninyong (Vincenty 1975): 54 972.271 m, 306°52′05.37″
        let a = (-(37.0 + 57.0 / 60.0 + 3.720_30 / 3600.0), 144.0 + 25.0 / 60.0 + 29.524_40 / 3600.0);
        let b = (-(37.0 + 39.0 / 60.0 + 10.156_10 / 3600.0), 143.0 + 55.0 / 60.0 + 35.383_90 / 3600.0);
        let (d, brg) = distance(a, b);
        assert!(near(d, 54_972.271, 0.01), "{d}");
        assert!(near(brg, 306.0 + 52.0 / 60.0 + 5.37 / 3600.0, 1e-5), "{brg}");
        // antipodal-ish falls back without panicking
        let (d, _) = distance((0.0, 0.0), (0.5, 179.7));
        assert!(d > 19_000_000.0 && d < 20_100_000.0);
        assert_eq!(compass(306.9), "NW");
        assert_eq!(compass(359.0), "N");
    }
}
