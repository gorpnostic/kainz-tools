//! Internet speed test against Cloudflare's public speed endpoints (speed.cloudflare.com, the same ones its own
//! test page uses): idle latency + jitter, download and upload over several parallel connections, and latency
//! while the line is loaded (bufferbloat). Everything runs on worker threads; the UI reads `Test::snapshot()`.
//!
//! Nothing about the user is sent: requests carry a generic user agent and no ids.

use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const HOST: &str = "https://speed.cloudflare.com";
/// bytes per download request (Cloudflare refuses more than ~50 MB)
const DOWN_CHUNK: u64 = 25_000_000;
/// bytes per upload request
const UP_CHUNK: u64 = 8_000_000;
const DOWN_STREAMS: usize = 6;
const UP_STREAMS: usize = 4;
/// how long each direction runs, and the slow-start part left out of the result
const RUN: f64 = 9.0;
const WARMUP: f64 = 1.5;
const IDLE_PINGS: usize = 20;
/// speed graph: one point every SAMPLE seconds
pub const SAMPLE: f64 = 0.1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Meta,
    Ping,
    Down,
    Up,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Default)]
pub struct Meta {
    /// the internet provider, "CABLE ONE, INC."
    pub isp: String,
    pub ip: String,
    /// where the test server is: city + airport code
    pub server_city: String,
    pub server_code: String,
}

/// What the test knows so far. Speeds are bits per second.
#[derive(Clone, Debug)]
pub struct Live {
    pub phase: Phase,
    /// seconds into the current phase
    pub phase_t: f64,
    pub error: String,
    pub meta: Option<Meta>,
    /// idle latency samples, ms
    pub pings: Vec<f32>,
    pub ping: Option<f32>,
    pub jitter: Option<f32>,
    /// speed right now (smoothed over ~0.6 s), for the gauge
    pub now_bps: f64,
    pub down: Option<f64>,
    pub up: Option<f64>,
    /// the speed graphs, Mbps every SAMPLE seconds
    pub down_curve: Vec<f32>,
    pub up_curve: Vec<f32>,
    /// latency samples while downloading / uploading, ms
    pub down_lat: Vec<f32>,
    pub up_lat: Vec<f32>,
    /// data the test moved (bytes)
    pub used: u64,
}

impl Live {
    pub fn blank() -> Live {
        Live { phase: Phase::Meta, phase_t: 0.0, error: String::new(), meta: None, pings: Vec::new(), ping: None, jitter: None, now_bps: 0.0, down: None, up: None, down_curve: Vec::new(), up_curve: Vec::new(), down_lat: Vec::new(), up_lat: Vec::new(), used: 0 }
    }
    pub fn running(&self) -> bool {
        matches!(self.phase, Phase::Meta | Phase::Ping | Phase::Down | Phase::Up)
    }
    pub fn down_loaded(&self) -> Option<f32> {
        median(&self.down_lat)
    }
    pub fn up_loaded(&self) -> Option<f32> {
        median(&self.up_lat)
    }
}

pub struct Test {
    live: Arc<Mutex<Live>>,
    cancel: Arc<AtomicBool>,
}

impl Test {
    pub fn start() -> Test {
        let live = Arc::new(Mutex::new(Live::blank()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (l2, c2) = (live.clone(), cancel.clone());
        thread::Builder::new()
            .name("speedtest".into())
            .spawn(move || {
                let r = run(&l2, &c2);
                let mut l = l2.lock().unwrap();
                l.now_bps = 0.0;
                l.phase_t = 0.0;
                match r {
                    _ if c2.load(Ordering::Relaxed) => l.phase = Phase::Cancelled,
                    Ok(()) => l.phase = Phase::Done,
                    Err(e) => {
                        l.phase = Phase::Failed;
                        l.error = e;
                    }
                }
            })
            .ok();
        Test { live, cancel }
    }
    pub fn snapshot(&self) -> Live {
        self.live.lock().unwrap().clone()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn agent(streams: usize) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(6)))
        .timeout_per_read(Some(Duration::from_secs(6)))
        .max_idle_connections_per_host(streams + 2)
        // a browser-like agent: /meta answers empty to unknown clients. Generic, nothing about the user
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) KainzTools/0.1")
        .http_status_as_error(true)
        .build()
        .into()
}

