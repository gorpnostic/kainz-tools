//! Timer alarms on their own thread, so the chime plays on time even while the window is minimised (a minimised
//! window gets no paint, so the UI loop can't be the clock). The UI hands over the running timers' deadlines.

use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

struct S {
    deadlines: Vec<i64>,
    volume: f32,
    fired: Vec<i64>,
    muted: bool,
}

static ST: Mutex<S> = Mutex::new(S { deadlines: Vec::new(), volume: 0.8, fired: Vec::new(), muted: false });
static CV: Condvar = Condvar::new();
static STARTED: OnceLock<()> = OnceLock::new();
static ON_FIRE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn start(on_fire: Box<dyn Fn() + Send + Sync>, muted: bool) {
    let _ = ON_FIRE.set(on_fire);
    ST.lock().unwrap().muted = muted;
    STARTED.get_or_init(|| {
        std::thread::Builder::new().name("alarm".into()).spawn(run).ok();
    });
}

/// Replace the deadline list (unix ms). Cheap no-op when nothing changed.
pub fn set(mut deadlines: Vec<i64>, volume: f32) {
    deadlines.sort_unstable();
    let mut g = ST.lock().unwrap();
    if g.deadlines != deadlines || (g.volume - volume).abs() > 1e-3 {
        g.deadlines = deadlines;
        g.volume = volume;
        CV.notify_all();
    }
}

fn run() {
    let mut g = ST.lock().unwrap();
    loop {
        let now = super::now_ms();
        let next = g.deadlines.iter().copied().filter(|d| !g.fired.contains(d)).min();
        match next {
            Some(d) if d <= now => {
                g.fired.push(d);
                if g.fired.len() > 256 {
                    g.fired.remove(0);
                }
                let (vol, muted) = (g.volume, g.muted);
                drop(g);
                if !muted {
                    super::chime(vol, 2);
                    super::flash();
                }
                if let Some(f) = ON_FIRE.get() {
                    f();
                }
                g = ST.lock().unwrap();
            }
            Some(d) => {
                let wait = Duration::from_millis((d - now).clamp(1, 60_000) as u64);
                g = CV.wait_timeout(g, wait).unwrap().0;
            }
            None => {
                g = CV.wait_timeout(g, Duration::from_secs(60)).unwrap().0;
            }
        }
    }
}
