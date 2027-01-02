# Emulator snapshots

Golden snapshots of what the terminal emulator does with a given byte stream. Today they record alacritty_terminal's behavior through Brisa's `emulator` facade. When Brisa's own core lands, it must produce the same snapshots, so any difference shows up as a failing test that names the case and the first line that changed.

The tests live in `src/emulator/snapshot.rs` and run with `cargo test`:

- `corpus_matches_snapshots` feeds every case and compares the result with its `.snap` file.
- `byte_by_byte_feeding_matches_whole_feeding` feeds every case one byte at a time and checks the result matches feeding it whole, which catches parsers that break on escape sequences split across reads.

The same corpus checks Brisa's own core in `src/emulator/vt/`: `native_core_matches_snapshots` and `native_core_byte_by_byte_feeding_matches_whole_feeding` run it against the same `.snap` files.

`native_core_matches_alacritty_on_generated_input` generates random byte streams (text, wide and combining characters, controls, CSI, SGR, ESC, OSC, DCS, invalid UTF-8 and resizes), feeds each one to both engines and compares their snapshots. A failing case is shrunk to the smallest input that still differs and printed in the case format below. It runs 400 streams by default; run more with:

```bash
BRISA_GENERATED_CASES=50000 cargo test --release native_core_matches_alacritty
```

`random_input_never_panics_or_hangs` in `src/emulator/fuzz.rs` checks Brisa's core alone. Each case starts at a random size from 2x1, then mixes random bytes and escape sequences fed in random chunks with resizes, selections, searches and scrolling, and checks that the cursor and the visible cells stay on the screen. A case that panics or runs longer than 20 seconds fails with its seed. It runs 150 cases by default; run more, or repeat one, with:

```bash
BRISA_FUZZ_CASES=50000 cargo test --release random_input_never_panics
BRISA_FUZZ_SEED=1234 cargo test random_input_never_panics
```

`native_core_matches_alacritty_after_style_compaction` writes more than 20 000 distinct styles and hyperlinks, clears the history, switches to the alternate screen and back, restores a saved cursor and resizes, so the core drops unused styles and renumbers the rest several times. Its screen must still match alacritty's.

Some known differences are left out of the generated streams on purpose:

- Synchronized updates. alacritty holds the bytes after `CSI ? 2026 h` until the update ends or a timeout fires, so a resize in between applies before them. Brisa's core applies bytes in order. The test makes alacritty release held bytes before each resize and snapshot.
- Stale backgrounds after widening. alacritty only clears a row up to the last cell it wrote, unless the last cell's background differs from the new one. Cells added by a wider resize break that rule, so a row cleared with a colored background, widened and then cleared again keeps the old color. Brisa's core clears the whole row. Generated streams that use background colors never widen the terminal.
- Fixes alacritty does not have. Brisa's core blanks a wide character cut in half by `ICH`, `DCH`, `ECH`, insert mode or an alternate screen resize, clamps `DCH` to the end of the line, keeps cursor moves relative to the scroll region in origin mode and stops `CUU`/`CUD` at the margins, rejects a scrolling region that starts below the screen, clears the first line on `ED 1` from the second, caps combining characters per cell, resets the title and colors on `ESC c`, and answers XTVERSION and the modifyOtherKeys query. The generators skip the input that would show those differences: `CSI > q`, `CSI ? 4 m`, `ESC c`, `ED 1`, `DCH` past one character, scrolling regions starting below the screen, relative moves while a partial region is set, `REP` of a combining character, and, in streams with wide characters, `ICH`, `DCH`, `ECH`, insert mode and column resizes on the alternate screen.

When Brisa's core intentionally differs from alacritty on a written case, its expected output lives in `NAME.native.snap` next to `NAME.snap`; `native_core_matches_snapshots` prefers it. Write them with `BRISA_UPDATE_NATIVE_SNAPSHOTS=1 cargo test native_core_matches_snapshots`, which writes `NAME.native.snap` only for the cases whose output differs from the snapshot they are checked against.

The input the generators skip is covered by written cases with native snapshots, so those fixes stay tested without alacritty:

- `reset-full`: `ESC c` resets the title.
- `erase-display-above-second-line`: `ED 1` from the second line clears the first.
- `erase-delete-characters-many`: `DCH` of several characters, clamped to the end of the line.
- `text-wide-cut-by-edits`: `ICH`, `DCH`, `ECH` and insert mode on the right half of a wide character.
- `modes-alt-screen-wide-resize`: an alternate screen resize that cuts a wide character.
- `cursor-origin-mode-relative`: relative moves and the cursor report inside a scrolling region, with and without origin mode.
- `scroll-region-below-screen`: a scrolling region that starts below the screen is ignored.
- `reports-device` and `vim`: the answers to XTVERSION and to the modifyOtherKeys query, which vim sends when it starts. The snapshots say `VERSION` instead of Brisa's version.
- `text-combining-repeat`: `REP` after a combining character, and the limit of 16 combining characters per cell.

## Cases

`*.vt` files are written by hand. The first line sets the grid size, then the input follows:

```
#size 20x5
\e[1mbold\e[0m\r\n
plain
```

- Line breaks in the file are ignored. Write `\r\n` for a new line.
- Escapes: `\e` (ESC), `\r`, `\n`, `\t`, `\b`, `\a`, `\\`, and `\xNN` for any byte. Other characters are written as UTF-8.
- `#resize 30x10` resizes the terminal at that point in the stream.
- A line starting with `#` is a directive. Write `\x23` for a literal `#` at the start of a line.

`*.COLUMNSxLINES.bin` files are raw output recorded from real programs (vim, less, man, `git log`) in an 80x24 pseudo-terminal. Record them again with:

```bash
python3 scripts/record-vt.py
```

## Snapshots

Each `.snap` file lists the grid size, the cursor, the modes that are on, the events the terminal sent (replies, titles, bells, clipboard), palette changes, and every non-empty line from the top of the scrollback down, with the style of each run of cells.

After a deliberate change in behavior, write the snapshots again and review the diff:

```bash
BRISA_UPDATE_SNAPSHOTS=1 cargo test emulator::snapshot
```
