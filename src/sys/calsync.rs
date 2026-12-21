//! Calendar connections with the user's own keys: Google Calendar (their own OAuth "Desktop app" client, signed
//! in through the browser with PKCE and a loopback redirect, read-only scope) and Cal.com (a personal API key).
//! Events are fetched read-only for 30 days back to 180 days ahead and shown in the Calendar page.
//!
//! Secrets never touch state.json: they live in `connections.dat`, encrypted with Windows DPAPI for this Windows
//! account (CryptProtectData). The fetched events are cached in `calendar-sync.json` so they show offline.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const GOOGLE: u8 = 1;
pub const CALCOM: u8 = 2;
/// sync again after this long (while the app runs)
const EVERY_MS: i64 = 15 * 60 * 1000;
const SCOPE: &str = "https://www.googleapis.com/auth/calendar.readonly";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub google_id: String,
    pub google_secret: String,
    pub google_refresh: String,
    pub cal_key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncEvent {
    pub source: u8,
    pub ymd: [i32; 3],
    pub title: String,
    /// "14:30" local, empty = all day
    pub time: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    google: Vec<SyncEvent>,
    cal: Vec<SyncEvent>,
    google_at: i64,
    cal_at: i64,
}

#[derive(Clone, Default)]
pub struct Conn {
    pub connected: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// unix ms of the last good sync
    pub synced: i64,
    pub count: usize,
}

#[derive(Default)]
struct St {
    keys: Option<Keys>,
    cache: Option<Cache>,
    google_busy: bool,
    cal_busy: bool,
    google_err: Option<String>,
    cal_err: Option<String>,
    /// "Waiting for the browser" while the Google sign-in runs
    signin: Option<String>,
    tried_at: i64,
}

fn st() -> &'static Mutex<St> {
    static S: OnceLock<Mutex<St>> = OnceLock::new();
    S.get_or_init(Default::default)
}
/// bumps when the events change (the Calendar page re-reads them)
pub static GEN: AtomicU64 = AtomicU64::new(1);
static CANCEL_SIGNIN: AtomicBool = AtomicBool::new(false);

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).http_status_as_error(false).user_agent("KainzTools").build().into())
}

// ---------------------------------------------------------------- secrets (DPAPI)

fn keys_path() -> std::path::PathBuf {
    super::data_dir().join("connections.dat")
}
fn cache_path() -> std::path::PathBuf {
    super::data_dir().join("calendar-sync.json")
}

