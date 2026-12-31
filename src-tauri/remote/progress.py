# Only common status words are sent to the UI. Other output can contain arbitrary credentials.
STATUS_WORDS = frozenset(('starting started checking checked running building build built compiling compiled '
                          'preparing prepared dependencies installing installed copying copied assets tests '
                          'passed failed updating update updated recorded database migration migrations '
                          'executed complete completed successfully success deploying deployed deployment '
                          'restarting restarted service health check ok ready done finished skipped error warning').split())


class ScriptOutput:
    def __init__(self, run):
        self.run = run
        self.buffer = b''
        self.remaining = 16384
        self.lines = 0
        self.hidden = False
        self.limited = False

    def consume(self, block):
        if self.limited:
            return
        data = self.buffer + block[:self.remaining]
        self.remaining -= len(block)
        lines = data.split(b'\n')
        self.buffer = lines.pop()
        for line in lines:
            self.line(line)
            if self.lines == 64:
                break
        if self.remaining <= 0 or self.lines >= 64:
            self.limited = True
            self.buffer = b''
            self.run.event('output', 'Output limit reached.')

    def line(self, raw):
        if not raw:
            return
        self.lines += 1
        text = raw.decode('ascii', errors='replace').strip(' ')
        if re.fullmatch(r'[A-Za-z][A-Za-z ]{0,115}[.!]{0,3}', text) and set(text.rstrip('.!').lower().split()) <= STATUS_WORDS:
            self.run.event('output', text)
            return
        if not self.hidden:
            self.run.event('output', 'Some output was hidden for privacy.')
            self.hidden = True


def read_script(child, run, timeout):
    deadline = time.monotonic() + timeout
    output = ScriptOutput(run)
    with selectors.DefaultSelector() as ready, child.stdout:
        ready.register(child.stdout, selectors.EVENT_READ)
        while time.monotonic() < deadline:
            if not ready.select(0.2):
                if child.poll() is not None:
                    break
                continue
            block = os.read(child.stdout.fileno(), 16384)
            if not block:
                break
            output.consume(block)
        output.line(output.buffer)
        return child.wait(timeout=max(0, deadline - time.monotonic()))
