<p align="center">
  <img src="website/src/assets/brisa-icon.png" width="128" height="128" alt="Brisa icon">
</p>

<h1 align="center">Brisa</h1>

<p align="center">
  The macOS terminal that arrives ready.<br>
  <a href="https://github.com/KevinArce98/brisa/releases/latest">Download</a> ·
  <a href="https://brisa.kevinarias.dev/en/">Website</a> ·
  <a href="README.es.md">Español</a>
</p>

<p align="center">
  <a href="https://github.com/KevinArce98/brisa/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/KevinArce98/brisa"></a>
  <img alt="macOS 13 or later" src="https://img.shields.io/badge/macOS-13%2B-blue">
  <a href="LICENSE"><img alt="GPL-3.0 license" src="https://img.shields.io/github/license/KevinArce98/brisa"></a>
</p>

<p align="center">
  <img src="docs/screenshot.png" width="800" alt="Brisa with two split panes: a git log on the left; on the right a failed command marked in red, the git-aware prompt and a grey autosuggestion">
</p>

A lightweight terminal for macOS, written in Swift on top of [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm). It ships with what you would normally install separately: Warp-style line editing, autosuggestions, syntax highlighting, a git-aware prompt and history search. It installs nothing on your system and never touches your `.zshrc`.

The app's interface is in Spanish and English.

## Requirements

- macOS 13 or later, Apple Silicon or Intel
- zsh (the default macOS shell). bash and fish also work, with fewer built-in extras.

## Install

1. Download `Brisa-<version>.dmg` from [Releases](https://github.com/KevinArce98/brisa/releases/latest).
2. Open it and drag Brisa to Applications.

The app is signed with a Developer ID and notarized by Apple, so it opens without warnings.

## Features

- Tabs, windows and split panes (Cmd+D, Cmd+Shift+D), restored when you reopen the app.
- Command-line editing: Cmd/Option + arrows, Shift selection, Cmd+C/X/Z, click to move the cursor.
- History suggestions (→ to accept), syntax highlighting and history search with Ctrl+R.
- Two-line prompt with folder, git branch and status (computed in the background) and command duration.
- Command blocks: Cmd+↑/↓ jumps between commands, Cmd+Shift+C copies the last output, failed outputs are marked.
- Command palette (Cmd+Shift+P), jump to frequent folders with `z`, global quick terminal (Ctrl+Option+Space).
- Type in all panes at once, move between panes by direction, profiles per tab or folder, snippets.
- Themes: follow the system light/dark appearance, import from iTerm2, Ghostty or base16.
- `brisa` command and `brisa://` links to open tabs, splits and commands from scripts. SSH hosts in the palette.
- On-screen search (Cmd+F), Cmd+click to open paths (`file:line` opens in your editor), inline images with `imgcat`.
- Warning when closing with running commands, confirmation before pasting risky text, notification when long commands finish.
- Settings (Cmd+,) for theme, font, cursor, opacity, shortcuts and interface language (Spanish or English), saved to `~/.config/brisa/config.json`.

## Project structure

- `terminal/`: the macOS app (Swift).
- `website/`: the website (Astro), live at https://brisa.kevinarias.dev. Its product and design notes are in `website/docs/`.

## Build from source

Requires Xcode 15 or later (Swift 5.9).

```bash
cd terminal
BRISA_SKIP_NOTARIZE=1 ./scripts/build-app.sh   # terminal/dist/Brisa.app
```

### Releasing

```bash
./scripts/build-app.sh   # signs with "Developer ID Application" and notarizes with the notarytool profile "brisa"
./scripts/build-dmg.sh   # terminal/dist/Brisa-<version>.dmg, signed and notarized
```

Upload the DMG to the `v<version>` release and bump `version` in `website/src/config.ts`.

## Contributing

Issues and pull requests are welcome. For larger changes, open an issue first to discuss them.

## License

Brisa is released under the [GNU General Public License v3.0](LICENSE).

## Credits

- [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm), MIT
- [zsh-autosuggestions](https://github.com/zsh-users/zsh-autosuggestions), MIT
- [zsh-syntax-highlighting](https://github.com/zsh-users/zsh-syntax-highlighting), BSD 3-Clause
- [DM Mono](https://github.com/googlefonts/dm-mono), SIL Open Font License 1.1

The full license texts are in `terminal/Resources/licenses/`.
