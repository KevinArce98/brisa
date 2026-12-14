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
| `pty plain`, `pty colored` | End to end without rendering: spawns `/bin/sh`, `cat`s the data through a real PTY and Brisa's shell filter, then times until the terminal answers `ESC[6n`. Unix only. Median of 3 runs. These now run only on the core, through Brisa's own PTY code; the alacritty numbers below were measured before the app stopped using alacritty_terminal. |
| `memory plain`, `memory colored` | Live heap bytes for one pane, 200x50 with 10 000 lines of scrollback filled edge to edge. `parser` is one parser's state, `empty` is parser plus a fresh terminal, `full` is after filling the scrollback. `bytes/cell` excludes the parser. |
| `frame plain`, `frame colored` | `frame::build` over a full 200x50 screen. Covers turning the grid into draw data, not glyph shaping or the GPU. Median of 300 builds. The first number builds every line from scratch, `redrawn` rebuilds every line with the pane's cache kept (as after a focus change), and `unchanged` builds again with nothing changed. The `native frame` lines do the same on Brisa's core. |
| `unicode`, `tui`, `region` | Parser and grid only, like `parse`, for both engines: `parse ...` lines are alacritty, `native ...` lines are Brisa's core. `unicode` mixes accented, CJK and emoji words with log words (~28 MB). `tui` redraws a 120x40 screen 3 000 times with cursor moves, colors and line erases, like htop or vim (~26 MB). `region` sets a scrolling region one line short of the screen at each end and prints the plain data through it, as vim and less do when they scroll part of the screen (~31 MB). `truecolor` gives every word its own 24-bit color (~52 MB), like lolcat or images drawn with colored blocks. |
| `truecolor_memory` | Live heap bytes for both engines after 50 250 lines of 200 columns where every word has its own 24-bit color, five times what the 10 000 lines of scrollback keep. Shows that styles no longer on screen or in scrollback are freed. |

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

## Brisa's core

`terminal/src/emulator/vt/` is Brisa's own emulation core, and every pane runs on it. alacritty_terminal is no longer part of the app: the tests and these benchmarks keep it as the reference the core is compared with. The `native` lines measure it the same way as the alacritty lines, on the same machine, 2026-12-14:

| Line | alacritty_terminal | Brisa's core |
| --- | --- | --- |
| pty plain | 0.209 s | 0.088 s, 2.4x faster |
| pty colored | 0.294 s | 0.169 s, 1.7x faster |
| parse plain | 0.135 s | 0.021 s, 6.4x faster |
| parse colored | 0.179 s | 0.075 s, 2.4x faster |
| unicode | 0.156 s | 0.074 s, 2.1x faster |
| tui | 0.112 s | 0.037 s, 3.0x faster |
| region | 0.157 s | 0.027 s, 5.8x faster |
| truecolor | 0.196 s | 0.184 s, 1.1x faster |
| memory, empty pane | 2584 KB | 166 KB, 15x less |
| memory, full scrollback | 51.1 MB, 24.4 bytes per cell | 16.6 MB, 8.2 bytes per cell |
| memory, truecolor | 51.1 MB | 47.7 MB |
| frame, nothing changed | ~180 µs plain, ~220 µs colored | 4 µs |

What makes the difference:

- Cells are 8 bytes: a character with its wide and wrap flags, and the id of a shared style. Colors, attributes, underline color and hyperlink live once in a style table. Combining characters live in a side table on the row.
- A style is 20 bytes, with each color packed in 32 bits. The table finds a style's id through a hash table of ids that compares against the list, so each style is stored once.
- SGR sequences do not build or hash a style. Each one is a lookup from the current style id and the operation (a code, or a color with its target) to the next style id, cached the first time it happens. The cache holds at most 16 384 transitions and starts over when full. Each style id also keeps the id of its blank style for erasing.
- When the table holds more than twice the styles that survived the last compaction (at least 4096), styles that no cell, cursor or saved cursor uses are dropped, along with hyperlinks that no remaining style uses, and the ids are renumbered. Without this, output with many distinct 24-bit colors grew the table forever: the `truecolor_memory` line reached 350 MB.
- Printable ASCII is written to the row in one pass per run, not one call per character. A CSI sequence that starts in the middle of text is parsed and dispatched without leaving the text loop, and its parameters are parsed in a tight loop. Valid UTF-8 is decoded one character at a time without a separate validation pass.
- Scrolling recycles rows in a ring and clears them with a fill, so scrolling a line does not move the grid. Scrolling inside a region rotates the region's rows in one move instead of swapping them one by one.
- Nothing is allocated up front beyond the visible screen: no 2 MiB synchronized-update buffer, and scrollback grows line by line.
- Each row carries a stamp that changes whenever the row is written. A pane keeps the draw data of each visible line with the stamp it came from, so a frame rebuilds only the lines whose stamp changed and the lines of the cursor. alacritty has no such stamps, so its panes rebuild every line.

It produces the same snapshots as alacritty for the whole corpus in `tests/vt` and for 50 000 generated byte streams (see `tests/vt/README.md`), so the numbers compare equal work.

Before the tuning on 2026-12-14 the core took 0.025 s for plain, 0.109 s for colored, 0.088 s for unicode, 0.057 s for tui and 0.050 s for region.

## Targets for the core

- `pty plain` at or under 0.10 s: met, 0.088 s with the core's own PTY loop (Brisa 0.6 took 0.14 s).
- 8 bytes per cell or less: cells are 8 bytes; with row headers and allocator overhead a full pane takes 8.2 bytes per cell.
- An empty pane well under 512 KB, with buffers allocated only when used: met, 165 KB.
- Frame build work proportional to the rows that changed: met, through row stamps and the per-pane frame cache.
