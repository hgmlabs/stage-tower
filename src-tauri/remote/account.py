"""Run once inside the approved user session. Only accept the existing fixed request types."""
import pwd


def serve_account():
    os.umask(0o077)
    account = pwd.getpwuid(os.geteuid())
    home = safe_text(account.pw_dir, 'home folder')
    require(Path(home).is_absolute(), 'Invalid account home.')
    os.environ.update(HOME=home, USER=account.pw_name, LOGNAME=account.pw_name, SHELL=account.pw_shell)
    for key in ('SSH_AUTH_SOCK', 'KRB5CCNAME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_DATA_HOME',
                'XDG_STATE_HOME', 'XDG_RUNTIME_DIR', 'SSH_ASKPASS'):
        os.environ.pop(key, None)
    # Do not keep the login user's directory as the working directory.
    os.chdir('/')
    send(dict(value=dict(user=account.pw_name, home=home)))
    limit = 4 * 1024 * 1024
    while True:
        line = sys.stdin.buffer.readline(limit + 2)
        if not line or not line.endswith(b'\n') or len(line) > limit + 1:
            return
        main(line[:-1])


serve_account()
