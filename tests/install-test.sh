#!/bin/sh
# Installs into a throw-away HOME and removes it again with the copied uninstall.sh. Needs a release
# build in $CARGO_TARGET_DIR (or target/). Run: sh tests/install-test.sh
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/mm-install-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# XDG_DATA_HOME honoured, --no-build accepted after another argument.
env -u PREFIX HOME="$tmp/home" XDG_DATA_HOME="$tmp/data" PATH="$PATH" sh "$repo/install.sh" --extra --no-build >/dev/null 2>&1 \
    || fail "install.sh --extra --no-build"
[ -x "$tmp/home/.local/bin/minice-monitor" ] || fail "binary not in ~/.local/bin"
[ -f "$tmp/data/applications/org.minice.Monitor.desktop" ] || fail ".desktop not under XDG_DATA_HOME"
[ -f "$tmp/data/icons/hicolor/scalable/apps/org.minice.Monitor.svg" ] || fail "icon not under XDG_DATA_HOME"
for size in 16 24 32 48 64 128 256; do
    [ -f "$tmp/data/icons/hicolor/${size}x${size}/apps/org.minice.Monitor.png" ] || fail "no ${size} px icon"
done
# One name everywhere: the app id, the .desktop file and the icon.
grep -qx "Icon=org.minice.Monitor" "$tmp/data/applications/org.minice.Monitor.desktop" || fail "Icon= is not org.minice.Monitor"
grep -qx "StartupWMClass=org.minice.Monitor" "$tmp/data/applications/org.minice.Monitor.desktop" || fail "StartupWMClass"
grep -q 'APP_ID: &str = "org.minice.Monitor"' "$repo/src/ui/mod.rs" || fail "app id changed"
[ -x "$tmp/data/minice-monitor/uninstall.sh" ] || fail "uninstall.sh not copied"
[ ! -e "$tmp/home/.local/share/applications" ] || fail "wrote to ~/.local/share although XDG_DATA_HOME is set"

# The copy removes everything without the repo.
(cd / && env -u PREFIX HOME="$tmp/home" XDG_DATA_HOME="$tmp/data" PATH="$PATH" sh "$tmp/data/minice-monitor/uninstall.sh" >/dev/null) \
    || fail "copied uninstall.sh"
[ ! -e "$tmp/home/.local/bin/minice-monitor" ] || fail "binary left"
[ ! -e "$tmp/data/minice-monitor" ] || fail "uninstall.sh copy left"
[ ! -e "$tmp/data/applications/org.minice.Monitor.desktop" ] || fail ".desktop left"
[ -z "$(find "$tmp/data/icons" -name 'org.minice.Monitor.*' 2>/dev/null)" ] || fail "icons left"

# Without XDG_DATA_HOME: ~/.local/share.
env -u PREFIX -u XDG_DATA_HOME HOME="$tmp/home2" PATH="$PATH" sh "$repo/install.sh" --no-build >/dev/null 2>&1 || fail "default install"
[ -x "$tmp/home2/.local/share/minice-monitor/uninstall.sh" ] || fail "default data dir"
echo "install-test: ok"
