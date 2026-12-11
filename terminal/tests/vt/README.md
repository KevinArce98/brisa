# Emulator snapshots

Golden snapshots of what the terminal emulator does with a given byte stream. Today they record alacritty_terminal's behavior through Brisa's `emulator` facade. When Brisa's own core lands, it must produce the same snapshots, so any difference shows up as a failing test that names the case and the first line that changed.

The tests live in `src/emulator/snapshot.rs` and run with `cargo test`:

- `corpus_matches_snapshots` feeds every case and compares the result with its `.snap` file.
- `byte_by_byte_feeding_matches_whole_feeding` feeds every case one byte at a time and checks the result matches feeding it whole, which catches parsers that break on escape sequences split across reads.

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
