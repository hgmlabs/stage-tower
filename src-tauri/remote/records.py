import contextlib
import fcntl
import tempfile
import uuid


def milliseconds():
    return time.time_ns() // 1000000


def sync_directory(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def atomic_record(path, value):
    payload = json.dumps(value, ensure_ascii=True, separators=(',', ':')).encode()
    require(len(payload) < 3 * 1024 * 1024, 'The run record is too large. Inspect this run on the server.')
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as temporary:
        temporary.write(payload)
        temporary.flush()
        os.fsync(temporary.fileno())
    os.replace(temporary.name, path)
    sync_directory(path.parent)


def private_state(root):
    state = Path.home().resolve(strict=True) / '.local' / 'state' / 'deploy-tower'
    require(not state.is_relative_to(root), 'Keep the private state folder outside the checkout.')
    for directory in [state.parent.parent, state.parent, state, state / 'runs', state / 'active']:
        directory.mkdir(mode=0o700, exist_ok=True)
        info = directory.lstat()
        limit = 0o077 if directory.is_relative_to(state) else 0o022
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.geteuid() and not info.st_mode & limit,
                'Use a private, account-owned state folder without symbolic links.')
        require(not root.is_relative_to(state), 'Choose a checkout outside the private state folder.')
    return state


class Busy(Failure):
    """The live worker owns the shared directory."""


@contextlib.contextmanager
def repository_lock(common):
    descriptor = os.open(common, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise Busy('Another deployment holds the repository lock. Check its run ID.') from error
        require(os.path.samestat(os.fstat(descriptor), common.stat()), STALE)
        yield
    finally:
        os.close(descriptor)


class Run:
    def __init__(self, state, review):
        self.sequence = 0
        self.review = review
        self.selection = selection = review['selection']
        self.snapshot = snapshot = review['snapshot']
        self.root = Path(selection['root'])
        identifier = review['id']
        require(str(uuid.UUID(identifier)) == identifier, 'Invalid run ID.')
        require(re.fullmatch('[0-9a-f]{64}', snapshot['repository']), 'Invalid repository identity.')
        self.path = state / 'runs' / identifier
        self.marker = state / 'active' / snapshot['repository']
        try:
            self.path.mkdir(mode=0o700)
        except FileExistsError as error:
            raise Failure('This run ID already exists. Check the saved status. Do not replay it.') from error
        sync_directory(self.path.parent)
        self.data = dict(id=identifier, repository=snapshot['repository'], approval=digest(review),
                         root=selection['root'], base=selection['base'], target=selection['target']['name'],
                         sources=selection['sources'], old=selection['target']['local'], headBefore=snapshot['head'],
                         gitCommit=None, finalCommit=None, current=None, checkout=None, backup=None, merges=[], steps=[],
                         startedAt=milliseconds(), finishedAt=None, outcome='running', reason=None, manual=False,
                         git='pending', script='pending', scriptStartedAt=None, scriptEndedAt=None, exitCode=None)
        self.step('preflight')

    def save(self):
        atomic_record(self.path / 'status.json', self.data)

    def event(self, kind, text):
        self.sequence += 1
        position = len(self.data['merges']) if text in ('merge', 'merging', 'merged', 'included') else None
        send(dict(event=dict(id=self.data['id'], sequence=self.sequence, kind=kind, text=text, position=position)))

    def step(self, name):
        self.data['phase'] = name
        self.data['steps'].append(dict(name=name, at=milliseconds()))
        self.save()
        self.event('step', name)

    def finish(self, reason=None):
        if reason and self.data['git'] in ('pending', 'running'):
            self.data.update(git='failed')
        if reason and self.data['script'] == 'pending':
            self.data['script'] = 'skipped'
        self.data.update(outcome='failed' if reason else 'succeeded', reason=reason, finishedAt=milliseconds())
        self.save()
        return self.data
