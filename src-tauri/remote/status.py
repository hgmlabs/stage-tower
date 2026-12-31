def read_record(path):
    if not os.path.lexists(path):
        return None
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid() and not info.st_mode & 0o077
            and info.st_size <= 3 * 1024 * 1024, 'Check access and permissions on the run record.')
    try:
        with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW), 'rb') as stream:
            return json.load(stream)
    except (json.JSONDecodeError, OSError) as error:
        raise Failure('Cannot read the private run record. Inspect the server.') from error


def inspect_run(root, state, request, locked):
    identifier = request['id']
    marker = read_record(state / 'active' / request['repository'])
    record = read_record(state / 'runs' / identifier / 'status.json')
    if record is not None:
        require(record['id'] == identifier and record['repository'] == request['repository']
                and record['root'] == str(root), 'The server record belongs to a different run.')
    branch, head = current_head(root)
    dirty = bool(git(root, 'status', '--porcelain=v1', '-z', '--untracked-files=all'))
    return dict(record=record, locked=locked, active=marker['id'] if marker else None,
                branch=branch, head=head, dirty=dirty)


def status(request):
    require(str(uuid.UUID(request['id'])) == request['id'], 'Invalid run ID.')
    root = checked_root(request['path'])
    common = common_directory(root)
    require(directory_id(common) == request['repository'], 'Repository identity changed. Inspect the original checkout.')
    state = private_state(root)
    try:
        with repository_lock(common):
            return inspect_run(root, state, request, False)
    except Busy:
        return inspect_run(root, state, request, True)

def acknowledge(request):
    identifier = request['id']
    require(str(uuid.UUID(identifier)) == identifier, 'Invalid run ID.')
    root = checked_root(request['path'])
    common = common_directory(root)
    require(directory_id(common) == request['repository'], 'Repository identity changed. Check the original checkout.')
    state = private_state(root)
    with repository_lock(common):
        current = inspect_run(root, state, request, False)
        require(current['active'] in (None, identifier), 'Another run requires inspection.')
        require(current['head'] == request['head'] and current['branch'] == request['branch']
                and current['dirty'] == request['dirty'], 'The checkout changed. Inspect the current status again.')
        record = current['record']
        require(not record or record['outcome'] in ('running', 'unknown'), 'Final status is available. Check it again.')
        directory = state / 'runs' / identifier
        directory.mkdir(mode=0o700, exist_ok=True)
        atomic_record(directory / 'inspected.json', dict(id=identifier, at=milliseconds(), head=current['head']))
        if current['active'] == identifier:
            marker = state / 'active' / request['repository']
            marker.unlink()
            sync_directory(marker.parent)
        return dict(id=identifier)