fn short(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(429) => "The test server is busy. Try again in a minute".into(),
        ureq::Error::StatusCode(c) => format!("The test server said {c}"),
        ureq::Error::Timeout(_) => "Timed out. Check your connection".into(),
        ureq::Error::HostNotFound | ureq::Error::Io(_) | ureq::Error::ConnectionFailed => "No connection to the test server".into(),
        e => e.to_string(),
    }
}

fn median(v: &[f32]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    let n = s.len();
    Some(if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 })
}

/// One latency sample: a zero-byte request on a warm connection, minus the time the server says it spent.
fn ping_once(a: &ureq::Agent) -> Result<f32, String> {
    ping_raw(a).map(|(ms, server)| (ms - server).max(ms * 0.1).max(0.5))
}

/// (round trip ms, server time ms)
fn ping_raw(a: &ureq::Agent) -> Result<(f32, f32), String> {
    let t = Instant::now();
    let mut r = a.get(format!("{HOST}/__down?bytes=0")).header("Accept-Encoding", "identity").call().map_err(short)?;
    let ms = t.elapsed().as_secs_f32() * 1000.0;
    // "cfSpeedEdge;dur=4, cfSpeedWorker;dur=26": the largest dur is the server's own time
    let server: f32 = r
        .headers()
        .get_all("server-timing")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(',').map(str::to_owned).collect::<Vec<_>>())
        .filter_map(|part| part.split(';').find_map(|kv| kv.trim().strip_prefix("dur=").and_then(|d| d.parse::<f32>().ok())))
        .fold(0.0, f32::max);
    let _ = r.body_mut().read_to_vec();
    Ok((ms, server))
}

fn meta(a: &ureq::Agent) -> Option<Meta> {
    let mut r = a.get(format!("{HOST}/meta")).header("Referer", "https://speed.cloudflare.com/").call().ok()?;
    let v: serde_json::Value = serde_json::from_str(&r.body_mut().read_to_string().ok()?).ok()?;
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let colo = &v["colo"];
    let (server_city, server_code) = if colo.is_object() {
        (colo["city"].as_str().unwrap_or("").to_string(), colo["iata"].as_str().unwrap_or("").to_string())
    } else {
        (String::new(), colo.as_str().unwrap_or("").to_string())
    };
    Some(Meta { isp: s("asOrganization"), ip: s("clientIp"), server_city, server_code })
}

fn run(live: &Arc<Mutex<Live>>, cancel: &Arc<AtomicBool>) -> Result<(), String> {
    let set = |f: &dyn Fn(&mut Live)| f(&mut live.lock().unwrap());
    let a = agent(1);
    // ---- who and where (also opens the connection the pings reuse)
    let m = meta(&a);
    set(&|l| l.meta = m.clone());
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }

    // ---- idle latency
    set(&|l| l.phase = Phase::Ping);
    // warm-up: TLS handshake, first request on the connection
    ping_once(&a)?;
    ping_once(&a)?;
    let mut pings = Vec::new();
    for _ in 0..IDLE_PINGS {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let ms = ping_once(&a)?;
        pings.push(ms);
        let (p, j) = (median(&pings), jitter(&pings));
        let snap = pings.clone();
        set(&|l| {
            l.pings = snap.clone();
            l.ping = p;
            l.jitter = j;
        });
    }

    // ---- download, then upload
    for down in [true, false] {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        set(&|l| {
            l.phase = if down { Phase::Down } else { Phase::Up };
            l.phase_t = 0.0;
            l.now_bps = 0.0;
        });
        let bps = transfer(live, cancel, down)?;
        set(&|l| {
            if down {
                l.down = bps;
            } else {
                l.up = bps;
            }
            l.now_bps = 0.0;
        });
    }
    Ok(())
}

/// Mean difference between neighbouring samples (how much the ping wobbles). A lone stall (a sample over
/// twice the median, usually the server, not the line) counts as twice the median, not as itself.
fn jitter(v: &[f32]) -> Option<f32> {
    let cap = median(v)? * 2.0;
    let c: Vec<f32> = v.iter().map(|x| x.min(cap)).collect();
    (c.len() >= 2).then(|| c.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (c.len() - 1) as f32)
}

