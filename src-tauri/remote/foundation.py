"""Stage Tower fixed operations. Loaded into one isolated Python process per SSH request."""
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import signal
import stat
import subprocess
import sys
import time


class Failure(Exception):
    """Only send messages that are safe to display."""


def require(condition, message):
    if not condition:
        raise Failure(message)


def safe_text(value, description, limit=4096):
    require(isinstance(value, str) and 0 < len(value) <= limit and
            not re.search(r'[\x00-\x1f\x7f-\x9f\ud800-\udfff\u202a-\u202e\u2066-\u2069]', value),
            'Invalid ' + description + '. Check the name and try again.')
    return value


def folder(value):
    path = Path(safe_text(value, 'folder path'))
    require(path.is_absolute(), 'Choose an absolute server path.')
    try:
        absolute = path.resolve(strict=True)
        require(absolute.is_dir(), 'Choose a directory on the server.')
        require(os.access(absolute, os.R_OK | os.X_OK), 'Permission denied. Choose a readable folder.')
        return Path(safe_text(str(absolute), 'folder path'))
    except PermissionError as error:
        raise Failure('Permission denied. Choose a readable folder.') from error
    except (OSError, RuntimeError) as error:
        raise Failure('Server folder is missing or inaccessible.') from error


def repository_kind(path):
    """Read only Git layout markers. Selection still validates the root with Git."""
    try:
        marker = path / '.git'
        if marker.is_file():  # Linked worktree or submodule.
            with marker.open('rb') as gitfile:
                line = gitfile.readline(4097)
            location = line[8:].rstrip(b'\r\n')
            if len(line) > 4096 or not line.startswith(b'gitdir: ') or not location:
                return None
            marker = path / os.fsdecode(location)
        if (marker / 'HEAD').is_file() and ((marker / 'objects').is_dir() or (marker / 'commondir').is_file()):
            return 'checkout'
        if (path / 'HEAD').is_file() and (path / 'objects').is_dir() and (path / 'refs').is_dir():
            return 'bare'
    except (OSError, ValueError):
        # A missing or inaccessible marker must not hide a navigable folder.
        return None
    return None


def browse(value):
    root = folder(value)
    entries = []
    with os.scandir(root) as scan:
        for entry in scan:
            try:
                if entry.is_dir() and entry.name != '.git':
                    entries.append(dict(name=safe_text(entry.name, 'folder name'),
                                        repository=repository_kind(Path(entry.path))))
            except (FileNotFoundError, PermissionError):
                continue
            require(len(entries) <= 10000, 'Too many folders. Choose a narrower path.')
    return dict(path=str(root), entries=sorted(entries, key=lambda item: (item['name'].casefold(), item['name'])))


def git_environment():
    env = {key: value for key, value in os.environ.items() if not key.startswith('GIT_')}
    env.update(LC_ALL='C', GIT_TERMINAL_PROMPT='0', GIT_ASKPASS='/bin/false',
               GIT_EDITOR='/bin/false', GIT_MERGE_AUTOEDIT='no', GIT_OPTIONAL_LOCKS='0',
               SSH_ASKPASS_REQUIRE='never', GIT_NO_REPLACE_OBJECTS='1',
               GIT_SSH_COMMAND='ssh -T -o BatchMode=yes -o StrictHostKeyChecking=yes -o ForwardAgent=no')
    return env


def bounded_output(child, timeout, limit):
    deadline = time.monotonic() + timeout
    data = bytearray()
    with selectors.DefaultSelector() as ready, child.stdout:
        ready.register(child.stdout, selectors.EVENT_READ)
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not ready.select(remaining):
                raise subprocess.TimeoutExpired(child.args, timeout)
            block = os.read(child.stdout.fileno(), 65536)
            if not block:
                child.wait(timeout=max(0, deadline - time.monotonic()))
                return bytes(data)
            if len(data) + len(block) > limit:
                child.kill()
                child.wait()
                raise Failure('This Git result is too large to display. Choose a smaller change.')
            data.extend(block)


def git_result(root, *args, timeout=45, on_start=None, limit=None):
    command = ['git', '-c', 'core.hooksPath=/dev/null', '-c', 'core.fsmonitor=false',
               '-c', 'submodule.recurse=false', '-c', 'protocol.ext.allow=never',
               '-c', 'commit.gpgSign=false', '-c', 'merge.autoStash=false',
               '-c', 'rerere.enabled=false', '-c', 'gc.auto=0', *args]
    try:
        child = subprocess.Popen(command, cwd=root, env=git_environment(), stdin=subprocess.DEVNULL,
                                 stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True)
    except FileNotFoundError as error:
        raise Failure('Install Git on the server and check the selected folder.') from error
    if on_start:
        on_start()
    try:
        result = bounded_output(child, timeout, limit) if limit else child.communicate(timeout=timeout)[0]
    except subprocess.TimeoutExpired as error:
        os.killpg(child.pid, signal.SIGKILL)
        child.wait()
        raise Failure('Server Git operation timed out. Inspect the repository before retrying.') from error
    require(len(result) <= 64 * 1024 * 1024, 'Git response too large for a safe review.')
    return child.returncode, result


def git(root, *args, reason='Server Git operation failed. Inspect the selected repository.'):
    status, data = git_result(root, *args)
    require(status == 0, reason)
    return data.decode('utf-8').removesuffix('\n')


def resolve_root(value):
    selected = folder(value)
    path = git(selected, 'rev-parse', '--show-toplevel',
               reason='Select a Git working folder. This folder is not an accessible checkout.')
    root = folder(path)
    require(selected.is_relative_to(root), 'Git returned an unexpected repository root.')
    return dict(selected=str(selected), root=str(root))


def checked_root(value):
    result = resolve_root(value)
    require(result['root'] == result['selected'] == value, 'The repository path changed. Select the root again.')
    return Path(result['root'])


def send(value):
    raw = json.dumps(value, ensure_ascii=True, separators=(',', ':'), allow_nan=False).encode() + b'\n'
    require(len(raw) <= 4 * 1024 * 1024, 'Response exceeds the review limit. Reduce the selection.')
    try:
        while raw:
            raw = raw[os.write(1, raw):]
    except (BrokenPipeError, ConnectionResetError):
        # A committed run must still write its durable record after a disconnect.
        return
