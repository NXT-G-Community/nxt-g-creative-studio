#!/bin/bash
# Makes the setup and the update from finished programs.
#
# Usage: scripts/package-windows.sh <folder with the .exe files> <release tool> <private key> <output folder> [note]...
#   release tool: cargo build --release --example release   (for this computer)
#   private key:  <release tool> new-key .keys/update.key src-tauri/update-key.pub   (once, before the build)
# Needs makensis and python3. The Penpot frontend must be in penpot-frontend (scripts/fetch-offline-frontend.sh).
set -e
root="$(cd "$(dirname "$0")/.." && pwd)"; build=$1 tool=$2 key=$3 out=$4; shift 4
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/src-tauri/Cargo.toml" | head -1)"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
program="$work/program"; mkdir -p "$program/file-types" "$work/setup" "$out"

cp "$build/nxt-g-studio.exe" "$build/nxt-g-mcp.exe" "$build/WebView2Loader.dll" "$root/LICENSE" "$program/"
python3 -I "$root/scripts/fix-mingw-relocations.py" "$program/nxt-g-studio.exe" "$program/nxt-g-mcp.exe"
cp "$root/src-tauri/icons/file-types/"*.ico "$program/file-types/"
cp -r "$root/penpot-frontend" "$program/"
chmod -R u+rwX,go+rX "$program"

"$tool" pack "$version" "$program" "$out/$version.nxp"
"$tool" feed "$out/$version.nxp" "$key" "$out/windows-x64.json" "$@"
cp "$program/nxt-g-studio.exe" "$program/WebView2Loader.dll" "$work/setup/"
cp "$out/$version.nxp" "$work/setup/studio.nxp"
name="NXT-G-Creative-Studio-$version-Setup.exe"
makensis -V2 -DVERSION="$version" -DSOURCE="$work/setup" -DOUT="$out/$name" -DICON="$root/src-tauri/icons/icon.ico" "$root/installer/setup.nsi"
(cd "$out" && sha256sum "$name" "$version.nxp" > SHA256SUMS && ls -l && cat SHA256SUMS)
