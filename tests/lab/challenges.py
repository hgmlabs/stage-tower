"""One-use codes and out-of-band approvals for loopback authentication only."""
import logging
import os
from pathlib import Path
import secrets
import socket
import sys
import threading
import time
from paramiko import (AUTH_FAILED, AUTH_PARTIALLY_SUCCESSFUL, AUTH_SUCCESSFUL,
                      Ed25519Key, InteractiveQuery, OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED,
                      OPEN_SUCCEEDED, ServerInterface, Transport)

logging.disable(logging.CRITICAL)
ROOT=Path(sys.argv[1]).resolve()
PUBLIC=(ROOT/'identity.pub').read_text().split()[1]
MASTER=b"""printf '%s\\0' "$HOME"; cat >/dev/null"""


class Challenge(ServerInterface):
    def __init__(self):
        self.key=False
        self.step=0
        self.done=threading.Event()

    def get_allowed_auths(self,username):
        if username=='keycode' and not self.key:
            return 'publickey'
        return 'keyboard-interactive'

    def check_auth_publickey(self,username,key):
        if username!='keycode' or key.get_base64()!=PUBLIC:
            return AUTH_FAILED
        self.key=True
        return AUTH_PARTIALLY_SUCCESSFUL

    def code(self):
        self.expected='%06d'%secrets.randbelow(1000000)
        (ROOT/'challenge-code').write_text(self.expected)
        self.step=2
        return InteractiveQuery('Tower lab','',('One-time code: ',False))

    def check_auth_interactive(self,username,submethods):
        if username=='keycode' and self.key:
            return self.code()
        if username in ('push','reject','timeout'):
            self.step=3
            return InteractiveQuery('Tower lab','',('Request approval: ',False))
        if username=='challenge':
            self.step=1
            return InteractiveQuery('Tower lab','',('Account password: ',False))
        return AUTH_FAILED

    def check_auth_interactive_response(self,responses):
        if len(responses)!=1:
            return AUTH_FAILED
        if self.step==1 and responses[0]==(ROOT/'test-password').read_text():
            return self.code()
        if self.step==2:
            self.step=0
            if secrets.compare_digest(self.expected,responses[0]):
                return AUTH_SUCCESSFUL
        if self.step==3:
            request=secrets.token_hex(12)
            (ROOT/'approval-request').write_text(request)
            until=time.monotonic()+12
            while time.monotonic()<until:
                answer=ROOT/('approval-'+request)
                if answer.exists():
                    return AUTH_SUCCESSFUL if answer.read_text()=='approve' else AUTH_FAILED
                time.sleep(.03)
        return AUTH_FAILED

    def check_channel_request(self,kind,chanid):
        return OPEN_SUCCEEDED if kind=='session' else OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED

    def check_channel_exec_request(self,channel,command):
        if command!=MASTER:
            return False
        channel.send(b'/home/disposable\x00')
        self.done.set()
        return True


def handle(connection,key):
    with connection, Transport(connection) as server:
        server.add_server_key(key)
        challenge=Challenge()
        server.start_server(server=challenge)
        channel=server.accept(35)
        if channel and challenge.done.wait(2):
            channel.settimeout(60)
            channel.recv(1)


def run():
    os.umask(0o077)
    key=Ed25519Key.from_private_key_file(str(ROOT/'host'))
    with socket.socket() as server:
        server.bind(('127.0.0.1',0))
        port=server.getsockname()[1]
        (ROOT/'challenge-hosts').write_text(f'[127.0.0.1]:{port} '+(ROOT/'host.pub').read_text())
        server.listen(8)
        (ROOT/'challenge-port').write_text(str(port))
        print('Challenge endpoint ready on loopback.',flush=True)
        while True:
            connection,_=server.accept()
            threading.Thread(target=handle,args=(connection,key),daemon=True).start()


if __name__=='__main__':
    run()
