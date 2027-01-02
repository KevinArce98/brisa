# Changelog

All notable changes to Brisa are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [1.3.0] - 2027-01-01

Brisa 1.3 shows on each tab whether a program is working, waiting for you or done, reopens closed tabs and opens the output of a command in your editor. It also fixes two security problems, keeps the text of your panes after a crash, and corrects the `brisa` command, `z` and the update checks.

### Added

- Program status on the tab (OSC 7501, the Program Status Protocol), which coding agents such as Claude Code send. A tab shows `?` while a program waits for you, `✓` when it finished something you have not seen and `!` when it failed. A program at rest no longer shows the moving mark of a busy tab. If a program starts waiting while you are not looking at it, Brisa notifies you with its message; the "Show notifications sent by programs" setting turns that off. Screen readers announce it too.
- Reopen Closed Tab (Cmd+Shift+T on macOS, and in the Shell menu and the command palette everywhere). The tab comes back in its place with its folders, text, splits, name and color. Its programs do not. Brisa remembers the last 10 tabs, in memory only.
- Open Last Command Output in Editor, in the Edit menu and the command palette (`open_last_output` in `keys`). It uses the editor chosen in Settings. The file is private and is deleted after a day.
- Programs can ask for Brisa's version (XTVERSION), for the current style, cursor shape and scrolling region (DECRQSS) and for what it supports (XTGETTCAP): true color, styled and colored underlines and the clipboard. The answers never repeat what the program sent.
- modifyOtherKeys, levels 1 and 2, which tells programs such as Vim keys like Shift+Enter, Ctrl+Tab or Ctrl+I from the plain ones. In tmux, add `set -s extended-keys on` and `set -as terminal-features 'xterm*:extkeys'` to its configuration.
- When Brisa stops with an error, it writes what happened to `crash.log` in its data folder (`~/Library/Application Support/Brisa` on macOS, `%APPDATA%\Brisa` on Windows, `~/.local/share/Brisa` on Linux), so you can attach it to a bug report. The file stays on your computer and leaves out the text of the terminal.

### Changed

- Pasting several lines no longer asks first when the program brackets pastes, as zsh, bash 5.1 or later and Claude Code do, because the line breaks run nothing there. Text with `sudo`, a deletion with `rm` or control characters still asks.
- Each pane has its own limit of one notification every 3 seconds. Before, all of them shared it, so a notification could hide the one from another pane.
- The text of every pane is saved once a minute while it changes, not only when Brisa closes. After a crash, a forced quit or a restart of the computer, you lose at most the last minute. Turning off session restore in Settings now also deletes the saved text.

### Fixed

- Dragging a selection past the top or the bottom of a pane scrolls it, so you can select more than one screen.
- In programs that read the mouse, such as vim or htop, a notch of the wheel sends one report instead of three.
- With a pane zoomed, moving to the next one gives it the whole tab. Before, it kept its old size in a corner, and a click where the scrollbar of a hidden pane had been scrolled that pane.
- On Windows and Linux, pasting into the command palette or the search bar types there. Before, the text went to the shell or was lost.
- Copy, Select and Open Last Command Output leave out the lines of a command that spans several, such as a loop or a here document.
- `brisa run` and `brisa ssh` keep the arguments as you wrote them. Before, `brisa run git commit -m "my message"` lost the quotes, and `brisa ssh host -p 2222` ignored everything after the host. A single argument still runs as a whole command line, as in `brisa run "make && make test"`.
- `z` no longer forgets your most used folders. Once the list had 400 folders, each new one pushed out the one added first, even if you had just visited it. Now it drops the folder you have gone longest without visiting.
- **Restart Now** in the update banner asks before stopping running commands, as closing Brisa does.
- Brisa looks for updates every day while it stays open. Before, it only looked when it started.

### Security

- On Windows, program output and `brisa://` links can no longer make Brisa reach a folder on another computer, such as `\\server\share`, which could have sent that server your Windows sign-in hash. It affects 1.2.0 and 1.2.1, where an image sent by file name was opened without checking where it was.
- In bash, the name of a folder can no longer send escape sequences to the terminal through Brisa's prompt.
- A link (OSC 8) longer than 2,083 bytes is shown as plain text. One of several hundred kilobytes could freeze the app.

## [1.2.1] - 2026-12-28

Brisa 1.2.1 fixes two crashes, several ways to lose saved tabs or scrollback, high CPU use while a command runs, and problems in zsh and on Windows.

