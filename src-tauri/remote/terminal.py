"""Interactive PTY on a separate channel of the authenticated SSH connection."""
import fcntl
import json
import os
import pty
import pwd
import select
import signal
import struct
import sys
import termios
import time


def resize(fd, frame):
    columns, rows = struct.unpack('!HH', frame)
    if not (1 <= columns <= 1024 and 1 <= rows <= 512):
        raise ValueError('terminal dimensions')
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', rows, columns, 0, 0))


def login(account, size):
    resize(0, size)
    shell = account.pw_shell
    env = dict(os.environ, HOME=account.pw_dir, USER=account.pw_name, LOGNAME=account.pw_name,
               SHELL=shell, TERM='xterm-256color', COLORTERM='truecolor',
               GHOSTTY_SHELL_FEATURES='sudo')
    # Preserve an existing terminfo location for sudo, as in Ghostty's bash integration.
    # Do not install files, set privileges or replace the user's login shell.
    if env.get('TERMINFO') and os.path.basename(shell) == 'bash':
        env['BASH_FUNC_sudo%%'] = '''() {
            case "$1" in -e|--edit) command sudo "$@";;
            *) command sudo --preserve-env=TERMINFO "$@";;
            esac
        }'''
    os.execve(shell, ['-' + os.path.basename(shell)], env)


def relay(master):
    # A zero-length frame carries the new column and row counts. All other
    # frames contain literal terminal input. Output is an unmodified VT stream.
    frames, keys, output = bytearray(), bytearray(), bytearray()
    for fd in (0, 1, master):
        os.set_blocking(fd, False)
    while True:
        readers, writers = [], []
        if len(keys) < 65536:
            readers.append(0)
        if len(output) < 65536:
            readers.append(master)
        if keys:
            writers.append(master)
        if output:
            writers.append(1)
        ready, writable, _ = select.select(readers, writers, [])
        if 1 in writable:
            del output[:os.write(1, output)]
        if master in writable:
            del keys[:os.write(master, keys)]
        if 0 in ready:
            data = os.read(0, 65536)
            if not data:
                return
            frames.extend(data)
            while len(frames) >= 4:
                count, = struct.unpack_from('!I', frames)
                end = 4 + (count or 4)
                if count > 65536:
                    raise ValueError('oversized input')
                if len(frames) < end:
                    break
                if count:
                    keys.extend(frames[4:end])
                else:
                    resize(master, frames[4:end])
                del frames[:end]
        if master in ready:
            try:
                data = os.read(master, 65536)
            except OSError:
                data = b''
            if not data:
                # Flush the final screen, including a command followed by exit.
                os.set_blocking(1, True)
                while output:
                    del output[:os.write(1, output)]
                return
            output.extend(data)


def stop(child, master):
    os.close(master)
    try:
        os.kill(child, signal.SIGHUP)
        for _ in range(20):
            if os.waitpid(child, os.WNOHANG)[0]:
                return
            time.sleep(0.025)
        os.kill(child, signal.SIGKILL)
        os.waitpid(child, 0)
    except (ChildProcessError, ProcessLookupError):
        pass


def open_terminal():
    request = json.loads(sys.stdin.buffer.readline(131072))
    account = pwd.getpwuid(os.geteuid())
    if request['user'] != account.pw_name:
        return
    shell = account.pw_shell
    if (not os.path.isabs(shell) or os.path.basename(shell) in ('false', 'nologin')
            or not os.path.isfile(shell) or not os.access(shell, os.X_OK)):
        print('NO_SHELL', flush=True)
        return
    try:
        os.chdir(request['folder'] or account.pw_dir)
    except OSError:
        print('NO_FOLDER', flush=True)
        return
    # No binary input can arrive before the desktop receives this notice.
    print('TOWER_PTY_READY', flush=True)
    first = b''
    while len(first) < 8:
        data = os.read(0, 8 - len(first))
        if not data:
            return
        first += data
    if first[:4] != bytes(4):
        return
    child, master = pty.fork()
    if child == 0:
        try:
            login(account, first[4:])
        finally:
            os._exit(1)
    try:
        relay(master)
    finally:
        stop(child, master)


try:
    open_terminal()
except (OSError, KeyError, ValueError):
    sys.exit(1)
