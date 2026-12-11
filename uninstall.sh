#!/bin/sh
# Remove what install.sh put in place. --purge also removes the small state file ("Today" network totals).
set -eu
PREFIX=${PREFIX:-"$HOME/.local"}
rm -f "$PREFIX/bin/minice-monitor" \
      "$PREFIX/share/applications/org.minice.Monitor.desktop" \
      "$PREFIX/share/icons/hicolor/scalable/apps/org.minice.Monitor.svg"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$PREFIX/share/applications" || true
if [ "${1:-}" = "--purge" ]; then
    rm -rf "${XDG_STATE_HOME:-$HOME/.local/state}/minice-monitor"
fi
echo "Removed Minice Monitor from $PREFIX"
