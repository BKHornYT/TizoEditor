#![windows_subsystem = "windows"]
//! One file that installs TizoEditor for this user: no administrator, a Start menu entry, "Edit with TizoEditor" on
//! right-click, and it can be removed from Windows' own list. Running a newer one over an old one updates it.
use std::{
    fs,
    io::{Cursor, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

const PAYLOAD: &[u8] = include_bytes!("../../setup/payload.zip");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\TizoEditor";
const HIDDEN: u32 = 0x0800_0000;

fn unpack(to: &Path, patience: u32) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(Cursor::new(PAYLOAD)).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = entry.enclosed_name() else { continue };
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        let at = to.join(&name);
        // an update starts while the old program is still closing
        let mut tries = 0;
        // Explorer may hold the menu part: a loaded file can be moved aside even when it cannot be written over
        if name.extension().is_some_and(|e| e == "dll") && at.exists() && fs::write(&at, &bytes).is_err() {
            let old = at.with_extension("old");
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&at, &old);
        }
        while let Err(e) = fs::write(&at, &bytes) {
            tries += 1;
            if tries > patience {
                return Err(format!("Could not write {}: {e}\n\nClose TizoEditor and try again.", entry.name()));
            }
            thread::sleep(Duration::from_millis(250));
        }
    }
    Ok(())
}

fn register(dir: &Path) {
    let remove = r#"$d = $PSScriptRoot
Get-Process tizo-editor -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Process (Join-Path $d 'tizo-editor.exe') --unregister -Wait
Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'TizoEditor.lnk'), (Join-Path ([Environment]::GetFolderPath('Desktop')) 'TizoEditor.lnk') -ErrorAction SilentlyContinue
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TizoEditor' -Recurse -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
foreach ($f in 'tizo-editor.exe','tizo_menu.dll','tizo_menu.old','AppxManifest.xml','logo.png','ffmpeg.exe','ffmpeg-license.txt','LICENSE.txt','uninstall.ps1') { Remove-Item (Join-Path $d $f) -Force -ErrorAction SilentlyContinue }
if (-not (Get-ChildItem $d)) { Remove-Item $d -Force }
"#;
    let _ = fs::write(dir.join("uninstall.ps1"), remove);
    let _ = Command::new("powershell")
        .creation_flags(HIDDEN)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", "$w = New-Object -ComObject WScript.Shell; foreach ($at in [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop')) { $s = $w.CreateShortcut((Join-Path $at 'TizoEditor.lnk')); $s.TargetPath = Join-Path $env:TZ 'tizo-editor.exe'; $s.WorkingDirectory = $env:TZ; $s.Save() }"])
        .env("TZ", dir)
        .status();
    let exe = dir.join("tizo-editor.exe");
    let _ = Command::new(&exe).arg("--register").creation_flags(HIDDEN).status();
    let uninstall = format!("powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"", dir.join("uninstall.ps1").display());
    for (name, value) in [("DisplayName", "TizoEditor".to_string()), ("DisplayVersion", VERSION.to_string()), ("Publisher", "Tizo".to_string()), ("DisplayIcon", exe.display().to_string()), ("InstallLocation", dir.display().to_string()), ("UninstallString", uninstall)] {
        let _ = Command::new("reg").creation_flags(HIDDEN).args(["add", KEY, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"]).status();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // for checking the package: only unpacks, into the named folder, touching nothing else
    if args.get(1).map(String::as_str) == Some("--unpack") {
        let to = PathBuf::from(args.get(2).cloned().unwrap_or_default());
        std::process::exit(unpack(&to, 0).is_err() as i32);
    }
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs").join("TizoEditor");
    let update = args.iter().any(|a| a == "--update");
    let silent = update || args.iter().any(|a| a == "/S" || a == "--silent");
    if !silent {
        let go = rfd::MessageDialog::new()
            .set_title("TizoEditor")
            .set_description(format!("Install TizoEditor {VERSION} for you on this PC?\n\nIt adds \"Edit with TizoEditor\" when you right-click a video, picture or sound file."))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if go != rfd::MessageDialogResult::Yes {
            return;
        }
    }
    match unpack(&dir, if update { 60 } else { 4 }) {
        Ok(()) => {
            register(&dir);
            if update || !silent {
                let _ = Command::new(dir.join("tizo-editor.exe")).spawn();
            }
        }
        Err(e) => {
            rfd::MessageDialog::new().set_title("TizoEditor").set_description(e).show();
            std::process::exit(1);
        }
    }
}
