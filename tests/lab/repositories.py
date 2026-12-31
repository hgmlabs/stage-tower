"""Create a new test root only. This module never accepts an existing checkout."""
from pathlib import Path
import json
import os
import subprocess
import tempfile

ENV = dict(os.environ, GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=os.devnull, GIT_TERMINAL_PROMPT='0',
           GIT_AUTHOR_DATE='2026-01-01T00:00:00Z', GIT_COMMITTER_DATE='2026-01-01T00:00:00Z')


def git(repo, *args):
    return subprocess.run(['git', *args], cwd=repo, text=True, capture_output=True, check=True,
                          timeout=20, env=ENV).stdout.strip()


def identify(repo):
    git(repo,'config','user.name','Tower Lab')
    git(repo,'config','user.email','tower@invalid.example')


def commit(repo, branch, filename, content):
    git(repo,'checkout','-qb',branch,'main')
    (repo/filename).write_text(content + '\n')
    git(repo,'add','--',filename)
    git(repo,'commit','-qm',branch)


def repository(root, name, primary):
    seed = root / ('Seed ' + name)
    seed.mkdir()
    git(seed,'init','-b','main')
    identify(seed)
    (seed/'src').mkdir()
    (seed/'src'/'price').write_text('original\n')
    (seed/'readme').write_text(name + '\n')
    (seed/'.gitignore').write_text('.env\ncache/\n')
    git(seed,'add','.')
    git(seed,'commit','-qm','initial')
    git(seed, 'branch', 'fix/included')
    commit(seed, 'master', 'master-only', name)
    commit(seed, 'trunk', 'trunk-only', name)
    commit(seed, 'feature/cart', 'src/price', 'cart')
    commit(seed, 'fix/conflict', 'src/price', 'conflict')
    commit(seed, 'fix/tax', 'tax', 'tax')
    commit(seed, 'feature/third', 'third', 'third')
    commit(seed, 'feature/only-' + name.lower(), 'distinct', name)
    git(seed, 'checkout', primary)
    bare = root / (name + '.git')
    git(root, 'clone', '--bare','--no-local',str(seed),str(bare))
    checkout = root / ('Shop ' + name)
    git(root, 'clone','--no-local',str(bare),str(checkout))
    identify(checkout)
    git(checkout,'branch','release','origin/trunk')
    (checkout/'.env').write_text('fixture-marker\n')
    heads = dict(line.split() for line in git(bare,'for-each-ref','--format=%(refname:short) %(objectname)','refs/heads/').splitlines())
    assert heads['main'] != heads['trunk']
    return {'path':str(checkout),'default':primary,'heads':heads}


SCRIPT = r"""#!/usr/bin/env python3
import json, os, pathlib, pwd, subprocess, sys, time
path = pathlib.Path(__file__).resolve()
root = path.parent
assert pathlib.Path.cwd().parent == root and (root/'.tower-fixture').is_file()
def git(*arguments):
    return subprocess.check_output(['git',*arguments],text=True,timeout=5).strip()
with (root/'calls.jsonl').open('a') as f:
    print(json.dumps(dict(folder=os.getcwd(),branch=git('branch','--show-current'),commit=git('rev-parse','HEAD'),
                          script=path.name,user=pwd.getpwuid(os.geteuid()).pw_name,home=os.environ['HOME'])),file=f,flush=True)
print('Update recorded.',flush=True)
if path.name == 'exit-seven':
    sys.exit(7)
if path.name == 'change-git':
    pathlib.Path('readme').write_text('test violation')
if path.name == 'slow':
    time.sleep(5)
if path.name == 'wait-for-test':
    for _ in range(1800):
        if (root/'release-test').exists():
            break
        time.sleep(0.1)
    else:
        sys.exit(8)
if path.name == 'loud':
    print('\033[2J' + 'password=' + 'TEST_' + 'SECRET')
    print('-----BEGIN PRIVATE KEY-----\nTEST_' + 'SECRET\n-----END PRIVATE KEY-----')
    print('<script>alert(1)</script>')
    for _ in range(5000):
        print('x'*1024)
"""


def create(parent):
    root = Path(tempfile.mkdtemp(prefix='tower-',dir=parent)).resolve()
    (root/'.tower-fixture').write_text('disposable\n')
    (root/'calls.jsonl').touch()
    (root/'not a repository').mkdir()
    (root/'unreadable').mkdir(mode=0)
    for name in ['update shop','exit-seven','slow','change-git','loud','nonexecutable','wait-for-test']:
        script = root/name
        script.write_text(SCRIPT)
        script.chmod(0o600 if name == 'nonexecutable' else 0o700)
    repo_a = repository(root, 'A','main')
    repo_b = repository(root, 'B','master')
    assert repo_a['heads'].keys() != repo_b['heads'].keys()
    assert not (root/'calls.jsonl').read_text()
    return {'root':str(root),'a':repo_a,'b':repo_b,'calls':0}


if __name__ == '__main__':
    os.umask(0o077)
    print(json.dumps(create(Path.home()), indent=2))
