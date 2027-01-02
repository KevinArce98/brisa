<p align="center">
  <img src="website/src/assets/brisa-icon.png" width="128" height="128" alt="Brisa icon">
</p>

<h1 align="center">Brisa</h1>

<p align="center">
  The terminal that arrives ready, for macOS, Windows and Linux.<br>
  <a href="https://github.com/KevinArce98/brisa/releases/latest">Download</a> ·
  <a href="https://brisa.kevinarias.dev/en/">Website</a> ·
  <a href="README.es.md">Español</a>
</p>

<p align="center">
  <a href="https://github.com/KevinArce98/brisa/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/KevinArce98/brisa"></a>
  <img alt="macOS 13 or later, Windows and Linux" src="https://img.shields.io/badge/platforms-macOS%2013%2B%20%7C%20Windows%20%7C%20Linux-blue">
  <a href="LICENSE"><img alt="GPL-3.0 license" src="https://img.shields.io/github/license/KevinArce98/brisa"></a>
</p>

<p align="center">
  <img src="docs/screenshot.png" width="800" alt="Brisa with two split panes: a git log on the left; on the right a failed command marked in red, the git-aware prompt and a grey autosuggestion">
</p>

A lightweight terminal for macOS, Windows and Linux, written in Rust with its own terminal engine and [wgpu](https://wgpu.rs). It ships with what you would normally install separately: Warp-style line editing, autosuggestions, syntax highlighting, a git-aware prompt and history search. It installs nothing on your system and never touches your `.zshrc`.

The app's interface is in English, Spanish, Brazilian Portuguese, French, German, Italian, Japanese, Simplified Chinese and Korean.

## Requirements

- macOS 13 or later, Apple Silicon or Intel
- Windows, 64-bit (x86_64)
- Linux, x86_64, with glibc 2.35 or later (Ubuntu 22.04 or later, for example)
- zsh, the default macOS shell, for every feature. PowerShell on Windows and bash 4 or newer get the suggestions, the completion menu, history search, click to move the cursor, the prompt, `z`, `imgcat` and the `brisa` command; PowerShell's own PSReadLine colors the syntax. The `/bin/bash` 3.2 that comes with macOS gets the prompt, `z` and `imgcat`. fish also works: it gets command blocks, folder tracking and the `brisa` command, but not the suggestions, highlighting, prompt, `z` or the line-editing shortcuts. Pick the shell in Settings > Behavior.

## Install

### macOS

1. Download `Brisa-<version>.dmg` from [Releases](https://github.com/KevinArce98/brisa/releases/latest).
2. Open it and drag Brisa to Applications.

The app is signed with a Developer ID and notarized by Apple, so it opens without warnings.

### Homebrew, Scoop and winget

```sh
brew tap kevinarce98/brisa https://github.com/KevinArce98/brisa
brew trust --cask kevinarce98/brisa/brisa
brew install --cask kevinarce98/brisa/brisa
```

```powershell
scoop bucket add brisa https://github.com/KevinArce98/brisa
scoop install brisa/brisa
```

```powershell
winget install KevinArias.Brisa
```

Homebrew 7 only loads casks from taps you trust, hence the `brew trust` line. Homebrew also links the `brisa` command, and Scoop adds Brisa to the Start menu. winget installs it as a portable app: run it with `brisa` from the Run dialog or a terminal. The Homebrew and winget copies also update themselves; with Scoop, run `scoop update brisa`. How these packages are kept up to date is in [packaging/README.md](packaging/README.md).

### Windows and Linux

Download from [Releases](https://github.com/KevinArce98/brisa/releases/latest):

- Windows: `Brisa-<version>-windows-x86_64.zip`. Extract it and run `Brisa\brisa.exe`. It is not code-signed, so SmartScreen may ask before it opens.
- Linux: `Brisa-<version>-linux-x86_64.tar.gz`. Extract it and run `Brisa/brisa`.

Keep the `resources` folder next to the executable: it holds the shell integration and the `brisa` command. On Windows, also keep `conpty.dll` and `OpenConsole.exe`, Microsoft's console host, which Brisa uses instead of the one built into Windows. Give Brisa a folder of its own: it updates itself only when nothing else is in it.

### Updates

From 0.5.2 on, Brisa updates itself. Brisa > Check for Updates offers **Download and Install**: Brisa downloads the new DMG, checks its SHA-256 against the one GitHub publishes and checks that the app is signed by the same developer, then installs it when it restarts. If a check fails, the installed app stays as it is. Brisa also checks once a day; turn that off with `check_for_updates`.

Beta versions get new features sooner. Turn on **Receive beta versions** in Settings > Behavior (or `"beta_updates": true`) and Brisa also offers releases marked as pre-releases, such as `1.0.0-beta.2`, then the final release when it ships. A beta build has this on until you turn it off.

## Features

### Command line (zsh)

- Editing shortcuts: Cmd/Option + arrows, Shift selection, Cmd+C/X/Z, click to move the cursor. On Windows and Linux the app shortcuts use Ctrl+Shift.
- Select the command line with the mouse: drag, double-click a word or triple-click a line, then type to replace the selection, Delete to remove it or Cmd+C/X to copy or cut it. Shift-click extends it.
- Tab opens a menu with the choices zsh offers and their descriptions. Type to filter, Return to insert, Tab on a folder to open it. Turn it off with `completion_menu`.
- History suggestions (→ to accept), syntax highlighting and history search with Ctrl+R.
- Two-line prompt with folder, git branch and status (computed in the background), active Python environment and command duration.
- Jump to frequent folders with `z`.

### Commands and output

- Every command is a block: Cmd+↑/↓ jumps between commands, failed output is marked in red.
- A scrollbar marks every prompt, and every failed command in red; click or drag on it to jump through the history.
- When a command's prompt scrolls out of view, a bar at the top of the pane shows the command; click it to jump back to the prompt. Turn it off with `sticky_command_header`.
- Synchronized output (mode 2026): programs that draw a screen in several steps show it only when it is complete.
- Grapheme clustering (mode 2027) for programs that turn it on: emoji sequences, flags and keycaps take their real width. `grapheme_clustering` starts every terminal with it on.
- Images from the kitty graphics protocol, for yazi, ranger, fzf previews, `kitten icat`, `chafa -f kitty`, `timg` and Neovim plugins: PNG or raw pixels, sent inline, from a file, a temporary file or shared memory, compressed or not, placed at the cursor or through Unicode placeholders, and animated. On Windows, Brisa ships Microsoft's own ConPTY (`conpty.dll` and `OpenConsole.exe`) next to `brisa.exe`, because the one built into Windows drops these sequences.
- Cmd+Shift+C copies the last output and Cmd+Shift+E runs the last command again. Open Last Command Output in Editor, in the command palette, opens it in your editor.
- Right-click a command to copy it, run it again, or copy or select its output.
- Notification when a long command finishes, and notifications that programs send with OSC 9 and OSC 777. Clicking one takes you to its pane.
- Progress that programs report with OSC 9;4 shows on the tab and on the Dock icon.
- Programs that report their status (OSC 7501), such as Claude Code, mark their tab: `?` while they wait for you, `✓` when they finished and `!` when they failed. Brisa notifies you when one starts waiting and you are not looking at it.
- Programs can ask what Brisa supports (XTVERSION, DECRQSS, XTGETTCAP) and tell apart keys such as Shift+Enter (modifyOtherKeys and the kitty keyboard protocol).

### Tabs, panes and sessions

- Tabs, windows and split panes (Cmd+D, Cmd+Shift+D). Move between panes with Option+Cmd+arrows and zoom one with Cmd+Shift+Return.
- Cmd+Shift+T reopens the last closed tab with its folders, text and splits. On Windows and Linux it is in the command palette (`reopen_tab` in `keys`).
- Arrange panes from the keyboard: Ctrl+Cmd+arrows moves the divider, Ctrl+Option+Cmd+arrows swaps the pane with its neighbor and Ctrl+Cmd+= makes every pane in the tab the same size. On Windows and Linux, Ctrl+Alt+Shift+arrows moves the divider and Ctrl+Alt+= evens the sizes; swapping has no default shortcut and is in the command palette (`swap_pane_left`, `swap_pane_right`, `swap_pane_up`, `swap_pane_down` in `keybindings`).
- Type in every pane of a tab at once with Option+Cmd+I; those panes get a yellow border.
- Tab titles follow the title a program sets, such as `ssh`, `vim` or `htop`. Running commands, failures and bells in background tabs are marked.
- The tab bar sits under the title bar, or in a sidebar with `"tab_position": "side"` that you widen by dragging its edge. Drag tabs to reorder them, double-click or press Cmd+Shift+R to rename them, right-click to rename, color or move them or close the others, middle-click to close, and hold ⌘ for a second to see their shortcuts.
- On relaunch Brisa restores windows, tabs with their names and colors, splits and their sizes, folders, text size and the text that was on screen, which it saves every minute in case it cannot close normally.
- Quick terminal over any app (Ctrl+Option+Space), at the top, bottom or sides of the screen, optionally hidden when it loses focus. On Linux with Wayland, the desktop assigns the shortcut where it supports global shortcuts (KDE Plasma, GNOME 48 or later); anywhere else, bind `brisa --toggle-quick` to a key in the keyboard settings, and the desktop decides where the window opens.
- Asks before closing while a command is running.

### Find and open

- Command palette (Cmd+Shift+P) with fuzzy search over actions, themes, settings, snippets, profiles, tab colors, tabs, folders, SSH hosts from `~/.ssh/config` and your shell history.
- On-screen search (Cmd+F), with regular expressions (`.*`, Alt+R) and match case (`Aa`, Alt+C).
- Quick Select (Cmd+Shift+Space) labels the URLs, paths, git hashes and IP addresses on screen. Type a label to copy that text, or type it in uppercase to copy it and paste it at the prompt.
- Cmd+click (Ctrl+click on Windows and Linux) opens links and paths; holding the key underlines them. A `file:line:column` path opens in VS Code, Cursor, Zed, Sublime Text or Xcode at that line.
- Drag files onto a pane to paste their escaped paths. Inline images with `imgcat`.

### Themes and settings

- Four built-in themes (Bruma, Tinta, Grafito, Papel). Follow the system light/dark mode with one theme for each.
- Programs that ask, such as Neovim and Helix, learn whether the theme is light or dark and hear when it changes (mode 2031).
- Import themes from iTerm2 (`.itermcolors`), Ghostty, base16 and Brisa; they are kept in `~/.config/brisa/themes/`.
- Settings (Cmd+,) for theme and every color, font, cursor, opacity, padding, tabs, interface language (one of nine, which shell messages also follow), command line, quick terminal, bell, notifications, shortcuts and snippets. Everything is saved to `~/.config/brisa/config.json` (`%APPDATA%\Brisa\config.json` on Windows), which reloads by itself when you edit it and reports mistakes.
- Profiles give a tab its own theme, font, text size, start command and folder, chosen from the palette or applied when you enter a folder.
- Snippets are saved commands you run from the palette or bind to a shortcut. A shortcut can also send text or an escape sequence to the program, as in `"ctrl+cmd+l": "send:\\x0c"`, with `\\e`, `\\n`, `\\r`, `\\t` and `\\xNN`.
- Option as Meta on macOS, copy on select and bell style.
- Box drawing, block and Powerline characters are drawn by Brisa to fit the cell, so lines and prompt segments join with any font. Ligatures can be turned off in Settings, and `font.features` turns OpenType features such as `ss01` on or off.

### Safety

- Programs cannot read the clipboard (OSC 52) unless you allow it with `clipboard_read`.
- Secure Keyboard Entry in the app menu on macOS.
- Confirmation before pasting `sudo`, `rm`, control characters, or several lines into a program that would run them one by one.
- Links with schemes other than web, mail and files ask before opening.

### Other apps and scripts

- The `brisa` command opens tabs, windows, splits and commands, inside Brisa and, on macOS, from any terminal:

  ```bash
  brisa                     # new tab in the current folder
  brisa new-window ~/code
  brisa split down
  brisa run npm test        # runs in a new tab
  brisa ssh my-server
  ```

- From other apps, `brisa://` links do the same, for example `brisa://new-tab?dir=/tmp` or `brisa://run?cmd=make`. A link that runs a command asks you first.
- Brisa can open `ssh://` links and folders. On macOS it adds an "Open in Brisa" service to Finder; on Windows, an "Open in Brisa" entry for folders in Explorer.
- Screen readers (VoiceOver, Narrator, Orca) read the tabs and the terminal text and announce when a command finishes.

## Configuration

Settings covers the common options. Everything else lives in `~/.config/brisa/config.json`, for example:

```json
{
  "shell": "/opt/homebrew/bin/fish",
  "font": { "family": "JetBrains Mono", "features": ["ss01", "-calt"] },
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

Panes run on Brisa's own terminal engine, which processes output several times faster than alacritty_terminal and keeps a pane in about a third of the memory; the numbers are in [terminal/BENCHMARK.md](terminal/BENCHMARK.md).

## Project structure

- `terminal/`: the app (Rust), for macOS, Windows and Linux. The shell integration, the `brisa` command, the fonts and the icon are in `terminal/resources/`.
- `website/`: the website (Astro), live at https://brisa.kevinarias.dev. Its product and design notes are in `website/docs/`.

## Build from source

Requires Rust (stable). On macOS, building the universal app also needs the Intel target: `rustup target add x86_64-apple-darwin`.

```bash
cd terminal
cargo run                                       # run from the source tree
cargo test                                      # unit tests
BRISA_SKIP_NOTARIZE=1 ./scripts/build-app.sh   # terminal/dist/Brisa.app (Apple Silicon and Intel)
./scripts/package.sh x86_64-unknown-linux-gnu  # terminal/dist/Brisa-<version>-linux-x86_64.tar.gz
./scripts/package.sh x86_64-pc-windows-msvc    # terminal/dist/Brisa-<version>-windows-x86_64.zip
```

The shell integration tests skip a shell that is not installed or does not reach its prompt. Set `BRISA_REQUIRE_SHELLS` to the shells that must run (`zsh`, `bash`, `fish` or `powershell`, separated by spaces), and those tests fail instead, as they do in CI: `BRISA_REQUIRE_SHELLS="zsh bash fish" cargo test`.

### Releasing

```bash
./scripts/build-app.sh   # signs with "Developer ID Application" and notarizes with the notarytool profile "brisa"
./scripts/build-dmg.sh   # terminal/dist/Brisa-<version>.dmg, signed and notarized
```

Bump `version` in `terminal/Cargo.toml` first. Upload the files to the `v<version>` release with these exact names: `Brisa-<version>.dmg`, `Brisa-<version>-windows-x86_64.zip` and `Brisa-<version>-linux-x86_64.tar.gz`. The in-app updater looks for the file of its platform and checks it against the SHA-256 that GitHub publishes; on macOS it also checks that the new app is signed by the same developer. On Windows and Linux it also needs `<file>.minisig` next to the file, signed with Brisa's update key: sign each file with `./scripts/sign-release.sh dist/<file>` (it uses `~/.minisign/brisa-update.key`, or `BRISA_SIGNING_KEY`) and upload the `.minisig` files with the archives. Without a valid signature, Brisa only links to the release page. Brisa 0.6 and later update themselves from the DMG, as long as it keeps the name `Brisa.app` and the identifier `kevinarce98.brisa.terminal`. Then bump `version` and `sizeMB` in `website/src/config.ts`.

CI runs the checks on pull requests only; merging to `main` runs nothing. Pushing the `v<version>` tag runs them once more and uploads the Windows and Linux archives, plus an unsigned macOS zip, as artifacts of that run. To get the archives for another commit, run the Terminal workflow by hand from the Actions tab.

For a beta, use a version such as `1.0.0-beta.1`, tag it `v1.0.0-beta.1` and mark the GitHub release as a pre-release. GitHub's latest release ignores pre-releases, so only people with beta versions turned on (and Brisa 0.6 never) get it.

## Contributing

Issues and pull requests are welcome. For larger changes, open an issue first to discuss them.

If Brisa closes by itself, attach `crash.log` to the issue. It is in `~/Library/Application Support/Brisa` on macOS, `%APPDATA%\Brisa` on Windows and `~/.local/share/Brisa` on Linux. Brisa never sends it, and it leaves out the text of the terminal.

## License

Brisa is released under the [GNU General Public License v3.0](LICENSE).

## Credits

- [alacritty_terminal](https://github.com/alacritty/alacritty), Apache 2.0: Brisa's pseudoterminal code is adapted from it
- [wgpu](https://github.com/gfx-rs/wgpu) and [glyphon](https://github.com/grovesNL/glyphon), MIT or Apache 2.0
- [winit](https://github.com/rust-windowing/winit), Apache 2.0
- [zsh-autosuggestions](https://github.com/zsh-users/zsh-autosuggestions), MIT
- [zsh-syntax-highlighting](https://github.com/zsh-users/zsh-syntax-highlighting), BSD 3-Clause
- [DM Mono](https://github.com/googlefonts/dm-mono), SIL Open Font License 1.1

The full license texts are in `terminal/resources/licenses/`.
