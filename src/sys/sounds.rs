//! The sound library for timers, alarms and reminders. The built-in sounds are synthesized here (no audio files to
//! ship or license): each is one short "round" that's repeated for a timer and looped seamlessly for an alarm.
//! People can add their own files (wav, mp3, m4a, wma, flac): they're copied into `sounds\` in the data folder and
//! decoded with Media Foundation when they play. Playback is PlaySound from a WAV built in memory, so the volume is
//! baked into the samples and nothing else needs to stay alive.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::PCWSTR;

const SR: usize = 44100;

/// How a sound is played: once to try it, a couple of rounds for a timer, on a loop for an alarm.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Preview,
    Timer,
    Alarm,
}

pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    /// index into GROUPS
    pub group: usize,
    /// seconds from one round to the next
    period: f32,
    round: fn(&mut Buf, f32),
}

pub const GROUPS: [&str; 3] = ["Gentle", "Bright", "Loud"];
/// The sound used when nothing else is picked.
pub const DEFAULT: &str = "chime";

pub static BUILTIN: &[Builtin] = &[
    Builtin { id: "chime", name: "Chime", group: 0, period: 1.35, round: chime },
    Builtin { id: "bell", name: "Temple bell", group: 0, period: 2.6, round: temple_bell },
    Builtin { id: "marimba", name: "Marimba", group: 0, period: 1.7, round: marimba },
    Builtin { id: "kalimba", name: "Kalimba", group: 0, period: 2.0, round: kalimba },
    Builtin { id: "harp", name: "Harp", group: 0, period: 2.4, round: harp },
    Builtin { id: "musicbox", name: "Music box", group: 0, period: 2.6, round: music_box },
    Builtin { id: "sunrise", name: "Sunrise", group: 0, period: 4.0, round: sunrise },
    Builtin { id: "steeldrum", name: "Steel drum", group: 1, period: 1.6, round: steel_drum },
    Builtin { id: "doorbell", name: "Doorbell", group: 1, period: 2.2, round: doorbell },
    Builtin { id: "ping", name: "Ping", group: 1, period: 1.2, round: ping },
    Builtin { id: "crystal", name: "Crystal", group: 1, period: 1.9, round: crystal },
    Builtin { id: "pulse", name: "Soft pulse", group: 1, period: 1.1, round: pulse },
    Builtin { id: "digital", name: "Digital clock", group: 2, period: 1.0, round: digital },
    Builtin { id: "retro", name: "Retro", group: 2, period: 0.95, round: retro },
    Builtin { id: "alert", name: "Alert", group: 2, period: 0.8, round: alert },
    Builtin { id: "buzzer", name: "Buzzer", group: 2, period: 1.3, round: buzzer },
];

pub fn builtin(id: &str) -> Option<&'static Builtin> {
    BUILTIN.iter().find(|b| b.id == id)
}

/// Display name for a sound id ("" = the default).
pub fn name(id: &str) -> String {
    if let Some(b) = builtin(id) {
        return b.name.to_string();
    }
    if let Some(f) = id.strip_prefix("file:") {
        return Path::new(f).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| f.to_string());
    }
    builtin(DEFAULT).map(|b| b.name.to_string()).unwrap_or_default()
}

/// The id that actually plays: `own` if it's set and still exists, else `fallback`, else the default.
pub fn resolve(own: &str, fallback: &str) -> String {
    for id in [own, fallback] {
        if builtin(id).is_some() || id.strip_prefix("file:").is_some_and(|f| dir().join(f).is_file()) {
            return id.to_string();
        }
    }
    DEFAULT.to_string()
}

// ---------------------------------------------------------------- your own sounds

pub const EXTS: [&str; 7] = ["wav", "mp3", "m4a", "aac", "wma", "flac", "mp4"];

pub fn dir() -> PathBuf {
    super::data_dir().join("sounds")
}

/// (id, name) of every added sound, by name.
pub fn customs() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().and_then(|x| x.to_str()).is_some_and(|x| EXTS.contains(&x.to_ascii_lowercase().as_str())))
        .map(|e| {
            let f = e.file_name().to_string_lossy().to_string();
            let id = format!("file:{f}");
            (name(&id), id)
        })
        .map(|(n, id)| (id, n))
        .collect();
    v.sort_by_key(|a| a.1.to_lowercase());
    v
}

