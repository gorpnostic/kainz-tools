//! Timers, alarms and calendar reminders ring from their own thread, so the sound plays on time even while the
//! window is minimised (a minimised window gets no paint, so the UI loop can't be the clock). The UI hands over
//! the next rings every frame (cheap when nothing changed). A timer plays its sound a couple of times; an alarm
//! loops until it's dismissed, snoozed or has rung for `ring_for`.

use super::sounds::{self, Mode};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// unix ms
    pub at: i64,
    /// unique per occurrence ("t3", "a2@1766300000000", "c5@..."), so each rings once
    pub key: String,
    /// sound id (sounds.rs)
    pub sound: String,
    /// loop until stopped (alarms, reminders) rather than play a couple of rounds (timers)
    pub alarm: bool,
    /// for the tray note: "Alarm" / "Reminder" and what it's for
    pub title: String,
    pub body: String,
}

struct S {
    rings: Vec<Ring>,
    volume: f32,
    ring_for_ms: i64,
    fired: Vec<String>,
    muted: bool,
    /// the alarm that's looping now and when it gives up
    looping: Option<(String, i64)>,
}

static ST: Mutex<S> = Mutex::new(S { rings: Vec::new(), volume: 0.8, ring_for_ms: 300_000, fired: Vec::new(), muted: false, looping: None });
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

/// Replace the list of coming rings. Cheap no-op when nothing changed.
pub fn set(mut rings: Vec<Ring>, volume: f32, ring_for_ms: i64) {
    rings.sort_by_key(|r| r.at);
    let mut g = ST.lock().unwrap();
    if g.rings != rings || (g.volume - volume).abs() > 1e-3 || g.ring_for_ms != ring_for_ms {
        g.rings = rings;
        g.volume = volume;
        g.ring_for_ms = ring_for_ms;
        CV.notify_all();
    }
}

/// Stop the looping alarm (dismiss / snooze). `key` = only if it's that one.
pub fn stop(key: Option<&str>) {
    let mut g = ST.lock().unwrap();
    let hit = match (&g.looping, key) {
        (Some(_), None) => true,
        (Some((k, _)), Some(want)) => k == want,
        _ => false,
    };
    if hit {
        g.looping = None;
        drop(g);
        sounds::stop();
        super::tray::set_ringing(false);
        CV.notify_all();
    }
}

/// The key of the alarm that's sounding now.
pub fn looping() -> Option<String> {
    ST.lock().unwrap().looping.as_ref().map(|(k, _)| k.clone())
}

fn run() {
    let mut g = ST.lock().unwrap();
    loop {
        let now = super::now_ms();
        // give up on an alarm nobody answered
        if let Some((_, until)) = &g.looping {
            if *until <= now {
                g.looping = None;
                drop(g);
                sounds::stop();
                super::tray::set_ringing(false);
                if let Some(f) = ON_FIRE.get() {
                    f();
                }
                g = ST.lock().unwrap();
                continue;
            }
        }
        let next = g.rings.iter().filter(|r| !g.fired.contains(&r.key)).min_by_key(|r| r.at).cloned();
        let wake_loop = g.looping.as_ref().map(|(_, u)| *u);
        match next {
            Some(r) if r.at <= now => {
                g.fired.push(r.key.clone());
                if g.fired.len() > 256 {
                    g.fired.remove(0);
                }
                if r.alarm {
                    g.looping = Some((r.key.clone(), now + g.ring_for_ms));
                }
                let (vol, muted) = (g.volume, g.muted);
                drop(g);
                if !muted {
                    sounds::play(&r.sound, vol, if r.alarm { Mode::Alarm } else { Mode::Timer });
                    super::flash();
                    if r.alarm {
                        super::tray::set_ringing(true);
                        super::tray::note(&r.title, &r.body);
                    }
                }
                if let Some(f) = ON_FIRE.get() {
                    f();
                }
                g = ST.lock().unwrap();
            }
            other => {
                let target = [other.map(|r| r.at), wake_loop].into_iter().flatten().min();
                let wait = target.map_or(60_000, |t| (t - now).clamp(1, 60_000));
                g = CV.wait_timeout(g, Duration::from_millis(wait as u64)).unwrap().0;
            }
        }
    }
}
