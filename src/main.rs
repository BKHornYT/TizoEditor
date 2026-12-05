#![windows_subsystem = "windows"]
//! TizoEditor: a window with the editor page in it. Closing it quits.
mod engine;
mod selftest;
mod server;
mod shell;

use std::{path::PathBuf, sync::atomic::Ordering, thread, time::Duration, time::Instant};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::WindowBuilder,
};
use wry::{DragDropEvent, WebContext, WebViewBuilder};

/// Temporary files of earlier runs (previews) older than two days are thrown away.
fn tidy() {
    for e in std::fs::read_dir(engine::temp()).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|m| m.elapsed().is_ok_and(|a| a.as_secs() > 2 * 86400)) {
            let p = e.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let here = std::env::current_exe().unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("--self-test") => {
            let dir = PathBuf::from(args.get(1).cloned().unwrap_or_else(|| "selftest".into()));
            std::process::exit(selftest::run(&dir));
        }
        Some("--register") => std::process::exit(shell::register(&here).is_err() as i32),
        Some("--unregister") => {
            shell::unregister();
            return;
        }
        // for tests: the same server without any window; the address is written to the named file
        Some("--serve") => {
            let (state, address) = server::start().expect("server");
            if let Some(file) = args.get(2) {
                state.arrived.lock().unwrap_or_else(|e| e.into_inner()).push(PathBuf::from(file));
            }
            let _ = std::fs::write(args.get(1).cloned().unwrap_or_default(), address);
            thread::sleep(Duration::from_secs(600));
            return;
        }
        _ => {}
    }
    thread::spawn(tidy);
    // asked early so the first save does not wait for the answer
    thread::spawn(engine::card);
    let Ok((state, address)) = server::start() else { return };
    state.arrived.lock().unwrap_or_else(|e| e.into_inner()).extend(args.iter().map(PathBuf::from).filter(|p| p.is_file()));

    let events = EventLoop::new();
    let icon = tao::window::Icon::from_rgba(include_bytes!("../assets/icon.rgba").to_vec(), 64, 64).ok();
    let window = WindowBuilder::new()
        .with_title("TizoEditor")
        .with_window_icon(icon)
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(860.0, 560.0))
        .build(&events)
        .expect("window");
    let mut context = WebContext::new(Some(engine::data().join("webview")));
    let dropped = state.clone();
    let built = WebViewBuilder::new_with_web_context(&mut context)
        .with_background_color(if window.theme() == tao::window::Theme::Dark { (19, 19, 20, 255) } else { (255, 255, 255, 255) })
        .with_url(&address)
        .with_clipboard(true)
        .with_navigation_handler(|url| url.starts_with("http://127.0.0.1:"))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_drag_drop_handler(move |event| {
            if let DragDropEvent::Drop { paths, .. } = event {
                dropped.arrived.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
            }
            true
        })
        .build(&window);
    let page = match built {
        Ok(p) => p,
        Err(e) => {
            rfd::MessageDialog::new().set_title("TizoEditor").set_description(format!("The window could not be made. Is Microsoft Edge WebView2 installed?\n\n{e}")).show();
            return;
        }
    };
    events.run(move |event, _, flow| {
        let _ = &page;
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500));
        let closing = matches!(event, Event::WindowEvent { event: WindowEvent::CloseRequested, .. });
        if closing || state.leave.load(Ordering::Relaxed) {
            window.set_visible(false);
            state.stop_all();
            *flow = ControlFlow::Exit;
        }
    });
}
