#!/bin/sh
# Install Minice Monitor for the current user: ~/.local/bin, the .desktop entry and the icon.
# Usage: ./install.sh [--no-build]     (PREFIX=~/.local by default; nothing is written outside it)
set -eu
cd "$(dirname "$0")"
PREFIX=${PREFIX:-"$HOME/.local"}
TARGET=${CARGO_TARGET_DIR:-target}

if [ "${1:-}" != "--no-build" ]; then
    cargo build --release
fi
BIN="$TARGET/release/minice-monitor"
[ -x "$BIN" ] || { echo "install.sh: $BIN not found (build first, or unset --no-build)" >&2; exit 1; }

install -Dm755 "$BIN" "$PREFIX/bin/minice-monitor"
install -Dm644 data/org.minice.Monitor.desktop "$PREFIX/share/applications/org.minice.Monitor.desktop"
install -Dm644 data/icons/org.minice.Monitor.svg "$PREFIX/share/icons/hicolor/scalable/apps/org.minice.Monitor.svg"

# Let menus see the new entry at once (optional). No icon cache is written: a stale user cache would hide
# icons other apps install later.
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$PREFIX/share/applications" || true

echo "Installed: $PREFIX/bin/minice-monitor"
case ":$PATH:" in *":$PREFIX/bin:"*) ;; *) echo "Note: $PREFIX/bin is not on your PATH." ;; esac
