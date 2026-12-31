# Read only the selected ref's committed objects. Never use the worktree as a diff endpoint.
PAGE_SIZE = 40
MAX_PATCH = 256 * 1024
DIFF_OPTIONS = ('--root', '-r', '--no-color', '--no-ext-diff', '--no-textconv',
                '--find-renames', '-l200', '--ignore-submodules=none')
SHORT_STAT = re.compile(rb'(\d+) files? changed(?:, (\d+) insertions?\(\+\))?(?:, (\d+) deletions?\(-\))?')
REF_CHANGED = 'This branch changed or disappeared. Refresh branches and select it again.'
DISPLAY_CONTROLS = re.compile(r'[\x00-\x08\x0b-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]')


def display_text(data):
    return DISPLAY_CONTROLS.sub(lambda match: ascii(match.group())[1:-1], data.decode('utf-8', 'replace'))


def display_path(data):
    return display_text(data).replace('\n', r'\n').replace('\t', r'\t')


def read_git(root, *args, limit=1024 * 1024):
    code, data = git_result(root, '--literal-pathspecs', *args, limit=limit, timeout=25)
    require(code == 0, 'Cannot read this Git history. Refresh branches and try again.')
    return data


def commit_totals(summary):
    # Git runs in the C locale. An empty commit has no shortstat line.
    if not summary.strip():
        return 0, 0, 0
    match = SHORT_STAT.fullmatch(summary.strip())
    require(match is not None, 'Cannot read the file and line counts for this commit.')
    return tuple(int(number) for number in match.groups(default=b'0'))


def branch_page(root, tip, offset):
    require(type(offset) is int and 0 <= offset <= 10000000, 'Invalid commit page.')
    # One bounded Git request for all rows. -z separates records, including empty commits.
    data = read_git(root, 'log', *DIFF_OPTIONS, '--no-decorate', '--no-notes', '--no-show-signature',
                    '--shortstat', '--diff-merges=first-parent', '--encoding=UTF-8', '-z',
                    '--format=format:%H%x00%aI%x00%an%x00%s%x00',
                    '--skip=' + str(offset), '--max-count=' + str(PAGE_SIZE + 1), tip, '--')
    values = data.split(b'\0') if data else []
    require(len(values) % 5 == 0, 'Invalid Git history.')
    items = []
    for start in range(0, len(values), 5):
        oid, date, author, subject, summary = values[start:start + 5]
        files, additions, deletions = commit_totals(summary)
        items.append(dict(id=commit_id(oid.decode()), date=date.decode(),
                          author=display_text(author)[:256], subject=display_text(subject)[:1024],
                          files=files, additions=additions, deletions=deletions))
    return dict(kind='commits', items=items[:PAGE_SIZE], more=len(items) > PAGE_SIZE)


def changed_files(root, revisions):
    data = read_git(root, *revisions, '--name-status', '-z', '--')
    entries = iter(data.removesuffix(b'\0').split(b'\0') if data else [])
    files = []
    for change in entries:
        status = change[:1].decode()
        require(status in ('A', 'D', 'M', 'T', 'R'), 'Unsupported change in this commit.')
        previous = next(entries) if status == 'R' else None
        path = next(entries)
        files.append((status, previous, path))
        require(len(files) <= 2000, 'This commit changes more than 2,000 files.')
    return files


def file_patch(root, revisions, files, index):
    require(type(index) is int and 0 <= index < len(files), 'Select a changed file in this commit.')
    # The file index refers to the same immutable tree pair. Only Git supplies path arguments.
    status, previous, path = files[index]
    names = [previous, path] if previous else [path]
    # A literal name can also match descendants when a file becomes a directory.
    data = read_git(root, *revisions, '-p', '--unified=3', '--diff-filter=' + status, '--', *names, limit=MAX_PATCH)
    require(data and (status == 'T' or b'\ndiff --git ' not in data),
            'Git could not isolate this file. Choose another file.')
    require(data.count(b'\n') <= 4000, 'This diff exceeds 4,000 lines. Choose a smaller file.')
    if b'\nBinary files ' in data or b'\0' in data:
        return dict(kind='patch', text='', binary=True)
    return dict(kind='patch', text=display_text(data), binary=False)


def inspect_branch(reference, view):
    root = checked_root(reference['root'])
    side = reference['side']
    tip = commit_id(reference['tip'])
    name = safe_text(reference['name'], 'branch name', 1024)
    require(side in ('remote', 'local') and local_and_remote(root).get(name, {}).get(side) == tip, REF_CHANGED)
    if view['kind'] == 'commits':
        return branch_page(root, tip, view['offset'])
    commit = commit_id(view['commit'])
    require(len(commit) == len(tip) and contains(root, commit, tip), 'Choose a commit on this branch.')
    line = git(root, 'rev-list', '--parents', '-n', '1', commit, '--').split()
    require(line and line[0] == commit, 'This commit is unavailable.')
    parents = [commit_id(value) for value in line[1:]]
    # The initial commit compares with the empty tree. Merges compare with the first parent.
    revisions = ['diff-tree', *DIFF_OPTIONS, '--no-commit-id', *parents[:1], commit]
    files = changed_files(root, revisions)
    if view['kind'] == 'files':
        items = [dict(status=status, path=display_path(path), previous=display_path(old) if old else None)
                 for status, old, path in files]
        return dict(kind='files', parents=parents, items=items)
    require(view['kind'] == 'patch', 'Invalid commit view.')
    return file_patch(root, revisions, files, view['file'])
