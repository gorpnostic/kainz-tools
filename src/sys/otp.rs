//! Authenticator engine: TOTP / HOTP / Steam Guard codes (RFC 4226 + 6238, HMAC from Windows CNG), otpauth://
//! and Google Authenticator export links, imports from other apps (Aegis, 2FAS, Proton Authenticator,
//! Bitwarden, plain lists), QR codes from the screen or a picture, and the account list on disk, encrypted with
//! DPAPI so only this Windows account on this PC can read it (`authenticator.dat`, previous copy in `.bak`).

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Algo {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

impl Algo {
    pub const ALL: [Algo; 3] = [Algo::Sha1, Algo::Sha256, Algo::Sha512];
    pub fn name(self) -> &'static str {
        match self {
            Algo::Sha1 => "SHA1",
            Algo::Sha256 => "SHA256",
            Algo::Sha512 => "SHA512",
        }
    }
    fn parse(s: &str) -> Option<Algo> {
        match s.to_ascii_uppercase().replace('-', "").as_str() {
            "SHA1" => Some(Algo::Sha1),
            "SHA256" => Some(Algo::Sha256),
            "SHA512" => Some(Algo::Sha512),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Kind {
    /// time based, a new code every `period` seconds (almost everything)
    #[default]
    Totp,
    /// counter based, a new code when you ask for one
    Hotp,
    /// Steam Guard: TOTP with 5 letters and digits
    Steam,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Totp => "totp",
            Kind::Hotp => "hotp",
            Kind::Steam => "steam",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: u64,
    pub issuer: String,
    pub name: String,
    /// base32, upper case, no padding
    pub secret: String,
    pub kind: Kind,
    pub algo: Algo,
    pub digits: u32,
    pub period: u32,
    pub counter: u64,
    /// unix seconds
    pub added: i64,
}

impl Default for Entry {
    fn default() -> Self {
        Entry { id: 0, issuer: String::new(), name: String::new(), secret: String::new(), kind: Kind::Totp, algo: Algo::Sha1, digits: 6, period: 30, counter: 0, added: 0 }
    }
}

impl Entry {
    /// What the card is called: the issuer, else the account, else "Account".
    pub fn title(&self) -> &str {
        if !self.issuer.is_empty() {
            &self.issuer
        } else if !self.name.is_empty() {
            &self.name
        } else {
            "Account"
        }
    }

    pub fn period(&self) -> u64 {
        self.period.clamp(1, 600) as u64
    }

    /// The code for counter / time step `step`.
    pub fn code_at(&self, step: u64) -> Option<String> {
        let key = base32_decode(&self.secret)?;
        let mac = hmac(self.algo, &key, &step.to_be_bytes())?;
        let off = (mac[mac.len() - 1] & 0x0F) as usize;
        let bin = u32::from_be_bytes([mac[off] & 0x7F, mac[off + 1], mac[off + 2], mac[off + 3]]);
        Some(match self.kind {
            Kind::Steam => {
                const A: &[u8] = b"23456789BCDFGHJKMNPQRTVWXY";
                let mut v = bin;
                (0..5)
                    .map(|_| {
                        let c = A[(v % 26) as usize] as char;
                        v /= 26;
                        c
                    })
                    .collect()
            }
            _ => {
                let d = self.digits.clamp(4, 10);
                format!("{:0w$}", bin as u64 % 10u64.pow(d), w = d as usize)
            }
        })
    }

    /// Time step for unix seconds `t` (TOTP), or the counter (HOTP).
    pub fn step(&self, t: i64) -> u64 {
        match self.kind {
            Kind::Hotp => self.counter,
            _ => t.max(0) as u64 / self.period(),
        }
    }

    pub fn uri(&self) -> String {
        let label = if self.issuer.is_empty() { enc(&self.name) } else { format!("{}:{}", enc(&self.issuer), enc(&self.name)) };
        let mut u = format!("otpauth://{}/{label}?secret={}", if self.kind == Kind::Steam { "totp" } else { self.kind.name() }, self.secret);
        if !self.issuer.is_empty() {
            u += &format!("&issuer={}", enc(&self.issuer));
        }
        if self.kind == Kind::Steam {
            u += "&encoder=steam&digits=5";
        } else {
            u += &format!("&algorithm={}&digits={}", self.algo.name(), self.digits);
        }
        match self.kind {
            Kind::Hotp => u += &format!("&counter={}", self.counter),
            _ => u += &format!("&period={}", self.period),
        }
        u
    }

    fn same(&self, o: &Entry) -> bool {
        self.secret == o.secret && self.issuer.eq_ignore_ascii_case(&o.issuer) && self.name.eq_ignore_ascii_case(&o.name)
    }
}

// ---------------------------------------------------------------- crypto + encodings

fn hmac(algo: Algo, key: &[u8], msg: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::*;
    let (id, len) = match algo {
        Algo::Sha1 => (BCRYPT_SHA1_ALGORITHM, 20),
        Algo::Sha256 => (BCRYPT_SHA256_ALGORITHM, 32),
        Algo::Sha512 => (BCRYPT_SHA512_ALGORITHM, 64),
    };
    if key.is_empty() {
        return None;
    }
    unsafe {
        let mut a = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(&mut a, id, None, BCRYPT_ALG_HANDLE_HMAC_FLAG).is_err() {
            return None;
        }
        let mut h = BCRYPT_HASH_HANDLE::default();
        let mut out = vec![0u8; len];
        let ok = BCryptCreateHash(a, &mut h, None, Some(key), 0).is_ok() && BCryptHashData(h, msg, 0).is_ok() && BCryptFinishHash(h, &mut out, 0).is_ok();
        let _ = BCryptDestroyHash(h);
        let _ = BCryptCloseAlgorithmProvider(a, 0);
        ok.then_some(out)
    }
}

/// Setup keys as sites show them: any case, spaces, dashes and '=' padding allowed.
pub fn clean_secret(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '=').map(|c| c.to_ascii_uppercase()).collect()
}

pub fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u64, 0u32);
    for c in clean_secret(s).chars() {
        let v = match c {
            'A'..='Z' => c as u64 - 'A' as u64,
            '2'..='7' => c as u64 - '2' as u64 + 26,
            _ => return None,
        };
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

pub fn base32_encode(b: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let (mut buf, mut bits) = (0u64, 0u32);
    for &x in b {
        buf = (buf << 8) | x as u64;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(A[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(A[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'@' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

// ---------------------------------------------------------------- parsing

/// One otpauth://totp|hotp|steam/Issuer:account?secret=... link.
pub fn parse_uri(uri: &str) -> Result<Entry, String> {
    let rest = uri.trim().strip_prefix("otpauth://").ok_or("Not an otpauth:// link")?;
    let (ty, rest) = rest.split_once('/').ok_or("The link has no account name")?;
    let (label, query) = rest.split_once('?').unwrap_or((rest, ""));
    let label = pct_decode(label);
    let mut e = Entry::default();
    match label.split_once(':') {
        Some((i, n)) => {
            e.issuer = i.trim().to_string();
            e.name = n.trim().to_string();
        }
        None => e.name = label.trim().to_string(),
    }
    e.kind = match ty.to_ascii_lowercase().as_str() {
        "totp" => Kind::Totp,
        "hotp" => Kind::Hotp,
        "steam" => Kind::Steam,
        other => return Err(format!("Unknown code type \u{201C}{other}\u{201D}")),
    };
    for kv in query.split('&') {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        let v = pct_decode(v);
        match k.to_ascii_lowercase().as_str() {
            "secret" => e.secret = clean_secret(&v),
            "issuer" if !v.trim().is_empty() => e.issuer = v.trim().to_string(),
            "algorithm" => e.algo = Algo::parse(&v).ok_or(format!("Unsupported algorithm {v}"))?,
            "digits" => e.digits = v.parse().map_err(|_| "Bad digits value")?,
            "period" => e.period = v.parse().map_err(|_| "Bad period value")?,
            "counter" => e.counter = v.parse().map_err(|_| "Bad counter value")?,
            "encoder" if v.eq_ignore_ascii_case("steam") => e.kind = Kind::Steam,
            _ => {}
        }
    }
    if e.kind == Kind::Steam {
        e.digits = 5;
    }
    check(&e)?;
    Ok(e)
}

/// Is this entry usable? The message says what's wrong.
pub fn check(e: &Entry) -> Result<(), String> {
    if e.secret.is_empty() {
        return Err("The setup key is missing".into());
    }
    match base32_decode(&e.secret) {
        Some(k) if k.len() >= 5 => {}
        Some(_) => return Err("The setup key is too short".into()),
        None => return Err("The setup key can only have letters A-Z and digits 2-7".into()),
    }
    if e.kind != Kind::Steam && !(6..=8).contains(&e.digits) {
        return Err("Codes need 6 to 8 digits".into());
    }
    if e.kind != Kind::Hotp && !(1..=600).contains(&e.period) {
        return Err("The period must be 1 to 600 seconds".into());
    }
    Ok(())
}

/// Google Authenticator's "Transfer accounts" QR: otpauth-migration://offline?data=<base64 protobuf>.
pub fn parse_migration(uri: &str) -> Result<Vec<Entry>, String> {
    let q = uri.trim().split_once("data=").ok_or("The export link has no data")?.1;
    let q = q.split('&').next().unwrap_or("");
    let data = base64_decode(&pct_decode(&q.replace('+', "%2B"))).ok_or("The export link is damaged")?;
    let mut out = Vec::new();
    for (field, val) in proto(&data).ok_or("The export link is damaged")? {
        let (1, Proto::Bytes(p)) = (field, val) else { continue };
        let mut e = Entry::default();
        let mut secret = Vec::new();
        for (f, v) in proto(p).ok_or("The export link is damaged")? {
            match (f, v) {
                (1, Proto::Bytes(b)) => secret = b.to_vec(),
                (2, Proto::Bytes(b)) => e.name = String::from_utf8_lossy(b).into_owned(),
                (3, Proto::Bytes(b)) => e.issuer = String::from_utf8_lossy(b).into_owned(),
                (4, Proto::Int(v)) => {
                    e.algo = match v {
                        2 => Algo::Sha256,
                        3 => Algo::Sha512,
                        _ => Algo::Sha1,
                    }
                }
                (5, Proto::Int(v)) => e.digits = if v == 2 { 8 } else { 6 },
                (6, Proto::Int(v)) => e.kind = if v == 1 { Kind::Hotp } else { Kind::Totp },
                (7, Proto::Int(v)) => e.counter = v,
                _ => {}
            }
        }
        // names often come as "Issuer:account"
        if let Some((i, n)) = e.name.clone().split_once(':') {
            if e.issuer.is_empty() || e.issuer.eq_ignore_ascii_case(i.trim()) {
                e.issuer = i.trim().to_string();
                e.name = n.trim().to_string();
            }
        }
        e.secret = base32_encode(&secret);
        if check(&e).is_ok() {
            out.push(e);
        }
    }
    if out.is_empty() {
        return Err("No accounts in that export".into());
    }
    Ok(out)
}

enum Proto<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

/// A flat protobuf message: (field number, value) pairs. Enough for the migration payload.
fn proto(mut b: &[u8]) -> Option<Vec<(u64, Proto<'_>)>> {
    fn varint(b: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for i in 0..10 {
            let (&x, rest) = b.split_first()?;
            *b = rest;
            v |= ((x & 0x7F) as u64) << (7 * i);
            if x & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = Vec::new();
    while !b.is_empty() {
        let key = varint(&mut b)?;
        match key & 7 {
            0 => out.push((key >> 3, Proto::Int(varint(&mut b)?))),
            2 => {
                let n = varint(&mut b)? as usize;
                if n > b.len() {
                    return None;
                }
                out.push((key >> 3, Proto::Bytes(&b[..n])));
                b = &b[n..];
            }
            1 => b = b.get(8..)?,
            5 => b = b.get(4..)?,
            _ => return None,
        }
    }
    Some(out)
}

/// Anything pasted, scanned or imported: otpauth links, Google exports, or another app's JSON backup.
pub fn parse_any(text: &str) -> Result<Vec<Entry>, String> {
    let text = text.trim_start_matches('\u{FEFF}').trim();
    let mut out: Vec<Entry> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut take = |s: &str, out: &mut Vec<Entry>| {
        let s = s.trim().trim_matches(|c| c == '"' || c == '\'' || c == ',' || c == ';');
        if s.starts_with("otpauth-migration://") {
            match parse_migration(s) {
                Ok(v) => out.extend(v),
                Err(e) => errors.push(e),
            }
        } else if s.starts_with("otpauth://") {
            match parse_uri(s) {
                Ok(e) => out.push(e),
                Err(e) => errors.push(e),
            }
        }
    };
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
        json_entries(&json, &mut out);
        let mut links = Vec::new();
        json_strings(&json, &mut links);
        for s in links {
            take(&s, &mut out);
        }
        if out.is_empty() && encrypted(&json) {
            return Err("That backup is password-protected. Export it again without a password (or as otpauth links) and import that".into());
        }
    } else {
        for tok in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '"') {
            take(tok, &mut out);
        }
    }
    let mut uniq: Vec<Entry> = Vec::new();
    for e in out {
        if !uniq.iter().any(|u| u.same(&e)) {
            uniq.push(e);
        }
    }
    if uniq.is_empty() {
        return Err(errors.into_iter().next().unwrap_or_else(|| "No accounts found in that".into()));
    }
    Ok(uniq)
}

fn json_strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) if s.starts_with("otpauth") => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| json_strings(x, out)),
        serde_json::Value::Object(o) => o.values().for_each(|x| json_strings(x, out)),
        _ => {}
    }
}

fn encrypted(v: &serde_json::Value) -> bool {
    let o = |k: &str| v.get(k);
    o("servicesEncrypted").is_some_and(|s| !s.is_null())
        || o("db").is_some_and(|d| d.is_string())
        || o("encrypted").is_some_and(|e| e.as_bool() == Some(true))
        || o("salt").is_some()
}

/// Backups that store fields instead of links: Aegis (plain), 2FAS, Bitwarden (raw secrets).
fn json_entries(v: &serde_json::Value, out: &mut Vec<Entry>) {
    let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let n = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())));
    // Aegis: db.entries[] {type, name, issuer, info{secret, algo, digits, period, counter}}
    if let Some(list) = v.get("db").and_then(|d| d.get("entries")).and_then(|e| e.as_array()) {
        for x in list {
            let info = x.get("info").cloned().unwrap_or_default();
            let mut e = Entry { issuer: s(x, "issuer"), name: s(x, "name"), secret: clean_secret(&s(&info, "secret")), ..Default::default() };
            e.kind = match s(x, "type").as_str() {
                "hotp" => Kind::Hotp,
                "steam" => Kind::Steam,
                "totp" => Kind::Totp,
                _ => continue,
            };
            e.algo = Algo::parse(&s(&info, "algo")).unwrap_or_default();
            e.digits = n(&info, "digits").unwrap_or(6) as u32;
            e.period = n(&info, "period").unwrap_or(30) as u32;
            e.counter = n(&info, "counter").unwrap_or(0);
            if check(&e).is_ok() {
                out.push(e);
            }
        }
    }
    // 2FAS: services[] {name, secret, otp{account, issuer, digits, period, algorithm, tokenType, counter}}
    if let Some(list) = v.get("services").and_then(|e| e.as_array()) {
        for x in list {
            let otp = x.get("otp").cloned().unwrap_or_default();
            let issuer = if s(&otp, "issuer").is_empty() { s(x, "name") } else { s(&otp, "issuer") };
            let mut e = Entry { issuer, name: s(&otp, "account"), secret: clean_secret(&s(x, "secret")), ..Default::default() };
            e.kind = match s(&otp, "tokenType").to_ascii_uppercase().as_str() {
                "HOTP" => Kind::Hotp,
                "STEAM" => Kind::Steam,
                _ => Kind::Totp,
            };
            e.algo = Algo::parse(&s(&otp, "algorithm")).unwrap_or_default();
            e.digits = n(&otp, "digits").unwrap_or(6) as u32;
            e.period = n(&otp, "period").unwrap_or(30) as u32;
            e.counter = n(&otp, "counter").unwrap_or(0);
            if e.kind == Kind::Steam {
                e.digits = 5;
            }
            if check(&e).is_ok() {
                out.push(e);
            }
        }
    }
    // Bitwarden: items[] {name, login{username, totp}}; totp is a link (handled by json_strings) or a raw key
    if let Some(list) = v.get("items").and_then(|e| e.as_array()) {
        for x in list {
            let Some(login) = x.get("login") else { continue };
            let t = s(login, "totp");
            if t.is_empty() || t.starts_with("otpauth") {
                continue;
            }
            let (kind, key) = match t.strip_prefix("steam://") {
                Some(k) => (Kind::Steam, k.to_string()),
                None => (Kind::Totp, t),
            };
            let e = Entry { issuer: s(x, "name"), name: s(login, "username"), secret: clean_secret(&key), kind, digits: if kind == Kind::Steam { 5 } else { 6 }, ..Default::default() };
            if check(&e).is_ok() {
                out.push(e);
            }
        }
    }
}

// ---------------------------------------------------------------- QR codes

/// Every QR code in an RGBA picture, as text.
pub fn qr_from_rgba(w: usize, h: usize, rgba: &[u8]) -> Vec<String> {
    let luma = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        let (r, g, b, a) = (rgba[i] as u32, rgba[i + 1] as u32, rgba[i + 2] as u32, rgba[i + 3] as u32);
        // transparent pixels read as white (QR pictures with a see-through background)
        let l = (r * 54 + g * 183 + b * 19) >> 8;
        ((l * a + 255 * (255 - a)) / 255) as u8
    };
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, luma);
    let mut out: Vec<String> = img.detect_grids().into_iter().filter_map(|g| g.decode().ok().map(|(_, s)| s)).collect();
    if out.is_empty() {
        // light-on-dark codes (dark mode pages): try the negative
        let mut inv = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| 255 - luma(x, y));
        out = inv.detect_grids().into_iter().filter_map(|g| g.decode().ok().map(|(_, s)| s)).collect();
    }
    out
}

