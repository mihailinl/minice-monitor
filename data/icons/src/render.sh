#!/bin/sh
# Renders the hicolor PNGs from the SVGs (needs resvg). Run from anywhere:
#   sh data/icons/src/render.sh
# 16, 24 and 32 come from drawings made on their own pixel grid (lines on
# whole pixels); 48 and up from the full drawing.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../hicolor"
for s in 16 24 32 48; do mkdir -p "$out/${s}x${s}/apps"; resvg -w $s -h $s "$here/org.minice.Monitor-$s.svg" "$out/${s}x${s}/apps/org.minice.Monitor.png"; done
for s in 64 128 256; do mkdir -p "$out/${s}x${s}/apps"; resvg -w $s -h $s "$here/../org.minice.Monitor.svg" "$out/${s}x${s}/apps/org.minice.Monitor.png"; done
