#!/usr/bin/env bash
# Builds a type-2 AppImage of rustyfiles from this tree, for the machine it runs on (x86_64 or aarch64).
# Usage: packaging/linux/build-appimage.sh
# Output: target/linux-appimage/rustyfiles-<version>-<x86_64|aarch64>.AppImage
#
# The AppImage tooling is cached in $APPIMAGE_TOOLS_DIR (or ~/.cache/rustyfiles-appimage).
# If the download needs a proxy, set https_proxy or http_proxy before running.
set -euo pipefail

ROOT="$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd)"
cd "$ROOT"

VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
TOOLS="${APPIMAGE_TOOLS_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/rustyfiles-appimage}"
mkdir -p "$TOOLS"
# The image is for the machine that builds it: cargo builds for the host, and the tool must run there too (issue 3943: aarch64).
MACHINE="$(uname -m)"
TOOL="$TOOLS/appimagetool-$MACHINE.AppImage"
RUNTIME="$TOOLS/runtime-$MACHINE"

# The AppImage tool and the runtime it puts in front of the image: each a named release, checked against its SHA-256. The tool
# runs in the release build and the runtime ships inside the AppImage, so neither may change under us (their "continuous"
# downloads are replaced in place). To move to a newer one, change the addresses and the sums together.
TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$MACHINE.AppImage"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$MACHINE"
case "$MACHINE" in
  x86_64)
    TOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
    RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
    ;;
  aarch64)
    TOOL_SHA256="f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158"
    RUNTIME_SHA256="00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444"
    ;;
  *)
    echo "No AppImage tool is pinned for $MACHINE (only x86_64 and aarch64)" >&2
    exit 1
    ;;
esac

# fetch <address> <file> <sha256>: a cached file with the right sum is kept; anything else is downloaded and must match.
fetch() {
  if [ ! -f "$2" ] || ! echo "$3  $2" | sha256sum -c --status; then
    curl -fsSL -o "$2" "$1"
    echo "$3  $2" | sha256sum -c
  fi
}
fetch "$TOOL_URL" "$TOOL" "$TOOL_SHA256"
chmod +x "$TOOL"
fetch "$RUNTIME_URL" "$RUNTIME" "$RUNTIME_SHA256"

cargo build --release --locked -p rf-app --bin rustyfiles

OUT_DIR="$ROOT/target/linux-appimage"
APPDIR="$OUT_DIR/RustyFiles.AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" \
         "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
         "$APPDIR/usr/share/icons/hicolor/scalable/apps" \
         "$APPDIR/usr/share/doc/rustyfiles"

install -m 755 target/release/rustyfiles "$APPDIR/usr/bin/rustyfiles"
install -m 644 crates/rf-app/assets/rustyfiles.png "$APPDIR/usr/share/icons/hicolor/256x256/apps/rustyfiles.png"
install -m 644 crates/rf-app/assets/rustyfiles.svg "$APPDIR/usr/share/icons/hicolor/scalable/apps/rustyfiles.svg"
install -m 644 packaging/linux/copyright "$APPDIR/usr/share/doc/rustyfiles/copyright"
install -m 644 "$APPDIR/usr/share/icons/hicolor/256x256/apps/rustyfiles.png" "$APPDIR/rustyfiles.png"
cp "$APPDIR/rustyfiles.png" "$APPDIR/.DirIcon"

# The root desktop entry is what AppImage integration installs: Exec is the bare program
# name, which AppRun resolves from the bundled usr/bin.
sed 's|^Exec=.*|Exec=rustyfiles %U|' packaging/linux/rustyfiles.desktop > "$APPDIR/rustyfiles.desktop"
cp "$APPDIR/rustyfiles.desktop" "$APPDIR/usr/share/applications/rustyfiles.desktop"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
exec "$HERE/usr/bin/rustyfiles" "$@"
EOF
chmod 755 "$APPDIR/AppRun"

# APPIMAGE_EXTRACT_AND_RUN lets appimagetool run without FUSE (default on: safe on CI runners).
APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}" ARCH="$MACHINE" "$TOOL" \
  --no-appstream --runtime-file "$RUNTIME" "$APPDIR" "$OUT_DIR/rustyfiles-${VER}-${MACHINE}.AppImage"
echo "Built $OUT_DIR/rustyfiles-${VER}-${MACHINE}.AppImage"