### Fixed

- Brisa no longer quits while the Tab completion menu, the history menu or another overlay is open. When the text drawn on top needed more room for glyphs and the screen showed box drawing, block elements or Powerline separators, the overlay could not redraw them in the bigger glyph cache and the app crashed. Since 1.2.0.
- In zsh, the prompt shows only the branch in a clean git repository, and each mark appears only for its own kind of change. Before, the staged `+` and modified `●` marks were always there, because the line break at the end of git's output counted as a changed file. Since 1.0.0.
- Brisa no longer quits when a pane gets narrower while Quick Select shows its labels, for example when you split the pane or drag the edge of the window. Since 1.2.0.
- Brisa uses little CPU while a command runs. The moving mark on a busy tab made the window redraw without pause instead of about 8 times per second, so a dev server, `ssh` or `vim` in one of two tabs could keep a whole core busy. On Windows and Linux one tab was enough. A tab you left while it was printing could also keep the window redrawing until you went back to it.
- Opening Brisa with a folder, as `brisa ~/code` and Open in Brisa on Windows do, restores your tabs and adds the folder as a new one. Before, the folder replaced the saved session. On macOS, clicking the Dock icon after closing the last window brings its tabs back instead of overwriting them with an empty window.
- When Brisa cannot start, for example without a usable graphics card, it no longer erases the saved session. On Windows, if the shell chosen in Settings is no longer installed, Brisa starts the default one.
- On Windows, minimizing a window no longer shrinks its panes to two columns, which threw away most of the scrollback and squeezed the programs running in them. A window closed while minimized comes back with its size and position.
- In zsh, changing folders inside `$(...)`, a pipe or a group whose output goes to a file no longer adds an escape sequence to that output. Before, `ls $(cd src && pwd)` failed, and so did sourced scripts that find their own folder that way.
- In zsh, history search (Ctrl+R) works on an empty line, where it used to search for `1` and highlight the wrong entry, and finds commands with characters such as `|`, `*`, `~` or `(`. `z` finds folders with those characters too.
- Brisa's prompt in zsh runs git only inside a repository. On a Mac without the command line developer tools, macOS could offer to install them at every prompt.
- Brisa's prompt in zsh and bash shows the active Python environment, from `venv`, virtualenv or conda, which it used to hide.
- Run Last Command Again and Copy Last Command never use an older command. When the last one spanned several lines, was longer than 2,000 characters or was kept out of the history, Brisa could run the one before it, or a cut version, without asking. Now it runs the right one, or beeps if the shell does not say which it was.
- The dialogs that ask before pasting, running a command or opening a link can be answered from the keyboard: Tab or the arrow keys choose the button and Return presses it. Cancel is still the default.
- On Windows and Linux, Ctrl+Left, Ctrl+Right, Ctrl+Delete, F3 and Shift+F3 reach full-screen programs such as vim, htop and Midnight Commander. In PowerShell and cmd, the three word keys go to the shell. Shortcuts you set yourself still win.
- On Windows, a program that prints a lot at once can no longer leave the pane frozen until you press a key.
- The Windows build no longer needs the Visual C++ runtime. Before, it did not open on a PC where no other program had installed it.
- On Windows, updating from the app works when Brisa was started from its own folder, as a double click on `brisa.exe` does. Before, it reopened the old version without saying why.
- On Windows and Linux, Brisa updates itself only when nothing else shares its folder. Before, updating a copy placed in a folder such as `~/.local/bin` deleted the other files there. In a shared folder, and with Scoop, the update banner links to the download instead.
- The winget package adds Brisa's folder to the PATH, so Brisa finds its shell integration when you start it with `brisa`.

## [1.2.0] - 2026-12-18

Brisa 1.2 brings pictures and animations through the kitty graphics protocol, a sticky command header, Quick Select, grapheme clustering, box drawing that fits the cell, font features, and Homebrew, Scoop and winget packages.

### Added

