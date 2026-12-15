# Minice Monitor

A system monitor and task manager for Linux desktops, written in Rust with
[iced](https://iced.rs). Its window is see-through glass blurred by the compositor, and its
colours follow your desktop's colour scheme and accent as they change.

![Overview](docs/screenshots/overview.jpg)

## What it shows

- **Overview**: the processor with a one-minute chart and a bar for every thread. On X3D
  Ryzen chips the threads are split into the 3D V-Cache and Frequency groups, found from
  each core's L3 cache size. Also memory (apps, cache, free, zram), the graphics card
  (AMD, read from sysfs), network traffic with today's totals, and the six busiest apps.
- **Cooling**: every fan and pump the sensors report (`/sys/class/hwmon`: the board's sensor chip once its driver
  is loaded, and the graphics card), turning at a scaled-down speed while the window is focused. The CPU card shows
  the CPU's fan (with liquid cooling, the radiator's) and the pump. A stopped pump turns red and sends one desktop
  notification; a graphics card's fan at rest just says "Stopped". Right-click a row to rename it, show it as a
  pump or a fan, or use it as the CPU fan; right-click the card to show headers with nothing plugged in. Board
  headers carry no names, so a small built-in table knows a few boards (today the ASRock B850M Pro RS).
- **Processes**: apps rather than loose processes ("Brave (30)"). Each app opens into its
  process tree. You can sort by any column and search by name or PID. **End task** asks
  first. If the app is still running three seconds later, it offers **Force quit**.
  Right-click a row (or a top process on Overview) for more: open the program's folder,
  Properties (path, command line, user, start time, CPU time, memory, threads, open files,
  environment), suspend and resume, priority, copy the name, PID or command line.
  Right-click the column titles to pick columns: swap, shared memory, GPU memory, CPU
  time, disk read and write, threads, priority, state, user, start time, command line and
  app scope (the choice is kept in `~/.config/minice-monitor/settings.conf`). Hold
  **Ctrl** to pause the list, so a row stays put while you aim at it.
- **Memory & swap** (right-click an app): keep an app in RAM (never swapped out),
  protect some of its memory, or push it out to swap now; for this run or for every
  launch. It uses the cgroup limits of the app's own systemd scope (`MemorySwapMax`,
  `MemoryLow`), so no root is needed; for every launch Monitor writes a drop-in
  (`~/.config/systemd/user/app-<id>-.scope.d/50-minice-monitor.conf`) and touches no
  drop-in it did not write. It also shows the system's swap devices and `vm.swappiness`.
- **History**: CPU, memory, network and disk over the last 1, 5 or 30 minutes.
- **Services**: your user's systemd services (`systemctl --user`): what runs, what starts
  at login, how much memory each uses. Right-click to start, stop, restart, or switch
  starting at login.
- **English or Russian**, following the system language (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`,
  `LANG`; `MINICE_LANG=en|ru` overrides): КБ/МБ/ГБ, a decimal comma, Russian plurals and dates.

| Processes | History |
|---|---|
| ![Processes](docs/screenshots/processes.jpg) | ![History](docs/screenshots/history.jpg) |

On a desktop without the Minice theme it uses that desktop's own colours. This is stock
Plasma with Breeze Dark:

![Breeze Dark](docs/screenshots/breeze-dark.jpg)

It reads only `/proc`, `/sys` and `.desktop` files, and it sends nothing anywhere.

## Requirements

- Linux with a Wayland compositor. The blur works on KDE Plasma 6 and on compositors with
  `ext-background-effect-v1`. Where blur is missing, the window is drawn opaque.
- Rust 1.88 or newer.
- minice-glass, the shared look of the Minice apps, checked out next to this repository
  (`../minice-glass`).

## Build and install

```sh
# minice-glass and minice-monitor side by side in one folder
cd minice-monitor
./install.sh            # builds and installs into ~/.local (binary, menu entry, icon)
```

Data files go to `$XDG_DATA_HOME` when it is set; `--no-build` installs an existing build.
`./uninstall.sh` removes the same files; install leaves a copy at
`~/.local/share/minice-monitor/uninstall.sh`, so it works without the repo too.
`./uninstall.sh --purge` also deletes the small state file that holds today's network totals. To build without installing, run
`cargo build --release`.

Monitor draws with the GPU (wgpu) when there is one and with the CPU (tiny-skia) otherwise; `ICED_BACKEND=tiny-skia`
picks the CPU. `cargo build --release --no-default-features` builds a CPU-only binary, 6 MB smaller.

## Use

```sh
minice-monitor                  # Overview
minice-monitor --tab processes  # overview, processes, history or services
```

Only one window runs at a time. Starting it again brings the existing window forward and
switches it to the tab you asked for. Keys: <kbd>Delete</kbd> ends the selected app (it
asks first); <kbd>Alt</kbd>+<kbd>Enter</kbd> shows its properties; <kbd>Esc</kbd> closes a
menu or dialog.

End task, suspend and priority are offered only for your own processes, and priority only
as far as works without administrator rights (lowering it always does; raising it back
usually does not). The compositor, the shell and the monitor itself are never suspended:
nobody could resume them. A system service shows its numbers, but the monitor cannot stop
it; the Services tab lists only your user's services, and never stops the session bus or
the compositor.

## How light it is

Sampling runs once a second on a low-priority thread. The `/proc` files read every second
stay open, so each one costs a single read. The process list is read only while a view
shows it. Charts glide only while the window has focus. In the background it reads
processes less often and repaints every two seconds.

For developers: `minice-monitor --bench 30 [all|top|none]` samples without a window and
prints the cost of sampling.

## Layout of the code

| Path | What |
|---|---|
| `src/data/` | Reading the system, with no UI: `cpu`, `mem`, `gpu`, `net`, `procs`, `apps` (grouping, process trees), `desktop` (names, icons), `kill` (End task, suspend), `priority`, `details` (Properties), `reveal` (open the folder), `disk`, `services` (systemd user services), `swapctl` (memory and swap per app), `sampler`. Every reader takes a `Root`, so tests run on fixture trees. |
| `src/history.rs`, `src/format.rs` | 30 minutes of samples; how numbers read (in either language). |
| `src/lang.rs` | What Monitor says: `tr`, `trf`, `trn`, `trk!`, `plural_form` and the English→Russian table; its tests fail on a key without Russian or English text left outside the table. |
| `src/single.rs` | One window per session (D-Bus name `org.minice.Monitor`). |
| `src/ui/` | The window: `overview`, `processes`, `history`, `services`, `columns` (the table's columns and picker), `freeze` (Ctrl pause), `menu` (right-click menus), `dialog` (End task, Properties, Stop), `swap` (Memory & swap), gliding `chart`, `bars`, `card`, `activate` (raising the window). |

`cargo test` runs the unit tests. The End task, suspend and priority tests touch only
`sleep` processes the tests start themselves; no test changes a service.

## Licence

MIT, see [LICENSE](LICENSE).
