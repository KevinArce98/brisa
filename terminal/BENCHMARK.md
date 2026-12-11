# Emulator benchmark

Baseline for replacing alacritty_terminal with Brisa's own emulation core. The core's goal is to be very light and very fast, so every change to it is judged against these numbers.

## Run

```bash
cargo test --release bench:: -- --ignored --nocapture --test-threads=1
```

Run it from `terminal/`. The benchmarks are ignored tests, so `cargo test` and CI skip them. `--test-threads=1` is required: the memory benchmark reads a process-wide allocation counter.

## What it measures

| Line | Measures |
| --- | --- |
| `parse plain`, `parse colored` | Parser and grid only, no PTY and no window. Feeds the data in 64 KiB chunks, the most alacritty's PTY loop parses per lock. 120x40 grid, 10 000 lines of scrollback. Median of 5 runs. |
| `pty plain`, `pty colored` | End to end without rendering: spawns `/bin/sh`, `cat`s the data through a real PTY and Brisa's shell filter, then times until the terminal answers `ESC[6n`. Unix only. Median of 3 runs. |
| `memory plain`, `memory colored` | Live heap bytes for one pane, 200x50 with 10 000 lines of scrollback filled edge to edge. `parser` is one parser's state, `empty` is parser plus a fresh terminal, `full` is after filling the scrollback. `bytes/cell` excludes the parser. |
| `frame plain`, `frame colored` | `frame::build` over a full 200x50 screen. Covers turning the grid into draw data, not glyph shaping or the GPU. Median of 300 builds. |

The data is the same shape as the earlier profiling files: 400 000 plain lines of log-like words (~30 MB) and 200 000 lines with an SGR color per word (~35 MB).

## Baseline

alacritty_terminal 0.26.0, Apple M4, 16 GB, rustc 1.100.1, 2026-12-10.

| Line | Result |
| --- | --- |
| parse plain | 30.9 MB in 0.138 s (225 MB/s) |
| parse colored | 35.0 MB in 0.177 s (198 MB/s) |
| pty plain | 30.5 MB in 0.212 s (144 MB/s) |
| pty colored | 34.8 MB in 0.293 s (119 MB/s) |
| memory, empty pane | 2584 KB, of which 2097 KB is the parser |
| memory, full scrollback | 51.1 MB, 24.4 bytes per cell |
| frame build | ~300 µs per frame, plain or colored |

Notes:

- The parser's 2 MiB is vte's synchronized-update buffer, allocated up front by every `Processor`. Each pane pays it even if no program ever uses synchronized updates.
- Memory per cell does not change with colors, because every alacritty cell stores its own colors (24 bytes).
- Frame build rebuilds every visible cell on every frame, whether or not anything changed.

## Targets for the core

- `pty plain` at or under 0.10 s.
- 8 bytes per cell or less.
- An empty pane well under 512 KB, with buffers allocated only when used.
- Frame build work proportional to the rows that changed.
