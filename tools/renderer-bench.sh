#!/usr/bin/env bash
# What a renderer costs, in a test session (never the live desktop): Monitor is started fresh on each tab, measured
# focused (a new window has the focus), then in the background (a click on the desktop), and stopped by its PID.
#   tools/renderer-bench.sh SESSION NAME=BIN [NAME=BIN ...]     Env: SECS (20), REPS (1), TABS, CLICK ("40 300")
# Prints one line per measurement:  NAME TAB focused|background cpu% rss_MiB pss_MiB
# and with FRAMES=1 first:          NAME TAB frames first_frame_ms commits/s
# (WAYLAND_DEBUG run: the toplevel surface's first buffer after exec, then that surface's commits over 10 s).
# CPU = utime+stime of /proc/PID/stat over SECS. The binaries alternate within a tab, so a change of load hits both.
set -euo pipefail
session=${1:?session}; shift
(( $# )) || { echo "usage: renderer-bench.sh SESSION NAME=BIN ..." >&2; exit 2; }
VPLASMA=${VPLASMA:-$HOME/dev/minice-desktop/tools/vplasma.sh}
VINPUT=${VINPUT:-$HOME/dev/minice-desktop/tools/vinput.sh}
SECS=${SECS:-20}; REPS=${REPS:-1}; TABS=${TABS:-overview processes history}; CLICK=${CLICK:-40 300}
dir=${TMPDIR:-$HOME/buildfs/tmp}/renderer-bench-$session; mkdir -p "$dir"
tck=$(getconf CLK_TCK)
pid=
stop() { [[ -n $pid ]] && kill "$pid" 2>/dev/null && for _ in $(seq 30); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done; pid=; }
trap stop EXIT

# start BIN TAB [env...]: the app's PID in $pid, its start time (ns) in $dir/start
start() {
  local bin=$1 tab=$2; shift 2
  rm -f "$dir/pid"
  "$VPLASMA" exec "$session" -- bash -c 'date +%s%N > "$0/start"; echo $$ > "$0/pid"; exec env "$@"' \
    "$dir" "$@" "$bin" --tab "$tab" >"$dir/log" 2>&1 &
  for _ in $(seq 50); do [[ -s $dir/pid ]] && break; sleep 0.1; done
  pid=$(cat "$dir/pid")
}
ticks() { awk '{ print $14 + $15 }' "/proc/$pid/stat"; }
cpu() { local a b; a=$(ticks); sleep "$SECS"; b=$(ticks); awk -v d=$((b - a)) -v s="$SECS" -v t="$tck" 'BEGIN { printf "%.2f", 100 * d / (s * t) }'; }
mem() { awk '/^Rss:/ { r = $2 } /^Pss:/ { p = $2 } END { printf "%.0f %.0f", r / 1024, p / 1024 }' "/proc/$pid/smaps_rollup"; }

if [[ ${FRAMES:-0} == 1 ]]; then
  for tab in $TABS; do
    for spec in "$@"; do
      name=${spec%%=*}; bin=${spec#*=}
      start "$bin" "$tab" WAYLAND_DEBUG=1
      sleep 15; stop
      # WAYLAND_DEBUG stamps are the wall clock's time of day (UTC), in microseconds
      t0=$(cat "$dir/start")
      awk -v t0="$t0" '
        function us(s) { gsub(/[\[\]]/, "", s); split(s, a, ":"); return ((a[1] * 60 + a[2]) * 60 + a[3]) * 1e6 }
        BEGIN { day = 86400e6; t0us = (t0 / 1000) % day }
        /get_xdg_surface\(/ && !surf { match($0, /wl_surface#[0-9]+\)/); surf = substr($0, RSTART, RLENGTH - 1) }
        # Mesa tags its own lines with its queue ("{mesa vk display queue}  -> wl_surface#22.attach(...)")
        surf && !first && index($0, "-> " surf ".attach(wl_buffer#") { first = us($1) }
        first && index($0, "-> " surf ".commit(") { t = us($1); if (t - first > 5e6 && t - first <= 15e6) n++ }
        END { printf "%.0f %.1f\n", (first - t0us) / 1000, n / 10 }' "$dir/log" | {
        read -r ff rate; echo "$name $tab frames $ff ms first frame, $rate commits/s (5-15 s)"; }
    done
  done
fi

for rep in $(seq "$REPS"); do
  for tab in $TABS; do
    for spec in "$@"; do
      name=${spec%%=*}; bin=${spec#*=}
      start "$bin" "$tab"
      sleep 8
      f=$(cpu); m=$(mem)
      echo "$name $tab focused $f $m"
      # shellcheck disable=SC2086
      "$VINPUT" "$session" move $CLICK click left >/dev/null 2>&1
      sleep 3
      b=$(cpu); m=$(mem)
      echo "$name $tab background $b $m"
      stop; sleep 1
    done
  done
done
