//! The page talks to the app over a local address only it knows the key of. Files are served from it too, in parts,
//! so that the player can jump around in them.
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    hash::{BuildHasher, Hasher},
    io::{Read, Seek, SeekFrom},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex, MutexGuard,
    },
    thread,
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::{engine, shell};

const PAGE: &str = include_str!("../ui/index.html");

type Outcome = Result<Value, String>;

#[derive(Default)]
struct Work {
    watch: engine::Watch,
    result: Mutex<Option<Outcome>>,
}

#[derive(Default)]
pub struct State {
    pub key: String,
    files: Mutex<HashMap<u32, PathBuf>>,
    works: Mutex<HashMap<u32, Arc<Work>>>,
    next: AtomicU32,
    /// files dropped on the window or named when it was started, waiting for the page to ask
    pub arrived: Mutex<Vec<PathBuf>>,
    /// the app should close (an update is taking over)
    pub leave: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn register(&self, path: PathBuf) -> u32 {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        lock(&self.files).insert(id, path);
        id
    }

    fn file(&self, id: u32) -> Option<PathBuf> {
        lock(&self.files).get(&id).cloned()
    }

    fn open(&self, path: &Path) -> Outcome {
        if !path.is_file() {
            return Err("That file is not there".into());
        }
        let ext = engine::extension(path);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let info = engine::probe(path)?;
        // a GIF that moves is edited like a video, a still one like a picture
        let moving = ext == "gif" && info.duration > 0.15;
        if engine::PICTURES.contains(&ext.as_str()) && !moving {
            let readable = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "avif", "ico", "jfif"].contains(&ext.as_str());
            let shown = if readable { path.to_path_buf() } else { engine::picture(path)? };
            let id = self.register(path.to_path_buf());
            let media = self.register(shown);
            return Ok(json!({ "kind": "picture", "id": id, "media": media, "name": name, "path": path, "size": size, "info": info }));
        }
        let playable = match ext.as_str() {
            "mp4" | "m4v" | "mov" | "webm" | "mkv" => ["h264", "vp8", "vp9", "av1", "hevc", ""].contains(&info.codec.as_str()),
            "mp3" | "wav" | "m4a" | "flac" | "ogg" | "opus" | "aac" => true,
            _ => false,
        };
        let kind = if info.width == 0 { "sound" } else { "video" };
        let id = self.register(path.to_path_buf());
        Ok(json!({ "kind": kind, "id": id, "media": id, "name": name, "path": path, "size": size, "info": info, "playable": playable }))
    }

    /// Runs something slow in the background; the page asks how far it has come.
    fn start(self: &Arc<Self>, make: impl FnOnce(&Arc<State>, &engine::Watch) -> Outcome + Send + 'static) -> Value {
        let work = Arc::new(Work::default());
        let number = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        lock(&self.works).insert(number, work.clone());
        let state = self.clone();
        thread::spawn(move || {
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&state, &work.watch))).unwrap_or_else(|_| Err("Something went wrong while making it".into()));
            *lock(&work.result) = Some(made);
        });
        json!({ "job": number })
    }

    /// Stops whatever is still running and gives it a moment to let go.
    pub fn stop_all(&self) {
        let running: Vec<Arc<Work>> = lock(&self.works).values().filter(|w| lock(&w.result).is_none()).cloned().collect();
        for w in &running {
            w.watch.stop.store(true, Ordering::Relaxed);
        }
        for _ in 0..40 {
            if running.iter().all(|w| lock(&w.result).is_some()) {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

fn random() -> String {
    (0..3).map(|_| format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())).collect()
}

fn videos() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Videos").join("TizoEditor")
}

/// A name that does not overwrite anything.
pub fn fresh(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let stem: String = stem.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '-' } else { c }).take(120).collect();
    let stem = if stem.trim().is_empty() { "file".to_string() } else { stem };
    (1..).map(|n| dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") })).find(|p| !p.exists()).expect("a free name")
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".tizo-{}", std::process::id()));
    let ok = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(probe);
    ok
}

/// Where a result goes: beside the original under a new name, or where the owner says. The original is never touched.
fn destination(source: &Path, tag: &str, ext: &str, ask: bool) -> Result<Option<PathBuf>, String> {
    let beside = source.parent().filter(|p| writable(p)).map(Path::to_path_buf);
    let dir = beside.unwrap_or_else(videos);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let suggested = fresh(&dir, &format!("{stem} ({tag})"), ext);
    if !ask {
        return Ok(Some(suggested));
    }
    let picked = rfd::FileDialog::new()
        .set_directory(&dir)
        .set_file_name(suggested.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        .add_filter(ext.to_uppercase(), &[ext])
        .save_file();
    match picked {
        Some(p) if same(&p, source) => Err("Pick another name: the original stays as it is".into()),
        other => Ok(other),
    }
}

fn same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn finished(state: &State, to: PathBuf, made: engine::Made) -> Value {
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned());
    json!({ "path": to, "name": name, "made": made, "id": state.register(to) })
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("header")
}

