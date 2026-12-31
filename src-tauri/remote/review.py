STALE = 'The reviewed inputs changed. Refresh branches and review the changes again.'


def script_identity(value):
    path = Path(safe_text(value, 'script path'))
    require(path.is_absolute(), 'Enter an absolute path to one server executable.')
    try:
        resolved = path.resolve(strict=True)
        require(resolved.is_file() and os.access(resolved, os.R_OK | os.X_OK),
                'Choose a readable executable script on the server.')
        return safe_text(str(resolved), 'script path'), digest(fingerprint(resolved))
    except (OSError, RuntimeError) as error:
        raise Failure('The script is missing or inaccessible. Choose a server executable.') from error


def common_directory(root):
    return folder(git(root, 'rev-parse', '--path-format=absolute', '--git-common-dir'))


def directory_id(path):
    info = path.stat()
    return digest([str(path), info.st_dev, info.st_ino])


def check_selection(root, selection, listing):
    branches = {item['name']: item for item in listing['branches']}
    target = selection['target']
    base = selection['base']
    sources = selection['sources']
    require(listing['origin'] == selection['origin'] and branches.get(target['name']) == target, STALE)
    require(base['name'] in BASES, 'Choose main, master or trunk as the remote base.')
    require(sources, 'Choose at least one source branch.')
    used = {base['name'], target['name']}
    for item in sources:
        require(item['name'] not in used, 'Exclude the base, target and duplicate sources.')
        used.add(item['name'])
    for item in [base, *sources]:
        name = item['name']
        require(name in branches and branches[name]['remote'] == commit_id(item['commit']), STALE)
    name = target['name']
    require(name not in ('HEAD', '@', '-') and not name.startswith('-')
            and git_result(root, 'check-ref-format', 'refs/heads/' + name)[0] == 0,
            'Select a valid local target branch.')


def preview(selection):
    root = checked_root(selection['root'])
    resolved, script_id = script_identity(selection['script'])
    listing = refresh(root)
    check_selection(root, selection, listing)
    changes, files = inventory(root)
    if Path(resolved).is_relative_to(root):
        require(str(Path(resolved).relative_to(root)) not in changes['untracked'],
                'An untracked script would move during cleanup. Choose an executable outside the checkout.')
    old = selection['target']['local']
    lost = []
    if old:
        lost = [commit_id(oid) for oid in git(root, 'rev-list', commit_id(old), '--not',
                                               selection['base']['commit']).splitlines()]
    snapshot = dict(repository=directory_id(common_directory(root)), checkout=directory_id(root),
                    current=listing['current'], head=listing['head'], script=resolved, scriptId=script_id,
                    lost=lost, **changes)
    return snapshot, files