/// Copy a sound file into the library. Returns its id. The file must decode (so a broken one isn't kept).
pub fn import(src: &Path) -> Result<String, String> {
    let ext = src.extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase()).unwrap_or_default();
    if !EXTS.contains(&ext.as_str()) {
        return Err("That isn't a sound file KainzTools can play (wav, mp3, m4a, wma, flac)".into());
    }
    let size = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    if size > 40 << 20 {
        return Err("That file is over 40 MB. Pick a shorter clip".into());
    }
    decode(src, 2).map_err(|e| format!("Couldn't read that sound: {e}"))?;
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Sound".into());
    let stem: String = stem.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let mut target = d.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while target.exists() {
        if std::fs::read(&target).ok() == std::fs::read(src).ok() {
            return Ok(format!("file:{}", target.file_name().unwrap().to_string_lossy()));
        }
        target = d.join(format!("{stem} {n}.{ext}"));
        n += 1;
    }
    std::fs::copy(src, &target).map_err(|e| e.to_string())?;
    Ok(format!("file:{}", target.file_name().unwrap().to_string_lossy()))
}

pub fn remove(id: &str) {
    if let Some(f) = id.strip_prefix("file:") {
        if !f.contains(['\\', '/']) {
            let _ = std::fs::remove_file(dir().join(f));
        }
    }
}

// ---------------------------------------------------------------- playing

static BUF: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// what's playing: (id, mode, ends at in ms; i64::MAX on a loop)
static NOW: Mutex<Option<(String, Mode, i64)>> = Mutex::new(None);

/// Play a sound (async; replaces whatever is playing). Custom files are decoded first, so call this off the UI
/// thread for them (`play_bg`).
pub fn play(id: &str, volume: f32, mode: Mode) {
    let wav = match render(id, volume, mode) {
        Some(w) => w,
        None => match render(DEFAULT, volume, mode) {
            Some(w) => w,
            None => return,
        },
    };
    let secs = wav_secs(&wav);
    let mut g = BUF.lock().unwrap();
    stop_raw();
    *g = wav;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_LOOP, SND_MEMORY};
    let flags = if mode == Mode::Alarm { SND_MEMORY | SND_ASYNC | SND_LOOP } else { SND_MEMORY | SND_ASYNC };
    unsafe {
        let _ = PlaySoundW(PCWSTR(g.as_ptr() as *const u16), None, flags);
    }
    let end = if mode == Mode::Alarm { i64::MAX } else { super::now_ms() + (secs * 1000.0) as i64 };
    *NOW.lock().unwrap() = Some((id.to_string(), mode, end));
}

/// `play` on a worker thread (decoding a file can take a moment).
pub fn play_bg(id: &str, volume: f32, mode: Mode) {
    if builtin(id).is_some() {
        play(id, volume, mode);
        return;
    }
    *NOW.lock().unwrap() = Some((id.to_string(), mode, super::now_ms() + 60_000));
    let id = id.to_string();
    std::thread::spawn(move || play(&id, volume, mode));
}

pub fn stop() {
    let _g = BUF.lock().unwrap();
    stop_raw();
    *NOW.lock().unwrap() = None;
}

fn stop_raw() {
    use windows::Win32::Media::Audio::PlaySoundW;
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, Default::default());
    }
}

/// The sound playing right now, if any (id, mode).
pub fn playing() -> Option<(String, Mode)> {
    let g = NOW.lock().unwrap();
    g.as_ref().filter(|(_, _, end)| *end > super::now_ms()).map(|(id, m, _)| (id.clone(), *m))
}

fn wav_secs(w: &[u8]) -> f32 {
    if w.len() < 44 {
        return 0.0;
    }
    let ch = u16::from_le_bytes([w[22], w[23]]).max(1) as f32;
    let rate = u32::from_le_bytes([w[24], w[25], w[26], w[27]]).max(1) as f32;
    (w.len() - 44) as f32 / 2.0 / ch / rate
}

/// The WAV bytes for a sound at a volume, shaped for `mode`.
pub fn render(id: &str, volume: f32, mode: Mode) -> Option<Vec<u8>> {
    let vol = volume.clamp(0.0, 1.0);
    if let Some(b) = builtin(id) {
        let s = synth(b, mode);
        let data: Vec<i16> = s.iter().map(|v| ((v * vol * 1.15).tanh() * 30000.0) as i16).collect();
        return Some(wav(&data, 1, SR as u32));
    }
    let f = id.strip_prefix("file:")?;
    // a timer or a preview plays the file once (up to 2 min); an alarm loops it
    let (pcm, ch, rate) = decode(&dir().join(f), 120).ok()?;
    let data: Vec<i16> = pcm.iter().map(|s| (*s as f32 * vol) as i16).collect();
    Some(wav(&data, ch, rate))
}

