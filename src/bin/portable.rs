#![windows_subsystem = "windows"]
//! One file that runs without installing: it unpacks itself once into the user's cache and starts the editor there.
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::Command,
};

const PAYLOAD: &[u8] = include_bytes!("../../setup/payload.zip");
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn unpack(to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(Cursor::new(PAYLOAD)).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = entry.enclosed_name() else { continue };
        let at = to.join(name);
        if fs::metadata(&at).is_ok_and(|m| m.len() == entry.size()) {
            continue;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        let part = at.with_extension("part");
        fs::write(&part, bytes).and_then(|_| fs::rename(&part, &at)).map_err(|e| format!("Could not unpack: {e}"))?;
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let unpack_only = args.first().map(String::as_str) == Some("--unpack");
    let dir = match args.get(1) {
        Some(d) if unpack_only => PathBuf::from(d),
        _ => PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("TizoEditor").join("portable").join(VERSION),
    };
    if let Err(e) = unpack(&dir) {
        rfd::MessageDialog::new().set_title("TizoEditor").set_description(e).show();
        std::process::exit(1);
    }
    if !unpack_only {
        let _ = Command::new(dir.join("tizo-editor.exe")).args(args).spawn();
    }
}
