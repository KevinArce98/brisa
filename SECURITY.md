# Security policy

Brisa runs shell commands and handles everything you type and paste, so security reports are taken seriously.

## Reporting a vulnerability

Please do not open a public issue. Report it privately from the repository's **Security** tab with **Report a vulnerability**. Include the Brisa version, your operating system and its version, the shell and the steps to reproduce.

## Supported versions

Only the latest release receives fixes.

## Known limitations

### Command markers from shells without Brisa's integration

Brisa learns where each command starts and ends from the shell. Brisa's own integration for zsh, bash, fish and PowerShell signs the end of each command with a secret that only that shell knows, so a program's output cannot claim that a command finished. Extra prompt markers, such as the ones fish 4 or a prompt theme writes next to Brisa's, do not change this: every marker before a command starts belongs to the same prompt.

Shells without that integration send only the standard OSC 133 markers, which carry no secret. That covers a shell on another host over ssh, `bash --norc`, a fish that does not load Brisa's integration (fish 4 sends the markers by itself) and any other shell Brisa does not set up. There, any program that writes `OSC 133;D` (for example `cat` on a crafted file) can make Brisa treat the command as finished:

- The block shows the exit status the program chose, and the tab can be marked as failed.
- The screen reader announces that the command finished.
- The tab stops showing a running command, so closing the pane, tab or window no longer asks for confirmation while the real command keeps running.

The program cannot run commands, read anything or trigger the finished-command notification this way, because that notification needs the command's duration, which only the signed marker carries. A command that runs inside a shell with Brisa's integration, such as `ssh` started from zsh, keeps its own signed marker: output from the remote host can only finish the remote host's commands.
