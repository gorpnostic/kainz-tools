//! "Check for updates": asks GitHub for the latest release of KainzTools, only when the user clicks.

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const REPO: &str = "gorpnostic/kainz-tools";

#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    Busy,
    /// up to date (latest tag)
    Current(String),
    /// newer tag + its release page
    Newer(String, String),
    Failed(String),
}

fn slot() -> &'static Mutex<Option<Check>> {
    static S: OnceLock<Mutex<Option<Check>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

pub fn state() -> Option<Check> {
    slot().lock().unwrap().clone()
}

pub fn check() {
    {
        let mut s = slot().lock().unwrap();
        if *s == Some(Check::Busy) {
            return;
        }
        *s = Some(Check::Busy);
    }
    std::thread::spawn(|| {
        let r = latest();
        *slot().lock().unwrap() = Some(r);
    });
}

fn latest() -> Check {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).http_status_as_error(false).user_agent("KainzTools").build().into();
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut r = match agent.get(&url).header("Accept", "application/vnd.github+json").call() {
        Ok(r) => r,
        Err(e) => return Check::Failed(format!("Couldn't reach GitHub ({e})")),
    };
    let code = r.status().as_u16();
    let v: serde_json::Value = r.body_mut().read_to_string().ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if code == 404 {
        return Check::Failed("No releases published yet".into());
    }
    if code != 200 {
        return Check::Failed(format!("GitHub answered {code}"));
    }
    let tag = v["tag_name"].as_str().unwrap_or("").to_string();
    let page = v["html_url"].as_str().unwrap_or("").to_string();
    if newer(&tag, env!("CARGO_PKG_VERSION")) {
        Check::Newer(tag, page)
    } else {
        Check::Current(tag)
    }
}

/// "v0.2.0" vs "0.1.0" -> true.
pub fn newer(tag: &str, mine: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> { s.trim_start_matches(['v', 'V']).split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect() };
    parse(tag) > parse(mine)
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert!(super::newer("v0.2.0", "0.1.0"));
        assert!(super::newer("1.0.0", "0.9.9"));
        assert!(!super::newer("v0.1.0", "0.1.0"));
        assert!(!super::newer("0.0.9", "0.1.0"));
        assert!(super::newer("v0.1.1", "0.1.0"));
    }
}