/// Encrypt for this Windows account (only it can decrypt, on this PC).
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    unsafe {
        let inb = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&inb, windows::core::w!("KainzTools connections"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    unsafe {
        let inb = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&inb, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

pub fn keys() -> Keys {
    let mut s = st().lock().unwrap();
    if s.keys.is_none() {
        let k = std::fs::read(keys_path()).ok().and_then(|b| unprotect(&b)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        s.keys = Some(k);
    }
    s.keys.clone().unwrap_or_default()
}

pub fn set_keys(k: Keys) {
    let json = serde_json::to_vec(&k).unwrap_or_default();
    let path = keys_path();
    if k.google_id.is_empty() && k.google_secret.is_empty() && k.google_refresh.is_empty() && k.cal_key.is_empty() {
        let _ = std::fs::remove_file(&path);
    } else if let Some(enc) = protect(&json) {
        let _ = std::fs::create_dir_all(super::data_dir());
        let _ = std::fs::write(&path, enc);
    }
    st().lock().unwrap().keys = Some(k);
}

fn cache() -> Cache {
    let mut s = st().lock().unwrap();
    if s.cache.is_none() {
        s.cache = Some(std::fs::read(cache_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    }
    s.cache.clone().unwrap_or_default()
}

fn store(source: u8, evs: Vec<SyncEvent>) {
    let mut c = cache();
    if source == GOOGLE {
        c.google = evs;
        c.google_at = super::now_ms();
    } else {
        c.cal = evs;
        c.cal_at = super::now_ms();
    }
    let _ = std::fs::write(cache_path(), serde_json::to_vec(&c).unwrap_or_default());
    st().lock().unwrap().cache = Some(c);
    GEN.fetch_add(1, Ordering::Relaxed);
}

fn forget(source: u8) {
    let mut c = cache();
    if source == GOOGLE {
        c.google.clear();
        c.google_at = 0;
    } else {
        c.cal.clear();
        c.cal_at = 0;
    }
    if c.google.is_empty() && c.cal.is_empty() {
        let _ = std::fs::remove_file(cache_path());
    } else {
        let _ = std::fs::write(cache_path(), serde_json::to_vec(&c).unwrap_or_default());
    }
    st().lock().unwrap().cache = Some(c);
    GEN.fetch_add(1, Ordering::Relaxed);
}

/// Every synced event (Google + Cal.com).
pub fn events() -> Vec<SyncEvent> {
    let c = cache();
    c.google.into_iter().chain(c.cal).collect()
}

pub fn status(source: u8) -> Conn {
    let k = keys();
    let c = cache();
    let s = st().lock().unwrap();
    if source == GOOGLE {
        Conn { connected: !k.google_refresh.is_empty(), busy: s.google_busy, error: s.google_err.clone(), synced: c.google_at, count: c.google.len() }
    } else {
        Conn { connected: !k.cal_key.is_empty(), busy: s.cal_busy, error: s.cal_err.clone(), synced: c.cal_at, count: c.cal.len() }
    }
}

/// The Google sign-in step in progress, if any ("Finish signing in in your browser").
pub fn signin_state() -> Option<String> {
    st().lock().unwrap().signin.clone()
}

pub fn cancel_signin() {
    CANCEL_SIGNIN.store(true, Ordering::Relaxed);
}

pub fn disconnect(source: u8) {
    let mut k = keys();
    if source == GOOGLE {
        k.google_refresh.clear();
    } else {
        k.cal_key.clear();
    }
    set_keys(k);
    forget(source);
    let mut s = st().lock().unwrap();
    if source == GOOGLE {
        s.google_err = None;
    } else {
        s.cal_err = None;
    }
}

/// Call now and then (every frame is fine): syncs what's connected when it's due.
pub fn tick() {
    let now = super::now_ms();
    {
        let mut s = st().lock().unwrap();
        if now - s.tried_at < 60_000 {
            return;
        }
        s.tried_at = now;
    }
    let (k, c) = (keys(), cache());
    if !k.google_refresh.is_empty() && now - c.google_at > EVERY_MS {
        sync(GOOGLE);
    }
    if !k.cal_key.is_empty() && now - c.cal_at > EVERY_MS {
        sync(CALCOM);
    }
}

/// Fetch one source's events again in the background.
pub fn sync(source: u8) {
    {
        let mut s = st().lock().unwrap();
        let busy = if source == GOOGLE { &mut s.google_busy } else { &mut s.cal_busy };
        if *busy {
            return;
        }
        *busy = true;
    }
    std::thread::spawn(move || {
        let k = keys();
        let res = if source == GOOGLE { google_events(&k) } else { cal_events(&k.cal_key) };
        let mut err = None;
        match res {
            Ok(evs) => store(source, evs),
            Err(e) => err = Some(e),
        }
        let mut s = st().lock().unwrap();
        if source == GOOGLE {
            s.google_busy = false;
            s.google_err = err;
        } else {
            s.cal_busy = false;
            s.cal_err = err;
        }
        GEN.fetch_add(1, Ordering::Relaxed);
    });
}

/// Save a Cal.com key and sync with it (the sync says if it's wrong).
pub fn connect_cal(key: &str) {
    let mut k = keys();
    k.cal_key = key.trim().to_string();
    set_keys(k);
    sync(CALCOM);
}

// ---------------------------------------------------------------- dates

/// The window synced: 30 days back, 180 ahead (UTC RFC 3339).
fn window() -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    let now = chrono::Utc::now();
    (now - chrono::Duration::days(30), now + chrono::Duration::days(180))
}

/// "2026-12-24T15:00:00+01:00" or "...Z" -> local day + "15:00".
fn local(ts: &str) -> Option<([i32; 3], String)> {
    use chrono::{Datelike, Local};
    let t = chrono::DateTime::parse_from_rfc3339(ts).ok()?.with_timezone(&Local);
    Some(([t.year(), t.month() as i32, t.day() as i32], t.format("%H:%M").to_string()))
}

fn ymd_of(date: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()
}

// ---------------------------------------------------------------- Cal.com

fn cal_events(key: &str) -> Result<Vec<SyncEvent>, String> {
    if key.is_empty() {
        return Err("No Cal.com API key".into());
    }
    let (from, to) = window();
    let mut out = Vec::new();
    let take = 100;
    for page in 0..10 {
        let url = format!("https://api.cal.com/v2/bookings?take={take}&skip={}&afterStart={}&beforeEnd={}", page * take, from.format("%Y-%m-%dT%H:%M:%SZ"), to.format("%Y-%m-%dT%H:%M:%SZ"));
        let mut r = agent().get(&url).header("Authorization", &format!("Bearer {key}")).header("cal-api-version", "2024-08-13").call().map_err(|e| format!("Couldn't reach Cal.com ({e})"))?;
        let code = r.status().as_u16();
        let v: Value = r.body_mut().read_to_string().ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        if code == 401 || code == 403 {
            return Err("Cal.com didn't accept the API key".into());
        }
        if code != 200 {
            return Err(format!("Cal.com answered {code}{}", api_msg(&v).map(|m| format!(": {m}")).unwrap_or_default()));
        }
        let rows = parse_cal(&v);
        let n = v["data"].as_array().map_or(0, |a| a.len());
        out.extend(rows);
        if n < take {
            break;
        }
    }
    Ok(out)
}

fn parse_cal(v: &Value) -> Vec<SyncEvent> {
    let mut out = Vec::new();
    for b in v["data"].as_array().into_iter().flatten() {
        let status = b["status"].as_str().unwrap_or("").to_ascii_lowercase();
        if matches!(status.as_str(), "cancelled" | "rejected") {
            continue;
        }
        let Some((ymd, time)) = b["start"].as_str().and_then(local) else { continue };
        let title = b["title"].as_str().unwrap_or("Booking").to_string();
        out.push(SyncEvent { source: CALCOM, ymd, title, time });
    }
    out
}

fn api_msg(v: &Value) -> Option<String> {
    v["error"]["message"].as_str().or(v["message"].as_str()).or(v["error_description"].as_str()).or(v["error"].as_str()).map(String::from)
}

// ---------------------------------------------------------------- Google

fn b64url(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

fn sha256(data: &[u8]) -> [u8; 32] {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    unsafe {
        let _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out);
    }
    out
}

/// PKCE (RFC 7636): a random verifier and its S256 challenge.
fn pkce() -> (String, String) {
    let verifier = b64url(&super::random_bytes(32));
    let challenge = b64url(&sha256(verifier.as_bytes()));
    (verifier, challenge)
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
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
    String::from_utf8_lossy(&out).to_string()
}

fn auth_url(id: &str, redirect: &str, challenge: &str, state: &str) -> String {
    format!("https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={challenge}&code_challenge_method=S256&state={state}&access_type=offline&prompt=consent", enc(id), enc(redirect), enc(SCOPE))
}

/// Sign in with the user's own OAuth client: opens the browser, waits for Google to redirect back to a local port,
/// trades the code for a refresh token, then syncs. Runs in the background; `signin_state` says where it is.
pub fn connect_google(id: &str, secret: &str) {
    let (id, secret) = (id.trim().to_string(), secret.trim().to_string());
    {
        let mut s = st().lock().unwrap();
        if s.signin.is_some() {
            return;
        }
        s.signin = Some("Opening your browser\u{2026}".into());
        s.google_err = None;
    }
    let mut k = keys();
    k.google_id = id.clone();
    k.google_secret = secret.clone();
    set_keys(k);
    CANCEL_SIGNIN.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        let res = google_signin(&id, &secret);
        let mut s = st().lock().unwrap();
        s.signin = None;
        match res {
            Ok(refresh) => {
                drop(s);
                let mut k = keys();
                k.google_refresh = refresh;
                set_keys(k);
                sync(GOOGLE);
            }
            Err(e) => s.google_err = Some(e),
        }
        GEN.fetch_add(1, Ordering::Relaxed);
    });
}

fn google_signin(id: &str, secret: &str) -> Result<String, String> {
    if id.is_empty() || secret.is_empty() {
        return Err("Fill in the client ID and client secret first".into());
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Couldn't open a local port ({e})"))?;
    listener.set_nonblocking(true).ok();
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let (verifier, challenge) = pkce();
    let state = b64url(&super::random_bytes(16));
    super::shell::open(&auth_url(id, &redirect, &challenge, &state));
    st().lock().unwrap().signin = Some("Finish signing in in your browser".into());
    let code = wait_for_code(&listener, &state, Duration::from_secs(300))?;
    st().lock().unwrap().signin = Some("Connecting\u{2026}".into());
    let v = token(&[("code", code.as_str()), ("client_id", id), ("client_secret", secret), ("redirect_uri", redirect.as_str()), ("grant_type", "authorization_code"), ("code_verifier", verifier.as_str())])?;
    v["refresh_token"].as_str().map(String::from).ok_or_else(|| "Google didn't send a refresh token. Remove KainzTools from your Google account's third-party access and connect again".into())
}

/// Wait for the browser to come back to the loopback port with ?code=...&state=..., answer it with a small page.
fn wait_for_code(listener: &std::net::TcpListener, state: &str, timeout: Duration) -> Result<String, String> {
    use std::io::{Read, Write};
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if CANCEL_SIGNIN.load(Ordering::Relaxed) {
            return Err("Sign-in cancelled".into());
        }
        if std::time::Instant::now() > deadline {
            return Err("Sign-in timed out. Try again".into());
        }
        let Ok((mut sock, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        sock.set_nonblocking(false).ok();
        sock.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut buf = [0u8; 4096];
        let n = sock.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let target = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("").to_string();
        let params = query_params(&target);
        let get = |k: &str| params.iter().find(|(a, _)| a == k).map(|(_, b)| b.clone());
        // favicon and other stray requests: ignore
        if get("code").is_none() && get("error").is_none() {
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        let ok = get("state").as_deref() == Some(state) && get("code").is_some();
        let msg = if ok { "KainzTools is connected to Google Calendar. You can close this tab." } else { "Sign-in didn't finish. Go back to KainzTools and try again." };
        let body = format!("<!doctype html><meta charset=utf-8><title>KainzTools</title><body style=\"font:16px Segoe UI,sans-serif;background:#202020;color:#eee;display:grid;place-items:center;height:90vh\"><p>{msg}</p>");
        let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        if let Some(e) = get("error") {
            return Err(if e == "access_denied" { "Google sign-in was cancelled".into() } else { format!("Google said: {e}") });
        }
        if !ok {
            return Err("Sign-in answer didn't match. Try again".into());
        }
        return Ok(get("code").unwrap_or_default());
    }
}

fn query_params(target: &str) -> Vec<(String, String)> {
    let q = target.split_once('?').map(|x| x.1).unwrap_or("");
    q.split('&').filter_map(|kv| kv.split_once('=')).map(|(a, b)| (dec(a), dec(b))).collect()
}

fn token(form: &[(&str, &str)]) -> Result<Value, String> {
    let mut r = agent().post("https://oauth2.googleapis.com/token").send_form(form.iter().copied()).map_err(|e| format!("Couldn't reach Google ({e})"))?;
    let code = r.status().as_u16();
    let v: Value = r.body_mut().read_to_string().ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    if code != 200 {
        let what = v["error"].as_str().unwrap_or("");
        return Err(match what {
            "invalid_client" => "Google didn't accept the client ID or secret".into(),
            "invalid_grant" => "Google access expired or was removed. Connect again".into(),
            _ => format!("Google answered {code}{}", api_msg(&v).map(|m| format!(": {m}")).unwrap_or_default()),
        });
    }
    Ok(v)
}

fn google_events(k: &Keys) -> Result<Vec<SyncEvent>, String> {
    if k.google_refresh.is_empty() {
        return Err("Not connected".into());
    }
    let t = token(&[("client_id", k.google_id.as_str()), ("client_secret", k.google_secret.as_str()), ("refresh_token", k.google_refresh.as_str()), ("grant_type", "refresh_token")])?;
    let access = t["access_token"].as_str().ok_or("Google sent no access token")?.to_string();
    let get = |url: &str| -> Result<Value, String> {
        let mut r = agent().get(url).header("Authorization", &format!("Bearer {access}")).call().map_err(|e| format!("Couldn't reach Google ({e})"))?;
        let code = r.status().as_u16();
        let v: Value = r.body_mut().read_to_string().ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        if code != 200 {
            return Err(if code == 403 { "Google Calendar API is off for this client. Enable it in Google Cloud Console".into() } else { format!("Google answered {code}{}", api_msg(&v).map(|m| format!(": {m}")).unwrap_or_default()) });
        }
        Ok(v)
    };
    let list = get("https://www.googleapis.com/calendar/v3/users/me/calendarList?minAccessRole=reader")?;
    let cals: Vec<String> = list["items"].as_array().into_iter().flatten().filter(|c| c["selected"].as_bool().unwrap_or(false) || c["primary"].as_bool().unwrap_or(false)).filter_map(|c| c["id"].as_str().map(String::from)).take(12).collect();
    let (from, to) = window();
    let mut out = Vec::new();
    for id in cals {
        let mut page_token = String::new();
        for _ in 0..5 {
            let url = format!("https://www.googleapis.com/calendar/v3/calendars/{}/events?timeMin={}&timeMax={}&singleEvents=true&orderBy=startTime&maxResults=2500{}", enc(&id), enc(&from.to_rfc3339()), enc(&to.to_rfc3339()), if page_token.is_empty() { String::new() } else { format!("&pageToken={}", enc(&page_token)) });
            let v = get(&url)?;
            out.extend(parse_google(&v));
            match v["nextPageToken"].as_str() {
                Some(t) => page_token = t.to_string(),
                None => break,
            }
        }
    }
    Ok(out)
}

fn parse_google(v: &Value) -> Vec<SyncEvent> {
    let mut out = Vec::new();
    for e in v["items"].as_array().into_iter().flatten() {
        if e["status"].as_str() == Some("cancelled") {
            continue;
        }
        let title = e["summary"].as_str().unwrap_or("(No title)").to_string();
        if let Some((ymd, time)) = e["start"]["dateTime"].as_str().and_then(local) {
            out.push(SyncEvent { source: GOOGLE, ymd, title, time });
        } else if let Some(d) = e["start"]["date"].as_str().and_then(ymd_of) {
            // all day; the end date is exclusive. Long spans show on their first 14 days
            use chrono::Datelike;
            let end = e["end"]["date"].as_str().and_then(ymd_of).unwrap_or(d + chrono::Duration::days(1));
            let mut day = d;
            while day < end && (day - d).num_days() < 14 {
                out.push(SyncEvent { source: GOOGLE, ymd: [day.year(), day.month() as i32, day.day() as i32], title: title.clone(), time: String::new() });
                day += chrono::Duration::days(1);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_and_encoding() {
        // RFC 7636 appendix B
        assert_eq!(b64url(&sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        let (v, c) = pkce();
        assert_eq!(v.len(), 43);
        assert_eq!(c.len(), 43);
        assert_eq!(enc("a b/c"), "a%20b%2Fc");
        assert_eq!(dec("4%2F0Ab_x+y"), "4/0Ab_x y");
        let p = query_params("/?state=abc&code=4%2F0AX&scope=x");
        assert_eq!(p[1], ("code".to_string(), "4/0AX".to_string()));
        let u = auth_url("id.apps.googleusercontent.com", "http://127.0.0.1:5555", "CH", "ST");
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A5555") && u.contains("code_challenge=CH") && u.contains("calendar.readonly"));
    }

    #[test]
    fn loopback_redirect() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let port = l.local_addr().unwrap().port();
        let browser = std::thread::spawn(move || {
            // a stray favicon request first, then the real redirect
            for path in ["/favicon.ico", "/?state=ST8&code=4%2F0Abc&scope=x"] {
                let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                s.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).unwrap();
                let mut page = String::new();
                let _ = s.read_to_string(&mut page);
                if path.contains("code") {
                    assert!(page.contains("connected to Google Calendar"), "{page}");
                }
            }
        });
        assert_eq!(wait_for_code(&l, "ST8", Duration::from_secs(10)).unwrap(), "4/0Abc");
        browser.join().unwrap();
    }

    #[test]
    fn dpapi_round_trip() {
        let secret = b"cal_live_not_a_real_key";
        let enc = protect(secret).unwrap();
        assert!(!enc.windows(secret.len()).any(|w| w == secret));
        assert_eq!(unprotect(&enc).unwrap(), secret);
    }

    #[test]
    fn parse_events() {
        let g: Value = serde_json::from_str(r#"{"items":[
            {"summary":"Dentist","start":{"dateTime":"2026-03-04T15:30:00Z"},"end":{"dateTime":"2026-03-04T16:00:00Z"}},
            {"summary":"Trip","start":{"date":"2026-05-01"},"end":{"date":"2026-05-04"}},
            {"summary":"Gone","status":"cancelled","start":{"date":"2026-05-01"}}]}"#).unwrap();
        let ev = parse_google(&g);
        assert_eq!(ev.len(), 4);
        assert_eq!(ev[0].title, "Dentist");
        assert!(ev[0].time.len() == 5);
        assert_eq!((ev[1].ymd, ev[3].ymd), ([2026, 5, 1], [2026, 5, 3]));
        assert!(ev[1].time.is_empty());
        let c: Value = serde_json::from_str(r#"{"status":"success","data":[
            {"title":"Intro call","status":"accepted","start":"2026-06-10T09:00:00.000Z","end":"2026-06-10T09:30:00.000Z"},
            {"title":"Nope","status":"cancelled","start":"2026-06-11T09:00:00.000Z"}]}"#).unwrap();
        let ev = parse_cal(&c);
        assert_eq!(ev.len(), 1);
        assert_eq!((ev[0].source, ev[0].title.as_str()), (CALCOM, "Intro call"));
    }

    /// Talks to the real services with fake credentials and checks the errors read well:
    /// `cargo test --release -- --ignored calsync_live --nocapture`
    #[test]
    #[ignore]
    fn calsync_live() {
        let e = cal_events("cal_live_0000000000000000").unwrap_err();
        println!("cal.com: {e}");
        assert!(e.contains("API key"), "{e}");
        let e = google_events(&Keys { google_id: "123-fake.apps.googleusercontent.com".into(), google_secret: "GOCSPX-fake".into(), google_refresh: "1//fake".into(), ..Default::default() }).unwrap_err();
        println!("google: {e}");
        assert!(e.contains("client") || e.contains("expired"), "{e}");
    }
}
