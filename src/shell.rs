//! The right-click entry in Explorer, for this user only (no administrator), and the update check.
use crate::engine::{PICTURES, SOUNDS, VIDEOS};
use serde_json::{json, Value};
use std::{fs, io::Read, os::windows::process::CommandExt, path::Path, process::Command};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://api.github.com/repos/BKHornYT/TizoEditor/releases/latest";
pub const PAGE: &str = "https://github.com/BKHornYT/TizoEditor/releases/latest";

/// Where file types are described. Tests point this somewhere harmless.
fn classes() -> String {
    std::env::var("TIZOEDITOR_CLASSES").unwrap_or_else(|_| r"Software\Classes".into())
}

fn types() -> impl Iterator<Item = &'static str> {
    VIDEOS.iter().chain(PICTURES).chain(SOUNDS).copied()
}

fn changed() {
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, a: *const std::ffi::c_void, b: *const std::ffi::c_void);
    }
    // "file types changed", so Explorer shows the entry at once
    unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) }
}

pub fn register(exe: &Path) -> Result<(), String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let base = classes();
    let exe = exe.display().to_string();
    let open = format!("\"{exe}\" \"%1\"");
    let say = |e: std::io::Error| format!("Windows would not save it: {e}");
    let (app, _) = user.create_subkey(format!(r"{base}\Applications\tizo-editor.exe")).map_err(say)?;
    app.set_value("FriendlyAppName", &"TizoEditor").map_err(say)?;
    app.create_subkey(r"shell\open\command").map_err(say)?.0.set_value("", &open).map_err(say)?;
    let (supported, _) = app.create_subkey("SupportedTypes").map_err(say)?;
    for ext in types() {
        supported.set_value(format!(".{ext}"), &"").map_err(say)?;
        let (verb, _) = user.create_subkey(format!(r"{base}\SystemFileAssociations\.{ext}\shell\TizoEditor")).map_err(say)?;
        verb.set_value("MUIVerb", &"Edit with TizoEditor").map_err(say)?;
        verb.set_value("Icon", &format!("\"{exe}\",0")).map_err(say)?;
        verb.create_subkey("command").map_err(say)?.0.set_value("", &open).map_err(say)?;
    }
    modern_off();
    if modern_on(Path::new(&exe)) {
        // Windows shows the packaged entry in both menus: the old one would be there twice
        remove_old(&user, &base);
        app.set_value("MainMenu", &exe).map_err(say)?;
    }
    changed();
    Ok(())
}

fn powershell(script: &str, value: &Path) -> bool {
    Command::new("powershell").creation_flags(0x0800_0000).args(["-NoProfile", "-NonInteractive", "-Command", script]).env("TIZO_AT", value).output().is_ok_and(|o| o.status.success())
}

fn developer_mode() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock")
        .and_then(|k| k.get_value::<u32, _>("AllowDevelopmentWithoutDevLicense"))
        .is_ok_and(|v| v == 1)
}

/// The first page of the Windows 11 menu takes only packaged programs. The package is not signed, so Windows accepts it
/// only with Developer Mode on; without it the entry stays under "Show more options".
fn modern_on(exe: &Path) -> bool {
    let manifest = exe.with_file_name("AppxManifest.xml");
    if std::env::var_os("TIZOEDITOR_CLASSES").is_some() || !manifest.exists() || !exe.with_file_name("tizo_menu.dll").exists() || !developer_mode() {
        return false;
    }
    powershell("$ErrorActionPreference = 'Stop'; Add-AppxPackage -Register $env:TIZO_AT", &manifest)
}

fn modern_off() {
    if std::env::var_os("TIZOEDITOR_CLASSES").is_none() {
        powershell("Get-AppxPackage -Name Tizo.TizoEditor | Remove-AppxPackage", Path::new(""));
    }
}

fn remove_old(user: &RegKey, base: &str) {
    for ext in types() {
        let _ = user.delete_subkey_all(format!(r"{base}\SystemFileAssociations\.{ext}\shell\TizoEditor"));
    }
}

pub fn unregister() {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let base = classes();
    let _ = user.delete_subkey_all(format!(r"{base}\Applications\tizo-editor.exe"));
    remove_old(&user, &base);
    modern_off();
    changed();
}

/// Is the right-click entry there and pointing at this program?
pub fn registered(exe: &Path) -> bool {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let here = exe.display().to_string().to_lowercase();
    if main_menu(exe) {
        return true;
    }
    user.open_subkey(format!(r"{}\SystemFileAssociations\.mp4\shell\TizoEditor\command", classes()))
        .and_then(|k| k.get_value::<String, _>(""))
        .is_ok_and(|v| v.to_lowercase().contains(&here))
}

/// Is the entry in the first page of the menu?
pub fn main_menu(exe: &Path) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"{}\Applications\tizo-editor.exe", classes()))
        .and_then(|k| k.get_value::<String, _>("MainMenu"))
        .is_ok_and(|v| v.eq_ignore_ascii_case(&exe.display().to_string()))
}

pub fn installed() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("uninstall.ps1").exists())).unwrap_or(false)
}

pub fn newer(a: &str, b: &str) -> bool {
    let n = |v: &str| v.trim_start_matches('v').split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) > n(b)
}

fn latest() -> Option<Value> {
    let text = ureq::get(RELEASES).set("User-Agent", "TizoEditor").timeout(std::time::Duration::from_secs(8)).call().ok()?.into_string().ok()?;
    serde_json::from_str(&text).ok()
}

pub fn check() -> Value {
    match latest() {
        Some(r) => {
            let tag = r["tag_name"].as_str().unwrap_or("");
            json!({ "update": if newer(tag, VERSION) { Some(tag.trim_start_matches('v')) } else { None }, "installed": installed() })
        }
        None => json!({ "update": null }),
    }
}

/// Fetches the new setup program and lets it replace this one.
pub fn update() -> Result<(), String> {
    let release = latest().ok_or("GitHub did not answer")?;
    let url = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with("-setup.exe"))))
        .and_then(|a| a["browser_download_url"].as_str())
        .filter(|u| u.starts_with("https://github.com/BKHornYT/TizoEditor/"))
        .ok_or("That release has no setup program")?
        .to_string();
    let mut bytes = Vec::new();
    ureq::get(&url).set("User-Agent", "TizoEditor").call().map_err(|e| e.to_string())?.into_reader().take(400_000_000).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let at = crate::engine::temp().join("TizoEditor-update-setup.exe");
    fs::write(&at, bytes).map_err(|e| e.to_string())?;
    Command::new(at).arg("--update").creation_flags(0x0800_0000).spawn().map_err(|e| e.to_string())?;
    Ok(())
}
