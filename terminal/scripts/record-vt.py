import fcntl
import os
import pty
import select
import signal
import struct
import sys
import tempfile
import termios
from pathlib import Path

TERMINAL = Path(__file__).resolve().parent.parent
CORPUS = TERMINAL / "tests" / "vt"
COLUMNS = 80
LINES = 24
QUIET_SECONDS = 1.5

PROGRAMS = {
    "vim": ["vim", "-u", "NONE", "-i", "NONE", "-N", "-n", "-c", "syntax on", "-c", "set number", "src/quick.rs"],
    "less": ["less", "../LICENSE"],
    "git-log": ["git", "--no-pager", "log", "--graph", "--oneline", "--decorate", "--color=always", "-n", "30", "v1.0.0-beta.2"],
    "man": ["man", "ls"],
}


def record(name, argv, home):
    environment = {
        "TERM": "xterm-256color",
        "LANG": "en_US.UTF-8",
        "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
        "HOME": home,
        "COLUMNS": str(COLUMNS),
        "LINES": str(LINES),
    }
    pid, descriptor = pty.fork()
    if pid == 0:
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", LINES, COLUMNS, 0, 0))
        os.chdir(TERMINAL)
        os.execvpe(argv[0], argv, environment)
    output = bytearray()
    while True:
        ready, _, _ = select.select([descriptor], [], [], QUIET_SECONDS)
        if not ready:
            break
        try:
            chunk = os.read(descriptor, 65536)
        except OSError:
            break
        if not chunk:
            break
        output += chunk
    try:
        os.kill(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    os.waitpid(pid, 0)
    os.close(descriptor)
    path = CORPUS / f"{name}.{COLUMNS}x{LINES}.bin"
    path.write_bytes(bytes(output))
    print(f"{path.relative_to(TERMINAL)}: {len(output)} bytes")


def main():
    names = sys.argv[1:] or list(PROGRAMS)
    with tempfile.TemporaryDirectory() as home:
        for name in names:
            record(name, PROGRAMS[name], home)


if __name__ == "__main__":
    main()
