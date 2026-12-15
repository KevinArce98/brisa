# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Astro (chosen by the owner), static output. Site lives in `website/`. Nine languages: Spanish (default), English, Brazilian Portuguese, French, German, Italian, Japanese, Simplified Chinese and Korean, using Astro i18n routing. Hosted on Cloudflare (Workers static assets) at https://brisa.kevinarias.dev; the build stays plain static output.

## Users

Developers on macOS who live in the terminal and want one that works well from the first launch, without assembling plugins, prompts and dotfiles themselves. (Inferred from the README, not yet confirmed by the owner.)

## Product Purpose

Brisa is a lightweight terminal for macOS, Windows and Linux, written in Rust on top of alacritty_terminal. It ships with what is normally installed separately: Warp-style line editing, history suggestions, syntax highlighting, a git-aware prompt and history search. The website exists to explain Brisa and get the visitor to download it.

## Positioning

Everything is built in and nothing leaks out: Brisa installs nothing on the system and never touches the user's `.zshrc`. The whole app is a 6.4 MB download, and its source is public so anyone can check what a program that sees every keystroke actually does.

## Operating Context

- macOS 13 or later. zsh (the macOS default shell) gets the full experience; bash and fish get shell integration without the bundled zsh extras.
- Universal build: Apple Silicon and Intel.
- Installed by dragging the app from a DMG to Applications. Signed with Developer ID and notarized by Apple.
- Settings live in `~/.config/brisa/config.json` and in a settings window (Cmd+,).

## Capabilities and Constraints

Confirmed in `README.md` and `terminal/src`:

- Tabs, windows and split panes (Cmd+D, Cmd+Shift+D), restored on relaunch.
- Command-line editing: Cmd/Option + arrows, Shift selection, Cmd+C/X/Z, click to move the cursor.
- History suggestions (→ accepts), syntax highlighting, history search with Ctrl+R.
- Two-line prompt with folder, git branch and status (computed in the background) and command duration.
- Command blocks: Cmd+↑/↓ jumps between commands, Cmd+Shift+C copies the last output, failed outputs are marked.
- Command palette (Cmd+Shift+P), jump to frequent folders with `z`, global quick terminal (Ctrl+Option+Space).
- On-screen search (Cmd+F), Cmd+click opens paths, inline images with `imgcat`.
- Warning when closing with running commands, confirmation before pasting risky text, notification when long commands finish.
- Four built-in themes: Bruma (default), Tinta, Grafito, Papel. Font, cursor, opacity and shortcuts are configurable.
- Version 0.6.0.

Distribution: free and open source under GPL-3.0 (`LICENSE`). Source at https://github.com/KevinArce98/brisa. The DMG is published as a GitHub Release asset (`Brisa-<version>.dmg` on tag `v<version>`).

## Brand Commitments

- Name: Brisa ("breeze").
- App icon: `terminal/resources/Brisa.icns`. Two wind streaks, a prompt chevron and a mint cursor block on a navy-to-teal ground.
- Default palette (theme Bruma) from `terminal/src/config.rs`: background `#12161b`, foreground `#d6dde6`, cursor `#8fd0ea`, selection `#26384a`, plus its 16 ANSI colors. The owner asked the site to use the app's palette.
- Typeface bundled with the app: DM Mono.
- The app's own interface is in English, Spanish, Brazilian Portuguese, French, German, Italian, Japanese, Simplified Chinese and Korean.

## Evidence on Hand

- The app itself, its source and its README.
- Real themes, real shortcuts and real prompt behavior, all reproducible on the site.
- Owner's benchmark against Terminal and iTerm2 (CPU, wakeups, memory), stored in `website/src/data/benchmarks.json`. Brisa wins on almost every metric; the exception is Unicode/emoji, where Terminal uses slightly less CPU.
- No testimonials, user counts or press. None may be invented.

## Product Principles

1. Complete on first launch: nothing to install, nothing to configure.
2. Leave no trace: the user's system and dotfiles stay untouched.
3. Light: small download, native code, no bloat.
4. Keyboard first, with the Mac conventions people already know.
