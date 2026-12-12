#!/usr/bin/env bash
# How Monitor animates on a fast screen, in a test session (never the live desktop): frame pacing focused (glass
# tools/frame-pace.sh) and cost focused and in the background (glass tools/frame-cost.sh), per tab and binary.
#   tools/anim-bench.sh SESSION HZ NAME=BIN [NAME=BIN ...]       Env: TABS (overview history processes), SECS (10),
#                                                                CLICK (a point on the desktop of that output)
# The window opens on the output under the pointer: put the pointer there first (vinput move X Y).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
session=${1:?session}; hz=${2:?hz}; shift 2
GLASS=${GLASS:-$here/../../minice-glass/tools}
VINPUT=${VINPUT:-$HOME/dev/minice-desktop/tools/vinput.sh}
SECS=${SECS:-10}; TABS=${TABS:-overview history processes}; CLICK=${CLICK:-3900 1100}
for tab in $TABS; do
  for spec in "$@"; do
    name=${spec%%=*}; bin=${spec#*=}
    pace=$(SECS=$SECS "$GLASS/frame-pace.sh" "$session" "$hz" -- "$bin" --tab "$tab")
    fps=$(sed -n 's/^frames: \([0-9.]*\).*/\1/p' <<<"$pace")
    echo "$name $tab pacing: $pace"
    echo "$name $tab focused: $(SECS=$SECS FPS=${fps:-0} "$GLASS/frame-cost.sh" "$session" -- "$bin" --tab "$tab")"
    # shellcheck disable=SC2086
    echo "$name $tab background: $(SECS=$SECS WARM=6 PRE="$VINPUT $session move $CLICK click left" "$GLASS/frame-cost.sh" "$session" -- "$bin" --tab "$tab")"
  done
done
