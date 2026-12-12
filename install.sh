#!/bin/sh
# Install Minice Monitor for the current user: the binary, the .desktop entry, the icon, and a copy of
# uninstall.sh (so it can be removed without this repo).
# Usage: ./install.sh [--no-build]
#   PREFIX (default ~/.local) gets bin/; the data files go to $XDG_DATA_HOME when it is set, else $PREFIX/share.
#   Nothing is written outside those two places.
set -eu
cd "$(dirname "$0")"
PREFIX=${PREFIX:-"$HOME/.local"}
DATA=${XDG_DATA_HOME:-"$PREFIX/share"}
TARGET=${CARGO_TARGET_DIR:-target}

build=1
for arg in "$@"; do
    case "$arg" in
        --no-build) build=0 ;;
        *) echo "install.sh: ignoring unknown argument '$arg'" >&2 ;;
    esac
done

if [ "$build" = 1 ]; then
    cargo build --release
fi
BIN="$TARGET/release/minice-monitor"
[ -x "$BIN" ] || { echo "install.sh: $BIN not found (build first, or drop --no-build)" >&2; exit 1; }

install -Dm755 "$BIN" "$PREFIX/bin/minice-monitor"
install -Dm644 data/org.minice.Monitor.desktop "$DATA/applications/org.minice.Monitor.desktop"
install -Dm644 data/icons/org.minice.Monitor.svg "$DATA/icons/hicolor/scalable/apps/org.minice.Monitor.svg"
# Hinted PNGs for the small sizes (a scaled SVG blurs at 16-48 px).
for size in 16 24 32 48 64 128 256; do
    install -Dm644 "data/icons/hicolor/${size}x${size}/apps/org.minice.Monitor.png" \
        "$DATA/icons/hicolor/${size}x${size}/apps/org.minice.Monitor.png"
done
install -Dm755 uninstall.sh "$DATA/minice-monitor/uninstall.sh"

# Let menus see the new entry at once (optional). No icon cache is written: a stale user cache would hide
# icons other apps install later.
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$DATA/applications" || true

echo "Installed: $PREFIX/bin/minice-monitor (remove with $DATA/minice-monitor/uninstall.sh)"
case ":$PATH:" in *":$PREFIX/bin:"*) ;; *) echo "Note: $PREFIX/bin is not on your PATH." ;; esac