- A sticky command header. When the prompt of a command scrolls out of view, a bar at the top of the pane shows the command that produced the output under it, with a red mark if it failed. Click the bar to jump to the prompt. It works while scrolling through the history and while a long output is still running. Turn it off with "Pin the command above its output" in Settings, or `"sticky_command_header": false` in config.json.
- Quick Select (Cmd+Shift+Space on macOS, Ctrl+Shift+Space on Windows and Linux, also in the Edit menu and the command palette). Every URL, file path, git hash and IP address on screen gets a short label. Type a label to copy that text, or type it in uppercase to copy it and paste it at the prompt. Escape or a click closes it.
- Grapheme clustering, mode 2027. When a program turns it on with `CSI ? 2027 h`, an emoji sequence joined with ZWJ, a flag, a keycap or an emoji with a skin tone or VS16 takes one cell of the right width instead of one cell per code point, so a family emoji takes 2 columns instead of 6. DECRQM reports the mode. It is off by default because shells such as zsh and bash measure text code point by code point; `"grapheme_clustering": true` in config.json starts every terminal with it on.
- Box drawing (U+2500 to U+257F), block elements (U+2580 to U+259F) and Powerline separators (U+E0B0 to U+E0BF) are drawn by Brisa to the exact size of the cell, so lines, boxes and prompt segments join without gaps with any font or line height.
- Font features. `"font": {"features": ["ss01", "cv05=2", "-zero"]}` in config.json turns OpenType features on or off, and the new Ligatures switch in Settings (`"ligatures": false`) turns off `calt`, `liga`, `clig` and `dlig`.
- The kitty graphics protocol, so yazi, ranger, fzf previews, `kitten icat`, `chafa -f kitty`, `timg` and Neovim image plugins show pictures. Programs can send PNG or raw RGB and RGBA pixels, zlib-compressed or not, inline in chunks, from a file, from a temporary file or from shared memory (not on Windows); transmit once and place an image many times; crop it, scale it to a number of cells and offset it inside its first cell; delete placements by image, number, id range or z-index; place images through Unicode placeholders; and query support before sending anything. Brisa answers with `OK` or an error unless the program asks for quiet. The main and alternate screens keep separate images. Animated images play: programs can send new frames or change existing ones, copy part of one frame onto another, set how long each frame stays on screen, and start, stop or loop the animation, and every placement of the image follows it. Placements can also be deleted at the cursor, at a cell, in a column or in a row, or only those at one z-index under a cell. Deleting single animation frames is not supported yet.
- `CSI 16 t` reports the cell size in pixels, which image tools use to size their pictures.
- Swap a pane with its neighbor (Ctrl+Option+Cmd+arrows on macOS) and give every pane in the tab the same size (Ctrl+Cmd+= on macOS, Ctrl+Alt+= on Windows and Linux, also in the Shell menu). Both are in the command palette and can be bound with `swap_pane_left`, `swap_pane_right`, `swap_pane_up`, `swap_pane_down` and `equalize_panes`.
- Homebrew, Scoop and winget packages. This repository works as a Homebrew tap (`brew tap kevinarce98/brisa https://github.com/KevinArce98/brisa`, then `brew trust --cask kevinarce98/brisa/brisa`) and a Scoop bucket, and `terminal/scripts/update-packages.sh` points them and the winget manifests to a new release.
- The Windows build can be code-signed through SignPath. The steps in the Terminal workflow stay off until the repository has the SignPath settings described in `packaging/README.md`.

### Changed

- The Windows zip includes Microsoft's ConPTY (`conpty.dll` and `OpenConsole.exe` from the Microsoft.Windows.Console.ConPTY package, MIT license), and Brisa uses it instead of the console host built into Windows. The built-in one drops sequences it does not know, such as kitty graphics. The packaging script checks the package against the SHA-512 that NuGet publishes, and the updater waits for these console hosts to close before it replaces the folder.
- Text stays on the cell grid: if a font's bold or italic face is wider than its regular face, that run of text is drawn cell by cell instead of drifting to the right. A ligature never forms across the cursor, so the character under the cursor always shows on its own.

### Fixed

- The update banner no longer lets the mouse through to the pane under it. Scrolling over the banner no longer scrolls the pane, and programs that track the mouse, such as vim, no longer get its movement while the pointer is over the banner. The pointer also turns into an arrow, or back into the text cursor, when the banner appears or closes under a pointer that is not moving.

## [1.1.0] - 2026-12-16

Brisa 1.1 brings the full kitty keyboard protocol, synchronized output, a scrollbar with prompt and failure marks, regular-expression search, and programs that follow the light or dark theme.

### Added