fn media(request: Request, path: &Path) {
    let Ok(mut file) = fs::File::open(path) else {
        let _ = request.respond(Response::empty(404));
        return;
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let kind = match engine::extension(path).as_str() {
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" | "aac" => "audio/mp4",
        _ => "video/mp4",
    };
    let range = request.headers().iter().find(|h| h.field.equiv("Range")).and_then(|h| {
        let v = h.value.as_str().strip_prefix("bytes=")?;
        let (a, b) = v.split_once('-')?;
        let from: u64 = a.parse().ok()?;
        Some((from, b.parse::<u64>().ok().map_or(len.saturating_sub(1), |b| b.min(len.saturating_sub(1)))))
    });
    let (code, from, to) = match range {
        Some((a, b)) if a <= b && a < len => (206, a, b.min(a + 8_000_000)),
        _ => (200, 0, len.saturating_sub(1)),
    };
    let n = if len == 0 { 0 } else { to - from + 1 };
    let _ = file.seek(SeekFrom::Start(from));
    let mut headers = vec![header("Content-Type", kind), header("Accept-Ranges", "bytes"), header("Cache-Control", "no-store")];
    if code == 206 {
        headers.push(header("Content-Range", &format!("bytes {from}-{to}/{len}")));
    }
    let response = Response::new(StatusCode(code), headers, file.take(n), Some(n as usize), None).with_chunked_threshold(usize::MAX);
    let _ = request.respond(response);
}

fn api(state: &Arc<State>, path: &str, body: Value) -> Outcome {
    let text = |k: &str| body[k].as_str().unwrap_or("").to_string();
    let id = body["id"].as_u64().unwrap_or(0) as u32;
    let ask = body["ask"] == true;
    let source = || state.file(id).ok_or_else(|| "Open the file again".to_string());
    let exe = std::env::current_exe().map_err(|e| e.to_string());
    Ok(match path {
        "/api/open" => state.open(Path::new(&text("path")))?,
        "/api/pick" => {
            let all: Vec<&str> = engine::VIDEOS.iter().chain(engine::PICTURES).chain(engine::SOUNDS).copied().collect();
            match rfd::FileDialog::new().add_filter("Videos, pictures and sound", &all).add_filter("Everything", &["*"]).pick_file() {
                Some(p) => state.open(&p)?,
                None => json!(null),
            }
        }
        "/api/events" => {
            let paths: Vec<PathBuf> = lock(&state.arrived).drain(..).collect();
            // one file at a time: the last one wins
            match paths.last() {
                Some(p) => match state.open(p) {
                    Ok(v) => json!({ "opened": v }),
                    Err(e) => json!({ "notice": e }),
                },
                None => json!({}),
            }
        }
        "/api/export" => {
            let source = source()?;
            let mut job: engine::Job = serde_json::from_value(body["job"].clone()).map_err(|e| format!("bad settings: {e}"))?;
            job.source = source.clone();
            let info = engine::probe(&source)?;
            let ext = engine::kind(&job, &info);
            let tag = match job.mode.as_str() {
                "instant" => "clip",
                "size" => "small",
                _ => "edited",
            };
            let Some(to) = destination(&source, tag, &ext, ask)? else { return Ok(json!(null)) };
            state.start(move |state, watch| engine::export(job, &to, watch).map(|made| finished(state, to, made)))
        }
        "/api/preview" => {
            let source = source()?;
            state.start(move |state, watch| engine::preview(&source, watch).map(|p| json!({ "id": state.register(p) })))
        }
        "/api/job" | "/api/stop" => {
            let work = lock(&state.works).get(&id).cloned().ok_or("Unknown job")?;
            if path == "/api/stop" {
                work.watch.stop.store(true, Ordering::Relaxed);
            }
            let result = lock(&work.result).clone();
            match result {
                None => json!({ "done": work.watch.done.load(Ordering::Relaxed), "finished": false }),
                Some(Ok(made)) => json!({ "done": 100, "finished": true, "result": made }),
                Some(Err(e)) => json!({ "done": 0, "finished": true, "error": e }),
            }
        }
        "/api/frame" => {
            let source = source()?;
            let at = body["at"].as_f64().unwrap_or(0.0).max(0.0);
            let Some(to) = destination(&source, "frame", "png", ask)? else { return Ok(json!(null)) };
            engine::frame(&source, at, &to)?;
            let bytes = fs::metadata(&to).map(|m| m.len()).unwrap_or(0);
            finished(state, to, engine::Made { bytes, seconds: 0.0, note: "one frame".into() })
        }
        // a picture the page has edited
        "/api/save" => {
            let source = source()?;
            let ext = text("format");
            if !["png", "jpg", "webp"].contains(&ext.as_str()) {
                return Err("Unknown picture type".into());
            }
            let data = text("data");
            let bytes = B64.decode(data.split_once(',').map(|(_, d)| d).ok_or("No picture came")?).map_err(|e| e.to_string())?;
            let Some(to) = destination(&source, "edited", &ext, ask)? else { return Ok(json!(null)) };
            fs::write(&to, &bytes).map_err(|e| format!("Could not save: {e}"))?;
            finished(state, to, engine::Made { bytes: bytes.len() as u64, seconds: 0.0, note: String::new() })
        }
        // only files this app has opened or made can be shown or copied
        "/api/reveal" => {
            let file = source()?;
            let _ = Command::new("explorer").raw_arg(format!("/select,\"{}\"", file.display())).spawn();
            json!({})
        }
        "/api/copy" => {
            let file = source()?;
            let ok = Command::new("powershell").creation_flags(0x0800_0000).args(["-NoProfile", "-STA", "-Command", "Set-Clipboard -LiteralPath $env:TIZO_COPY"]).env("TIZO_COPY", &file).status().is_ok_and(|s| s.success());
            if !ok {
                return Err("Windows would not copy it".into());
            }
            json!({})
        }
        "/api/about" => json!({ "version": shell::VERSION, "menu": shell::registered(exe.as_ref()?), "main": shell::main_menu(exe.as_ref()?), "installed": shell::installed() }),
        "/api/menu" => {
            if body["on"] == true {
                shell::register(exe.as_ref()?)?;
            } else {
                shell::unregister();
            }
            let now = std::env::current_exe().map_err(|e| e.to_string())?;
            json!({ "menu": shell::registered(&now), "main": shell::main_menu(&now) })
        }
        "/api/check" => shell::check(),
        "/api/update" => {
            if shell::installed() {
                shell::update()?;
                state.leave.store(true, Ordering::Relaxed);
            } else {
                let _ = Command::new("explorer").arg(shell::PAGE).spawn();
            }
            json!({})
        }
        _ => return Err("unknown".into()),
    })
}

fn handle(state: &Arc<State>, mut request: Request) {
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    // the page holds nothing secret; everything else wants the key
    if path == "/" {
        let _ = request.respond(Response::from_string(PAGE).with_header(header("Content-Type", "text/html; charset=utf-8")).with_header(header("Cache-Control", "no-store")));
        return;
    }
    let sent = request.headers().iter().find(|h| h.field.equiv("X-Key")).map(|h| h.value.to_string());
    let asked = query.split('&').find_map(|p| p.strip_prefix("k="));
    if sent.as_deref() != Some(&state.key) && asked != Some(&state.key) {
        let _ = request.respond(Response::empty(403));
        return;
    }
    if let Some(id) = path.strip_prefix("/media/").and_then(|v| v.parse().ok()) {
        match state.file(id) {
            Some(f) => media(request, &f),
            None => drop(request.respond(Response::empty(404))),
        }
        return;
    }
    // /thumb/<file>/<milliseconds>
    if let Some((id, ms)) = path.strip_prefix("/thumb/").and_then(|v| v.split_once('/')) {
        let picture = id.parse().ok().and_then(|i| state.file(i)).and_then(|f| engine::thumb(&f, ms.parse::<f64>().unwrap_or(0.0) / 1000.0).ok());
        match picture {
            Some(p) => drop(request.respond(Response::from_data(p).with_header(header("Content-Type", "image/jpeg")))),
            None => drop(request.respond(Response::empty(404))),
        }
        return;
    }
    if *request.method() != Method::Post {
        let _ = request.respond(Response::empty(405));
        return;
    }
    let mut body = String::new();
    // edited pictures come this way: room for big ones, but not without end
    let _ = request.as_reader().take(300_000_000).read_to_string(&mut body);
    let reply = match api(state, path, serde_json::from_str(&body).unwrap_or(Value::Null)) {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "error": e }),
    };
    let _ = request.respond(Response::from_string(reply.to_string()).with_header(header("Content-Type", "application/json")));
}

/// Starts serving; gives the state and the address the window opens.
pub fn start() -> Result<(Arc<State>, String), String> {
    let server = Arc::new(Server::http("127.0.0.1:0").map_err(|e| e.to_string())?);
    let port = server.server_addr().to_ip().ok_or("no address")?.port();
    let state = Arc::new(State { key: random(), ..Default::default() });
    for _ in 0..4 {
        let (server, state) = (server.clone(), state.clone());
        thread::spawn(move || {
            while let Ok(request) = server.recv() {
                let state = state.clone();
                // a file dialog or a long probe must not hold up the rest
                thread::spawn(move || handle(&state, request));
            }
        });
    }
    let address = format!("http://127.0.0.1:{port}/#k={}", state.key);
    Ok((state, address))
}