/// Endless zeros for an upload body, counted as ureq reads them; errors out once `stop` is set.
struct Feed {
    left: u64,
    count: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl Read for Feed {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
        let n = (buf.len() as u64).min(self.left).min(64 * 1024) as usize;
        buf[..n].fill(0);
        self.left -= n as u64;
        self.count.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Saturate the line one way for RUN seconds; returns the steady speed after the warm-up.
fn transfer(live: &Arc<Mutex<Live>>, cancel: &Arc<AtomicBool>, down: bool) -> Result<Option<f64>, String> {
    let count = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let fails = Arc::new(AtomicU64::new(0));
    let last_err = Arc::new(Mutex::new(String::new()));
    let streams = if down { DOWN_STREAMS } else { UP_STREAMS };
    let a = agent(streams);
    let mut workers = Vec::new();
    for i in 0..streams {
        let (a, count, stop, fails, last_err) = (a.clone(), count.clone(), stop.clone(), fails.clone(), last_err.clone());
        workers.push(thread::spawn(move || {
            // stagger the starts a little so the connections don't all handshake at once
            thread::sleep(Duration::from_millis(40 * i as u64));
            let mut buf = vec![0u8; 64 * 1024];
            while !stop.load(Ordering::Relaxed) {
                let r = if down {
                    a.get(format!("{HOST}/__down?bytes={DOWN_CHUNK}")).header("Accept-Encoding", "identity").call().and_then(|mut res| {
                        let mut rd = res.body_mut().as_reader();
                        loop {
                            if stop.load(Ordering::Relaxed) {
                                break;
                            }
                            match rd.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    count.fetch_add(n as u64, Ordering::Relaxed);
                                }
                                Err(e) => return Err(ureq::Error::Io(e)),
                            }
                        }
                        Ok(())
                    })
                } else {
                    let feed = Feed { left: UP_CHUNK, count: count.clone(), stop: stop.clone() };
                    a.post(format!("{HOST}/__up"))
                        .header("Content-Type", "application/octet-stream")
                        .header("Content-Length", UP_CHUNK.to_string())
                        .send(ureq::SendBody::from_owned_reader(feed))
                        .map(|_| ())
                };
                if let Err(e) = r {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    fails.fetch_add(1, Ordering::Relaxed);
                    *last_err.lock().unwrap() = short(e);
                    thread::sleep(Duration::from_millis(300));
                }
            }
        }));
    }
    // latency under load, on its own connection
    let lat_a = agent(1);
    let (lat_stop, lat_live) = (stop.clone(), live.clone());
    let pinger = thread::spawn(move || {
        thread::sleep(Duration::from_millis(600));
        while !lat_stop.load(Ordering::Relaxed) {
            if let Ok(ms) = ping_once(&lat_a) {
                if lat_stop.load(Ordering::Relaxed) {
                    break;
                }
                let mut l = lat_live.lock().unwrap();
                if down {
                    l.down_lat.push(ms);
                } else {
                    l.up_lat.push(ms);
                }
            }
            thread::sleep(Duration::from_millis(250));
        }
    });

    let t0 = Instant::now();
    let mut hist: Vec<(f64, u64)> = vec![(0.0, 0)];
    let mut warm: Option<(f64, u64)> = None;
    let mut next = SAMPLE;
    let base_used = live.lock().unwrap().used;
    let result = loop {
        let t = t0.elapsed().as_secs_f64();
        if t < next {
            thread::sleep(Duration::from_secs_f64((next - t).min(SAMPLE)));
            continue;
        }
        next += SAMPLE;
        let b = count.load(Ordering::Relaxed);
        hist.push((t, b));
        if warm.is_none() && t >= WARMUP {
            warm = Some((t, b));
        }
        // the gauge: speed over the last ~0.6 s
        let back = hist.iter().rev().find(|(ht, _)| t - ht >= 0.6).copied().unwrap_or(hist[0]);
        let now_bps = (b - back.1) as f64 * 8.0 / (t - back.0).max(1e-3);
        let mbps = now_bps as f32 / 1e6;
        {
            let mut l = live.lock().unwrap();
            l.phase_t = t;
            l.now_bps = now_bps;
            l.used = base_used + b;
            if down {
                l.down_curve.push(mbps);
            } else {
                l.up_curve.push(mbps);
            }
        }
        if cancel.load(Ordering::Relaxed) {
            break Ok(None);
        }
        // nothing at all after a few seconds: the server can't be reached
        if b == 0 && t > 4.0 && fails.load(Ordering::Relaxed) > 0 {
            let e = last_err.lock().unwrap().clone();
            break Err(if e.is_empty() { "No connection to the test server".to_string() } else { e });
        }
        if t >= RUN {
            let (wt, wb) = warm.unwrap_or((0.0, 0));
            break Ok(Some((b - wb) as f64 * 8.0 / (t - wt).max(1e-3)));
        }
    };
    stop.store(true, Ordering::Relaxed);
    // don't wait for slow requests to finish: workers notice `stop` within one read / write
    drop(workers);
    drop(pinger);
    result
}

