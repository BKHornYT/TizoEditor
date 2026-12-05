//! Everything that is done to files, all through ffmpeg. Pictures are edited by the page itself; ffmpeg only opens the
//! ones the page cannot read.
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        OnceLock,
    },
    thread,
};

const HIDDEN: u32 = 0x0800_0000; // no console window
pub const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "avif", "ico", "jfif"];
pub const VIDEOS: &[&str] = &["mp4", "mkv", "mov", "webm", "avi", "wmv", "m4v", "flv", "ts", "mts", "m2ts", "mpg", "mpeg", "3gp"];
pub const SOUNDS: &[&str] = &["mp3", "wav", "m4a", "flac", "ogg", "opus", "aac", "wma"];

pub fn ffmpeg() -> &'static PathBuf {
    static AT: OnceLock<PathBuf> = OnceLock::new();
    AT.get_or_init(|| {
        let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("ffmpeg.exe")));
        std::env::var_os("TIZOEDITOR_FFMPEG")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| beside.filter(|p| p.exists()))
            .unwrap_or_else(|| PathBuf::from("ffmpeg.exe"))
    })
}

pub fn command() -> Command {
    let mut c = Command::new(ffmpeg());
    c.args(["-hide_banner", "-nostdin"]).creation_flags(HIDDEN);
    c
}

pub fn data() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("TizoEditor")
}

pub fn temp() -> PathBuf {
    let dir = data().join("temp");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Info {
    pub duration: f64,
    /// as it is shown: a phone video's turn is already counted
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    /// sound tracks (game recordings often have two: game and microphone)
    pub audio: u32,
    pub audio_codec: String,
}

fn clock(text: &str) -> Option<f64> {
    text.split(':').try_fold(0.0, |n, p| p.parse::<f64>().ok().map(|v| n * 60.0 + v))
}

pub fn probe(path: &Path) -> Result<Info, String> {
    let out = command().arg("-i").arg(path).output().map_err(|e| format!("ffmpeg did not start: {e}"))?;
    let text = String::from_utf8_lossy(&out.stderr);
    // a cover picture inside a music file is not a video
    let video = text.lines().find(|l| l.contains("Stream #") && l.contains("Video:") && !l.contains("attached pic"));
    let mut info = Info::default();
    let sounds: Vec<&str> = text.lines().filter(|l| l.contains("Stream #") && l.contains("Audio:")).collect();
    info.audio = sounds.len() as u32;
    if let Some(s) = sounds.first() {
        info.audio_codec = Regex::new(r"Audio: (\w+)").unwrap().captures(s).map(|c| c[1].to_string()).unwrap_or_default();
    }
    if let Some(video) = video {
        let size = Regex::new(r",\s*(\d{1,5})x(\d{1,5})").unwrap().captures(video).ok_or("The picture size could not be read")?;
        info.width = size[1].parse().unwrap_or(0);
        info.height = size[2].parse().unwrap_or(0);
        let turned = Regex::new(r"rotation of (-?[\d.]+)").unwrap().captures(&text).and_then(|c| c[1].parse::<f64>().ok());
        if turned.is_some_and(|t| (t.round() as i32).rem_euclid(180) == 90) {
            std::mem::swap(&mut info.width, &mut info.height);
        }
        info.fps = Regex::new(r"([\d.]+) fps").unwrap().captures(video).and_then(|c| c[1].parse().ok()).filter(|&f: &f64| f > 0.0 && f < 1000.0).unwrap_or(30.0);
        info.codec = Regex::new(r"Video: (\w+)").unwrap().captures(video).map(|c| c[1].to_string()).unwrap_or_default();
    } else if info.audio == 0 {
        return Err("That is not a video, picture or sound file".into());
    }
    info.duration = Regex::new(r"Duration: (\d+:\d+:[\d.]+)").unwrap().captures(&text).and_then(|c| clock(&c[1])).unwrap_or(0.0);
    if info.duration <= 0.0 {
        // some recordings do not say how long they are: count it
        let out = command().arg("-i").arg(path).args(["-c", "copy", "-f", "null", "-"]).output().map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stderr);
        info.duration = Regex::new(r"time=(\d+:\d+:[\d.]+)").unwrap().captures_iter(&text).last().and_then(|c| clock(&c[1])).unwrap_or(0.0);
    }
    Ok(info)
}