/// The samples (mono, -1..1, peak ~0.85) of a built-in sound.
pub fn synth(b: &Builtin, mode: Mode) -> Vec<f32> {
    let p = (b.period * SR as f32) as usize;
    let tail = SR * 3;
    let out = match mode {
        Mode::Preview | Mode::Timer => {
            let rounds = if mode == Mode::Preview { 1 } else { (2.6 / b.period).ceil().max(2.0) as usize };
            let mut buf = Buf::new(p * rounds + tail, false);
            for r in 0..rounds {
                (b.round)(&mut buf, r as f32 * b.period);
            }
            buf.reverb(reverb_mix(b));
            buf.trim()
        }
        Mode::Alarm => {
            // whole rounds filling ~6 s; the tail wraps round to the start so the loop has no seam
            let rounds = (6.0 / b.period).ceil().max(1.0) as usize;
            let mut buf = Buf::new(p * rounds, true);
            for r in 0..rounds {
                (b.round)(&mut buf, r as f32 * b.period);
            }
            buf.reverb(reverb_mix(b));
            buf.s
        }
    };
    level(dc_block(out), [0.19, 0.22, 0.26][b.group.min(2)])
}

/// A gentle high-pass (~10 Hz) so no sound carries an offset.
fn dc_block(mut v: Vec<f32>) -> Vec<f32> {
    let (mut px, mut py) = (0f32, 0f32);
    for s in v.iter_mut() {
        let y = *s - px + 0.9986 * py;
        px = *s;
        py = y;
        *s = y;
    }
    v
}

fn reverb_mix(b: &Builtin) -> f32 {
    match b.group {
        0 => 0.22,
        1 => 0.16,
        _ => 0.06,
    }
}

/// Even out loudness: bring the RMS of the sounding part to `target` (louder for the Loud group), but never let a
/// peak past 0.95. Peak-normalising alone left a bell 11 dB quieter than a beep.
fn level(mut v: Vec<f32>, target: f32) -> Vec<f32> {
    let peak = v.iter().fold(0f32, |m, s| m.max(s.abs()));
    if peak < 1e-6 {
        return v;
    }
    let floor = peak * 0.01;
    let (sum, n) = v.iter().filter(|s| s.abs() > floor).fold((0f64, 0usize), |(a, n), s| (a + (*s as f64).powi(2), n + 1));
    let rms = (sum / n.max(1) as f64).sqrt() as f32;
    let k = (target / rms.max(1e-6)).min(0.95 / peak);
    v.iter_mut().for_each(|s| *s *= k);
    v
}

fn wav(data: &[i16], ch: u16, rate: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + data.len() * 2);
    let dl = (data.len() * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + dl).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * ch as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(ch * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&dl.to_le_bytes());
    for s in data {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------- decoding (Media Foundation)

/// Decode an audio file to 16-bit PCM (interleaved, at most 2 channels, at most `max_secs`).
pub fn decode(path: &Path, max_secs: u32) -> Result<(Vec<i16>, u16, u32), String> {
    use windows::core::HSTRING;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| e.message())?;
        let res = (|| -> windows::core::Result<(Vec<i16>, u16, u32)> {
            let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)?;
            let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            reader.SetStreamSelection(stream, true)?;
            let mt = MFCreateMediaType()?;
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            mt.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            mt.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            reader.SetCurrentMediaType(stream, None, &mt)?;
            let cur = reader.GetCurrentMediaType(stream)?;
            let ch = cur.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?.max(1);
            let rate = cur.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?.max(1);
            let keep = ch.min(2) as usize;
            let max = max_secs as usize * rate as usize * keep;
            let mut out: Vec<i16> = Vec::new();
            loop {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
                let Some(s) = sample else { continue };
                let buf = s.ConvertToContiguousBuffer()?;
                let mut p = std::ptr::null_mut();
                let mut len = 0u32;
                buf.Lock(&mut p, None, Some(&mut len))?;
                let frames = std::slice::from_raw_parts(p as *const i16, len as usize / 2);
                if keep == ch as usize {
                    out.extend_from_slice(frames);
                } else {
                    for f in frames.chunks_exact(ch as usize) {
                        out.extend_from_slice(&f[..keep]);
                    }
                }
                buf.Unlock()?;
                if out.len() >= max {
                    out.truncate(max);
                    break;
                }
            }
            Ok((out, keep as u16, rate))
        })();
        let _ = MFShutdown();
        let (pcm, ch, rate) = res.map_err(|e| e.message())?;
        if pcm.len() < rate as usize / 20 {
            return Err("no sound in it".into());
        }
        Ok((pcm, ch, rate))
    }
}

