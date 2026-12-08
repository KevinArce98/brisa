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
- zsh, the default macOS shell, for every feature. bash and fish also work: they get command blocks, folder tracking and the `brisa` command, but not the suggestions, highlighting, prompt, `z` or the line-editing shortcuts.

## Install

1. Download `Brisa-<version>.dmg` from [Releases](https://github.com/KevinArce98/brisa/releases/latest).
2. Open it and drag Brisa to Applications.

The app is signed with a Developer ID and notarized by Apple, so it opens without warnings.

### Updates

From 0.5.2 on, Brisa updates itself. Brisa > Check for Updates offers **Download and Install**: Brisa downloads the new DMG, checks its SHA-256 against the one GitHub publishes and checks that the app is signed by the same developer, then installs it when it restarts. If a check fails, the installed app stays as it is. Brisa also checks once a day; turn that off with `check_for_updates`.

## Features

### Command line (zsh)

- Mac editing shortcuts: Cmd/Option + arrows, Shift selection, Cmd+C/X/Z, click to move the cursor.
- Select the command line with the mouse: drag, double-click a word or triple-click a line, then type to replace the selection, Delete to remove it or Cmd+C/X to copy or cut it. Shift-click extends it.
- Tab opens a menu with the choices zsh offers and their descriptions. Type to filter, Return to insert, Tab on a folder to open it. Turn it off with `completion_menu`.
- History suggestions (→ to accept), syntax highlighting and history search with Ctrl+R.
- Two-line prompt with folder, git branch and status (computed in the background) and command duration.
- Jump to frequent folders with `z`.

### Commands and output

- Every command is a block: Cmd+↑/↓ jumps between commands, failed output is marked in red.
- Cmd+Shift+C copies the last output and Cmd+Shift+E runs the last command again.
- Right-click a command to copy it, run it again, or copy or select its output.
- Notification when a long command finishes, and notifications that programs send with OSC 9 and OSC 777.
- Progress that programs report with OSC 9;4 shows on the tab and on the Dock icon.

### Tabs, panes and sessions

- Tabs, windows and split panes (Cmd+D, Cmd+Shift+D). Move between panes with Option+Cmd+arrows and zoom one with Cmd+Shift+Return.
- Type in every pane of a tab at once with Option+Cmd+I.
- Tab titles follow the title a program sets, such as `ssh`, `vim` or `htop`. A bell in a background tab marks it.
- The tab bar sits under the title bar, or in a resizable sidebar with `"tab_position": "side"`. Drag tabs to reorder them, middle-click to close, right-click to rename or color them, and hold ⌘ for a second to see their shortcuts.
- On relaunch Brisa restores windows, tabs, splits and their sizes, folders, text size and the text that was on screen.
- Quick terminal over any app (Ctrl+Option+Space), at the top, bottom or sides of the screen, optionally hidden when it loses focus.

### Find and open

- Command palette (Cmd+Shift+P) with fuzzy search over actions, themes, settings, snippets, profiles, tabs, folders, SSH hosts from `~/.ssh/config` and your shell history.
- On-screen search (Cmd+F).
- Cmd+click opens paths. A `file:line:column` path opens in VS Code, Cursor, Zed, Sublime Text or Xcode at that line.
- Drag files onto a pane to paste their escaped paths. Inline images with `imgcat`.

### Themes and settings

- Four built-in themes (Bruma, Tinta, Grafito, Papel). Follow the system light/dark mode with one theme for each.
- Import themes from iTerm2 (`.itermcolors`), Ghostty and base16; they are kept in `~/.config/brisa/themes/`.
- Settings (Cmd+,) for theme, the 16 ANSI colors, font, cursor, opacity, shortcuts, snippets and interface language (Spanish or English), which shell messages also follow. Everything is saved to `~/.config/brisa/config.json`, which reloads by itself when you edit it.
- Profiles give a tab its own theme, font, start command and folder, chosen by hand or applied when you enter a folder.
- Snippets are saved commands you run from the palette or bind to a shortcut.
- Option as Meta, copy on select, bell style and optional GPU rendering with Metal (experimental).

### Safety

- Programs cannot read the clipboard (OSC 52) unless you allow it with `clipboard_read`.
- Secure Keyboard Entry in the app menu.
- Warning before closing with commands running, and confirmation before pasting multiple lines, `sudo` or `rm`.

### Other apps and scripts

- Inside Brisa, the `brisa` command opens tabs, windows, splits and commands:

  ```bash
  brisa                     # new tab in the current folder
  brisa new-window ~/code
  brisa split down
  brisa run npm test        # runs in a new tab
  brisa ssh my-server
  ```

- From other apps, `brisa://` links do the same, for example `brisa://new-tab?dir=/tmp` or `brisa://run?cmd=make`. A link that runs a command asks you first.
- You can choose Brisa as the app that opens `ssh://` links and folders. It also adds an "Open in Brisa" service to Finder.
- VoiceOver reads the terminal text and announces when a command finishes.

## Configuration

Settings covers the common options. Everything else lives in `~/.config/brisa/config.json`, for example:

```json
{
  "shell": "/opt/homebrew/bin/fish",
  "editor": "code",
  "option_as_meta": "left",
  "tab_position": "side",
  "follow_system_appearance": true,
  "light_theme": "Papel",
  "dark_theme": "Bruma",
  "snippets": [
    { "name": "Tests", "command": "npm test", "run": true }
  ],
  "profiles": [
    { "name": "Work", "theme": "Tinta", "match_directory": "~/work", "command": "git status" }
  ],
  "keys": { "ctrl+cmd+t": "snippet:Tests" }
}
```

## Project structure

- `terminal/`: the macOS app (Swift).
- `website/`: the website (Astro), live at https://brisa.kevinarias.dev. Its product and design notes are in `website/docs/`.

## Build from source

Requires Xcode 15 or later (Swift 5.9).

```bash
cd terminal
BRISA_SKIP_NOTARIZE=1 ./scripts/build-app.sh   # terminal/dist/Brisa.app
swift test                                      # unit tests
```

### Releasing

```bash
./scripts/build-app.sh   # signs with "Developer ID Application" and notarizes with the notarytool profile "brisa"
./scripts/build-dmg.sh   # terminal/dist/Brisa-<version>.dmg, signed and notarized
```

Bump `version` in `terminal/scripts/build-app.sh` first. Upload the DMG to the `v<version>` release with the exact name `Brisa-<version>.dmg`: the in-app updater looks for that file and checks it against the SHA-256 that GitHub publishes. Then bump `version` and `sizeMB` in `website/src/config.ts`.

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