- Synchronized output (mode 2026). While a program holds an update open with `CSI ? 2026 h`, Brisa keeps showing the pane's last complete picture and draws the new one when the program sends `CSI ? 2026 l`, so full-screen programs no longer flicker half-drawn. If an update stays open for more than 150 ms, Brisa draws anyway. DECRQM reports the mode, which it used to report as unsupported.
- A scrollbar on the right edge of every pane with history, with a mark for each prompt and a red mark for each command that failed. Click or drag on it to move through the history.
- Full kitty keyboard protocol. Besides disambiguating keys (flag 1), programs can now ask for repeat and release events (flag 2), the shifted and base layout keys (flag 4), every key as an escape code, including Enter, Tab, Backspace, plain letters, modifier keys and the keypad (flag 8), and the text a key types (flag 16). Release events go to the pane that got the key press, so a key used for a Brisa shortcut never sends a release.
- On-screen search (Cmd+F) can use regular expressions and match case. Turn them on with the `.*` and `Aa` buttons in the search bar, or with Alt+R and Alt+C while typing. Without match case, a query with an uppercase letter is still case-sensitive. A pattern that is not a valid regular expression shows "invalid" instead of the match count. The next search starts with the same choices.
- Programs can follow the light or dark theme. `CSI ? 996 n` answers `CSI ? 997 ; 1 n` for a dark theme and `CSI ? 997 ; 2 n` for a light one, and with mode 2031 on (`CSI ? 2031 h`) Brisa sends that answer by itself whenever the theme changes, including when it follows the system appearance. Neovim and Helix use it to switch themes on their own. A theme counts as dark when its background is dark.
- Curly, dotted and dashed underlines (`SGR 4:3`, `4:4` and `4:5`), which Neovim and Helix use to mark errors, are drawn in their own style instead of as a plain underline, and restored sessions keep them.

### Changed

- Closing the last tab of a window with a shortcut, the tab's close button or a middle click now works like closing the window: the next launch restores the session. A window whose shells all exit is still not restored.
- The Run and Open Link dialogs wrap the command or URL again when the window gets smaller, the scale changes or the font size changes. Before, the action was refused whenever the window size changed after the dialog opened.

### Fixed

- On macOS 26 and later, a see-through window has clean rounded corners. Before, the background blur kept the older, smaller corner of macOS 15 and earlier, so a light arc and a flattened border showed at each corner, outside the window's real rounded edge.
- In zsh older than 5.9, such as zsh 5.8 on Ubuntu 22.04, typing at the prompt works. Before, every key printed an error about a missing widget, `._warp_original_self-insert`, and nothing was typed, because zsh-syntax-highlighting in those versions calls the built-in form of every built-in widget, and the copy Brisa's selection support made of `self-insert` has none.
- An inline image that cannot be decoded (damaged, too large or in an unsupported format) leaves a short notice in the terminal, in the app's language, instead of disappearing without a trace.
- In bash, the completion menu opens for file names that are not valid UTF-8, as it already did in zsh. Before, a single such name kept the menu from opening.
- The pointer is an arrow over the update banner and its buttons, the command palette, the completion menu and the dialogs, instead of the text cursor. It is the text cursor over the palette's search field, the tab name while you rename a tab, and the text fields in Settings. A click on the update banner outside its buttons no longer selects text in the pane under it.

### Security

- When fish 4 or a prompt theme writes its own command markers next to Brisa's, program output can no longer mark the running command as finished. Every prompt marker before a command starts now belongs to the same prompt. SECURITY.md describes what output can still do in shells without Brisa's integration.
- The git status in the prompt no longer runs `clean` or `process` filters that a repository defines in its own `.git/config`. Before, entering a downloaded repository with such a filter could run its command. Filters from your global or system git config, such as Git LFS, still work. If a repository defines a filter whose name Brisa cannot turn off, the prompt shows no git status there.
- On Windows and Linux, Brisa installs an update only if it is signed with Brisa's own update key (minisign, with post-quantum SLH-DSA or Ed25519 keys), in addition to matching the SHA-256 that GitHub publishes. The signature also names the file, so a signed archive cannot be passed off as another version. A release without a valid signature is offered only as a link to its page.

## [1.0.0] - 2026-12-14

Brisa 1.0: the Rust rewrite of Brisa for macOS, Windows and Linux, now on its own terminal engine, with an interface in nine languages and the fixes from a security audit. The changes from 0.6 to 1.0 are spread over this release and the three betas below.

### Added

