#!/bin/sh
# Remove what install.sh put in place (same PREFIX / XDG_DATA_HOME rules). Works from the repo or from the
# copy install.sh leaves in $XDG_DATA_HOME/minice-monitor/ (default ~/.local/share/minice-monitor/).
# --purge also removes the small state file ("Today" network totals) and the settings (shown columns).
set -eu
PREFIX=${PREFIX:-"$HOME/.local"}
DATA=${XDG_DATA_HOME:-"$PREFIX/share"}
purge=0
for arg in "$@"; do
    [ "$arg" = "--purge" ] && purge=1
done
rm -f "$PREFIX/bin/minice-monitor" \
      "$DATA/applications/org.minice.Monitor.desktop" \
      "$DATA/icons/hicolor/scalable/apps/org.minice.Monitor.svg" \
      "$DATA/minice-monitor/uninstall.sh"
for size in 16 24 32 48 64 128 256; do
    rm -f "$DATA/icons/hicolor/${size}x${size}/apps/org.minice.Monitor.png"
done
rmdir "$DATA/minice-monitor" 2>/dev/null || true
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$DATA/applications" || true
if [ "$purge" = 1 ]; then
    rm -rf "${XDG_STATE_HOME:-$HOME/.local/state}/minice-monitor"
    rm -rf "${XDG_CONFIG_HOME:-$HOME/.config}/minice-monitor"
fi
echo "Removed Minice Monitor from $PREFIX"