/// One small picture of the video at a moment, for the timeline.
pub fn thumb(path: &Path, at: f64) -> Result<Vec<u8>, String> {
    let out = command()
        .args(["-v", "error", "-skip_frame", "nokey", "-ss", &format!("{at:.3}"), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=-2:64", "-q:v", "6", "-f", "image2pipe", "-c:v", "mjpeg", "-"])
        .output()
        .map_err(|e| e.to_string())?;
    if out.stdout.is_empty() {
        return Err("no picture there".into());
    }
    Ok(out.stdout)
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Job {
    #[serde(skip)]
    pub source: PathBuf,
    /// the kept parts, in seconds of the source, in order
    pub segments: Vec<(f64, f64)>,
    /// "instant" (no re-encoding) | "exact" | "size" | "gif" | "audio"
    pub mode: String,
    pub rotate: u32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// x, y, width, height in pixels of the turned picture
    pub crop: Option<[u32; 4]>,
    /// largest height of the result, 0 keeps it
    pub height: u32,
    pub speed: f64,
    pub mute: bool,
    pub volume: f64,
    #[serde(rename = "targetMB")]
    pub target_mb: f64,
    /// "high" | "medium" | "small"
    pub quality: String,
}

impl Default for Job {
    fn default() -> Self {
        Job { source: PathBuf::new(), segments: vec![], mode: "exact".into(), rotate: 0, flip_h: false, flip_v: false, crop: None, height: 0, speed: 1.0, mute: false, volume: 1.0, target_mb: 10.0, quality: "high".into() }
    }
}

#[derive(Default)]
pub struct Watch {
    /// per cent
    pub done: AtomicU32,
    pub stop: AtomicBool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Made {
    pub bytes: u64,
    pub seconds: f64,
    pub note: String,
}

/// Runs one ffmpeg, moving the bar from `from` to `to` per cent while it works through `length` seconds of result.
fn run(mut c: Command, length: f64, from: f64, to: f64, watch: &Watch) -> Result<(), String> {
    if watch.stop.load(Ordering::Relaxed) {
        return Err("stopped".into());
    }
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg did not start: {e}"))?;
    let mut err = child.stderr.take().ok_or("no error pipe")?;
    let errors = thread::spawn(move || {
        let mut all = Vec::new();
        let _ = err.read_to_end(&mut all);
        let text = String::from_utf8_lossy(&all);
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        lines[lines.len().saturating_sub(3)..].join("\n")
    });
    let out = child.stdout.take().ok_or("no progress pipe")?;
    for line in BufReader::new(out).lines().map_while(Result::ok) {
        if watch.stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            break;
        }
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) {
            let part = (us / 1e6 / length.max(0.01)).clamp(0.0, 1.0);
            watch.done.fetch_max((from + (to - from) * part).min(99.0) as u32, Ordering::Relaxed);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let said = errors.join().unwrap_or_default();
    if watch.stop.load(Ordering::Relaxed) {
        return Err("stopped".into());
    }
    if !status.success() {
        return Err(format!("ffmpeg could not do it:\n{said}"));
    }
    Ok(())
}

fn writing() -> Command {
    let mut c = command();
    c.args(["-v", "error", "-progress", "pipe:1", "-nostats", "-y"]);
    c
}

/// Does this PC's graphics card encode H.264? Asked once.
pub fn card() -> bool {
    static YES: OnceLock<bool> = OnceLock::new();
    *YES.get_or_init(|| {
        if std::env::var_os("TIZOEDITOR_CPU").is_some() {
            return false;
        }
        command().args(["-v", "error", "-f", "lavfi", "-i", "color=s=640x360:d=0.2", "-c:v", "h264_nvenc", "-f", "null", "-"]).output().is_ok_and(|o| o.status.success())
    })
}

fn length(job: &Job) -> f64 {
    job.segments.iter().map(|(a, b)| b - a).sum::<f64>() / job.speed
}

fn tidy_job(job: &mut Job, info: &Info) -> Result<(), String> {
    if !job.speed.is_finite() || job.speed <= 0.0 {
        job.speed = 1.0;
    }
    job.speed = job.speed.clamp(0.25, 8.0);
    job.volume = if job.volume.is_finite() { job.volume.clamp(0.0, 4.0) } else { 1.0 };
    job.rotate %= 360;
    if job.segments.is_empty() {
        job.segments.push((0.0, info.duration));
    }
    for s in &mut job.segments {
        s.0 = s.0.max(0.0);
        if info.duration > 0.0 {
            s.1 = s.1.min(info.duration);
        }
    }
    job.segments.retain(|(a, b)| a.is_finite() && b.is_finite() && b - a > 0.02);
    if job.segments.is_empty() {
        return Err("Nothing is left to save: keep at least one part".into());
    }
    Ok(())
}

/// The filters that join the kept parts and change the picture. Returns (graph, video label, audio label).
fn graph(job: &Job, info: &Info, video: bool, audio: bool, extra: &str) -> (String, String, String) {
    let n = job.segments.len();
    let mut g = String::new();
    let tracks = info.audio.max(1);
    for i in 0..n {
        if video {
            g += &format!("[{i}:v:0]setpts=PTS-STARTPTS,format=yuv420p[v{i}];");
        }
        if audio {
            if tracks > 1 {
                for t in 0..tracks {
                    g += &format!("[{i}:a:{t}]");
                }
                g += &format!("amix=inputs={tracks}:normalize=0,asetpts=PTS-STARTPTS[a{i}];");
            } else {
                g += &format!("[{i}:a:0]asetpts=PTS-STARTPTS[a{i}];");
            }
        }
    }
    for i in 0..n {
        if video {
            g += &format!("[v{i}]");
        }
        if audio {
            g += &format!("[a{i}]");
        }
    }
    g += &format!("concat=n={n}:v={}:a={}", video as u8, audio as u8);
    if video {
        g += "[vj]";
    }
    if audio {
        g += "[aj]";
    }
    if video {
        let mut f: Vec<String> = vec![];
        match job.rotate {
            90 => f.push("transpose=1".into()),
            180 => f.push("hflip,vflip".into()),
            270 => f.push("transpose=2".into()),
            _ => {}
        }
        if job.flip_h {
            f.push("hflip".into());
        }
        if job.flip_v {
            f.push("vflip".into());
        }
        let (mut w, mut h) = if job.rotate % 180 == 90 { (info.height, info.width) } else { (info.width, info.height) };
        if let Some([x, y, cw, ch]) = job.crop {
            let x = x.min(w.saturating_sub(2));
            let y = y.min(h.saturating_sub(2));
            let cw = (cw.min(w - x) & !1).max(2);
            let ch = (ch.min(h - y) & !1).max(2);
            f.push(format!("crop={cw}:{ch}:{x}:{y}:exact=1"));
            (w, h) = (cw, ch);
        }
        if (job.speed - 1.0).abs() > 0.001 {
            f.push(format!("setpts=PTS/{}", job.speed));
            // keep the frame rate sensible when speeding up
            f.push(format!("fps={:.3}", info.fps.min(60.0)));
        }
        if job.height > 0 && h > job.height {
            f.push(format!("scale=-2:{}:flags=lanczos", job.height & !1));
        } else if w % 2 != 0 || h % 2 != 0 {
            f.push("crop=trunc(iw/2)*2:trunc(ih/2)*2".into());
        }
        if !extra.is_empty() {
            f.push(extra.into());
        }
        if f.is_empty() {
            f.push("null".into());
        }
        g += &format!(";[vj]{}[vo]", f.join(","));
    }
    if audio {
        let mut f: Vec<String> = vec![];
        let mut s = job.speed;
        // one tempo step reaches from half to double
        while s > 2.0 {
            f.push("atempo=2.0".into());
            s /= 2.0;
        }
        while s < 0.5 {
            f.push("atempo=0.5".into());
            s *= 2.0;
        }
        if (s - 1.0).abs() > 0.001 {
            f.push(format!("atempo={s}"));
        }
        if (job.volume - 1.0).abs() > 0.001 {
            f.push(format!("volume={}", job.volume));
        }
        if f.is_empty() {
            f.push("anull".into());
        }
        g += &format!(";[aj]{}[ao]", f.join(","));
    }
    (g, "[vo]".into(), "[ao]".into())
}

/// Each kept part is its own input that starts right at the cut: quick to find and exact to the frame.
fn inputs(c: &mut Command, job: &Job) {
    for (a, b) in &job.segments {
        c.args(["-ss", &format!("{a:.3}"), "-t", &format!("{:.3}", b - a), "-i"]).arg(&job.source);
    }
}

fn instant(job: &Job, info: &Info, to: &Path, watch: &Watch) -> Result<(), String> {
    let n = job.segments.len();
    let work = temp().join(format!("cut-{}-{:?}", std::process::id(), thread::current().id()).replace(['(', ')'], ""));
    let _ = fs::create_dir_all(&work);
    let result = (|| {
        let mut parts = vec![];
        for (i, (a, b)) in job.segments.iter().enumerate() {
            let part = if n == 1 { to.to_path_buf() } else { work.join(format!("part{i}.{}", extension(to))) };
            let mut c = writing();
            c.args(["-ss", &format!("{a:.3}"), "-i"]).arg(&job.source).args(["-t", &format!("{:.3}", b - a), "-map", "0:v?", "-map", "0:a?"]);
            if job.mute || info.audio == 0 {
                c.arg("-an");
            }
            c.args(["-c", "copy", "-avoid_negative_ts", "make_zero", "-map_metadata", "0"]);
            if matches!(extension(to).as_str(), "mp4" | "mov" | "m4v") {
                c.args(["-movflags", "+faststart"]);
            }
            c.arg(&part);
            let share = 90.0 / n as f64;
            run(c, b - a, share * i as f64, share * (i + 1) as f64, watch)?;
            parts.push(part);
        }
        if n > 1 {
            let list: String = parts.iter().map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\\', "/").replace('\'', "'\\''"))).collect();
            let at = work.join("list.txt");
            fs::write(&at, list).map_err(|e| e.to_string())?;
            let mut c = writing();
            c.args(["-f", "concat", "-safe", "0", "-i"]).arg(&at).args(["-map", "0", "-c", "copy"]);
            if matches!(extension(to).as_str(), "mp4" | "mov" | "m4v") {
                c.args(["-movflags", "+faststart"]);
            }
            c.arg(to);
            run(c, length(job), 90.0, 99.0, watch)?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&work);
    result
}

fn video_codec(c: &mut Command, use_card: bool, quality: &str, bitrate: Option<u64>) {
    if use_card {
        c.args(["-c:v", "h264_nvenc", "-preset", "p5", "-tune", "hq", "-rc", "vbr"]);
        match bitrate {
            Some(b) => c.args(["-multipass", "fullres", "-b:v", &b.to_string(), "-maxrate", &(b * 5 / 4).to_string(), "-bufsize", &(b * 2).to_string()]),
            None => c.args(["-cq", match quality { "small" => "30", "medium" => "25", _ => "20" }, "-b:v", "0"]),
        };
    } else {
        c.args(["-c:v", "libx264", "-preset", "veryfast"]);
        match bitrate {
            Some(b) => c.args(["-b:v", &b.to_string(), "-maxrate", &(b * 5 / 4).to_string(), "-bufsize", &(b * 2).to_string()]),
            None => c.args(["-crf", match quality { "small" => "28", "medium" => "23", _ => "18" }]),
        };
    }
    c.args(["-pix_fmt", "yuv420p"]);
}

fn encode(job: &Job, info: &Info, to: &Path, use_card: bool, bitrate: Option<(u64, u64)>, watch: &Watch) -> Result<(), String> {
    let audio = info.audio > 0 && !job.mute;
    let (g, v, a) = graph(job, info, true, audio, "");
    let mut c = writing();
    inputs(&mut c, job);
    c.args(["-filter_complex", &g, "-map", &v]);
    video_codec(&mut c, use_card, &job.quality, bitrate.map(|b| b.0));
    if audio {
        let rate = bitrate.map_or(192_000, |b| b.1);
        c.args(["-map", &a, "-c:a", "aac", "-b:a", &rate.to_string()]);
    }
    c.args(["-movflags", "+faststart", "-map_metadata", "0", "-metadata:s:v:0", "rotate=0"]).arg(to);
    run(c, length(job), 0.0, 99.0, watch)
}

/// Encodes with the graphics card when there is one, and with the processor if the card refuses.
fn encode_any(job: &Job, info: &Info, to: &Path, bitrate: Option<(u64, u64)>, watch: &Watch) -> Result<&'static str, String> {
    if card() {
        match encode(job, info, to, true, bitrate, watch) {
            Ok(()) => return Ok("graphics card"),
            Err(e) if e == "stopped" => return Err(e),
            Err(_) => watch.done.store(0, Ordering::Relaxed),
        }
    }
    encode(job, info, to, false, bitrate, watch).map(|_| "processor")
}

fn to_size(job: &Job, info: &Info, to: &Path, watch: &Watch) -> Result<String, String> {
    let limit = (job.target_mb.clamp(0.2, 4000.0) * 1_000_000.0) as u64;
    let seconds = length(job);
    let audio = if info.audio == 0 || job.mute { 0 } else if limit as f64 * 8.0 / seconds > 800_000.0 { 128_000 } else { 64_000 };
    let mut video = (limit as f64 * 8.0 * 0.94 / seconds - audio as f64) as i64;
    if video < 40_000 {
        return Err(format!("{:.0} seconds cannot fit in {} MB. Keep less, or allow a bigger file.", seconds, job.target_mb));
    }
    let mut job = job.clone();
    // few bits look better on a smaller picture
    let fits = if video < 500_000 { 360 } else if video < 1_200_000 { 480 } else if video < 3_000_000 { 720 } else if video < 8_000_000 { 1080 } else { 0 };
    if fits > 0 && (job.height == 0 || job.height > fits) {
        job.height = fits;
    }
    for attempt in 0..4 {
        watch.done.store(0, Ordering::Relaxed);
        let by = encode_any(&job, info, to, Some((video as u64, audio.max(64_000))), watch)?;
        let got = fs::metadata(to).map(|m| m.len()).unwrap_or(u64::MAX);
        if got <= limit {
            return Ok(format!("fits under {} MB, {by}", job.target_mb));
        }
        video = (video as f64 * (limit as f64 / got as f64) * 0.93) as i64;
        if video < 30_000 || attempt == 3 {
            break;
        }
    }
    let _ = fs::remove_file(to);
    Err(format!("It would not fit in {} MB. Keep less, or allow a bigger file.", job.target_mb))
}

/// The file type a job makes.
pub fn kind(job: &Job, info: &Info) -> String {
    match job.mode.as_str() {
        "gif" => "gif".into(),
        "audio" => "mp3".into(),
        "instant" => {
            let e = extension(&job.source);
            if e.is_empty() { "mp4".into() } else { e }
        }
        _ if info.width == 0 => "mp3".into(),
        _ => "mp4".into(),
    }
}

pub fn export(mut job: Job, to: &Path, watch: &Watch) -> Result<Made, String> {
    let info = probe(&job.source)?;
    tidy_job(&mut job, &info)?;
    if info.width == 0 && job.mode != "instant" {
        job.mode = "audio".into();
    }
    let note = (|| -> Result<String, String> {
        match job.mode.as_str() {
            "instant" => {
                instant(&job, &info, to, watch)?;
                Ok("copied without re-encoding".into())
            }
            "size" => to_size(&job, &info, to, watch),
            "gif" => {
                if length(&job) > 90.0 {
                    return Err("A GIF longer than 90 seconds would be huge. Keep less.".into());
                }
                let h = if job.height == 0 { 480 } else { job.height.min(720) };
                let mut j = job.clone();
                j.height = h;
                let (g, v, _) = graph(&j, &info, true, false, "fps=15");
                let g = format!("{g};{v}split[x][y];[x]palettegen=stats_mode=diff[p];[y][p]paletteuse=dither=bayer:bayer_scale=3[g]");
                let mut c = writing();
                inputs(&mut c, &j);
                c.args(["-filter_complex", &g, "-map", "[g]", "-loop", "0"]).arg(to);
                run(c, length(&j), 0.0, 99.0, watch)?;
                Ok("GIF, 15 frames a second".into())
            }
            "audio" => {
                if info.audio == 0 {
                    return Err("This file has no sound".into());
                }
                let mut j = job.clone();
                j.mute = false;
                let (g, _, a) = graph(&j, &info, false, true, "");
                let mut c = writing();
                inputs(&mut c, &j);
                c.args(["-filter_complex", &g, "-map", &a, "-c:a", "libmp3lame", "-q:a", "2"]).arg(to);
                run(c, length(&j), 0.0, 99.0, watch)?;
                Ok("sound only".into())
            }
            _ => encode_any(&job, &info, to, None, watch).map(|by| format!("encoded by the {by}")),
        }
    })();
    match note {
        Ok(note) => {
            let bytes = fs::metadata(to).map(|m| m.len()).unwrap_or(0);
            if bytes == 0 {
                return Err("Nothing came out".into());
            }
            let seconds = probe(to).map(|i| i.duration).unwrap_or(0.0);
            Ok(Made { bytes, seconds, note })
        }
        Err(e) => {
            let _ = fs::remove_file(to);
            Err(e)
        }
    }
}

/// The frame at a moment, full size, as it is shown.
pub fn frame(source: &Path, at: f64, to: &Path) -> Result<(), String> {
    let out = command().args(["-v", "error", "-y", "-ss", &format!("{at:.3}"), "-i"]).arg(source).args(["-frames:v", "1", "-update", "1"]).arg(to).output().map_err(|e| e.to_string())?;
    if !out.status.success() || !to.exists() {
        return Err("That moment could not be saved".into());
    }
    Ok(())
}

/// A copy the page can certainly play, for formats it cannot.
pub fn preview(source: &Path, watch: &Watch) -> Result<PathBuf, String> {
    let info = probe(source)?;
    let to = temp().join(format!("preview-{}-{}.mp4", std::process::id(), fs::metadata(source).map(|m| m.len()).unwrap_or(0)));
    if to.exists() {
        return Ok(to);
    }
    let job = Job { source: source.to_path_buf(), segments: vec![(0.0, info.duration.max(0.1))], height: 720, quality: "small".into(), ..Job::default() };
    if info.width == 0 {
        return Err("There is no picture to show".into());
    }
    let part = to.with_extension("part.mp4");
    encode_any(&job, &info, &part, None, watch)?;
    fs::rename(&part, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

/// Pictures the page cannot read (TIFF and the like) are turned into PNG first.
pub fn picture(source: &Path) -> Result<PathBuf, String> {
    let to = temp().join(format!("picture-{}-{}.png", std::process::id(), fs::metadata(source).map(|m| m.len()).unwrap_or(0)));
    frame(source, 0.0, &to)?;
    Ok(to)
}
