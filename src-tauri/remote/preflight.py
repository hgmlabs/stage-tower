def check_git_state(root, target):
    gitdir = folder(git(root, 'rev-parse', '--absolute-git-dir'))
    states = ['rebase-apply', 'rebase-merge', 'MERGE_HEAD', 'REVERT_HEAD', 'CHERRY_PICK_HEAD', 'sequencer',
              'BISECT_START', 'index.lock', 'HEAD.lock', 'AUTO_MERGE', 'MERGE_AUTOSTASH']
    require(not any(os.path.lexists(gitdir / name) for name in states),
            'A Git operation is active. Resolve it on the server first.')
    require(not git(root, 'ls-files', '--unmerged'), 'Resolve the unmerged index before deploying.')
    require(git(root, 'rev-parse', '--is-shallow-repository') == 'false',
            'This checkout needs complete Git history.')
    require(git_result(root, 'config', '--get', 'extensions.partialClone')[0] == 1
            and git_result(root, 'config', '--get', 'remote.origin.promisor')[0] == 1,
            'Use a complete checkout without partial clone filters.')
    require(git_result(root, 'config', '--bool', '--get', 'core.sparseCheckout')[1] != b'true\n',
            'Use a full checkout without sparse paths.')
    require(os.access(gitdir, os.W_OK | os.X_OK) and os.access(root, os.W_OK | os.X_OK),
            'Check write access to this working folder and its Git directory.')
    for field in ['user.name', 'user.email']:
        require(bool(git(root, 'config', '--get', field, reason='Configure the server Git author name and email.').strip()),
                'Configure the server Git author name and email.')
    for field in ['GIT_AUTHOR_IDENT', 'GIT_COMMITTER_IDENT']:
        require(git_result(root, 'var', field)[0] == 0, 'Check the server Git author settings.')
    require(git_result(root, 'config', '--get', 'branch.' + target + '.mergeOptions')[0] == 1,
            'Remove custom target merge options before deployment.')
    check_worktrees(root, target)


def check_worktrees(root, target):
    branch = 'refs/heads/' + target
    current = None
    for field in fields(git(root, 'worktree', 'list', '--porcelain', '-z')):
        if field.startswith('worktree '):
            current = Path(field[9:]).resolve()
        if field == 'branch ' + branch:
            require(current == root, 'The target is active in another worktree. Choose another target.')
    for ref in git(root, 'for-each-ref', '--format=%(refname)', 'refs/heads').splitlines():
        require(not (ref.startswith(branch + '/') or branch.startswith(ref + '/')),
                'The target conflicts with an existing local branch name.')
    require(git_result(root, 'symbolic-ref', '-q', branch)[0] == 1, 'Use a direct local target branch.')


def revalidate(run, common):
    require(common == common_directory(run.root) and directory_id(common) == run.snapshot['repository'], STALE)
    require(directory_id(run.root) == run.snapshot['checkout'], STALE)
    check_git_state(run.root, run.data['target'])
    snapshot, files = preview(run.selection)
    require(snapshot == run.snapshot, STALE)
    check_git_state(run.root, run.data['target'])
    run.data.update(current=snapshot['current'], finalCommit=snapshot['head'])
    run.step('validated')
    return files


def perform(run, files):
    clean_checkout(run, files)
    checkout_target(run, files)
    merge_sources(run, files)
    execute_script(run)


def deploy(review):
    root = checked_root(review['selection']['root'])
    common = common_directory(root)
    run = Run(private_state(root), review)
    try:
        with repository_lock(common):
            require(not os.path.lexists(run.marker), 'An earlier run needs inspection. Check its status before retrying.')
            files = revalidate(run, common)
            atomic_record(run.marker, dict(id=run.data['id']))
            try:
                perform(run, files)
                result = run.finish()
            except Failure as error:
                result = run.finish(str(error))
            run.marker.unlink()
            sync_directory(run.marker.parent)
            return result
    except Failure as error:
        return run.finish(str(error))
