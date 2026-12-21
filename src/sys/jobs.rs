//! Background jobs for the Compressor and the hash tool: zip / unzip (zip crate), video to a target size and
//! image shrinking (FFmpeg), file hashes. Each runs on its own thread and reports through a shared `Job`.

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Outcome {
    pub outputs: Vec<PathBuf>,
    pub in_bytes: u64,
    pub out_bytes: u64,
    pub note: String,
    /// hash tool: MD5, SHA-1, SHA-256, SHA-512
    pub hashes: Option<[String; 4]>,
}

#[derive(Default)]
pub struct Job {
    pub title: String,
    /// 0..1000
    pub progress: AtomicU32,
    pub status: Mutex<String>,
    pub done: AtomicBool,
    pub cancel: AtomicBool,
    pub result: Mutex<Option<Result<Outcome, String>>>,
    pub started: f64,
}

impl Job {
    pub fn set(&self, frac: f32, status: &str) {
        self.progress.store((frac.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
        *self.status.lock().unwrap() = status.to_string();
    }
    pub fn frac(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / 1000.0
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

pub fn spawn(title: &str, f: impl FnOnce(&Job) -> Result<Outcome, String> + Send + 'static) -> Arc<Job> {
    let job = Arc::new(Job { title: title.into(), started: crate::sys::now_ms() as f64 / 1000.0, ..Default::default() });
    let j = job.clone();
    std::thread::Builder::new()
        .name("job".into())
        .spawn(move || {
            let r = f(&j);
            *j.result.lock().unwrap() = Some(r);
            j.done.store(true, Ordering::SeqCst);
        })
        .ok();
    job
}

// ---------------------------------------------------------------- zip

fn walk(dir: &Path, base: &Path, files: &mut Vec<(PathBuf, String, u64)>, dirs: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut any = false;
    for e in rd.flatten() {
        any = true;
        let p = e.path();
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() {
            walk(&p, base, files, dirs);
        } else {
            files.push((p.clone(), rel(&p, base), md.len()));
        }
    }
    if !any {
        dirs.push(format!("{}/", rel(dir, base)));
    }
}

fn rel(p: &Path, base: &Path) -> String {
    p.strip_prefix(base).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

/// Default output for a zip of `inputs`: next to the first one, named after it (or "Archive").
pub fn zip_target(inputs: &[PathBuf]) -> PathBuf {
    let first = &inputs[0];
    let dir = first.parent().unwrap_or(Path::new(".")).to_path_buf();
    let stem = if inputs.len() == 1 {
        if first.is_dir() {
            first.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or("Archive".into())
        } else {
            first.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("Archive".into())
        }
    } else {
        "Archive".into()
    };
    crate::sys::unique_path(&dir, &stem, "zip")
}

/// level: 0 = store, 1 = fast, 6 = normal, 9 = smallest
pub fn zip(inputs: Vec<PathBuf>, level: i64, out: PathBuf, job: &Job) -> Result<Outcome, String> {
    use zip::write::SimpleFileOptions;
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for inp in &inputs {
        let base = inp.parent().unwrap_or(Path::new("")).to_path_buf();
        if inp.is_dir() {
            walk(inp, &base, &mut files, &mut dirs);
        } else if let Ok(md) = std::fs::metadata(inp) {
            files.push((inp.clone(), rel(inp, &base), md.len()));
        }
    }
    let total: u64 = files.iter().map(|f| f.2).sum::<u64>().max(1);
    let f = std::fs::File::create(&out).map_err(|e| format!("Can't create {}: {e}", out.display()))?;
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
    let method = if level == 0 { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
    let base_opts = SimpleFileOptions::default().compression_method(method).compression_level(if level == 0 { None } else { Some(level) });
    for d in &dirs {
        z.add_directory(d.as_str(), base_opts).map_err(|e| e.to_string())?;
    }
    let mut done = 0u64;
    let mut buf = vec![0u8; 256 << 10];
    let res: Result<(), String> = (|| {
        for (path, name, size) in &files {
            let opts = base_opts.large_file(*size >= 0xFFFF_FFFF);
            z.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
            let mut src = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
            loop {
                if job.cancelled() {
                    return Err("Cancelled".into());
                }
                let n = src.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                z.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                done += n as u64;
                job.set(done as f32 / total as f32, name);
            }
        }
        Ok(())
    })();
    if let Err(e) = res {
        drop(z);
        let _ = std::fs::remove_file(&out);
        return Err(e);
    }
    z.finish().map_err(|e| e.to_string())?;
    let out_bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    Ok(Outcome { outputs: vec![out], in_bytes: total, out_bytes, note: format!("{} files", files.len()), hashes: None })
}

pub fn unzip(archive: PathBuf, job: &Job) -> Result<Outcome, String> {
    let f = std::fs::File::open(&archive).map_err(|e| e.to_string())?;
    let in_bytes = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut a = zip::ZipArchive::new(f).map_err(|e| format!("Not a zip I can read: {e}"))?;
    let dir = archive.parent().unwrap_or(Path::new(".")).to_path_buf();
    let stem = archive.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("Extracted".into());
    let mut dest = dir.join(&stem);
    let mut i = 2;
    while dest.exists() {
        dest = dir.join(format!("{stem} ({i})"));
        i += 1;
    }
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let n = a.len().max(1);
    let mut out_bytes = 0u64;
    for i in 0..a.len() {
        if job.cancelled() {
            return Err("Cancelled".into());
        }
        let mut e = a.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = e.enclosed_name() else { continue };
        let p = dest.join(rel);
        if e.is_dir() {
            let _ = std::fs::create_dir_all(&p);
        } else {
            if let Some(par) = p.parent() {
                let _ = std::fs::create_dir_all(par);
            }
            let mut o = std::fs::File::create(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            out_bytes += std::io::copy(&mut e, &mut o).map_err(|e| e.to_string())?;
        }
        job.set(i as f32 / n as f32, e.name());
    }
    Ok(Outcome { outputs: vec![dest], in_bytes, out_bytes, note: format!("{} entries", a.len()), hashes: None })
}

// ---------------------------------------------------------------- ffmpeg

fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

pub struct Probe {
    pub duration: f64,
    pub height: u32,
    pub has_audio: bool,
}

pub fn probe(p: &Path) -> Result<Probe, String> {
    let out = hidden(std::process::Command::new(crate::sys::ffprobe()).args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,height", "-of", "compact=p=0"]).arg(p))
        .output()
        .map_err(|_| "FFmpeg isn't installed (ffprobe not found)".to_string())?;
    let s = String::from_utf8_lossy(&out.stdout);
    let mut pr = Probe { duration: 0.0, height: 0, has_audio: false };
    for line in s.lines() {
        let kv: Vec<(&str, &str)> = line.split('|').filter_map(|x| x.split_once('=')).collect();
        let get = |k: &str| kv.iter().find(|(a, _)| *a == k).map(|(_, v)| *v);
        if let Some(d) = get("duration").and_then(|v| v.parse::<f64>().ok()) {
            pr.duration = d;
        }
        match get("codec_type") {
            Some("video") if pr.height == 0 => pr.height = get("height").and_then(|v| v.parse().ok()).unwrap_or(0),
            Some("audio") => pr.has_audio = true,
            _ => {}
        }
    }
    if pr.duration <= 0.0 {
        return Err(format!("Couldn't read the length of {}", p.file_name().unwrap_or_default().to_string_lossy()));
    }
    Ok(pr)
}

/// Run ffmpeg with `-progress pipe:1`; progress maps time into base..base+span.
fn run_ffmpeg(args: &[String], dur: f64, job: &Job, base: f32, span: f32, label: &str) -> Result<(), String> {
    let mut child = hidden(std::process::Command::new(crate::sys::ffmpeg()).args(["-hide_banner", "-nostats", "-progress", "pipe:1", "-y"]).args(args))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|_| "FFmpeg isn't installed (ffmpeg not found)".to_string())?;
    let err_thread = child.stderr.take().map(|mut se| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = se.read_to_string(&mut s);
            s
        })
    });
    let stdout = child.stdout.take().unwrap();
    for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
        if job.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cancelled".into());
        }
        if let Some(v) = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms=")) {
            if let Ok(us) = v.trim().parse::<f64>() {
                let f = (us / 1e6 / dur.max(0.01)) as f32;
                job.set(base + span * f.clamp(0.0, 1.0), label);
            }
        }
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    if !st.success() {
        let e = err_thread.and_then(|t| t.join().ok()).unwrap_or_default();
        return Err(ffmpeg_error(&e));
    }
    Ok(())
}

/// The most telling line of FFmpeg's stderr, without its "[codec @ 0x...]" prefix.
fn ffmpeg_error(e: &str) -> String {
    let clean = |l: &str| -> String {
        let l = l.trim();
        match (l.starts_with('['), l.find("] ")) {
            (true, Some(i)) => l[i + 2..].trim().to_string(),
            _ => l.to_string(),
        }
    };
    let lines: Vec<&str> = e.lines().filter(|l| !l.trim().is_empty()).collect();
    let key = ["No such file", "Invalid data", "failed", "Error", "error", "not found", "Unknown"];
    lines
        .iter()
        .find(|l| key.iter().any(|k| l.contains(k)))
        .or(lines.last())
        .map(|l| clean(l))
        .unwrap_or_else(|| "FFmpeg failed".into())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct VideoOpts {
    pub target_mb: f32,
    /// None = pick from the bitrate
    pub height: Option<u32>,
    pub gpu: bool,
}

pub fn video(input: PathBuf, mut o: VideoOpts, job: &Job) -> Result<Outcome, String> {
    job.set(0.0, "Reading the video");
    let pr = probe(&input)?;
    let in_bytes = std::fs::metadata(&input).map(|m| m.len()).unwrap_or(0);
    let target_bytes = o.target_mb as f64 * 1_000_000.0 * 0.96;
    let total_kbps = target_bytes * 8.0 / pr.duration / 1000.0;
    let audio_kbps = if !pr.has_audio { 0.0 } else if total_kbps < 600.0 { 64.0 } else { 96.0 };
    let mut v_kbps = (total_kbps - audio_kbps) * 0.98;
    if v_kbps < 90.0 {
        return Err(format!("{:.0} s is too long to fit in {} MB. Try a bigger size or trim it.", pr.duration, o.target_mb));
    }
    let auto_h = if v_kbps >= 4500.0 {
        1440
    } else if v_kbps >= 2200.0 {
        1080
    } else if v_kbps >= 1000.0 {
        720
    } else if v_kbps >= 500.0 {
        540
    } else {
        360
    };
    let h = o.height.unwrap_or(auto_h);
    let stem = input.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("video".into());
    let dir = input.parent().unwrap_or(Path::new(".")).to_path_buf();
    let out = crate::sys::unique_path(&dir, &format!("{stem}-{}MB", o.target_mb), "mp4");
    let scale = if pr.height > h { vec!["-vf".to_string(), format!("scale=-2:{h}:flags=lanczos")] } else { vec![] };
    let audio: Vec<String> = if pr.has_audio { ["-c:a", "aac", "-b:a"].iter().map(|s| s.to_string()).chain([format!("{audio_kbps:.0}k")]).collect() } else { vec!["-an".into()] };
    let inp = input.to_string_lossy().to_string();
    let outs = out.to_string_lossy().to_string();
    let mut attempt = 0;
    let mut gpu_note = "";
    loop {
        let vb = format!("{v_kbps:.0}k");
        if o.gpu {
            let mut a: Vec<String> = vec!["-i".into(), inp.clone()];
            a.extend(scale.clone());
            a.extend(
                ["-c:v", "h264_nvenc", "-preset", "p6", "-tune", "hq", "-rc", "vbr", "-multipass", "fullres", "-spatial-aq", "1", "-pix_fmt", "yuv420p", "-b:v", &vb, "-maxrate", &vb, "-bufsize", &format!("{:.0}k", v_kbps * 2.0)]
                    .iter()
                    .map(|s| s.to_string()),
            );
            a.extend(audio.clone());
            a.extend(["-movflags", "+faststart"].iter().map(|s| s.to_string()));
            a.push(outs.clone());
            if let Err(e) = run_ffmpeg(&a, pr.duration, job, 0.0, 1.0, "Encoding on the GPU") {
                if e == "Cancelled" {
                    return Err(e);
                }
                // no NVENC (other GPU, old driver, or every encoder session taken): do it on the CPU
                o.gpu = false;
                gpu_note = " \u{00B7} GPU busy, used CPU";
                job.set(0.0, "GPU encoder unavailable, using the CPU");
                continue;
            }
        } else {
            let log = std::env::temp_dir().join(format!("kainztools-2pass-{}", std::process::id()));
            let logs = log.to_string_lossy().to_string();
            let common = |pass: &str| -> Vec<String> {
                let mut a: Vec<String> = vec!["-i".into(), inp.clone()];
                a.extend(scale.clone());
                a.extend(["-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p", "-b:v", &vb, "-pass", pass, "-passlogfile", &logs].iter().map(|s| s.to_string()));
                a
            };
            let mut p1 = common("1");
            p1.extend(["-an", "-f", "null", "NUL"].iter().map(|s| s.to_string()));
            run_ffmpeg(&p1, pr.duration, job, 0.0, 0.4, "Pass 1 of 2")?;
            let mut p2 = common("2");
            p2.extend(audio.clone());
            p2.extend(["-movflags", "+faststart"].iter().map(|s| s.to_string()));
            p2.push(outs.clone());
            let r = run_ffmpeg(&p2, pr.duration, job, 0.4, 0.6, "Pass 2 of 2");
            for ext in ["-0.log", "-0.log.mbtree"] {
                let _ = std::fs::remove_file(format!("{logs}{ext}"));
            }
            r?;
        }
        let out_bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        // NVENC can overshoot a little: one retry at a lower rate
        if out_bytes as f64 > o.target_mb as f64 * 1_000_000.0 && attempt == 0 {
            attempt += 1;
            v_kbps *= o.target_mb as f64 * 1_000_000.0 * 0.95 / out_bytes as f64;
            job.set(0.0, "A bit too big, encoding again");
            continue;
        }
        let res = if pr.height > h { format!("{h}p") } else { format!("{}p", pr.height) };
        return Ok(Outcome { outputs: vec![out], in_bytes, out_bytes, note: format!("{res}, {:.0} kbps video{gpu_note}", v_kbps), hashes: None });
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ImageOpts {
    /// "jpg" | "webp" | "png"
    pub format: &'static str,
    pub quality: u32,
    pub max_side: Option<u32>,
}

pub fn images(inputs: Vec<PathBuf>, o: ImageOpts, job: &Job) -> Result<Outcome, String> {
    let mut outc = Outcome::default();
    let n = inputs.len().max(1) as f32;
    for (i, inp) in inputs.iter().enumerate() {
        if job.cancelled() {
            return Err("Cancelled".into());
        }
        let name = inp.file_name().unwrap_or_default().to_string_lossy().to_string();
        job.set(i as f32 / n, &name);
        let stem = inp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("image".into());
        let dir = inp.parent().unwrap_or(Path::new(".")).to_path_buf();
        let out = crate::sys::unique_path(&dir, &format!("{stem}-small"), o.format);
        let mut a: Vec<String> = vec!["-i".into(), inp.to_string_lossy().to_string()];
        if let Some(m) = o.max_side {
            a.extend(["-vf".into(), format!("scale=w='min(iw,{m})':h='min(ih,{m})':force_original_aspect_ratio=decrease:flags=lanczos")]);
        }
        match o.format {
            "jpg" => {
                let q = 2 + (100 - o.quality.min(100)) * 29 / 100;
                a.extend(["-q:v".into(), q.to_string(), "-pix_fmt".into(), "yuvj420p".into()]);
            }
            "webp" => a.extend(["-c:v".into(), "libwebp".into(), "-quality".into(), o.quality.to_string(), "-compression_level".into(), "6".into()]),
            _ => a.extend(["-compression_level".into(), "100".into(), "-pred".into(), "mixed".into()]),
        }
        a.extend(["-frames:v".into(), "1".into(), "-update".into(), "1".into(), out.to_string_lossy().to_string()]);
        run_ffmpeg(&a, 1.0, job, i as f32 / n, 0.0, &name)?;
        outc.in_bytes += std::fs::metadata(inp).map(|m| m.len()).unwrap_or(0);
        outc.out_bytes += std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        outc.outputs.push(out);
    }
    outc.note = format!("{} image{}", inputs.len(), if inputs.len() == 1 { "" } else { "s" });
    Ok(outc)
}

pub fn hash(path: PathBuf, job: &Job) -> Result<Outcome, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    job.set(0.0, &name);
    let h = crate::sys::hash_file(&path, &job.progress, &job.cancel)?;
    let in_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Ok(Outcome { outputs: vec![path], in_bytes, out_bytes: 0, note: name, hashes: Some(h) })
}

/// Real end-to-end runs (FFmpeg + disk). `KT_JOBTEST=<empty dir> cargo test --release -- --ignored jobs`
#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = PathBuf::from(std::env::var("KT_JOBTEST").expect("set KT_JOBTEST to a scratch dir"));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn ff(args: &[&str]) {
        let ok = std::process::Command::new(crate::sys::ffmpeg()).args(["-y", "-v", "error"]).args(args).status().unwrap().success();
        assert!(ok, "ffmpeg {args:?}");
    }

    #[test]
    #[ignore]
    fn jobs_zip_round_trip() {
        let d = dir().join("zipme");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.txt"), "hello ".repeat(20_000)).unwrap();
        std::fs::write(d.join("sub").join("b.bin"), (0..50_000u32).map(|i| (i * 7919 % 251) as u8).collect::<Vec<_>>()).unwrap();
        let job = Job::default();
        let out = zip_target(&[d.clone()]);
        let r = zip(vec![d.clone()], 6, out.clone(), &job).unwrap();
        println!("zip: {} -> {} bytes, {:?}", r.in_bytes, r.out_bytes, r.outputs);
        assert!(r.out_bytes > 0 && r.out_bytes < r.in_bytes);
        let u = unzip(out, &job).unwrap();
        println!("unzip: {:?}", u.outputs);
        let back = std::fs::read_to_string(u.outputs[0].join("zipme").join("a.txt")).or_else(|_| std::fs::read_to_string(u.outputs[0].join("a.txt"))).unwrap();
        assert_eq!(back.len(), 120_000);
    }

    #[test]
    #[ignore]
    fn jobs_video_and_images() {
        let d = dir();
        let src = d.join("clip.mp4");
        ff(&["-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60:duration=20", "-f", "lavfi", "-i", "sine=frequency=440:duration=20", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-c:a", "aac", "-shortest", src.to_str().unwrap()]);
        let in_mb = std::fs::metadata(&src).unwrap().len() as f64 / 1e6;
        for gpu in [true, false] {
            let job = Job::default();
            let t = std::time::Instant::now();
            let r = video(src.clone(), VideoOpts { target_mb: 4.0, height: None, gpu }, &job).unwrap();
            let mb = r.out_bytes as f64 / 1e6;
            println!("video gpu={gpu}: {in_mb:.1} MB -> {mb:.2} MB ({}) in {:.1}s", r.note, t.elapsed().as_secs_f32());
            assert!(mb <= 4.0 && mb > 2.0, "{mb}");
            std::fs::remove_file(&r.outputs[0]).ok();
        }
        let png = d.join("shot.png");
        ff(&["-f", "lavfi", "-i", "testsrc2=size=2560x1440", "-frames:v", "1", png.to_str().unwrap()]);
        for fmt in ["jpg", "webp", "png"] {
            let job = Job::default();
            let r = images(vec![png.clone()], ImageOpts { format: fmt, quality: 80, max_side: Some(1920) }, &job).unwrap();
            println!("image {fmt}: {} -> {} bytes {:?}", r.in_bytes, r.out_bytes, r.outputs);
            assert!(r.out_bytes > 0);
        }
        let job = Job::default();
        let h = hash(png, &job).unwrap().hashes.unwrap();
        println!("hash: md5 {} sha256 {}", h[0], h[2]);
        assert_eq!(h[0].len(), 32);
        assert_eq!(h[2].len(), 64);
    }
}
