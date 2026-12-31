#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
lib=src-tauri/vendor/libghostty-vt
xcrun clang -fobjc-arc -fblocks -Wall -Wextra -I"$lib/include" \
    tests/terminal.m src-tauri/native/keys.m src-tauri/native/screen.m src-tauri/native/terminal.m \
    "$lib/lib/libghostty-vt.a" -framework AppKit -o "$work/check"
"$work/check"
