"""Run in the original SSH account. The target name arrives as data, never as shell code."""
import os
import pwd
import re
import sys

name = sys.stdin.buffer.readline(130).removesuffix(b'\n').decode('ascii')
if not re.fullmatch(r'[A-Za-z_][A-Za-z0-9_.-]{0,63}', name):
    sys.exit(1)
try:
    pwd.getpwnam(name)
except KeyError:
    print('TOWER_NO_ACCOUNT', flush=True)
    sys.exit(1)

# Only startup notices share stdout. The desktop ignores banners and never displays raw sudo diagnostics.
os.dup2(1, 2)
bootstrap = """
import os, sys
os.dup2(os.open(os.devnull, os.O_WRONLY), 2)
print('TOWER_AUTHORIZED', flush=True)
__name__ = 'tower_account'
stream = sys.stdin.buffer
exec(stream.read(int(stream.readline())))
"""
try:
    os.execv('/usr/bin/sudo', ['sudo', '-H', '-k', '-S', '-p', '\nTOWER_PASSWORD:%p\n',
                              '-u', name, '--', '/usr/bin/python3', '-I', '-u', '-c', bootstrap])
except OSError:
    print('TOWER_NO_SUDO', flush=True)
    sys.exit(1)