/// Grab every monitor and look for QR codes on it. Blocking (~0.1-0.5 s); call it off the UI thread.
pub fn scan_screen() -> Vec<String> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (vw, vh) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        if vw <= 0 || vh <= 0 {
            return Vec::new();
        }
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: vw, biHeight: -vh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            return Vec::new();
        };
        let old = SelectObject(dc, bmp.into());
        let _ = BitBlt(dc, 0, 0, vw, vh, Some(screen), vx, vy, SRCCOPY);
        ReleaseDC(None, screen);
        let (w, h) = (vw as usize, vh as usize);
        // BGRA -> RGBA, alpha forced opaque
        let src = std::slice::from_raw_parts(bits as *const u8, w * h * 4);
        let mut px = vec![0u8; w * h * 4];
        for (d, s) in px.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], 255]);
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        qr_from_rgba(w, h, &px)
    }
}

// ---------------------------------------------------------------- the account list

struct Store {
    loaded: bool,
    list: Vec<Entry>,
    /// the file exists but can't be read here (another Windows account or PC): never overwrite it
    unreadable: bool,
}

static ST: Mutex<Store> = Mutex::new(Store { loaded: false, list: Vec::new(), unreadable: false });
/// screenshots and --demo: made-up accounts, nothing read or written
pub static DEMO: AtomicBool = AtomicBool::new(false);