- The interface is also in Brazilian Portuguese, French, German, Italian, Japanese, Simplified Chinese and Korean. Pick a language in Settings > Behavior, or set the `language` key in `config.json` to `pt-BR`, `fr`, `de`, `it`, `ja`, `zh-Hans` or `ko`. With `system`, Brisa follows the system language when it is one of these, and uses English otherwise. Shell messages and the `brisa` command help follow the same language.
- Let programs write to the clipboard (OSC 52) in Settings > Behavior, or `clipboard_write` in `config.json`, turns off clipboard writes from programs. It is on by default.

### Changed

- zsh keeps your own prompt when `.zshrc` sets one or loads starship, Powerlevel10k, oh-my-posh, pure, spaceship or an oh-my-zsh theme. Brisa's prompt replaces only the default one, as in bash (`BRISA_PROMPT=1` always uses it, `BRISA_PROMPT=0` never). bash also keeps starship and oh-my-posh prompts.
- Panes run on Brisa's own terminal engine instead of alacritty_terminal. Through a shell it reads 30 MB of plain output in 0.09 s instead of 0.22 s, keeps a full pane with 10 000 lines of scrollback in 16.6 MB instead of 51 MB, and redraws only the lines that changed. Selection, search, scrollback, links, images and the shell integration work as before.
- Brisa starts the shell with its own pseudoterminal code, adapted from alacritty_terminal, on macOS, Linux and Windows (ConPTY). alacritty_terminal is no longer part of the app, which is about 200 KB smaller.
- Drawing a pane takes about half the time, because Brisa no longer creates a string for every cell of every frame.
- Restored panes keep their colors, the marks of failed commands and their command blocks, so jumping between commands works on restored output too. Wrapped lines reflow to the new width. Text saved by earlier versions still restores, as plain text.
- The session is kept when you close the last window, so the next launch brings it back.

### Security

- Brisa asks before it runs a command that a program in the terminal sends it, such as `brisa run`. Each pane gets its own secret token for Brisa's prompt and command marks, and `brisa:` links that come from program output are dropped.
- The Run and Open Link dialogs show the whole command or URL, wrapped over several lines, and refuse text with bidirectional, control or zero-width characters that could hide part of it. The risky paste dialog now selects Cancel by default.
- Clicking a file in the output opens only documents, images, audio and video directly. Other files open in your editor or show in the file manager, and network paths are never opened.
- Programs can write at most 1 MiB to the clipboard at a time, and only while the window has focus.
- An inline image that would take more than 128 MiB once decoded is refused, so one escape sequence can no longer use up the memory. Titles, OSC strings, the title and kitty keyboard stacks, and combining characters per cell are bounded too.
- The git prompt no longer runs a repository's `core.fsmonitor` command.
- `brisa://` links from other apps are rate-limited, paths dropped on a pane are quoted for the shell it runs, and session and update files are readable only by you.
- On Windows, Brisa loads a bundled `conpty.dll` only from its own folder, never from the current folder or `PATH`.

### Fixed

- Copying a selection that ends where a wide character (such as a CJK character or an emoji) wrapped to the next line copies that character, instead of the first character of the line above.
- On macOS, the pointer is an arrow over the window buttons and the title, instead of the text cursor. It also stays an arrow over the tab bar when it leaves a link while ⌘ is held.
- Text typed with an input method (IME), such as Japanese or Chinese, shows while you compose it, and the candidate window opens at the cursor.
- Characters whose bytes arrive split across two reads are no longer garbled, and wide characters stay whole when a program inserts, deletes or erases characters next to them or the screen is resized.
- The terminal handles more escape sequences correctly: deleting characters past the end of a line, relative moves and cursor reports in origin mode, erasing from the second line up, scroll regions with invalid margins, DCS strings, OSC color changes and resets.
- Searching the scrollback no longer stops responding on some lines with wide characters.
- Closing a pane no longer waits for programs that ignore the hangup signal, and the last output of a program that exits is shown.
- Ctrl+/ sends the same code as in other terminals, and mouse reports in UTF-8 mouse mode are correct past column 94.
- Brisa never overwrites a `config.json` it cannot read, keeps a `config.json` that is a symlink, and shows an error when saving or reloading settings fails.
- Update checks: a manual check no longer interrupts an update that is downloading, a failed check is retried sooner, a dismissed update banner comes back only on a manual check, and rolling back a failed update works on Windows.
- bash keeps `$?` for your own `PROMPT_COMMAND`, leaves prompt frameworks and your own key bindings alone, keeps the integration after `exec zsh`, clears the line in vi mode and keeps the text of commands that `HISTCONTROL` skips as duplicates. zsh's integration keeps working when a plugin rebuilds the keymaps.
- On PowerShell, a click on the right half of a character puts the cursor after it, clicks after wide characters land in the right place, a double click highlights the whole word, the highlight clears when a click moves the cursor, and a click or menu sent while a command runs no longer shows up as text like `ep;4;0;2;0;2;`.
- Command blocks longer than 5000 lines and focus reports when switching panes work correctly, as do `match_directory` on Windows and menu actions with no window open.
- Session restore writes its files atomically, keeps restored text until the next save, saves real hyperlinks, restores the shell screen under a full-screen program, no longer repeats the restored note, and limits what a damaged session file can restore.

