# Handoff — minice-monitor

## Map of src/
- `main.rs` — flags (`--tab`, `--bench N [all|top|none]`, `--help`), starts `ui::run`.
- `data/` — system reading, no UI; every reader takes a `Root` (fixtures in tests).
  `cpu` (stat, L3 groups, clock, temp) · `mem` (meminfo, zram) · `gpu` (DRM sysfs, amdgpu.ids/pci.ids names)
  · `net` (/proc/net/dev, "today" state file) · `procs` (per-process table, kept-open /proc files)
  · `apps` (grouping into apps, process tree, labels) · `desktop` (.desktop index, icon lookup)
  · `kill` (pidfd signals, own-uid targets, `suspended`, `must_keep_running`) · `priority` (nice per thread, what works
  without root) · `details` (Properties, read once) · `reveal` (FileManager1.ShowItems, else xdg-open) · `disk`
  (/proc/diskstats, physical whole disks) · `fans` (hwmon fans and pumps: Kind, BOARD_HEADERS, cpu_fan role,
  empty headers) · `notify` (org.freedesktop.Notifications) · `swapctl` (per-app MemorySwapMax/MemoryLow via systemctl --user, own prefix
  drop-in `50-minice-monitor.conf` with HEADER line, memory.reclaim, /proc/swaps) · `services` (systemd --user over D-Bus: session bus, else $XDG_RUNTIME_DIR/bus;
  NOT the private socket: zbus 5.19 panics on it) · `sampler` (snapshot per tick on a thread; `DEMAND`, `BACKGROUND`).
- `history.rs` — 30 min ring buffers + chart bucketing. `format.rs` — number formatting (КБ/МБ/ГБ, decimal comma, ч/мин/с
  and "9 дек" in Russian). `lang.rs` — Russian (below).
- `config.rs` — `~/.config/minice-monitor/settings.conf` (key = value; `columns = cpu,memory,…`).
- `ui/` — iced 0.14 on minice-glass: `mod` (state, update, subscriptions, frame rate, service feed/actions, `off_thread`),
  `overview`, `fans` (Cooling card, fan/pump pictures, CPU/GPU cooling lines, menu, Rename dialog, pump alarm), `processes` (table, tree), `columns` (Col, Columns set, widths, Cells = one row's values + sort),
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
- Renderer: wgpu by default (tiny-skia without a GPU, `ICED_BACKEND=tiny-skia`, or `--no-default-features`).
  Cost per renderer: `tools/renderer-bench.sh monitor tiny=BIN wgpu=BIN` (`FRAMES=1 REPS=3`; ~20 min).

## Open items (round 2, coordinator 2026-12-11)
1. [~] Cost: focused ≤3 %, background ≤0.5 %. Baseline (tiny-skia): Overview focused ~19 %, bg 0.8–1.4 %.
   Found: vendored iced_tiny_skia treats uncached geometry as changed every frame (REQUESTS.md round 2) -> full repaint.
   Done here: caches for grid/bars/card edge, 12.5 fps glides, slower bg table. On kit HEAD 4407a85 (load ~20):
   Overview 15.5 % focused / 0.76 % bg, Processes 2.2 / 0.86, History 5.2 / 0.50. With the kit fix simulated:
   Overview 5.4 / 0.56, History 1.9 / 0.40, Processes 2.1 / 1.1 (before the 4 s bg table). wgpu: 3.4 / 0.36 but
   96 MB RSS and washed-out alpha. Next: re-measure when the kit lands the Live/Group damage fix.
   -> [x] Round 5: wgpu is the default now; focused 0.9-2.1 %, background 0.2-0.6 % (table below).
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
- Fixed on the way: `python3 -c "code"` was named after its code (several lines); now `python3` (`-m mod` = mod).

## Round 5 (2026-12-11): renderer
- [x] wgpu by default (c5ba85d), tiny-skia as the fallback, like Files. `tools/renderer-bench.sh` in the session
  `monitor` (2560x1440 at 125 %, window 1180x740, 3 runs each, medians, load 3-16):

  | tab | renderer | focused CPU | background CPU | RSS / PSS MiB | first frame | commits/s |
  |---|---|---|---|---|---|---|
  | Overview | tiny-skia | 5.8 % | 0.65 % | 35 / 26 | 71 ms | 13 |
  | Overview | wgpu | 2.05 % | 0.35 % | 94 / 44 | 114 ms | 13 |
  | Processes | tiny-skia | 2.4 % | 1.0 % | 44 / 34 | 86 ms | 1 |
  | Processes | wgpu | 1.75 % | 0.55 % | 110 / 58 | 129 ms | 1.2 |
  | History | tiny-skia | 2.8 % | 0.45 % | 32 / 23 | 50 ms | 9 |
  | History | wgpu | 0.85 % | 0.2 % | 89 / 38 | 89 ms | 9 |

  Stripped binary 15.9 MB (tiny-skia only) vs 21.9 MB. Same frame rate on both; wgpu takes a third to two thirds of
  the CPU, +18-24 MiB PSS, +40 ms to the first frame. Processes' CPU is mostly reading /proc (same for both).
- [x] Glass identical on both (compositor screenshots, Overview, same window position): body gap, header, cards,
  bottom edge equal to the level; the selected tab pill differed (tiny-skia drew the shadow under the translucent
  quad: 94 vs 64 grey). Fixed in glass's iced_tiny_skia (shadow only outside its quad): now 66 vs 64.
- winit in glass also drops events for released outputs/keyboards/touch now (glass vendor/README.md); Monitor never
  asks winit for a monitor.

## Round 6 (2026-12-12): Cooling (handoff v8 §5; coordinator notes v7 -> v8)
- [x] Overview in four columns: CPU (3) + Memory; GPU, Network, Cooling, Top processes. CPU card: clock · temp, then
  CPU fan (AIO: radiator) · pump. GPU card: its fan or "Stopped" (still, muted).
- [x] Cooling card: pump and fan rows, "N of M spinning" (fans only, empty headers not counted), "Liquid N °C" when
  the cooler reports it, "Pump stopped" in red; big 44 px pump (else the CPU fan) turning.
- [x] data/fans.rs: hwmon fan*_input/_label/_max, keys `chip.device.fanN` (stable across boots), rescan every 10 s.
  Kind fan/pump: label (pump/AIO/WP) or BOARD_HEADERS; CPU-fan role: user pick > table > CPU label > none (never a
  pump or a card). Owner's board (ASRock B850M Pro RS WiFi, nct6799 at a changing hwmonN): fan1 = Pump (5.6-5.9k
  RPM at 92 %), fan2 = "Radiator" (CPU-fan role), fan3/fan5 empty headers (hidden; "Show empty headers"), fan4,
  fan7 chassis (unnamed until he renames them), amdgpu fan1 = GPU. Fixture test `the_owners_board`.
