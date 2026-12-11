# Minice Monitor

A system monitor and task manager for Linux in the Minice glass style: a translucent window
blurred by the compositor, colours taken live from the desktop, and three views.

- **Overview**: CPU with a 60-second chart and every thread as a bar, split into the two core
  groups of an X3D Ryzen (3D V-Cache and Frequency, found from the L3 cache size; one group on
  other CPUs); memory with apps / cache / free and zram; the GPU (AMD through sysfs; a GPU it
  cannot read is left out); network; the six busiest apps.
- **Processes**: apps rather than raw processes ("Brave (14)"), each with its process tree.
  Sort by any column, search by name or PID, End task (asks first; if the app is still running
  after three seconds it offers Force quit).
- **History**: CPU, memory and network over the last 1, 5 or 30 minutes.

It reads only `/proc`, `/sys` and `.desktop` files. It sends nothing anywhere.

## Build

Rust 1.88 or newer. The shared look lives in [minice-glass](../minice-glass), which must be
checked out next to this repository:

```
dev/
  minice-glass/
  minice-monitor/
```

```
cargo build --release
```

## Install

```
install -Dm755 target/release/minice-monitor ~/.local/bin/minice-monitor
install -Dm644 data/org.minice.Monitor.desktop ~/.local/share/applications/org.minice.Monitor.desktop
```

## Use

```
minice-monitor                    # Overview
minice-monitor --tab processes    # open on a tab: overview, processes, history
minice-monitor --bench 30 [all|top|none]   # sample without a window, print its own CPU cost
```

Keys: <kbd>Delete</kbd> ends the selected app (asks first), <kbd>Esc</kbd> closes the dialog.

Environment, for tests: `MINICE_GLASS=0` (opaque window), `MINICE_REDUCED_MOTION=1`,
`MINICE_BUTTONS=auto|minice|circles` (see minice-glass).

## How it stays light

Sampling runs once a second on its own thread at a lower priority. The `/proc` files read every
second stay open and are re-read with one call each; kernel threads are skipped. The process table
is read every second only while Processes is on screen (every second second for Overview's top
list, never for History), and half as often again while the window is in the background. Charts
glide and bars ease only while the window is focused; in the background the window repaints once
every two seconds.

Measured on a Ryzen 9 9950X3D with about 660 processes and 6,700 threads, the window in the
background: 0.8–1.4 % of one core depending on the tab, about 35 MB resident.

## Layout

| Path | What |
|---|---|
| `src/data/` | Everything read from the system, no UI: `cpu`, `mem`, `gpu`, `net`, `procs` (per-process table), `apps` (grouping into apps, process trees), `desktop` (names and icons), `kill` (End task), `sampler` (one snapshot per tick, worker thread). Each reader takes a `Root`, so tests run on fixture trees. |
| `src/history.rs` | 30 minutes of samples and the bucketing the charts use. |
| `src/format.rs` | How numbers read on screen. |
| `src/ui/` | The window (iced 0.14 on minice-glass): `overview`, `processes`, `history`, `chart` (gliding charts), `bars`, `card`, `parts`. |

## Licence

MIT.
