#!/usr/bin/env bash
# Monitor in the session's language, for checking a translation: each state on a compositor screenshot, cropped to
# the window plus 32 logical px, in a vplasma test session (never the live desktop).
#   tools/lang-shots.sh SESSION [NAME...]   -> $OUT/NAME.png (default all: overview processes menu properties swap
#                                              priority frozen services history)
# Start the session in Russian with `MINICE_VPLASMA_LANG=ru_RU ~/dev/minice-desktop/tools/vplasma.sh start SESSION`;
# MINICE_LANG=en shows the same states in English. Env: OUT (default ~/buildfs/tmp/monitor-shots/lang), BIN (default
# the release build), SCALE (the session's, 1.25). Input goes through vinput.sh (the session's own KWin); the rows
# clicked are the first rows of the Processes table, whatever they are.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
session=${1:?session}; shift
names=("$@"); [[ ${#names[@]} -gt 0 ]] || names=(overview processes menu properties swap priority frozen services history)
OUT=${OUT:-$HOME/buildfs/tmp/monitor-shots/lang}; mkdir -p "$OUT"
BIN=${BIN:-${CARGO_TARGET_DIR:-$HOME/buildfs/cargo-targets/minice-monitor}/release/minice-monitor}
SCALE=${SCALE:-1.25}
VD=$HOME/dev/minice-desktop/tools
VRUN=$HOME/dev/minice-files/tools/vrun.sh
envs=(); [[ -n ${MINICE_LANG:-} ]] && envs+=("MINICE_LANG=$MINICE_LANG")
px() { python3 -c "print(round($1 * $SCALE))"; }
start() { # TAB
  "$VRUN" "$session" monitor-lang -- env "${envs[@]}" "$BIN" --tab "$1" >/dev/null
  sleep 5
  read -r x y w h < <("$VD/vwindows.sh" "$session" | awk '$1 == "org.minice.Monitor" { print $2, $3, $4, $5; exit }')
}
input() { "$VD/vinput.sh" "$session" "$@" >/dev/null 2>&1; }
shoot() { # NAME
  local full=$OUT/$1-full.png m=32
  "$VD/vplasma.sh" shot "$session" "$full" >/dev/null
  magick "$full" -crop "$(px $((w + 2 * m)))x$(px $((h + 2 * m)))+$(px $((x - m)))+$(px $((y - m)))" +repage "$OUT/$1.png"
  # the margin shows the session's desktop, whose icons are the owner's real Desktop folder: blur it past reading
  magick "$OUT/$1.png" -blur 0x16 \( "$OUT/$1.png" -crop "$(px "$w")x$(px "$h")+$(px $m)+$(px $m)" +repage \) -geometry "+$(px $m)+$(px $m)" -composite "$OUT/$1.png"
  rm -f "$full"
  echo "$OUT/$1.png"
}
stop() { "$VRUN" "$session" monitor-lang stop; sleep 1; }
row() { echo $((x + 200)) $((y + 112 + 41 * ($1 - 1))); } # the Nth row of the Processes table (logical px)
# A probe of our own for Properties and Memory & swap (HANDOFF: never another process's details on a screenshot): a
# `sleep` in its own app scope with an empty environment, found by typing its PID into the search field.
unit=app-mmprobe-lang-$$
probe() {
  systemd-run --user --scope --quiet --unit="$unit" -- env -i A=b sleep 600 >/dev/null 2>&1 &
  sleep 1
  pid=$(head -1 "/sys/fs/cgroup/user.slice/user-$(id -u).slice/user@$(id -u).service/app.slice/$unit.scope/cgroup.procs")
  input move $((x + 816)) $((y + 26)) click left wait 200 type "$pid" wait 1200
}
trap 'systemctl --user stop "$unit.scope" 2>/dev/null || true' EXIT
for n in "${names[@]}"; do
  case $n in
    overview | services | history) start "$n"; shoot "$n" ;;
    processes) start processes; shoot processes ;;
    menu) start processes; read -r rx ry < <(row 1); input move "$rx" "$ry" click right wait 400; shoot menu ;;
    properties) start processes; probe; read -r rx ry < <(row 1); input move "$rx" "$ry" click left wait 200 keydown 56 key 28 keyup 56 wait 600; shoot properties ;;
    swap) start processes; probe; read -r rx ry < <(row 1); input move "$rx" "$ry" click right wait 400 move $((rx + 60)) $((ry + 173)) wait 200 click left wait 800; shoot swap ;;
    priority) start processes; probe; read -r rx ry < <(row 1); input move "$rx" "$ry" click right wait 400 move $((rx + 60)) $((ry + 139)) wait 700; shoot priority ;;
    frozen) start processes; input move $((x + w / 2)) $((y + h - 60)) click left wait 300 keydown 29 wait 4000 keyup 29 & sleep 1.5; shoot frozen; wait ;;
    *) echo "unknown shot $n" >&2; exit 2 ;;
  esac
  stop
done
