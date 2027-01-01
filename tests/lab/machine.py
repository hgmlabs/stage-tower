"""Disposable Linux SSH fixture. No host shares or outbound network."""
import argparse
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys

QEMU = Path(os.environ.get('DEPLOY_TOWER_QEMU', '/opt/podman/qemu'))
FILES = Path(__file__).resolve().parent


def command(*arguments, **options):
    return subprocess.run(list(map(str, arguments)), check=True, timeout=90, **options)


def generate_key(folder, filename, *options):
    path = folder / filename
    command('/usr/bin/ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-C', filename, '-f', path, *options)
    return path.with_suffix('.pub').read_text().strip()


def guest_config(root, port, realm=None, switch_users=False):
    if not 1024 < port < 65520:
        raise ValueError('Supply spare high ports.')
    root.mkdir(mode=0o700)
    public = generate_key(root, 'identity')
    second = generate_key(root, 'second')
    host = generate_key(root, 'host')
    ca = generate_key(root, 'ca')
    generate_key(root, 'certified')
    command('/usr/bin/ssh-keygen', '-q', '-s', root/'ca', '-I', 'lab-user', '-n', 'lab',
            '-V', '-1h:+3d', root/'certified.pub')
    secret = secrets.token_urlsafe(18)
    (root/'test-password').write_text(secret)
    hashed = command('openssl', 'passwd', '-6', '-stdin', input=secret.encode(),
                     stdout=subprocess.PIPE).stdout.decode().strip()
    users = [dict(name=name, shell='/bin/bash', lock_passwd=False, passwd=hashed,
                  ssh_authorized_keys=[public, second]) for name in ['lab', 'alternate']]
    security = ('TrustedUserCAKeys /etc/ssh/tower-ca.pub\nAllowAgentForwarding no\n'
                'PermitRootLogin no\nPasswordAuthentication yes\nPubkeyAuthentication yes\n')
    files = [{'path':'/etc/ssh/tower-ca.pub', 'content':ca + '\n'},
             {'path':'/etc/ssh/sshd_config.d/00-tower-lab.conf', 'content':security}]
    if switch_users:
        # This policy exists only in the ephemeral, network-restricted guest.
        users.append(dict(name='deployer', shell='/usr/sbin/nologin', lock_passwd=True))
        files.append(dict(path='/etc/sudoers.d/90-tower-test', permissions='0440',
                          content='lab ALL=(deployer) NOPASSWD: /usr/bin/python3\n'
                                  'lab ALL=(alternate) PASSWD: /usr/bin/python3\n'))
    if realm:
        from kerberos import server_files
        files.extend(server_files(realm))
    startup = []
    for index, methods in enumerate(['publickey,password', 'publickey,publickey', 'publickey,keyboard-interactive'], 1):
        startup.append(['/usr/sbin/sshd', '-p', str(2200 + index), '-o', 'KbdInteractiveAuthentication=yes',
                        '-o', 'AuthenticationMethods=' + methods, '-o', 'PidFile=/run/sshd-lab%d.pid' % index])
    config = dict(users=users, ssh_pwauth=True, ssh_keys=dict(ed25519_private=(root/'host').read_text(),
                ed25519_public=host), write_files=files, runcmd=startup,
                ssh_genkeytypes=['ed25519'], ssh_publish_hostkeys={'enabled': False})
    (root/'port').write_text(str(port))
    (root/'known-local').write_text(f'[localhost]:{port} {host}\n')
    (root/'known_hosts').write_text(''.join(f'[127.0.0.1]:{p} {host}\n' for p in range(port,port+6)))
    return config


def prepare(root, image, port, realm=None, switch_users=False):
    if not image.is_file():
        raise ValueError('Supply a verified Ubuntu ARM64 image.')
    config = guest_config(root, port, realm, switch_users)
    seed = root / 'seed'
    seed.mkdir()
    (seed/'user-data').write_text('#cloud-config\n' + json.dumps(config))
    (seed/'meta-data').write_text('instance-id: tower-' + secrets.token_hex(5) + '\nlocal-hostname: tower-lab\n')
    command('hdiutil','makehybrid','-iso','-joliet','-default-volume-name','cidata','-o',root/'seed.iso',seed)
    command(QEMU/'bin/qemu-img', 'create','-f','qcow2','-F','qcow2','-b',image,root/'run.qcow2','8G')
    shutil.copyfile(QEMU/'share/qemu/edk2-arm-vars.fd',root/'vars.fd')


def launch(root):
    port = int((root/'port').read_text())
    forwards = ','.join(f'hostfwd=tcp:127.0.0.1:{port+offset}-:{remote}'
                        for offset, remote in enumerate([22,2201,2202,2203,22,22]))
    program = str(QEMU/'bin/qemu-system-aarch64')
    args = [program,'-accel','hvf','-cpu','host','-machine','virt,highmem=off',
            '-smp','2','-m','1536','-display','none','-monitor','none','-no-reboot',
            '-serial',f'file:{root}/serial.log',
            '-drive',f'if=pflash,format=raw,unit=0,file={QEMU}/share/qemu/edk2-aarch64-code.fd,readonly=on',
            '-drive',f'if=pflash,format=raw,unit=1,file={root}/vars.fd',
            '-drive',f'if=virtio,format=qcow2,file={root}/run.qcow2',
            '-drive',f'if=virtio,format=raw,file={root}/seed.iso,readonly=on',
            '-netdev','user,id=net,restrict=on,'+forwards,'-device','virtio-net-pci,netdev=net',
            '-device','virtio-rng-pci']
    os.execv(program,args)


def ssh(root, *operation, **options):
    port = (root/'port').read_text()
    return command('/usr/bin/ssh', '-F','/dev/null','-p',port,'-T','-i',root/'identity',
                   '-o','BatchMode=yes','-o','IdentitiesOnly=yes','-o','IdentityAgent=none',
                   '-o','StrictHostKeyChecking=yes','-o',f'UserKnownHostsFile={root}/known_hosts',
                   '-o','GlobalKnownHostsFile=/dev/null','-o','ConnectTimeout=6',
                   'lab@127.0.0.1', *operation, **options)


if __name__ == '__main__':
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['prepare','start','check','seed'])
    parser.add_argument('directory', type=Path)
    parser.add_argument('--image',type=Path)
    parser.add_argument('--realm',type=Path)
    parser.add_argument('--port',type=int,default=49530)
    parser.add_argument('--switch-users', action='store_true', help='Add restricted test sudo accounts in this guest')
    args = parser.parse_args()
    folder = args.directory.resolve()
    if args.action == 'prepare':
        prepare(folder,args.image.resolve(),args.port,args.realm,args.switch_users)
    if args.action == 'start':
        launch(folder)
    if args.action == 'check':
        ssh(folder,'id -un && git --version && python3 --version && cloud-init status --wait')
    if args.action == 'seed':
        worker = 'sudo -n -H -u deployer -- /usr/bin/python3 -I -' if args.switch_users else 'python3 -I -'
        ssh(folder, worker, input=(FILES/'repositories.py').read_bytes())
