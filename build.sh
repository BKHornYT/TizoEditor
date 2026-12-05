#!/bin/bash
# Builds the release set into $OUT: setup, portable, zip, latest.yml.
# FFMPEG = path to ffmpeg.exe, LICENSES = its licence file. CARGO_TARGET_DIR and OUT are optional.
set -euo pipefail
cd "$(dirname "$0")"
FFMPEG=${FFMPEG:-D:/gif-studio/tools/ffmpeg.exe}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-D:/tizo-editor/build}
OUT=${OUT:-D:/tizo-editor/release}
B=$CARGO_TARGET_DIR/release
V=$(grep -m1 '^version = ' Cargo.toml | sed 's/version = "\(.*\)"/\1/' | tr -d '\r')

cargo build --release --bin tizo-editor
P=$OUT/payload
rm -rf "$OUT" && mkdir -p "$P" setup
cp "$B/tizo-editor.exe" "$FFMPEG" "$P/"
cp LICENSE "$P/LICENSE.txt"
# the Windows 11 menu entry
cargo build --release --manifest-path menu/Cargo.toml
cp "$B/tizo_menu.dll" assets/logo.png "$P/"
python gen_manifest.py "$P/AppxManifest.xml"
{
  echo "ffmpeg.exe is the FFmpeg project's program (https://ffmpeg.org), Windows build from https://www.gyan.dev/ffmpeg/builds/,"
  echo "distributed under the GNU General Public License v3 (see LICENSE.txt). Source code: https://github.com/FFmpeg/FFmpeg"
} > "$P/ffmpeg-license.txt"
rm -f setup/payload.zip
python -c "import zipfile,glob,os,sys; z=zipfile.ZipFile('setup/payload.zip','w',zipfile.ZIP_DEFLATED,compresslevel=9); [z.write(f,os.path.basename(f)) for f in glob.glob(sys.argv[1]+'/*')]; z.close()" "$P"
cargo build --release --features setup --bin tizo-editor-setup --bin tizo-editor-portable
cp "$B/tizo-editor-setup.exe" "$OUT/TizoEditor-$V-setup.exe"
cp "$B/tizo-editor-portable.exe" "$OUT/TizoEditor-$V-portable.exe"
cp setup/payload.zip "$OUT/TizoEditor-$V-x64.zip"
python - "$OUT" "$V" <<'PY'
import base64, datetime, hashlib, os, sys
out, v = sys.argv[1], sys.argv[2]
name = f"TizoEditor-{v}-setup.exe"
data = open(os.path.join(out, name), "rb").read()
sha = base64.b64encode(hashlib.sha512(data).digest()).decode()
date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")
open(os.path.join(out, "latest.yml"), "w", newline="\n").write(
    f"version: {v}\nfiles:\n  - url: {name}\n    sha512: {sha}\n    size: {len(data)}\npath: {name}\nsha512: {sha}\nreleaseDate: '{date}'\n")
PY
ls -la "$OUT"
