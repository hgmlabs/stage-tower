def verify_position(root, target, expected):
    current, head = current_head(root)
    require(current == target, 'Wrong checkout branch. Stop and inspect the server folder.')
    require(head == expected, 'Unexpected target commit. Stop and inspect the server folder.')
    require(not git(root, 'status', '--porcelain=v1', '-z', '--untracked-files=all'),
            'Working files changed during this run. Inspect the server folder.')
    return dict(branch=current, commit=head)


def other_branches(root, target):
    return {name: item['local'] for name, item in local_and_remote(root).items()
            if name != target and item['local']}


def checkout_target(run, files):
    root, target = run.root, run.data['target']
    expected = run.data['base']['commit']
    before = other_branches(root, target)
    require(local_and_remote(root).get(target) == run.selection['target'], STALE)
    verify_position(root, run.snapshot['current'], run.snapshot['head'])
    check_git_state(root, target)
    run.step('checkout')
    git(root, 'checkout', '--no-overwrite-ignore', '--no-recurse-submodules', '-B', target, expected, '--',
        reason='Checkout failed. Inspect the local target and working files.')
    position = verify_position(root, target, expected)
    require(before == other_branches(root, target), 'Another branch changed. Check the local references.')
    verify_ignored(root, files)
    run.data.update(current=target, finalCommit=expected, checkout=position)
    run.step('verifiedCheckout')
