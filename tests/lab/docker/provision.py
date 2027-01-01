"""Apply the lab's private guest configuration inside the disposable SSH server."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys

if not Path('/.dockerenv').exists() or os.getuid() != 0:
    sys.exit('Run only inside the Docker lab server.')

config = json.load(sys.stdin)
os.umask(0o077)
for user in config['users']:
    name = user['name']
    home = Path('/home') / name
    home.chmod(0o700)
    if user['lock_passwd']:
        continue
    subprocess.run(['chpasswd', '-e'], input=f"{name}:{user['passwd']}\n", text=True, check=True)
    folder = home / '.ssh'
    folder.mkdir()
    authorized = folder / 'authorized_keys'
    authorized.write_text('\n'.join(user['ssh_authorized_keys']) + '\n')
    for item in (folder, authorized):
        os.chown(item, home.stat().st_uid, home.stat().st_gid)

for item in config['write_files']:
    path = Path(item['path'])
    data = item['content']
    path.write_bytes(base64.b64decode(data) if item.get('encoding') == 'b64' else data.encode())
    path.chmod(int(item.get('permissions', '0644'), 8))

Path('/etc/ssh/ssh_host_ed25519_key').write_text(config['ssh_keys']['ed25519_private'])
# All Mac-side cases share one relay IP, including deliberate cancellations
# and denied test accounts. Keep one case from throttling unrelated cases.
Path('/etc/ssh/sshd_config.d/01-tower-relay.conf').write_text('PerSourcePenalties no\n')
os.umask(0o022)
subprocess.run(['/usr/sbin/sshd'], check=True)
for command in config['runcmd']:
    subprocess.run(command, check=True)