## [1.0.0-beta.3] - 2026-12-14

Third beta of Brisa 1.0, focused on bash and Linux: bash gets what zsh has, and the quick terminal works on Linux with Wayland.

### Added

- bash gets what zsh has, on Linux, in Git Bash and with a newer bash on macOS: gray suggestions from history (Right or End accepts them), the Tab completion menu with bash's own completions, history search in a menu with Ctrl+R, clicking to move the cursor, Brisa's prompt with the git branch and the last command's duration when the prompt is still the system's default one (`BRISA_PROMPT=1` always uses it, `BRISA_PROMPT=0` never), `z` to jump to frequent folders, `imgcat`, and the `brisa` command where zsh is not installed. The suggestions, menus and clicks need bash 4 or newer, so the `/bin/bash` 3.2 that comes with macOS gets the prompt, `z` and `imgcat`.
- The quick terminal works on Linux with Wayland. Where the desktop offers global shortcuts (KDE Plasma, GNOME 48 or later, Hyprland), Brisa asks it for the shortcut and the desktop's keyboard settings can change it. Where it does not, Settings > Behavior shows the command to bind to a key in the desktop's keyboard settings, with a button to copy it. Wayland does not let apps place their windows, so the desktop decides where the quick terminal opens, and it shows without the slide animation. On desktops that cannot minimize windows, such as sway, the shortcut brings the quick terminal back but does not hide it.
- `brisa --toggle-quick` shows or hides the quick terminal of the running Brisa on Linux and Windows, or starts Brisa and shows it. Bind it to a key in any desktop.

### Fixed

- bash keeps the `DEBUG` trap, `PROMPT_COMMAND` (also as an array) and bash-preexec hooks from your own startup files instead of replacing them, and key bindings made with `bind -x` no longer start an empty command block.
- With bash 5, a command that bash keeps out of its history, such as one starting with a space, no longer shows the previous command in notifications or for Run Last Command Again.
- bash reads `~/.bashrc` when there is no `~/.bash_profile`, `~/.bash_login` or `~/.profile`.
- Git Bash reports its folder as a Windows path, so tab titles, new tabs and splits follow it.
- Timestamps that bash writes to its history file when `HISTTIMEFORMAT` is set no longer show up as commands.

## [1.0.0-beta.2] - 2026-12-10

Second beta of Brisa 1.0, focused on Windows: PowerShell gets what zsh has, Windows and Linux get an in-window menu, and fixes found on a real Windows 11 machine.

### Added

- PowerShell on Windows gets what zsh has: gray suggestions from history (Right or End accepts them), the Tab completion menu, history search in a menu with Ctrl+R, clicking to move the cursor and double-clicking to select a word, Brisa's prompt with the git branch and the last command's duration when the prompt is still PowerShell's default one, `z` to jump to frequent folders and `imgcat`. PowerShell 7 and newer PSReadLine versions keep their own suggestions.
- Pick the shell for new tabs in Settings > Behavior: Windows PowerShell, PowerShell 7, Command Prompt, Git Bash or WSL on Windows, and the shells in `/etc/shells` on macOS and Linux.
- New Tab, Command Palette and Settings in the right-click menu on Windows and Linux, which have no menu bar.
- On Windows and Linux, a menu button at the end of the tab bar opens Brisa's menus (Brisa, Shell, Edit, View and Window), with the same items and shortcuts as the macOS menu bar. Submenus open on hover or with the arrow keys. The tab bar now always shows on these systems, because it holds the button.

### Changed

