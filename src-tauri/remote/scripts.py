SCRIPT_TIMEOUT = 900


def git_contract(root, target):
    check_git_state(root, target)
    refs = git(root, 'for-each-ref', '--format=%(refname)%00%(objectname)%00%(symref)')
    index = git(root, 'ls-files', '--stage', '-v', '-z')
    status = git(root, 'status', '--porcelain=v1', '-z', '--untracked-files=all')
    return digest([current_head(root), refs, index, status])


def start_script(run):
    path, identity = script_identity(run.selection['script'])
    require(path == run.snapshot['script'] and identity == run.snapshot['scriptId'],
            'Script changed after review. Inspect the merged target and review again.')
    env = git_environment()
    env.pop('SSH_AUTH_SOCK', None)
    env.pop('SSH_ASKPASS', None)
    run.data.update(script='starting')
    run.step('scriptStarting')
    try:
        return subprocess.Popen([path], cwd=run.root, env=env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True)
    except OSError as error:
        run.data.update(script='failed')
        raise Failure('Cannot start this executable. Check its permissions and interpreter.') from error


def wait_script(child, run):
    try:
        return read_script(child, run, SCRIPT_TIMEOUT), False
    except subprocess.TimeoutExpired:
        os.killpg(child.pid, signal.SIGKILL)
        return child.wait(timeout=5), True


def execute_script(run):
    data = run.data
    verify_result(run)
    before = git_contract(run.root, data['target'])
    child = start_script(run)
    data.update(script='running', scriptStartedAt=milliseconds())
    run.step('scriptRunning')
    code, interrupted = wait_script(child, run)
    data.update(exitCode=code, scriptEndedAt=milliseconds(), script='failed' if code or interrupted else 'succeeded')
    run.step('scriptExited')
    try:
        branch, head = current_head(run.root)
        data.update(current=branch, finalCommit=head)
        require(git_contract(run.root, data['target']) == before, 'Git state changed.')
    except Failure as error:
        data.update(manual=True, script='violation')
        raise Failure('The script changed Git state or prevented verification. Inspect the checkout manually.') from error
    if interrupted:
        data.update(manual=True)
        raise Failure('The update timed out. Inspect its side effects before any new run.')
    require(code == 0, 'The update script failed. The merged target is still available.')
    run.step('complete')
