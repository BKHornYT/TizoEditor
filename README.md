# TizoEditor

Quick video, picture and sound editing for Windows. Right-click a file, pick **Edit with TizoEditor**, fix it, save.
Your original is never changed.

![TizoEditor](docs/screenshot.png)

## What it does

**Video**
- Cut: drag the ends, or split and remove parts in the middle
- **Instant save**: copies without re-encoding, so there is no quality loss and it takes seconds
- **Exact save**: cuts to the frame, encoded by an NVIDIA card when there is one
- **Fit a file size**: 10, 25, 50 MB or your own number
- Crop, turn, mirror, change speed, volume, resolution
- GIF, MP3, or a single frame as PNG

**Pictures**
- Crop, turn, mirror, resize, brightness / contrast / colour
- Box, arrow, pen, text, and a blur block for hiding things
- Save as PNG, JPG or WebP, or copy straight to the clipboard

## Download

From [Releases](https://github.com/BKHornYT/TizoEditor/releases/latest):

| File | |
|---|---|
| `TizoEditor-x.y.z-setup.exe` | Installs for your user (no administrator), adds the right-click entry, updates itself |
| `TizoEditor-x.y.z-portable.exe` | Just run it. Turn the right-click entry on under Settings |
| `TizoEditor-x.y.z-x64.zip` | The plain files |

The programs are not code-signed, so Windows SmartScreen may warn the first time.
On Windows 11 the entry is in the first right-click menu when **Developer Mode** is on (Settings → System → For
developers). Without it, it is under **Show more options** and in **Open with**, because the package is not signed.

## Keys

| | |
|---|---|
| Space | Play / pause |
| I / O | Part starts / ends here |
| S | Split |
| Delete | Remove the part |
| ← → | One frame (with Shift: one second) |
| F | Save this frame |
| Ctrl+S / Ctrl+Shift+S | Save a copy / Save as |
| Ctrl+Z | Undo |
| Ctrl+O | Open |

## Build

Rust, WebView2 (part of Windows) and [FFmpeg](https://ffmpeg.org).

```
FFMPEG=path/to/ffmpeg.exe CARGO_TARGET_DIR=target OUT=release bash build.sh
tizo-editor.exe --self-test <folder>     # tests without a window; report.txt in the folder
```

## Licence

GPL-3.0-or-later. Releases include the FFmpeg Windows build from gyan.dev, also GPL-3.0.