- The cursor stops blinking after 15 seconds without input. While it blinks, macOS keeps about 90 MB of window buffers for Brisa, so an idle window now uses about 55 MB instead of 150 MB. Typing, clicking or switching panes starts the blink again.

### Fixed

- On Windows, Brisa no longer opens a blank window that stops responding at first launch, and no console windows flash. Translucent windows show the Windows 11 acrylic background instead of a washed-out white, title bars follow the theme, and `brisa.exe` has Brisa's icon.
- On Windows, PowerShell gets command blocks, failed-command marks, jumping between commands, Run Last Command Again, notifications and tab titles with the folder name, and new tabs and splits open in the current folder. Commands Brisa types for you no longer show stray `^E^U` characters.
- The default quick terminal shortcut no longer shows a warning at every launch when another app already uses it.
- The quick terminal on Windows no longer goes under the taskbar or past the screen edge, and no longer types the last key of its hotkey.
- Shift+Enter inserts a new line in Claude Code and other programs that use the kitty keyboard protocol, instead of sending the prompt. Brisa now answers when a program asks for the protocol and then reports Enter, Tab and Backspace with modifiers, Escape, and Ctrl or Alt shortcuts the way the protocol defines. Programs that do not ask for it, such as zsh and vim, get the same keys as before.

## [1.0.0-beta.1] - 2026-12-09

First beta of Brisa 1.0, rewritten in Rust so it also runs on Windows and Linux.

### Added

- Windows and Linux versions with the same features as on macOS. The app shortcuts use Ctrl+Shift, progress shows on the taskbar or launcher, folders get "Open in Brisa" and `brisa://` links open Brisa. On Windows, PowerShell gets the `brisa` command.
- Receive beta versions in Settings > Behavior, or `"beta_updates": true`, offers pre-releases and then the final release when it ships. Beta builds start with it on.

### Changed

- Brisa is a native Rust app built on alacritty_terminal, winit and wgpu instead of Swift and SwiftTerm. `config.json` and `session.json` keep their format, so settings, tabs and folders from 0.6 carry over.

## [0.6.0] - 2026-12-08

### Added

- Select the command line with the mouse. Drag, double-click a word or triple-click a line, then type to replace the selection, press Delete to remove it or Cmd+C/X to copy or cut it. Shift-click extends the selection.
- Tab shows a menu with the choices zsh offers and their descriptions when there is more than one. Type to filter, Return inserts, and Tab on a folder opens its contents. Turn it off in Settings or with `completion_menu`.
- Tabs can sit in a resizable sidebar on the left (`tab_position`), and the tab bar can stay visible with a single tab (`always_show_tab_bar`). Holding the tab shortcut modifiers for a second shows each tab's shortcut.
- zsh messages, the `brisa` command help and the detached HEAD label follow the interface language.

### Changed

- Tabs use Brisa's own tab bar instead of macOS window tabs. Drag tabs to reorder them, middle-click to close them, and right-click to rename, color or close them.

### Fixed

- Typing over a command line selection could insert the text instead of replacing it after the Git status refreshed the prompt.
- A click on the command line placed the cursor on the wrong character after wide characters or tabs, or on an earlier line of multiline input.
- Tab titles stopped following the folder after the network renamed the Mac.
- Universal builds recorded macOS 13 as their SDK, so AppKit drew the older window style.

## [0.5.2] - 2026-12-05

### Added

- Updates install from inside the app. Check for Updates offers Download and Install: Brisa downloads the new version, checks its checksum and Apple signature, and installs it when it restarts. Your tabs and folders are restored.

## [0.5.1] - 2026-12-05

### Fixed

- Cmd+click on a path opened it twice, in your editor and in the default app. It now opens once.
- VoiceOver read only the first screen of the terminal and placed the cursor on the first line. It now reads the current text and cursor line.
- A `brisa://` or `ssh://` link opened from another app could show its confirmation twice and also open in Terminal. It now shows one confirmation and stays in Brisa.

## [0.5.0] - 2026-12-04

### Added