fn path() -> std::path::PathBuf {
    super::data_dir().join("authenticator.dat")
}

fn with<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = ST.lock().unwrap();
    if !g.loaded {
        g.loaded = true;
        if !DEMO.load(Ordering::Relaxed) {
            if let Ok(b) = std::fs::read(path()) {
                match super::calsync::unprotect(&b).and_then(|j| serde_json::from_slice::<Vec<Entry>>(&j).ok()) {
                    Some(v) => g.list = v,
                    None => g.unreadable = true,
                }
            }
        }
    }
    f(&mut g)
}

pub fn entries() -> Vec<Entry> {
    with(|s| s.list.clone())
}

pub fn unreadable() -> bool {
    with(|s| s.unreadable)
}

fn save(s: &mut Store) -> Result<(), String> {
    if DEMO.load(Ordering::Relaxed) {
        return Ok(());
    }
    let p = path();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    if s.unreadable {
        // keep the file we couldn't open, under another name, instead of writing over it
        let keep = p.with_extension(format!("unreadable-{}.dat", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::rename(&p, keep).map_err(|e| format!("Couldn't set the old accounts file aside: {e}"))?;
        s.unreadable = false;
    }
    let json = serde_json::to_vec(&s.list).map_err(|e| e.to_string())?;
    let blob = super::calsync::protect(&json).ok_or("Windows couldn't encrypt the accounts")?;
    let tmp = p.with_extension("dat.tmp");
    std::fs::write(&tmp, blob).map_err(|e| format!("Couldn't save: {e}"))?;
    if p.exists() {
        let _ = std::fs::copy(&p, p.with_extension("dat.bak"));
    }
    std::fs::rename(&tmp, &p).map_err(|e| format!("Couldn't save: {e}"))
}

/// Add accounts; returns (added, already there).
pub fn add(new: Vec<Entry>) -> Result<(usize, usize), String> {
    with(|s| {
        let (mut added, mut dup) = (0, 0);
        let now = chrono::Utc::now().timestamp();
        for mut e in new {
            if s.list.iter().any(|x| x.same(&e)) {
                dup += 1;
                continue;
            }
            let b = super::random_bytes(8);
            e.id = u64::from_le_bytes(b[..8].try_into().unwrap()) | 1;
            e.added = now;
            s.list.push(e);
            added += 1;
        }
        if added > 0 {
            save(s)?;
        }
        Ok((added, dup))
    })
}

pub fn update(e: Entry) -> Result<(), String> {
    with(|s| {
        if let Some(x) = s.list.iter_mut().find(|x| x.id == e.id) {
            *x = e;
        }
        save(s)
    })
}

pub fn remove(id: u64) -> Result<(), String> {
    with(|s| {
        s.list.retain(|x| x.id != id);
        save(s)
    })
}

/// Move an account up or down the list.
pub fn shift(id: u64, by: i32) -> Result<(), String> {
    with(|s| {
        let Some(i) = s.list.iter().position(|x| x.id == id) else { return Ok(()) };
        let j = (i as i32 + by).clamp(0, s.list.len() as i32 - 1) as usize;
        if i == j {
            return Ok(());
        }
        let e = s.list.remove(i);
        s.list.insert(j, e);
        save(s)
    })
}

/// HOTP: use the next counter value.
pub fn next_counter(id: u64) -> Result<(), String> {
    with(|s| {
        if let Some(x) = s.list.iter_mut().find(|x| x.id == id) {
            x.counter += 1;
        }
        save(s)
    })
}

/// Screenshots: no accounts at all.
pub fn demo_empty() {
    DEMO.store(true, Ordering::Relaxed);
    let mut g = ST.lock().unwrap();
    g.loaded = true;
    g.list.clear();
}

/// Screenshots: made-up accounts with random keys.
pub fn demo_seed() {
    DEMO.store(true, Ordering::Relaxed);
    let list = [("GitHub", "kainz"), ("Discord", "kainz"), ("Google", "kainz@example.com"), ("Steam", "kainz_plays"), ("Epic Games", "Kainz"), ("Proton", "kainz@proton.me"), ("Cloudflare", "kainz@example.com"), ("Microsoft", "kainz@outlook.com"), ("Twitch", "kainz"), ("Bitwarden", "kainz@example.com")];
    let mut g = ST.lock().unwrap();
    g.loaded = true;
    g.list = list
        .iter()
        .enumerate()
        .map(|(i, (iss, name))| Entry {
            id: i as u64 + 1,
            issuer: iss.to_string(),
            name: name.to_string(),
            secret: base32_encode(&super::random_bytes(20)),
            kind: if *iss == "Steam" { Kind::Steam } else { Kind::Totp },
            digits: if *iss == "Steam" { 5 } else { 6 },
            ..Default::default()
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ascii(s: &[u8]) -> String {
        base32_encode(s)
    }

    #[test]
    fn rfc_vectors() {
        // RFC 6238 appendix B (8 digits) and RFC 4226 appendix D
        let k1 = ascii(b"12345678901234567890");
        let k256 = ascii(b"12345678901234567890123456789012");
        let k512 = ascii(b"1234567890123456789012345678901234567890123456789012345678901234");
        let cases = [(59i64, "94287082", "46119246", "90693936"), (1111111109, "07081804", "68084774", "25091201"), (1234567890, "89005924", "91819424", "93441116"), (20000000000, "65353130", "77737706", "47863826")];
        for (t, s1, s256, s512) in cases {
            for (k, algo, want) in [(&k1, Algo::Sha1, s1), (&k256, Algo::Sha256, s256), (&k512, Algo::Sha512, s512)] {
                let e = Entry { secret: k.clone(), algo, digits: 8, ..Default::default() };
                assert_eq!(e.code_at(e.step(t)).unwrap(), want, "t={t} {algo:?}");
            }
        }
        let hotp = ["755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583", "399871", "520489"];
        for (c, want) in hotp.iter().enumerate() {
            let e = Entry { secret: k1.clone(), kind: Kind::Hotp, counter: c as u64, ..Default::default() };
            assert_eq!(e.code_at(e.step(0)).unwrap(), *want);
        }
    }

    #[test]
    fn uris_round_trip() {
        let e = parse_uri("otpauth://totp/ACME%20Co:john.doe@email.com?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ&issuer=ACME%20Co&algorithm=SHA1&digits=6&period=30").unwrap();
        assert_eq!((e.issuer.as_str(), e.name.as_str(), e.digits, e.period), ("ACME Co", "john.doe@email.com", 6, 30));
        let back = parse_uri(&e.uri()).unwrap();
        assert!(back.same(&e));
        let s = parse_uri("otpauth://totp/Steam:me?secret=JBSWY3DPEHPK3PXP&encoder=steam").unwrap();
        assert_eq!(s.kind, Kind::Steam);
        let code = s.code_at(s.step(1_700_000_000)).unwrap();
        assert_eq!(code.len(), 5);
        assert!(parse_uri(&s.uri()).unwrap().kind == Kind::Steam);
        assert!(parse_uri("otpauth://totp/x?secret=0189").is_err());
        assert_eq!(clean_secret("jbsw y3dp-ehpk 3pxp=="), "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn google_export() {
        // hand-built payload: one TOTP account "Example:alice", secret "Hello!" + 4 bytes
        let secret = b"Hello!\xde\xad\xbe\xef";
        let mut p = vec![0x0A, secret.len() as u8];
        p.extend_from_slice(secret);
        p.extend_from_slice(&[0x12, 13]);
        p.extend_from_slice(b"Example:alice");
        p.extend_from_slice(&[0x1A, 7]);
        p.extend_from_slice(b"Example");
        p.extend_from_slice(&[0x20, 1, 0x28, 1, 0x30, 2]);
        let mut msg = vec![0x0A, p.len() as u8];
        msg.extend(p);
        msg.extend_from_slice(&[0x10, 1]);
        const B: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for c in msg.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..=c.len() {
                b64.push(B[(n >> (18 - 6 * i)) as usize & 63] as char);
            }
        }
        let uri = format!("otpauth-migration://offline?data={}", enc(&b64));
        let v = parse_any(&uri).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].issuer.as_str(), v[0].name.as_str()), ("Example", "alice"));
        assert_eq!(base32_decode(&v[0].secret).unwrap(), secret);
    }

    #[test]
    fn app_backups() {
        let aegis = r#"{"version":1,"header":{"slots":null,"params":null},"db":{"version":2,"entries":[{"type":"totp","name":"alice","issuer":"Aegis","info":{"secret":"JBSWY3DPEHPK3PXP","algo":"SHA256","digits":8,"period":30}}]}}"#;
        let v = parse_any(aegis).unwrap();
        assert_eq!((v[0].issuer.as_str(), v[0].algo, v[0].digits), ("Aegis", Algo::Sha256, 8));
        let twofas = r#"{"services":[{"name":"GitLab","secret":"JBSWY3DPEHPK3PXP","otp":{"account":"bob","digits":6,"period":30,"algorithm":"SHA1","tokenType":"TOTP"}}],"schemaVersion":4}"#;
        assert_eq!(parse_any(twofas).unwrap()[0].issuer, "GitLab");
        let proton = r#"{"version":1,"entries":[{"id":"x","content":{"uri":"otpauth:\/\/totp\/Proton:carol?secret=JBSWY3DPEHPK3PXP&issuer=Proton","entry_type":"Totp","name":"carol"},"note":null}]}"#;
        assert_eq!(parse_any(proton).unwrap()[0].name, "carol");
        let enc = r#"{"version":1,"header":{"slots":[{}]},"db":"bm9wZQ=="}"#;
        assert!(parse_any(enc).unwrap_err().contains("password"));
        let list = "otpauth://totp/A:a?secret=JBSWY3DPEHPK3PXP\r\notpauth://totp/B:b?secret=JBSWY3DPEHPK3PXQ\notpauth://totp/A:a?secret=JBSWY3DPEHPK3PXP";
        assert_eq!(parse_any(list).unwrap().len(), 2);
    }

    #[test]
    fn qr_round_trip() {
        let uri = "otpauth://totp/Test:me?secret=JBSWY3DPEHPK3PXP&issuer=Test";
        let code = qrcode::QrCode::new(uri.as_bytes()).unwrap();
        let n = code.width();
        let colors = code.to_colors();
        // draw it small, inside a bigger dark-themed "screen"
        let (sc, pad) = (4usize, 300usize);
        let side = (n + 8) * sc;
        let (w, h) = (side + pad * 2, side + pad);
        let mut px = vec![30u8; w * h * 4];
        for y in 0..side {
            for x in 0..side {
                let (mx, my) = ((x / sc) as isize - 4, (y / sc) as isize - 4);
                let dark = mx >= 0 && my >= 0 && (mx as usize) < n && (my as usize) < n && colors[my as usize * n + mx as usize] == qrcode::Color::Dark;
                let i = ((y + pad / 2) * w + x + pad) * 4;
                let v = if dark { 0 } else { 255 };
                px[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        assert_eq!(qr_from_rgba(w, h, &px), vec![uri.to_string()]);
    }

    /// Real store under KT_DATA: add, read the encrypted file back, delete. Run with KT_DATA=<scratch dir>.
    #[test]
    #[ignore]
    fn store_live() {
        assert!(std::env::var_os("KT_DATA").is_some(), "set KT_DATA to a scratch folder");
        let e = parse_uri("otpauth://totp/LiveTest:me?secret=JBSWY3DPEHPK3PXP&issuer=LiveTest").unwrap();
        assert_eq!(add(vec![e.clone()]).unwrap(), (1, 0));
        assert_eq!(add(vec![e]).unwrap(), (0, 1));
        let raw = std::fs::read(path()).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("JBSWY3DP"), "the file must not hold the key in the clear");
        let back: Vec<Entry> = serde_json::from_slice(&crate::sys::calsync::unprotect(&raw).unwrap()).unwrap();
        assert_eq!(back.len(), 1);
        let id = back[0].id;
        next_counter(id).unwrap();
        remove(id).unwrap();
        assert!(path().with_extension("dat.bak").exists());
        let back: Vec<Entry> = serde_json::from_slice(&crate::sys::calsync::unprotect(&std::fs::read(path()).unwrap()).unwrap()).unwrap();
        assert!(back.is_empty());
        println!("store ok: {} bytes encrypted", raw.len());
    }

    /// Real screen: whatever QR codes are visible right now (prints only whether it parsed, not the secret).
    #[test]
    #[ignore]
    fn screen_live() {
        let t = std::time::Instant::now();
        let found = scan_screen();
        println!("{} code(s) in {:?}", found.len(), t.elapsed());
        for f in found {
            println!("  parses: {}", parse_any(&f).is_ok());
        }
    }
}
