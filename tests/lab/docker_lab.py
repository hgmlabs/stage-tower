"""Run Stage Tower against private Docker SSH fixtures on the local machine."""
import argparse
import json
import os
from contextlib import ExitStack
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

from machine import FILES, guest_config, ssh

SOURCE = FILES.parents[1] / 'src-tauri/src/ssh'


def docker(*args, data=None, timeout=45):
    return subprocess.run(['docker', *args], check=True, input=data, stdout=subprocess.PIPE,
                          timeout=timeout).stdout.decode().strip()


def build(work):
    # Keep the build context independent of local credentials and generated files.
    context = work / 'build'
    context.mkdir()
    for name in ('Dockerfile', 'host_based.rs', 'provision.py'):
        shutil.copyfile(FILES / 'docker' / name, context / name)
    for module in ('enterprise.rs', 'preflight.rs'):
        shutil.copyfile(SOURCE / module, context / module)
    return docker('build', '--quiet', str(context), timeout=600)


def start(stack, image, *args):
    container = docker('run', '--rm', '--detach', *args, image)
    stack.callback(docker, 'rm', '--force', container)
    return container


def address(container):
    return docker('inspect', '--format', '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}', container)


def host_based(client, server, host):
    # The two guests have distinct addresses, system keys and signing policies.
    probe = ('exec', '--user', 'lab', client, 'host-based')
    docker(*probe, 'unconfigured')
    public = docker('exec', client, 'sh', '-ec', """
        echo 'EnableSSHKeysign yes' > /etc/ssh/ssh_config
        ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/ssh_host_ed25519_key
        cat /etc/ssh/ssh_host_ed25519_key.pub
    """)
    docker('exec', '-i', client, 'sh', '-ec', 'cat > /etc/ssh/ssh_known_hosts',
           data=f'[tower-lab]:2206 {host}\n'.encode())
    docker('exec', server, 'sh', '-ec', """
        echo 'client.tower.test lab' > /etc/ssh/shosts.equiv
        /usr/sbin/sshd -f /dev/null -p 2206 \
            -o PidFile=/run/sshd-host.pid -o HostbasedAuthentication=yes \
            -o AuthenticationMethods=hostbased -o AllowUsers=lab -o UseDNS=yes
    """)
    docker(*probe, 'untrusted')
    docker('exec', '-i', server, 'sh', '-ec', 'cat > /etc/ssh/ssh_known_hosts',
           data=f'client.tower.test {public}\n'.encode())
    docker(*probe, 'trusted')
    docker('exec', server, 'truncate', '-s', '0', '/etc/ssh/ssh_known_hosts')
    docker(*probe, 'untrusted')
    print('Host-based SSH passed in Docker. Missing trust, trusted login and revoked trust checked.', flush=True)


def forward(stack, image, network, server, port):
    # Docker Desktop cannot publish directly from an internal network. Only
    # this unprivileged relay has an external interface. Each target is fixed.
    ports = []
    for offset in range(6):
        ports.extend(['-p', f'127.0.0.1:{port + offset}:{3022 + offset}'])
    relay = start(stack, image, '--user', 'nobody', '--cap-drop', 'ALL', '--read-only', *ports)
    docker('network', 'connect', network, relay)
    destination = address(server)
    for offset, target in enumerate([22, 2201, 2202, 2203, 22, 22]):
        docker('exec', '-d', relay, 'socat', f'TCP4-LISTEN:{3022+offset},reuseaddr,fork',
               f'TCP4:{destination}:{target}')


def lab(stack, work, image, port, realm):
    root = work / 'lab'
    config = guest_config(root, port, realm, switch_users=True)
    network = docker('network', 'create', '--internal', 'tower-' + secrets.token_hex(8))
    stack.callback(docker, 'network', 'rm', network)
    client = start(stack, image, '--network', network, '--hostname', 'client.tower.test')
    server = start(stack, image, '--network', network, '--hostname', 'tower-lab',
                   '--network-alias', 'tower-lab', '--add-host', 'client.tower.test:' + address(client))
    docker('exec', '-i', server, 'python3', '/usr/local/bin/provision.py', data=json.dumps(config).encode())
    (root / 'docker-id').write_text(server)
    host_based(client, server, config['ssh_keys']['ed25519_public'])
    if realm:
        forward(stack, image, network, server, port)
    return root


def background(stack, *args):
    process = stack.enter_context(subprocess.Popen([sys.executable, *args]))
    stack.callback(process.terminate)
    return process


def regression(stack, work, root, realm, passes):
    import kerberos
    from keys import prepare
    ssh(root, 'test "$(id -un)" = lab && git --version && python3 --version')
    prepare(root)
    challenge = background(stack, FILES / 'challenges.py', root)
    for _ in range(100):
        if (root / 'challenge-port').exists():
            break
        if challenge.poll() is not None:
            raise RuntimeError('Challenge server stopped during startup.')
        time.sleep(.1)
    if not (root / 'challenge-port').exists():
        raise TimeoutError('Challenge server did not start.')
    # The same server also has the disposable Kerberos service key.
    enterprise = work / 'enterprise'
    enterprise.mkdir()
    for name in ('port', 'known-local'):
        shutil.copyfile(root / name, enterprise / name)
    kdc = background(stack, FILES / 'kerberos.py', 'start', realm)
    time.sleep(1)
    if kdc.poll() is not None:
        raise RuntimeError('The private test KDC could not start.')
    auth = [sys.executable, FILES / 'kerberos.py']
    subprocess.run([*auth, 'login', realm], check=True, timeout=45)
    env = dict(os.environ, DEPLOY_TOWER_LAB=str(root), KRB5_CONFIG=str(realm / 'krb5.conf'),
               KRB5CCNAME='FILE:' + str(realm / 'ticket'))
    for _ in range(passes):
        subprocess.run(['sh', FILES / 'run.sh'], env=env, check=True, timeout=1200)
    expired = work / 'expired'
    expired.mkdir()
    for name in ('krb5.conf', 'lab.keytab'):
        shutil.copyfile(realm / name, expired / name)
    subprocess.run([*auth, 'expire', expired], check=True, timeout=45)
    time.sleep(6)
    env['KRB5CCNAME'] = 'FILE:' + str(expired / 'ticket')
    subprocess.run(['sh', FILES / 'run.sh', 's10_'], env=env, check=True, timeout=180)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--host-only', action='store_true', help='Check just the Docker SSH client and server.')
    parser.add_argument('--port', type=int, default=49550)
    parser.add_argument('--passes', type=int, choices=(1, 2), default=2)
    args = parser.parse_args()
    os.umask(0o077)
    endpoint = docker('context', 'inspect', '--format', '{{.Endpoints.docker.Host}}')
    if os.getenv('DOCKER_HOST') or not endpoint.startswith('unix://'):
        raise RuntimeError('Use a local Docker context without DOCKER_HOST.')
    with tempfile.TemporaryDirectory(prefix='tower-docker-') as directory, ExitStack() as stack:
        work = Path(directory).resolve()
        image = build(work)
        realm = None
        if not args.host_only:
            import kerberos
            realm = work / 'realm'
            kerberos.create(realm)
        root = lab(stack, work, image, args.port, realm)
        if realm:
            regression(stack, work, root, realm, args.passes)


if __name__ == '__main__':
    main()
