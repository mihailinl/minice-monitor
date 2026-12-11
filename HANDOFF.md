# Handoff — minice-monitor

## Map of src/
- `main.rs` — flags (`--tab`, `--bench N [all|top|none]`, `--help`), starts `ui::run`.
- `data/` — system reading, no UI; every reader takes a `Root` (fixtures in tests).
  `cpu` (stat, L3 groups, clock, temp) · `mem` (meminfo, zram) · `gpu` (DRM sysfs, amdgpu.ids/pci.ids names)
  · `net` (/proc/net/dev, "today" state file) · `procs` (per-process table, kept-open /proc files)
  · `apps` (grouping into apps, process tree, labels) · `desktop` (.desktop index, icon lookup)
  · `kill` (pidfd signals, own-uid targets) · `sampler` (snapshot per tick on a thread; `DEMAND`, `BACKGROUND`).
- `history.rs` — 30 min ring buffers + chart bucketing. `format.rs` — number formatting.
- `ui/` — iced 0.14 on minice-glass: `mod` (state, update, subscriptions, frame rate), `overview`,
  `processes` (table, tree, End task dialog), `history`, `chart` (gliding canvas), `bars`, `card`, `parts`.

## Build / run
- `CARGO_TARGET_DIR=~/buildfs/cargo-targets/minice-monitor TMPDIR=~/buildfs/tmp cargo build --release`
- Test session (never the live desktop): `~/dev/minice-desktop/tools/vplasma.sh start monitor`, Minice theme:
  `MINICE_ONLY=org.minice.none tools/vplasma.sh exec monitor -- tools/apply-test.sh`.
- Launch/relaunch own instance: `~/buildfs/tmp/minice-vplasma/monitor-shots/run.sh [ENV=..]` (ARGS="--tab x", WAIT=s);
  it kills only the PID it started (app.pid). Input: `tools/vinput.sh monitor move X Y click left` (logical px).
- Screenshot: `tools/vplasma.sh shot monitor out.png`; window frame from `tools/vwindows.sh monitor`, ×1.25 for crop.
- CPU: ticks of `/proc/$(cat app.pid)/stat` fields 14+15 over 20 s; background = click the desktop first.
- End task tests only on own probes: `systemd-run --user --scope --unit=app-mmprobe-N -- sh -c '...'`.
- Stop: `tools/vplasma.sh stop monitor`.

## Open items (round 2, coordinator 2026-12-11)
1. [~] Cost: focused ≤3 %, background ≤0.5 %. Baseline (tiny-skia): Overview focused ~19 %, bg 0.8–1.4 %.
   Found: vendored iced_tiny_skia treats uncached geometry as changed every frame (REQUESTS.md round 2) -> full repaint.
   Done here: caches for grid/bars/card edge, 12.5 fps glides, slower bg table. On kit HEAD 4407a85 (load ~20):
   Overview 15.5 % focused / 0.76 % bg, Processes 2.2 / 0.86, History 5.2 / 0.50. With the kit fix simulated:
   Overview 5.4 / 0.56, History 1.9 / 0.40, Processes 2.1 / 1.1 (before the 4 s bg table). wgpu: 3.4 / 0.36 but
   96 MB RSS and washed-out alpha. Next: re-measure when the kit lands the Live/Group damage fix.
2. [x] Single instance (D-Bus org.minice.Monitor, 67d4c9a): second launch raises the window and switches tab.
3. [x] Stock dark Breeze check; End task button clipped at the top — align with search field.
4. [x] Public README (screenshots) + install.sh / uninstall.sh (~/.local).

## Notes
- Kit requests filed in ~/dev/minice-glass/REQUESTS.md (damage cost, image tile, glass-watch wakeups, blur-before-resize).
- Process tree (owner): indent 28 + 18/level, capped at depth 8, guide lines.