// ---------------------------------------------------------------- the synth

pub struct Buf {
    s: Vec<f32>,
    /// circular: writes past the end wrap round (alarm loops)
    wrap: bool,
}

impl Buf {
    fn new(len: usize, wrap: bool) -> Buf {
        Buf { s: vec![0.0; len.max(1)], wrap }
    }
    #[inline]
    fn add(&mut self, i: usize, v: f32) {
        let n = self.s.len();
        if i < n {
            self.s[i] += v;
        } else if self.wrap {
            self.s[i % n] += v;
        }
    }
    /// One voice: `f(t)` for `dur` seconds from `t0`, times `amp`.
    fn voice(&mut self, t0: f32, dur: f32, amp: f32, mut f: impl FnMut(f32) -> f32) {
        let start = (t0 * SR as f32) as usize;
        let n = (dur * SR as f32) as usize;
        for k in 0..n {
            let t = k as f32 / SR as f32;
            let v = f(t) * amp;
            self.add(start + k, v);
        }
    }
    /// Drop the silent tail (one-shot sounds).
    fn trim(mut self) -> Vec<f32> {
        let peak = self.s.iter().fold(0f32, |m, s| m.max(s.abs()));
        let floor = peak * 0.002;
        let end = self.s.iter().rposition(|s| s.abs() > floor).unwrap_or(0);
        self.s.truncate((end + SR / 20).min(self.s.len()));
        // 20 ms fade so the end never clicks
        let n = self.s.len();
        let fade = (SR / 50).min(n);
        for i in 0..fade {
            self.s[n - fade + i] *= 1.0 - i as f32 / fade as f32;
        }
        self.s
    }
    /// A small room: four combs and two allpasses (Schroeder), mixed in. On a loop the delays wrap too.
    fn reverb(&mut self, mix: f32) {
        if mix <= 0.0 {
            return;
        }
        let n = self.s.len();
        let dry = self.s.clone();
        let mut wet = vec![0f32; n];
        let wrap = self.wrap;
        // a loop needs two passes so the reverb tail from the end lands on the start
        let passes = if wrap { 2 } else { 1 };
        for (d, g) in [(1557usize, 0.80f32), (1617, 0.79), (1491, 0.81), (1422, 0.82)] {
            let mut line = vec![0f32; d];
            let mut lp = 0f32;
            for pass in 0..passes {
                for i in 0..n {
                    let j = i % d;
                    let out = line[j];
                    lp = out * 0.7 + lp * 0.3; // damping
                    line[j] = dry[i] + lp * g;
                    if pass == passes - 1 {
                        wet[i] += out * 0.25;
                    }
                }
            }
        }
        for (d, g) in [(225usize, 0.5f32), (556, 0.5)] {
            let mut line = vec![0f32; d];
            for pass in 0..passes {
                for i in 0..n {
                    let j = i % d;
                    let buf = line[j];
                    let x = wet[i];
                    let y = -x + buf;
                    line[j] = x + buf * g;
                    if pass == passes - 1 {
                        wet[i] = y;
                    }
                }
            }
        }
        for i in 0..n {
            self.s[i] = dry[i] * (1.0 - mix * 0.5) + wet[i] * mix;
        }
    }
}

/// Fast attack (`a` s) and exponential decay (`k` per second).
#[inline]
fn env(t: f32, a: f32, k: f32) -> f32 {
    (t / a).min(1.0) * (-t * k).exp()
}

/// note number -> Hz (A4 = 69)
fn hz(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}

fn sine(f: f32, t: f32) -> f32 {
    (TAU * f * t).sin()
}

