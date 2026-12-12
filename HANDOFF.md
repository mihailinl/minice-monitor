# Handoff — minice-monitor

## Map of src/
- `main.rs` — flags (`--tab`, `--bench N [all|top|none]`, `--help`), starts `ui::run`.
- `data/` — system reading, no UI; every reader takes a `Root` (fixtures in tests).
  `cpu` (stat, L3 groups, clock, temp) · `mem` (meminfo, zram) · `gpu` (DRM sysfs, amdgpu.ids/pci.ids names)
  · `net` (/proc/net/dev, "today" state file) · `procs` (per-process table, kept-open /proc files)
  · `apps` (grouping into apps, process tree, labels) · `desktop` (.desktop index, icon lookup)
  · `kill` (pidfd signals, own-uid targets, `suspended`, `must_keep_running`) · `priority` (nice per thread, what works
  without root) · `details` (Properties, read once) · `reveal` (FileManager1.ShowItems, else xdg-open) · `disk`
  (/proc/diskstats, physical whole disks) · `swapctl` (per-app MemorySwapMax/MemoryLow via systemctl --user, own prefix
  drop-in `50-minice-monitor.conf` with HEADER line, memory.reclaim, /proc/swaps) · `services` (systemd --user over D-Bus: session bus, else $XDG_RUNTIME_DIR/bus;
  NOT the private socket: zbus 5.19 panics on it) · `sampler` (snapshot per tick on a thread; `DEMAND`, `BACKGROUND`).
- `history.rs` — 30 min ring buffers + chart bucketing. `format.rs` — number formatting.
- `config.rs` — `~/.config/minice-monitor/settings.conf` (key = value; `columns = cpu,memory,…`).
- `ui/` — iced 0.14 on minice-glass: `mod` (state, update, subscriptions, frame rate, service feed/actions, `off_thread`),
  `overview`, `processes` (table, tree), `columns` (Col, Columns set, widths, Cells = one row's values + sort),
  `freeze` (Ctrl pause of Processes/Services), `swap` (Memory & swap dialog), `history` (4 cards incl. Disk), `services` (tab + its menu), `menu` (row menu, generic
  `overlay`, submenus), `dialog` (End task / Force quit, Properties, Stop service; shared scrim+card), `chart`, `bars`,
  `card`, `parts` (segmented, table_pane/table_header/header_plate, scroll_style).

## Build / run
- `CARGO_TARGET_DIR=~/buildfs/cargo-targets/minice-monitor TMPDIR=~/buildfs/tmp cargo build --release`
- Test session (never the live desktop): `~/dev/minice-desktop/tools/vplasma.sh start monitor`, Minice theme:
  `MINICE_ONLY=org.minice.none tools/vplasma.sh exec monitor -- tools/apply-test.sh`.
- Launch/relaunch own instance: `~/buildfs/tmp/minice-vplasma/monitor-shots/run.sh [ENV=..]` (ARGS="--tab x", WAIT=s);
  it kills only the PID it started (app.pid). Input: `tools/vinput.sh monitor move X Y click left` (logical px).
- Screenshot: `tools/vplasma.sh shot monitor out.png`; window frame from `tools/vwindows.sh monitor`, ×1.25 for crop.
- CPU: ticks of `/proc/$(cat app.pid)/stat` fields 14+15 over 20 s; background = click the desktop first.
- End task tests only on own probes: `systemd-run --user --scope --unit=app-mmprobe-N -- sh -c '...'`. Find it by
  typing its PID in the search. For Properties/environment screenshots start the probe with `env -i A=b ...`:
  a probe that inherits the agent's environment would put its variables (tokens) on the screenshot.
- Services actions only on an own transient unit (`systemd-run --user --unit=mmprobe-svc sh -c 'exit 3'`: it stays
  listed because it failed; `systemctl --user reset-failed` it after). Never Start/Stop a real service.
- Stop: `tools/vplasma.sh stop monitor`.
- Installer check: `sh tests/install-test.sh` (throw-away HOME; needs a release build).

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

## Round 3 (2026-12-11): corners, right-click menu, features
- [x] Square header corner (d5355e3) + tab veil / dialog scrim follow the window radius (0 when maximized).
- [x] Row menu (Processes rows, Overview top processes): Open file location, Properties, Suspend/Resume, Priority ›,
  Copy ›, End task, Force quit. App row = all own processes; process row = its subtree. Suspended badge on rows.
- [x] Escape reaches the window even from the focused search field (event::listen_with filter `events`).
- [x] History Disk card; Services tab (user systemd services).
- [ ] Not done: column picker (6 columns fit; nothing to hide yet), chart-card right-click (nothing natural to put
  there), per-disk on Overview (the 5-card handoff layout has no room; per-disk rates sit beside History's Disk title).
- Cost (load ~7, kit HEAD of the day): Services 0.5 % focused / 0.2 % bg; History (4 charts) 2.8 / 0.5.

## Round 4 (2026-12-11): columns, per-app swap, Ctrl pause, icon
- [x] Column picker: right-click the titles; 19 columns (6 default), Name fixed, PID unsortable (as before). Swap is read
  from /proc/PID/status only while its column is on (sampler::WANT_SWAP), every 6th tick per pid (cost in noise).
- [x] Memory & swap dialog (row menu). Tests touch systemd only via `cargo test live_settings -- --ignored` on its own
  `app-mmtest-N.scope`. UI checks only on an own probe: `systemd-run --user --scope --unit=app-mmprobe-N -- env -i
  python3 -c '…'` (search its PID). NEVER Apply/Reset on real apps (the owner's Discord drop-in `50-no-swap.conf`).
  A drop-in applies to the running scope after daemon-reload (verified); runtime values of a transient scope live in
  /run/user/UID/systemd/transient/<unit>.d and vanish with it.
- [x] Hold Ctrl: Processes/Services lists pause ("Paused" pill), newest list lands on release, focus loss releases.
- [x] Icon: data/icons (handoff tile), hinted 16/24/32/48 in data/icons/src, `sh data/icons/src/render.sh`.
  xdg-toplevel-icon-v1: not cheap — winit 0.30.13 `set_window_icon` is a no-op on Wayland and raw-window-handle
  exposes no xdg_toplevel, so it needs a winit change; until then the dock icon comes from the installed .desktop.
- Left: app names taken from `python -c` scripts span lines in the table (apps::display uses the cmdline); the dialog
  and drop-in cut them to one line.

## Notes
- Kit requests filed in ~/dev/minice-glass/REQUESTS.md (damage cost, image tile, glass-watch wakeups, blur-before-resize).
- Process tree (owner): indent 28 + 18/level, capped at depth 8, guide lines.
