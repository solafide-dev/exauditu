#!/usr/bin/env bash
# Builds the command-line program for this computer's own system and puts it where Tauri
# expects a program to carry along (crates/exauditu-app/binaries/exauditu-<target>[.exe]),
# so every installer has both the window and the command line.
#
#   scripts/bundle-cli.sh
set -euo pipefail
cd "$(dirname "$0")/.."
target="$(rustc -vV | sed -n 's/^host: //p')"
cargo build --release -p exauditu
ext=""; case "$target" in *windows*) ext=".exe" ;; esac
cp "${CARGO_TARGET_DIR:-target}/release/exauditu$ext" "crates/exauditu-app/binaries/exauditu-$target$ext"
ls -la crates/exauditu-app/binaries