/// A band-limited square from odd harmonics (under ~9 kHz).
fn square(f: f32, t: f32) -> f32 {
    let mut s = 0.0;
    let mut h = 1.0;
    while h * f < 9000.0 && h < 16.0 {
        s += sine(f * h, t) / h;
        h += 2.0;
    }
    s * 0.8
}

/// A band-limited saw.
fn saw(f: f32, t: f32) -> f32 {
    let mut s = 0.0;
    let mut h = 1.0;
    while h * f < 7000.0 && h < 40.0 {
        s += sine(f * h, t) / h;
        h += 1.0;
    }
    s * 0.55
}

// a soft bell arpeggio (E major, three bell partials each): the original timer chime
fn chime(b: &mut Buf, t0: f32) {
    for (i, f) in [659.25f32, 830.61, 987.77, 1318.5].iter().enumerate() {
        let f = *f;
        b.voice(t0 + i as f32 * 0.11, 2.0, 0.22, |t| {
            let e = (1.0 - (-t * 400.0).exp()) * (-t * 3.2).exp();
            let w = TAU * f * t;
            (w.sin() + 0.35 * (w * 2.01).sin() * (-t * 6.0).exp() + 0.12 * (w * 3.02).sin() * (-t * 9.0).exp()) * e
        });
    }
}

/// A struck bell: inharmonic partials (hum, prime, tierce, quint, nominal...), each with its own decay.
fn bell_note(b: &mut Buf, t0: f32, f: f32, amp: f32, len: f32) {
    let parts = [(0.5f32, 0.35f32, 0.9f32), (1.0, 1.0, 1.6), (1.19, 0.45, 2.2), (1.5, 0.35, 2.6), (2.0, 0.55, 3.0), (2.74, 0.25, 4.5), (3.0, 0.18, 5.0), (4.07, 0.12, 7.0)];
    b.voice(t0, len, amp, |t| {
        let mut s = 0.0;
        for (r, a, k) in parts {
            // a slow beat between two close partials makes it shimmer
            s += a * sine(f * r, t) * (-t * k).exp() * (1.0 + 0.08 * (TAU * 1.7 * t).sin());
        }
        s * (t / 0.002).min(1.0)
    });
}

fn temple_bell(b: &mut Buf, t0: f32) {
    bell_note(b, t0, hz(57.0), 0.5, 2.6);
    bell_note(b, t0 + 1.0, hz(64.0), 0.32, 2.4);
}

/// Wooden bar: fundamental + the 4x and 10x modes that die fast.
fn mallet(b: &mut Buf, t0: f32, f: f32, amp: f32) {
    b.voice(t0, 1.4, amp, |t| {
        let s = sine(f, t) * env(t, 0.003, 4.5) + 0.35 * sine(f * 3.93, t) * env(t, 0.001, 18.0) + 0.12 * sine(f * 9.9, t) * env(t, 0.0005, 45.0);
        // the strike
        s + 0.25 * sine(f * 6.2, t) * (-t * 160.0).exp()
    });
}

fn marimba(b: &mut Buf, t0: f32) {
    for (i, n) in [72.0, 76.0, 79.0, 84.0, 79.0, 88.0].iter().enumerate() {
        mallet(b, t0 + i as f32 * 0.13, hz(*n), if i == 5 { 0.42 } else { 0.32 });
    }
}

/// Thumb piano tine: a clean fundamental with a short bright partial.
fn tine(b: &mut Buf, t0: f32, f: f32, amp: f32) {
    b.voice(t0, 1.8, amp, |t| {
        sine(f, t) * env(t, 0.002, 2.6) + 0.3 * sine(f * 5.4, t) * env(t, 0.001, 25.0) + 0.15 * sine(f * 2.0, t) * env(t, 0.002, 6.0)
    });
}

fn kalimba(b: &mut Buf, t0: f32) {
    let notes = [(74.0, 0.0), (78.0, 0.17), (81.0, 0.34), (78.0, 0.51), (83.0, 0.68), (81.0, 0.85)];
    for (n, at) in notes {
        tine(b, t0 + at, hz(n), 0.32);
    }
}

