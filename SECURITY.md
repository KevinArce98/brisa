# Security policy

Brisa runs shell commands and handles everything you type and paste, so security reports are taken seriously.

## Reporting a vulnerability

Please do not open a public issue. Report it privately from the repository's **Security** tab with **Report a vulnerability**. Include the Brisa version, your operating system and its version, the shell and the steps to reproduce.

## Supported versions

Only the latest release receives fixes.

## Known limitations

### Images that programs ask Brisa to read

The kitty graphics protocol lets a program name a file, a temporary file or a shared memory object for Brisa to read as an image, instead of sending the pixels in its output. Brisa reads them with your permissions, as kitty does, so a program on a remote host reached over ssh can ask Brisa to read a file on your computer. Brisa only shows what it reads as a picture inside the terminal and never sends file contents back, but the answer to the request tells the program whether the file could be read and decoded. To limit this:

- Brisa refuses anything under `/proc`, `/sys` and `/dev` (except `/dev/shm`) and anything that is not a regular file, and it reads at most 64 MiB.
- On Windows, Brisa refuses files on other computers (`\\server\share`), because opening one signs in to that server with your Windows account. Versions 1.2.0 and 1.2.1 did not.
- A temporary file must be in a temporary folder and have `tty-graphics-protocol` in its path; Brisa deletes it after reading it.
- A shared memory object is removed after it is read. Windows has no shared memory transfer.

### Command markers from shells without Brisa's integration

Brisa learns where each command starts and ends from the shell. Brisa's own integration for zsh, bash, fish and PowerShell signs the end of each command with a secret that only that shell knows, so a program's output cannot claim that a command finished. Extra prompt markers, such as the ones fish 4 or a prompt theme writes next to Brisa's, do not change this: every marker before a command starts belongs to the same prompt.

Shells without that integration send only the standard OSC 133 markers, which carry no secret. That covers a shell on another host over ssh, `bash --norc`, a fish that does not load Brisa's integration (fish 4 sends the markers by itself) and any other shell Brisa does not set up. There, any program that writes `OSC 133;D` (for example `cat` on a crafted file) can make Brisa treat the command as finished:

- The block shows the exit status the program chose, and the tab can be marked as failed.
- The screen reader announces that the command finished.
- The tab stops showing a running command, so closing the pane, tab or window no longer asks for confirmation while the real command keeps running.

The program cannot run commands, read anything or trigger the finished-command notification this way, because that notification needs the command's duration, which only the signed marker carries. A command that runs inside a shell with Brisa's integration, such as `ssh` started from zsh, keeps its own signed marker: output from the remote host can only finish the remote host's commands.
