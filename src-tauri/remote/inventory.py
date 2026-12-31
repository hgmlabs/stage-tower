def fields(data):
    return data.removesuffix('\0').split('\0') if data else []


def relative(value):
    path = Path(safe_text(value, 'file name'))
    require(not path.is_absolute() and '..' not in path.parts and '.git' not in path.parts
            and value == str(path) and path.parts, 'Nested repositories or unsafe paths require inspection.')
    return value


def fingerprint(path):
    info = path.lstat()
    identity = [info.st_mode, info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns]
    if stat.S_ISLNK(info.st_mode):
        return identity + [digest(os.readlink(path))]
    require(stat.S_ISREG(info.st_mode), 'A special file needs inspection before deployment.')
    checksum = hashlib.sha256()
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        require(os.path.samestat(info, os.fstat(stream.fileno())), 'A file changed during review.')
        for block in iter(lambda: stream.read(131072), b''):
            checksum.update(block)
    return identity + [checksum.hexdigest()]


def file_state(root, name):
    path = root / relative(name)
    require(not any(p.is_symlink() for p in path.parents if p != root and p.is_relative_to(root)),
            'A parent folder changed to a link. Inspect the checkout.')
    try:
        if stat.S_ISDIR(path.lstat().st_mode):
            return 'directory'
        return fingerprint(path)
    except (FileNotFoundError, NotADirectoryError):
        return 'absent'


def directory_paths(root):
    def failed(error):
        raise error

    paths, empty = set(), set()
    for parent, folders, children in os.walk(root, onerror=failed, followlinks=False):
        directory = Path(parent)
        if directory == root and '.git' in folders:
            folders.remove('.git')
        if directory != root and not folders and not children:
            empty.add(relative(str(directory.relative_to(root))))
        require(directory == root or '.git' not in children, 'A nested worktree needs inspection.')
        for name in folders:
            entry = directory / name
            if not entry.is_symlink():
                paths.add(relative(str(entry.relative_to(root))))
    return paths, empty


def inventory(root):
    index = git(root, 'ls-files', '--stage', '-v', '-z')
    tracked = set()
    for item in fields(index):
        mode, name = item.split('\t', 1)
        require(mode.startswith('H ') and '160000 ' not in mode and mode.endswith(' 0'),
                'Resolve conflicts, submodules, skipped or assume-unchanged files before deployment.')
        tracked.add(relative(name))
    staged, unstaged = [], []
    status = git(root, 'status', '--porcelain=v1', '-z', '--no-renames', '--untracked-files=no')
    for item in fields(status):
        name = relative(item[3:])
        if item[0] != ' ':
            staged.append(name)
        if item[1] != ' ':
            unstaged.append(name)
    untracked = [relative(name) for name in fields(git(root, 'ls-files', '--others', '--exclude-standard', '-z'))]
    ignored = [relative(name) for name in fields(git(root, 'ls-files', '--others', '--ignored', '--exclude-standard', '-z'))]
    folders, empty = directory_paths(root)
    changes = sorted(set(staged + unstaged + untracked + ignored))
    signatures = {name: file_state(root, name) for name in changes}
    require(all(isinstance(signatures[name], list) for name in untracked + ignored),
            'A nested checkout or special file needs inspection.')
    stamp = digest([index, status, signatures, untracked, ignored, sorted(folders)])
    summary = dict(staged=staged, unstaged=unstaged, untracked=untracked, ignored=len(ignored), changes=stamp)
    return summary, dict(ignored=set(ignored), folders=folders, empty=empty, tracked=tracked,
                         index=digest(index), signatures=signatures)
