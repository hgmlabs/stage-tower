#!/bin/sh
# Build only the terminal library. Never read or modify the user's Ghostty installation.
set -eu
cd "$(dirname "$0")/.."
destination="$PWD/src-tauri/vendor/libghostty-vt"
version=1.1.0
if test -f "$destination/lib/libghostty-vt.a" && test -f "$destination/include/ghostty/vt.h" &&
    test "$(cat "$destination/version")" = "$version"; then
  exit 0
fi
if test "$(uname -sm)" != "Darwin arm64"; then
  echo "This build targets Apple Silicon macOS." >&2
  exit 1
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/deploy-tower-ghostty.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
# Zig resolves generator paths relative to its physical working directory.
work=$(cd "$work" && pwd -P)
fetch_archive() {
  file=$1
  digest=$2
  address=$3
  if test -n "${DEPLOY_TOWER_ARCHIVES:-}" && test -f "$DEPLOY_TOWER_ARCHIVES/$file"; then
    cp "$DEPLOY_TOWER_ARCHIVES/$file" "$work/$file"
  else
    curl -fsSL --proto '=https' --max-time 240 --retry 2 "$address/$file" -o "$work/$file"
  fi
  (cd "$work" && printf '%s  %s\n' "$digest" "$file" | shasum -a 256 -c -)
  tar -xf "$work/$file" -C "$work"
}
source="https://release.files.ghostty.org/libghostty-vt/$version"
fetch_archive "libghostty-vt-$version.tar.gz" e6bc7f1299b57c74c61fbf8d8a05cc102974d0a848731dae568bb7a362eee570 "$source"
fetch_archive "libghostty-vt-$version-deps.tar.gz" a4165a3ad16193a0740eb77d1b1379d43cfd90f42d42a89bf74ce21794eb5ac8 "$source"
fetch_archive zig-aarch64-macos-0.17.1.tar.xz 75f1bc7a1e9852f17ec9a0c1895f767c4ec56d46bc8a834920eece1d0359dd8d https://ziglang.org/download/0.17.1
cd "$work/libghostty-vt-$version"
ZIG_GLOBAL_CACHE_DIR="$work/cache" "$work/zig-aarch64-macos-0.17.1/zig" build \
  --prefix "$work/install" --system "$work/libghostty-vt-$version-deps" \
  -Dtarget=aarch64-macos.13.0 -Dcpu=baseline -Doptimize=ReleaseSafe -Dsimd=false -Dstrip=true
mkdir -p "$destination/lib" "$destination/include"
cp "$work/install/lib/libghostty-vt.a" "$destination/lib/"
cp -R "$work/install/include/ghostty" "$destination/include/"
cp LICENSE "$destination/"
printf '%s\n' "$version" > "$destination/version"
