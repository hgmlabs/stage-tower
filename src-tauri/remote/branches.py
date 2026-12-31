from urllib.parse import urlsplit

BASES = ('main', 'master', 'trunk')
ACCESS = 'Git cannot fetch origin. Check the server account’s Git access and remote address.'


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=True).encode()).hexdigest()


def origin(root):
    address = safe_text(git(root, 'remote', 'get-url', 'origin', reason='This repository needs an origin remote.'),
                        'origin address')
    require(not address.startswith('-') and '::' not in address.split('://')[0], 'Unsupported origin transport.')
    if address.startswith('/'):
        return address
    if '://' in address:
        parsed = urlsplit(address)
        require(parsed.scheme in ('https', 'ssh', 'file') and not parsed.password
                and not parsed.query and not parsed.fragment and
                (parsed.scheme == 'ssh' or not parsed.username),
                'Use a Git remote without embedded credentials or query parameters.')
        return address
    require(re.fullmatch(r'(?:[\w.-]+@)?[\w.-]+:.+', address) and '::' not in address,
            'Use an SSH, HTTPS or absolute local origin address.')
    return address


def commit_id(value):
    require(isinstance(value, str) and re.fullmatch(r'(?:[0-9a-f]{40}|[0-9a-f]{64})', value),
            'Git returned an invalid commit ID.')
    return value


def current_head(root):
    code, data = git_result(root, 'symbolic-ref', '--quiet', 'HEAD')
    require(code in (0, 1), 'Cannot determine the current branch.')
    require(code or data.startswith(b'refs/heads/'), 'HEAD points outside the local branch namespace.')
    branch = safe_text(data.decode().strip()[11:], 'current branch') if not code else None
    head = git(root, 'rev-parse', '--verify', 'HEAD^{commit}', reason='The checkout needs an initial commit.')
    return branch, commit_id(head)


def local_and_remote(root):
    output = git(root, 'for-each-ref', '--format=%(refname)%00%(objectname)%00%(objecttype)%00%(symref)',
                 'refs/heads/', 'refs/remotes/origin/')
    groups = {}
    for line in output.split('\n') if output else []:
        ref, oid, kind, symbolic = line.split('\0')
        if symbolic or kind != 'commit':
            continue
        key, prefix = ('local', 'refs/heads/') if ref.startswith('refs/heads/') else ('remote', 'refs/remotes/origin/')
        name = safe_text(ref.removeprefix(prefix), 'branch name', 1024)
        group = groups.setdefault(name, dict(name=name, local=None, remote=None))
        group[key] = commit_id(oid)
        require(len(groups) <= 10000, 'Too many branches to display safely.')
    return groups


def refresh(root):
    remote = origin(root)
    require(git_result(root, 'config', '--get', 'remote.origin.uploadpack')[0] == 1,
            'Custom Git upload commands are not supported.')
    git(root, 'fetch', '--no-tags', '--prune', '--no-prune-tags', '--no-write-fetch-head', '--no-recurse-submodules',
        '--no-auto-maintenance', '--refmap=', 'origin', '+refs/heads/*:refs/remotes/origin/*',
        reason=ACCESS)
    defaults = git(root, 'ls-remote', '--symref', 'origin', 'HEAD', reason=ACCESS)
    refs = [line.split('\t')[0].removeprefix('ref: refs/heads/') for line in defaults.splitlines()
            if line.startswith('ref: refs/heads/') and line.endswith('\tHEAD')]
    groups = local_and_remote(root)
    primary = refs[0] if len(refs) == 1 and refs[0] in BASES and groups.get(refs[0], {}).get('remote') else None
    branch, head = current_head(root)
    return dict(root=str(root), origin=remote, current=branch, head=head, primary=primary,
                branches=sorted(groups.values(), key=lambda item: item['name']))