/// How well the connection suits everyday things, 1-5 dots each: browsing, gaming, streaming, video calls.
pub fn ratings(down_bps: f64, up_bps: f64, ping: f32, jitter: f32, loaded: f32) -> [u8; 4] {
    let d = down_bps / 1e6;
    let u = up_bps / 1e6;
    let steps = |v: f64, t: [f64; 4]| -> u8 { 1 + t.iter().filter(|&&x| v >= x).count() as u8 };
    // lower is better: count thresholds the value is under
    let under = |v: f32, t: [f32; 4]| -> u8 { 1 + t.iter().filter(|&&x| v <= x).count() as u8 };
    let browsing = steps(d, [3.0, 10.0, 25.0, 50.0]).min(under(ping, [300.0, 150.0, 80.0, 50.0]));
    let worst = loaded.max(ping);
    let gaming = under(ping, [150.0, 90.0, 60.0, 35.0]).min(under(jitter, [40.0, 20.0, 10.0, 5.0])).min(under(worst, [400.0, 200.0, 120.0, 70.0])).min(steps(d, [1.0, 3.0, 8.0, 15.0]));
    let streaming = steps(d, [3.0, 8.0, 15.0, 35.0]);
    let calls = steps(u, [0.5, 1.5, 3.0, 8.0]).min(steps(d, [1.0, 3.0, 5.0, 10.0])).min(under(ping, [300.0, 150.0, 90.0, 50.0])).min(under(jitter, [60.0, 30.0, 15.0, 8.0]));
    [browsing, gaming, streaming, calls]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_and_jitter() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(&[]), None);
        assert_eq!(jitter(&[10.0, 12.0, 9.0]), Some(2.5));
        // one 500 ms stall doesn't make a 30 ms line look jittery
        assert_eq!(jitter(&[30.0, 30.0, 500.0, 30.0]), Some(20.0));
        assert_eq!(jitter(&[10.0]), None);
    }

    #[test]
    fn ratings_scale() {
        // a fast, quiet line is great at everything
        assert_eq!(ratings(500e6, 50e6, 10.0, 1.0, 20.0), [5, 5, 5, 5]);
        // slow DSL with bufferbloat: streaming so-so, gaming poor
        let r = ratings(6e6, 0.8e6, 45.0, 6.0, 450.0);
        assert!(r[1] <= 1 && r[2] == 2 && r[3] == 2, "{r:?}");
    }

    /// Raw latency samples: `cargo test --release -- --ignored ping_live --nocapture`
    #[test]
    #[ignore]
    fn ping_live() {
        let a = agent(1);
        for _ in 0..25 {
            let (ms, s) = ping_raw(&a).unwrap();
            println!("rt {ms:6.1}  server {s:6.1}  net {:6.1}", ms - s);
        }
    }

    /// The real thing, against Cloudflare: ~20 s and a few hundred MB. `cargo test --release -- --ignored speed`
    #[test]
    #[ignore]
    fn speed_live() {
        let t = Test::start();
        loop {
            thread::sleep(Duration::from_millis(500));
            let l = t.snapshot();
            if !l.running() {
                let m = l.meta.clone().unwrap_or_default();
                println!(
                    "{:?} {} ping {:?} jitter {:?} down {:.1} up {:.1} loaded {:?}/{:?} used {} MB server {} {}",
                    l.phase,
                    l.error,
                    l.ping,
                    l.jitter,
                    l.down.unwrap_or(0.0) / 1e6,
                    l.up.unwrap_or(0.0) / 1e6,
                    l.down_loaded(),
                    l.up_loaded(),
                    l.used / 1_000_000,
                    m.server_city,
                    m.server_code
                );
                assert_eq!(l.phase, Phase::Done);
                break;
            }
        }
    }
}
