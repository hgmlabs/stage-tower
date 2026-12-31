def contains(root, source, head):
    code, _ = git_result(root, 'merge-base', '--is-ancestor', source, head)
    require(code in (0, 1), 'Cannot verify source ancestry. Inspect the commit history.')
    return code == 0


def recover_merge(run, item, files):
    root = run.root
    item['outcome'] = 'failed'
    item['conflicts'] = [relative(name) for name in fields(git(root, 'diff', '--name-only', '--diff-filter=U', '-z'))]
    run.save()
    branch, head = current_head(root)
    run.data.update(current=branch, finalCommit=head)
    gitdir = folder(git(root, 'rev-parse', '--absolute-git-dir'))
    merge_head = gitdir / 'MERGE_HEAD'
    if not merge_head.is_file():
        raise Failure('Merge failed. Inspect the target before retrying. The script was skipped.')
    require(branch == item['branch'] and head == item['before'] and not merge_head.is_symlink()
            and merge_head.read_text().splitlines() == [item['commit']],
            'The active merge cannot be identified safely. Inspect it manually.')
    git(root, 'merge', '--abort', reason='Cannot abort the merge. Inspect the repository manually.')
    require(not merge_head.exists(), 'The merge is still active. Inspect the repository manually.')
    verify_position(root, branch, head)
    verify_ignored(root, files)
    item.update(outcome='aborted', after=head)
    run.data['manual'] = head != run.data['base']['commit']
    if run.data['manual']:
        raise Failure('Merge aborted. Earlier merges remain. Inspect the target before starting a new review.')
    raise Failure('Merge aborted at the reviewed base. Resolve the source conflict before retrying.')


def merge_one(run, source, files):
    root, data = run.root, run.data
    branch, before = data['target'], data['finalCommit']
    check_git_state(root, branch)
    verify_position(root, branch, before)
    item = dict(**source, branch=branch, before=before, after=None, conflicts=[], outcome='running')
    data['merges'].append(item)
    run.step('merge')
    if contains(root, source['commit'], before):
        item.update(after=before, outcome='skipped')
        run.step('included')
        return
    verify_position(root, branch, before)
    code, _ = git_result(root, 'merge', '--no-ff', '--no-edit', '--no-overwrite-ignore', '--no-autostash',
                         '--no-gpg-sign', source['commit'], on_start=lambda: run.event('step', 'merging'))
    if code:
        recover_merge(run, item, files)
    current, after = current_head(root)
    data.update(current=current, finalCommit=after)
    verify_position(root, branch, after)
    parents = git(root, 'rev-list', '--parents', '-n', '1', after).split()
    require(parents == [after, before, source['commit']] and contains(root, source['commit'], after),
            'The merge parents differ from the approved sequence. Inspect the target.')
    verify_ignored(root, files)
    item.update(after=after, outcome='merged')
    run.step('merged')


def verify_result(run):
    data, root = run.data, run.root
    verify_position(root, data['target'], data['finalCommit'])
    require(len(data['sources']) == len(data['merges']), 'The approved sequence is incomplete.')
    for source in [data['base'], *data['sources']]:
        require(contains(root, source['commit'], data['finalCommit']),
                'An approved commit is missing. Inspect the target before retrying.')


def merge_sources(run, files):
    for source in run.data['sources']:
        try:
            merge_one(run, source, files)
        except Failure:
            for item in run.data['merges']:
                if item['outcome'] == 'running':
                    item['outcome'] = 'failed'
            raise
    verify_result(run)
    run.data.update(git='succeeded', gitCommit=run.data['finalCommit'], manual=False)
    run.step('gitComplete')
