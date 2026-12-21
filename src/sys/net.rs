//! Small blocking HTTP + Windows location helpers for the weather page. Always called from a worker thread.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(12)))
            // generic app name only: nothing about the user goes into requests
            .user_agent("KainzTools/0.1 (desktop weather)")
            .build()
            .into()
    })
}

pub fn get(url: &str) -> Result<String, String> {
    agent().get(url).call().map_err(short)?.body_mut().read_to_string().map_err(short)
}

fn short(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(c) => format!("Server said {c}"),
        ureq::Error::Timeout(_) => "Timed out. Check your connection".into(),
        ureq::Error::HostNotFound | ureq::Error::Io(_) | ureq::Error::ConnectionFailed => "No connection".into(),
        e => e.to_string(),
    }
}

/// Encode a query value (city names with spaces, accents).
pub fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Where this PC is, from Windows' location service (needs Settings > Privacy > Location on for desktop apps).
pub fn locate() -> Result<(f64, f64), String> {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
    let off = "Location is off for desktop apps (Windows Settings > Privacy > Location). Search a city instead";
    let status = Geolocator::RequestAccessAsync().and_then(|op| op.join()).map_err(|_| off.to_string())?;
    if status != GeolocationAccessStatus::Allowed {
        return Err(off.into());
    }
    let g = Geolocator::new().map_err(|e| e.message().to_string())?;
    let pos = g.GetGeopositionAsync().and_then(|op| op.join()).map_err(|_| "Windows couldn't find your location".to_string())?;
    let p = pos.Coordinate().and_then(|c| c.Point()).and_then(|p| p.Position()).map_err(|e| e.message().to_string())?;
    Ok((p.Latitude, p.Longitude))
}

/// Town name for a coordinate (OpenStreetMap Nominatim), or None.
pub fn place_name(lat: f64, lon: f64) -> Option<(String, String)> {
    let url = format!("https://nominatim.openstreetmap.org/reverse?format=jsonv2&zoom=10&accept-language=en&lat={lat:.3}&lon={lon:.3}");
    let v: serde_json::Value = serde_json::from_str(&get(&url).ok()?).ok()?;
    let a = &v["address"];
    let town = ["city", "town", "village", "municipality", "county"].iter().find_map(|k| a[*k].as_str())?;
    let region = [a["state"].as_str(), a["country"].as_str()].iter().flatten().cloned().collect::<Vec<_>>().join(", ");
    Some((town.to_string(), region))
}

/// A result slot filled by a worker thread.
pub type Slot<T> = Arc<Mutex<Option<Result<T, String>>>>;

pub fn spawn<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Slot<T> {
    let slot: Slot<T> = Arc::new(Mutex::new(None));
    let s2 = slot.clone();
    std::thread::Builder::new()
        .name("net".into())
        .spawn(move || {
            let r = f();
            *s2.lock().unwrap() = Some(r);
        })
        .ok();
    slot
}

/// The result if the worker finished (clears the slot).
pub fn take<T>(slot: &mut Option<Slot<T>>) -> Option<Result<T, String>> {
    let r = slot.as_ref()?.lock().unwrap().take();
    if r.is_some() {
        *slot = None;
    }
    r
}