- [x] Stopped pump: red picture, "Stopped", full red bar, CPU card's pump red; one desktop notification per stop
  (two samples at 0, re-armed when it turns). Seen in the session with a fixture: `MINICE_MONITOR_FANS_ROOT=DIR`
  (DIR/sys/class/hwmon/..., e.g. ~/buildfs/tmp/mm-bench/fans-stopped; never stop a real pump).
- [x] Menus: row: Rename…, Show as pump / fan, Use as CPU fan; card: Show empty headers. settings.conf:
  `fan.<key>.name`, `fan.<key>.kind`, `fan.cpu`, `fans.show_empty`. Rename dialog: Enter saves, empty = sensor's name.
- Motion: a fan turns once per 1150/RPM s, a pump per 1600/RPM s, by a per-sensor angle; only focused and without
  reduced motion; at most 24° a frame and 25 frames a second (a faster picture turns at 600°/s; the number is true).
- Cost (session, load ~14, wgpu): Overview focused 2.4 -> 4.9 % with everything turning, background 0.30 -> 0.45 %;
  History 0.9 -> 1.1 / 0.2 -> 0.35; Processes 1.8 -> 2.05 / 0.6 -> 0.75. Board fans are read every second only
  while Overview is in front (nct6775 refreshes all registers per read: ~0.3 % of a core at 1 Hz), else every 5 s.
- Open: Liquid temperature is untested on real hardware (no USB AIO here; fixture only). The owner's fan4/fan7
  names wait for him. Overview focused is above the old 3 % goal while fans turn: lower MIN_FRAME_MS's rate or
  STEP_DEG if he finds it too much (ui/fans.rs).

## Round 7 (2026-12-12): smooth motion (owner: "not smooth"; DP-1 is 2560x1440 at 260 Hz, HDMI-A-1 1920x1080 at 190)
- [x] Every animation follows the display's frame callbacks (glass `frames()`), by elapsed time: charts glided at
  12.5 frames a second, fans at 25, tab/menu/dialog transitions at a 60 Hz timer (a timer's frames land 4 or 5
  refreshes apart on a 260 Hz screen). `ui::pace_of`: the screen's frames for transitions, Overview (glide, bars,
  fans) and History 1 min; History 5 / 30 min by a 60 / 250 ms timer (a step under a quarter of a device pixel);
  no frames at all when nothing moves (or in the background: `moving()` needs focus).
