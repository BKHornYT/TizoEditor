//! `tizo-editor --self-test <folder>`: makes test files and runs every kind of save on them, without a window.
//! The report is written to <folder>\report.txt.
use crate::{
    engine::{self, Job},
    server, shell,
};
use std::{fs, path::Path, time::Instant};

pub fn run(dir: &Path) -> i32 {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).expect("test folder");
    let mut report = format!("graphics card encoding: {}\n", engine::card());
    let mut failed = 0;
    let mut check = |name: &str, f: &mut dyn FnMut() -> Result<String, String>| {
        let t = Instant::now();
        let line = match f() {
            Ok(d) => format!("ok    {name} ({} ms) {d}\n", t.elapsed().as_millis()),
            Err(e) => {
                failed += 1;
                format!("FAIL  {name}: {e}\n")
            }
        };
        report += &line;
    };

    // an awkward name on purpose: spaces, a quote, letters from outside English
    let video = dir.join("test video's æøå.mp4");
    check("make a test video with two sound tracks", &mut || {
        let ok = engine::command()
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=20", "-f", "lavfi", "-i", "sine=f=440:d=20", "-f", "lavfi", "-i", "sine=f=880:d=20", "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac"])
            .arg(&video)
            .status()
            .is_ok_and(|s| s.success());
        if ok { Ok(String::new()) } else { Err("ffmpeg failed".into()) }
    });
    check("read it", &mut || {
        let i = engine::probe(&video)?;
        expect(i.width == 1280 && i.height == 720 && i.audio == 2 && (i.duration - 20.0).abs() < 0.2, format!("{i:?}"))
    });
    check("timeline picture", &mut || engine::thumb(&video, 7.0).map(|p| format!("{} bytes", p.len())));

    let mut save = |name: &str, job: Job, ext: &str, seconds: f64, slack: f64, size: Option<(u32, u32)>, sound: Option<u32>| {
        let to = dir.join(format!("{name}.{ext}"));
        check(name, &mut || {
            let watch = engine::Watch::default();
            let made = engine::export(Job { source: video.clone(), ..job.clone() }, &to, &watch)?;
            let i = engine::probe(&to)?;
            let fine = (seconds == 0.0 || (made.seconds - seconds).abs() <= slack) && size.is_none_or(|s| s == (i.width, i.height)) && sound.is_none_or(|n| n == i.audio);
            expect(fine, format!("{}x{} {:.2}s {} sound, {} KB, {}", i.width, i.height, made.seconds, i.audio, made.bytes / 1000, made.note))
        });
    };
    let base = Job::default();
    save("instant cut", Job { mode: "instant".into(), segments: vec![(2.0, 7.0)], ..base.clone() }, "mp4", 5.0, 1.1, Some((1280, 720)), Some(2));
    save("instant, three parts joined", Job { mode: "instant".into(), segments: vec![(1.0, 3.0), (8.0, 10.0), (15.0, 18.0)], ..base.clone() }, "mp4", 7.0, 3.2, None, Some(2));
    save("instant without sound", Job { mode: "instant".into(), segments: vec![(0.0, 4.0)], mute: true, ..base.clone() }, "mp4", 4.0, 1.1, None, Some(0));
    save("exact cut, two parts", Job { segments: vec![(1.5, 3.25), (10.0, 12.5)], ..base.clone() }, "mp4", 4.25, 0.15, Some((1280, 720)), Some(1));
    save("turned and cropped", Job { segments: vec![(0.0, 3.0)], rotate: 90, flip_h: true, crop: Some([10, 20, 400, 600]), ..base.clone() }, "mp4", 3.0, 0.15, Some((400, 600)), Some(1));
    save("odd crop numbers", Job { segments: vec![(0.0, 2.0)], crop: Some([3, 5, 333, 201]), ..base.clone() }, "mp4", 2.0, 0.15, Some((332, 200)), None);
    save("crop past the edge", Job { segments: vec![(0.0, 1.0)], crop: Some([1200, 700, 500, 500]), ..base.clone() }, "mp4", 1.0, 0.15, Some((80, 20)), None);
    save("faster and smaller", Job { segments: vec![(0.0, 12.0)], speed: 4.0, height: 360, ..base.clone() }, "mp4", 3.0, 0.2, Some((640, 360)), Some(1));
    save("slow motion, louder", Job { segments: vec![(0.0, 1.0)], speed: 0.25, volume: 2.0, ..base.clone() }, "mp4", 4.0, 0.25, None, Some(1));
    save("fit in 2 MB", Job { mode: "size".into(), target_mb: 2.0, ..base.clone() }, "mp4", 20.0, 0.2, None, Some(1));
    save("gif", Job { mode: "gif".into(), segments: vec![(0.0, 3.0)], height: 240, ..base.clone() }, "gif", 3.0, 0.3, Some((426, 240)), Some(0));
    save("sound only", Job { mode: "audio".into(), segments: vec![(0.0, 6.0)], ..base.clone() }, "mp3", 6.0, 0.2, None, Some(1));

    check("a size that cannot be reached is refused", &mut || {
        let r = engine::export(Job { source: video.clone(), mode: "size".into(), target_mb: 0.2, segments: vec![(0.0, 20.0)], ..Job::default() }, &dir.join("no.mp4"), &Default::default());
        match r {
            Err(e) => expect(!dir.join("no.mp4").exists(), e),
            Ok(m) => expect(m.bytes <= 200_000, format!("fitted in {} bytes", m.bytes)),
        }
    });
    check("stopping leaves nothing behind", &mut || {
        let watch = engine::Watch::default();
        watch.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let to = dir.join("stopped.mp4");
        let r = engine::export(Job { source: video.clone(), ..Job::default() }, &to, &watch);
        expect(matches!(&r, Err(e) if e == "stopped") && !to.exists(), String::new())
    });
    check("one frame", &mut || {
        let to = dir.join("frame.png");
        engine::frame(&video, 5.0, &to)?;
        let i = engine::probe(&to)?;
        expect(i.width == 1280, String::new())
    });
    check("preview copy", &mut || engine::preview(&video, &Default::default()).and_then(|p| engine::probe(&p)).map(|i| format!("{}x{}", i.width, i.height)));
    check("tiff picture opens", &mut || {
        let tif = dir.join("p.tif");
        let ok = engine::command().args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=300x200:d=0.1", "-frames:v", "1"]).arg(&tif).status().is_ok_and(|s| s.success());
        if !ok {
            return Err("no tiff".into());
        }
        engine::picture(&tif).map(|_| String::new())
    });
    check("new names never overwrite", &mut || {
        let a = server::fresh(dir, "n", "txt");
        fs::write(&a, "x").map_err(|e| e.to_string())?;
        expect(server::fresh(dir, "n", "txt") != a, String::new())
    });
    check("version order", &mut || expect(shell::newer("v0.10.0", "0.9.1") && !shell::newer("0.1.0", "0.1.0"), String::new()));
    // only when pointed at a scratch place in the registry
    if std::env::var_os("TIZOEDITOR_CLASSES").is_some() {
        check("right-click entry on and off", &mut || {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            shell::register(&exe)?;
            let on = shell::registered(&exe);
            shell::unregister();
            expect(on && !shell::registered(&exe), String::new())
        });
    }

    report += &format!("{failed} failed\n");
    let _ = fs::write(dir.join("report.txt"), &report);
    (failed > 0) as i32
}

fn expect(good: bool, detail: String) -> Result<String, String> {
    if good { Ok(detail) } else { Err(detail) }
}