- Secure Keyboard Entry (app menu and Settings > Behavior).
- Drag files onto a pane to paste their escaped paths.
- Cmd+click on `file:line:col` opens the file at that line in VS Code, Cursor, Zed, Sublime Text or Xcode (`editor` in `config.json`).
- Tab titles follow the title a running program sets (OSC 0/2), for example `ssh`, `vim` or `htop`.
- Follow the system light/dark appearance with a theme for each (`follow_system_appearance`, `light_theme`, `dark_theme`).
- Right-click context menu: copy, paste, open link or path, per-command actions (copy command, run again, copy or select output), splits.
- Option as Meta, for the left, right or both Option keys (`option_as_meta`).
- Notifications that programs send with OSC 9 and OSC 777 (`program_notifications`), a visual bell and a tab mark for a bell in the background (`bell`).
- OSC 9;4 progress on the tab and on the Dock icon.
- `config.json` reloads by itself when it changes on disk.
- Copy on select (`copy_on_select`).
- Move focus between panes by direction (Opt+Cmd+arrows).
- Snippets: saved commands in the command palette, in Settings > Snippets and as `snippet:Name` shortcuts.
- Command palette: fuzzy matching, themes, setting toggles, snippets, profiles, SSH hosts and shell history.
- Type in all panes of a tab at once (Opt+Cmd+I).
- Import themes from iTerm2 (`.itermcolors`), Ghostty, base16 (`.yaml`) and Brisa JSON, stored in `~/.config/brisa/themes`. The 16 ANSI colors are editable in Settings.
- Profiles in `config.json` (`profiles`): theme, font, start command and folder for a tab, applied by hand or by folder (`match_directory`).
- Session restore keeps divider positions, per-pane text size and the screen text (`restore_scrollback`).
- Quick terminal: slide animation, position, size, screen, hide on focus loss, and a shortcut field in Settings.
- Run the last command again (Cmd+Shift+E), copy the last command, select the last output.
- `brisa` command inside Brisa, the `brisa://` URL scheme, `ssh://` links, opening folders with Brisa and an "Open in Brisa" Finder service. A link from outside Brisa asks before it runs a command.
- Daily check for a new release on GitHub (`check_for_updates`), and Check for Updates in the app menu.
- Universal build (Apple Silicon and Intel).
- Optional GPU rendering with Metal (`gpu_rendering`, experimental).
- bash and fish support with shell integration (`shell` in `config.json`, or your login shell).
- SSH hosts from `~/.ssh/config` in the command palette and Shell > New SSH Tab.
- VoiceOver can read the terminal text; command results are announced.

### Security

- Programs can no longer read the clipboard with OSC 52 unless you allow it (`clipboard_read`). Writing to the clipboard still works.

## [0.4.0] - 2026-12-04

### Added

- Interface language setting: Spanish, English or follow macOS. Change it in Settings > Behavior or with the `language` key in `config.json`. It applies without restarting.

### Changed

- The interface now follows the macOS language by default. It was always Spanish before.

## [0.3.1] - 2026-11-28

First public release.

### Added

- Tabs, windows and split panes, restored on relaunch.
- Warp-style command-line editing with Mac shortcuts.
- History suggestions, syntax highlighting and history search (Ctrl+R).
- Two-line prompt with folder, git branch and status, and command duration.
- Command blocks, command palette, frequent folders with `z` and a global quick terminal.
- Four built-in themes (Bruma, Tinta, Grafito, Papel) and a settings window.

[Unreleased]: https://github.com/KevinArce98/brisa/compare/v1.2.1...HEAD
[1.2.1]: https://github.com/KevinArce98/brisa/releases/tag/v1.2.1
[1.2.0]: https://github.com/KevinArce98/brisa/releases/tag/v1.2.0
[1.1.0]: https://github.com/KevinArce98/brisa/releases/tag/v1.1.0
[1.0.0]: https://github.com/KevinArce98/brisa/releases/tag/v1.0.0
[1.0.0-beta.3]: https://github.com/KevinArce98/brisa/releases/tag/v1.0.0-beta.3
[1.0.0-beta.2]: https://github.com/KevinArce98/brisa/releases/tag/v1.0.0-beta.2
[1.0.0-beta.1]: https://github.com/KevinArce98/brisa/releases/tag/v1.0.0-beta.1
[0.6.0]: https://github.com/KevinArce98/brisa/releases/tag/v0.6.0
[0.5.2]: https://github.com/KevinArce98/brisa/releases/tag/v0.5.2
[0.5.1]: https://github.com/KevinArce98/brisa/releases/tag/v0.5.1
[0.5.0]: https://github.com/KevinArce98/brisa/releases/tag/v0.5.0
[0.4.0]: https://github.com/KevinArce98/brisa/releases/tag/v0.4.0
[0.3.1]: https://github.com/KevinArce98/brisa/releases/tag/v0.3.1