/// A plucked string (Karplus-Strong), written straight into the buffer.
fn pluck(b: &mut Buf, t0: f32, f: f32, amp: f32, len: f32) {
    let n = (SR as f32 / f).round().max(2.0) as usize;
    // noise from a fixed seed so every render is identical
    let mut seed = (f * 1000.0) as u32 | 1;
    let mut line: Vec<f32> = (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
        })
        .collect();
    // no DC: the averaging loop keeps an offset alive for the whole note
    let mean = line.iter().sum::<f32>() / n as f32;
    line.iter_mut().for_each(|v| *v -= mean);
    // soften the excitation (a finger, not a pick)
    for _ in 0..3 {
        let first = line[0];
        for i in 0..n - 1 {
            line[i] = 0.5 * (line[i] + line[i + 1]);
        }
        line[n - 1] = 0.5 * (line[n - 1] + first);
    }
    let start = (t0 * SR as f32) as usize;
    let total = (len * SR as f32) as usize;
    let mut idx = 0;
    for k in 0..total {
        let cur = line[idx];
        let next = line[(idx + 1) % n];
        line[idx] = 0.4985 * (cur + next);
        idx = (idx + 1) % n;
        let fade = if k + 400 > total { (total - k) as f32 / 400.0 } else { 1.0 };
        b.add(start + k, cur * amp * fade);
    }
}

fn harp(b: &mut Buf, t0: f32) {
    // a C major 9 sweep up two octaves
    let notes = [60.0, 64.0, 67.0, 71.0, 74.0, 76.0, 79.0, 83.0, 86.0, 88.0];
    for (i, n) in notes.iter().enumerate() {
        pluck(b, t0 + i as f32 * 0.07, hz(*n), 0.42, 2.2);
    }
}

fn music_box(b: &mut Buf, t0: f32) {
    let notes = [(88.0, 0.0), (91.0, 0.22), (95.0, 0.44), (93.0, 0.66), (91.0, 0.88), (88.0, 1.1), (86.0, 1.32), (88.0, 1.54)];
    for (n, at) in notes {
        let f = hz(n);
        b.voice(t0 + at, 1.6, 0.22, move |t| sine(f, t) * env(t, 0.001, 3.2) + 0.25 * sine(f * 3.0, t) * env(t, 0.001, 9.0) + 0.1 * sine(f * 4.2, t) * env(t, 0.001, 20.0));
    }
}

/// A warm swell: a major chord of soft saws that grows, with a bell on top. The gentle wake-up.
fn sunrise(b: &mut Buf, t0: f32) {
    for (i, n) in [57.0, 64.0, 69.0, 73.0, 76.0].iter().enumerate() {
        let f = hz(*n);
        b.voice(t0, 4.0, 0.12, move |t| {
            let swell = if t < 2.4 { (t / 2.4).powf(1.6) } else { 1.0 - ((t - 2.4) / 1.6).min(1.0) };
            let det = 1.0 + 0.002 * (i as f32 - 2.0);
            (sine(f * det, t) + 0.3 * sine(f * 2.0 * det, t) + 0.12 * saw(f, t)) * swell
        });
    }
    bell_note(b, t0 + 2.3, hz(81.0), 0.16, 1.7);
}

/// FM: a carrier with a modulator at `ratio`, the index falling away (steel pan, glass).
fn fm(b: &mut Buf, t0: f32, f: f32, ratio: f32, index: f32, amp: f32, decay: f32, len: f32) {
    b.voice(t0, len, amp, move |t| {
        let i = index * (-t * decay * 1.6).exp();
        (TAU * f * t + i * sine(f * ratio, t)).sin() * env(t, 0.002, decay)
    });
}

fn steel_drum(b: &mut Buf, t0: f32) {
    for (n, at) in [(74.0, 0.0), (79.0, 0.15), (83.0, 0.3), (81.0, 0.6), (79.0, 0.75)] {
        fm(b, t0 + at, hz(n), 2.0, 2.2, 0.32, 3.5, 1.0);
        fm(b, t0 + at, hz(n) * 1.003, 3.0, 0.8, 0.08, 6.0, 0.6);
    }
}

fn doorbell(b: &mut Buf, t0: f32) {
    bell_note(b, t0, hz(76.0), 0.32, 1.6);
    bell_note(b, t0 + 0.55, hz(72.0), 0.36, 1.8);
}

fn ping(b: &mut Buf, t0: f32) {
    fm(b, t0, hz(93.0), 3.5, 1.4, 0.45, 3.0, 1.2);
    fm(b, t0, hz(81.0), 1.0, 0.3, 0.2, 2.2, 1.2);
}

fn crystal(b: &mut Buf, t0: f32) {
    for (i, n) in [96.0, 91.0, 100.0, 95.0, 103.0].iter().enumerate() {
        fm(b, t0 + i as f32 * 0.09, hz(*n), 1.41, 1.6, 0.22, 4.0, 1.2);
    }
}