- [x] The glide is continuous: one step per `SAMPLE_PERIOD` at an even speed, carried over when a sample lands
  before it finished (`glide_at`, `next_glide_from`; was 950 ms of glide, a 50 ms stop, then a jump). Fans keep
  their angle advance by frame time; 600 deg/s stays the top picture speed (`MAX_DEG_S`).
- [x] Cost cut in glass's iced_wgpu (meshes resolved only where they are, mesh-only layers in one pass): GPU per
  frame 1.0-1.5 -> 0.31-0.35 ms, CPU per frame 1.56 -> 1.0 ms (Overview, 1475x925 px).
- `tools/anim-bench.sh SESSION HZ before=BIN now=BIN` in a session whose output runs at 260 Hz
  (`kscreen-doctor output.Virtual-0.addCustomMode.2560.1440.260000.full`, then `output.Virtual-0.mode.N`; glass README).
  2026-12-12, load 28-46 (other sessions building), medians of one run each:

  | tab | build | frames/s, cadence | focused CPU | background CPU | GPU ms/s | RSS / PSS MiB | VRAM MiB |
  |---|---|---|---|---|---|---|---|
  | Overview | before | 26, 10-11 refreshes apart | 13.6 % (6.3 at load ~10) | 1.6 % | 38 | 96 / 49 | 107 |
  | Overview | now | 260, every refresh (1299 of 1299) | 40.6 % (26.1 at load ~10) | 0.7 % | 90 | 94 / 47 | 94 |
  | History 5 min | before | 8.8 | 1.2 % | 0.3 % | 3.1 | 89 / 42 | 100 |
  | History 5 min | now | 17.4 (quarter-pixel steps) | 2.0 % | 0.4 % | 4.3 | 89 / 42 | 84 |
  | Processes | before / now | 1 a second (no motion) | 2.5 / 2.9 % | 1.8 / 1.4 % | 1.8 / 0.5 | 105 / 58, 98 / 51 | 123 / 87 |

  Frame callback to commit: 0.8-0.95 ms median, 1.3-2.0 ms p99 (of the 3.85 ms a 260 Hz frame has). The session's
  KWin spends 10-20 % of a core compositing 260 frames a second. Present mode: Fifo (`AutoVsync`; Mesa paces it with
  wp_fifo_v1); `ICED_PRESENT_MODE=mailbox` paced worse (62 of 1285 frames two refreshes apart, p99 callback to
  commit 4.1 ms). A window moved between a 260 and a 190 Hz output follows the new rate at once (Files, measured).
- Open: Overview focused costs 26-40 % of a core at 260 Hz, over the 10 % the brief named. A 120 Hz cap was not
  made: from an app, iced/winit can only redraw on every frame callback or by a timer, and a timer's frames on a 260 Hz
  screen land 2 and 3 refreshes apart (the judder this round removes). Halving to 130 Hz in step with the screen needs
  presentation feedback (wp_presentation) that winit does not give. What is left of a frame: wgpu command encoding
  (~25 %), fan blade tessellation (~12 %), text prepare (~10 %), view + layout (~8 %).

## Russian (2026-12-14, owner: "if the system language is Russian, Russian; if English, English")
- Language: glass `i18n::lang()` (`MINICE_LANG`, the first entry of `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`).
- `src/lang.rs`: `tr("Stop")`, `trf("End {name}?", ..)`, `trn("{n} service|{n} services", n)` (Russian `one|few|many`),
  `plural_form` (a form with `{n}` still open, for a grouped number), `trk!` for keys in `const` tables (priority
  levels, Protect sizes, tab names, property rows). `RU`: 224 entries. Tab labels stay English keys: `--tab` and the
  single-instance `Show` call parse them; they are translated where drawn (`parts::tabs`).
- Tests (`lang::tests`, glass `i18n::audit::Check`): keys without Russian, unused entries, slots/plural forms, English
  literals outside the table (`ALLOWED` says why each exception is not UI). `format::tests::russian`.
- Shots: `MINICE_VPLASMA_LANG=ru_RU ~/dev/minice-desktop/tools/vplasma.sh start SESSION`, then the run.sh / vinput
  steps above; `MINICE_LANG=en` for English.

## Notes
- Kit requests filed in ~/dev/minice-glass/REQUESTS.md (damage cost, image tile, glass-watch wakeups, blur-before-resize).
- Process tree (owner): indent 28 + 18/level, capped at depth 8, guide lines.
