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
- **Processes**: apps rather than loose processes ("Brave (30)"). Each app opens into its
  process tree. You can sort by any column and search by name or PID. **End task** asks
  first. If the app is still running three seconds later, it offers **Force quit**.
- **History**: CPU, memory and network over the last 1, 5 or 30 minutes.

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

`./uninstall.sh` removes the same files. `./uninstall.sh --purge` also deletes the small
state file that holds today's network totals. To build without installing, run
`cargo build --release`.

## Use

```sh
minice-monitor                  # Overview
minice-monitor --tab processes  # overview, processes or history
```

Only one window runs at a time. Starting it again brings the existing window forward and
switches it to the tab you asked for. Keys: <kbd>Delete</kbd> ends the selected app (it
asks first); <kbd>Esc</kbd> closes the dialog.

End task is offered only for your own processes. A system service shows its numbers, but
the monitor cannot stop it.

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
| `src/data/` | Reading the system, with no UI: `cpu`, `mem`, `gpu`, `net`, `procs`, `apps` (grouping, process trees), `desktop` (names, icons), `kill` (End task), `sampler`. Every reader takes a `Root`, so tests run on fixture trees. |
| `src/history.rs`, `src/format.rs` | 30 minutes of samples; how numbers read. |
| `src/single.rs` | One window per session (D-Bus name `org.minice.Monitor`). |
| `src/ui/` | The window: `overview`, `processes`, `history`, gliding `chart`, `bars`, `card`, `activate` (raising the window). |

`cargo test` runs the unit tests. The End task tests signal only `sleep` processes the
tests start themselves.

## Licence

MIT, see [LICENSE](LICENSE).