fn pulse(b: &mut Buf, t0: f32) {
    for at in [0.0, 0.22] {
        b.voice(t0 + at, 0.18, 0.5, |t| {
            let e = (t / 0.015).min(1.0) * ((0.18 - t) / 0.06).clamp(0.0, 1.0);
            (sine(880.0, t) + 0.2 * sine(1760.0, t)) * e
        });
    }
}

fn beep(b: &mut Buf, t0: f32, f: f32, dur: f32, amp: f32, wave: fn(f32, f32) -> f32) {
    b.voice(t0, dur, amp, move |t| {
        let e = (t / 0.004).min(1.0) * ((dur - t) / 0.006).clamp(0.0, 1.0);
        wave(f, t) * e
    });
}

fn digital(b: &mut Buf, t0: f32) {
    for k in 0..4 {
        beep(b, t0 + k as f32 * 0.12, 1760.0, 0.07, 0.4, square);
    }
}

fn retro(b: &mut Buf, t0: f32) {
    for (i, n) in [72.0, 76.0, 79.0, 84.0, 79.0, 84.0].iter().enumerate() {
        beep(b, t0 + i as f32 * 0.075, hz(*n), 0.07, 0.35, square);
    }
}

fn alert(b: &mut Buf, t0: f32) {
    for (i, f) in [988.0, 784.0, 988.0, 784.0].iter().enumerate() {
        beep(b, t0 + i as f32 * 0.18, *f, 0.16, 0.4, |f, t| square(f, t) * 0.6 + sine(f, t) * 0.4);
    }
}

fn buzzer(b: &mut Buf, t0: f32) {
    for at in [0.0, 0.5] {
        beep(b, t0 + at, 146.8, 0.4, 0.5, |f, t| saw(f, t) + 0.5 * saw(f * 1.006, t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_renders() {
        for b in BUILTIN {
            for mode in [Mode::Preview, Mode::Timer, Mode::Alarm] {
                let s = synth(b, mode);
                assert!(s.len() > SR / 4, "{} {mode:?} too short", b.id);
                assert!(s.iter().all(|v| v.is_finite()), "{} {mode:?} has NaN", b.id);
                let peak = s.iter().fold(0f32, |m, v| m.max(v.abs()));
                assert!((0.2..=0.96).contains(&peak), "{} {mode:?} peak {peak}", b.id);
            }
            // the loop's tail wraps onto its start, so the end runs smoothly into it (no hard cut before the seam)
            let s = synth(b, Mode::Alarm);
            let n = s.len();
            let step = (s[n - 1] - s[n - 2]).abs();
            assert!(step < 0.15, "{} loop ends with a jump of {step}", b.id);
        }
    }

    #[test]
    fn names_and_fallbacks() {
        assert_eq!(name(""), "Chime");
        assert_eq!(name("file:Rooster crow.mp3"), "Rooster crow");
        assert_eq!(resolve("file:does-not-exist.mp3", "harp"), "harp");
        assert_eq!(resolve("", ""), DEFAULT);
        assert!(render("bell", 0.5, Mode::Preview).unwrap().starts_with(b"RIFF"));
    }

    /// Writes every built-in sound to KT_SOUNDS_OUT (one WAV per sound) so they can be listened to.
    #[test]
    #[ignore]
    fn dump_wavs() {
        let out = std::env::var("KT_SOUNDS_OUT").expect("KT_SOUNDS_OUT");
        std::fs::create_dir_all(&out).unwrap();
        for b in BUILTIN {
            std::fs::write(format!("{out}/{}.wav", b.id), render(b.id, 1.0, Mode::Timer).unwrap()).unwrap();
            std::fs::write(format!("{out}/{}-loop.wav", b.id), render(b.id, 1.0, Mode::Alarm).unwrap()).unwrap();
        }
    }

    /// Decodes KT_DECODE_IN with Media Foundation.
    #[test]
    #[ignore]
    fn decode_live() {
        let f = std::env::var("KT_DECODE_IN").expect("KT_DECODE_IN");
        let (pcm, ch, rate) = decode(Path::new(&f), 10).unwrap();
        eprintln!("{} samples, {ch} ch, {rate} Hz", pcm.len());
        assert!(pcm.len() > 1000);
    }
}
