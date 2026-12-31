COLLISION = 'Protected path collision. No reset was attempted. Inspect the server files and selected trees.'


def ancestors(path):
    return {str(part) for part in Path(path).parents if part.parts}


def inspect_trees(run, files):
    protected = set(run.snapshot['untracked']) | files['ignored']
    directories = set(files['empty'])
    for name in protected | files['empty']:
        directories.update(ancestors(name))
    ignored_dirs = {name[:-1] for name in fields(git(run.root, 'ls-files', '--others', '--ignored',
                                                     '--exclude-standard', '--directory', '-z')) if name.endswith('/')}
    protected_prefixes = protected | ignored_dirs
    commits = [run.snapshot['head'], run.data['base']['commit'], *[p['commit'] for p in run.data['sources']]]
    for oid in dict.fromkeys(commits):
        rows = git(run.root, 'ls-tree', '-r', '-z', commit_id(oid), reason='Cannot read a reviewed Git tree.')
        for entry in fields(rows):
            mode, name = entry.split('\t', 1)
            relative(name)
            require(mode.split()[1] == 'blob', 'A selected tree includes a submodule. Inspect it manually.')
            require(name not in protected and name not in directories and name not in ignored_dirs
                    and not ancestors(name).intersection(protected_prefixes), COLLISION)
    # A staged addition can be removed by reset even when HEAD has no such entry.
    require(not files['tracked'].intersection(protected | directories), COLLISION)


def protect_files(run, files):
    paths = run.snapshot['untracked']
    if not paths:
        return
    backup = run.path / 'untracked'
    backup.mkdir(mode=0o700)
    device = backup.stat().st_dev
    for name in paths:
        original = run.root / name
        require(original.lstat().st_dev == device and os.access(original.parent, os.W_OK | os.X_OK),
                'The untracked files need a writable private run folder on the same disk.')
        require(original.lstat().st_nlink == 1, 'An untracked hard link needs manual inspection.')
        (backup / name).parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    run.data.update(backup=str(backup), manual=True)
    run.step('isolate')
    for name in paths:
        source, destination = run.root / name, backup / name
        require(file_state(run.root, name) == files['signatures'][name], STALE)
        require(not os.path.lexists(destination), 'The backup path is occupied. Inspect the run folder.')
        try:
            source.rename(destination)
            sync_directory(source.parent)
            sync_directory(destination.parent)
        except OSError as error:
            raise Failure('File isolation stopped. Check the private run folder before recovery.') from error
        actual, expected = fingerprint(destination), files['signatures'][name]
        require(actual[:-2] == expected[:-2] and actual[-1] == expected[-1],
                'A moved file changed. Check the private run folder before recovery.')


def verify_ignored(root, files):
    for name in files['ignored']:
        require(file_state(root, name) == files['signatures'][name],
                'An ignored file changed. Inspect this checkout before proceeding.')


def clean_checkout(run, files):
    run.step('protect')
    inspect_trees(run, files)
    changes, current = inventory(run.root)
    require(changes['changes'] == run.snapshot['changes'], STALE)
    protect_files(run, current)
    remaining, now = inventory(run.root)
    require(not remaining['untracked'] and current['ignored'] == now['ignored']
            and current['index'] == now['index'] and current['folders'] == now['folders']
            and changes['staged'] == remaining['staged'] and changes['unstaged'] == remaining['unstaged'], STALE)
    require(all(current['signatures'].get(name) == value for name, value in now['signatures'].items()), STALE)
    require(current_head(run.root) == (run.snapshot['current'], run.snapshot['head']), STALE)
    check_git_state(run.root, run.data['target'])
    run.data.update(git='running', manual=True)
    run.step('cleanup')
    if changes['staged'] or changes['unstaged']:
        git(run.root, 'reset', '--hard', '--no-recurse-submodules', 'HEAD',
            reason='Reset failed. Inspect the checkout and the private run folder.')
    require(not git(run.root, 'status', '--porcelain=v1', '-z', '--untracked-files=all'),
            'The checkout still has changes. Inspect the working files.')
    verify_ignored(run.root, files)
    run.step('clean')
