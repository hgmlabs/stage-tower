"""Prepare disposable user keys inside the private fixture directory."""
import os
import shutil
import sys
from pathlib import Path
from cryptography.hazmat.primitives.asymmetric import ec, ed25519, rsa
from cryptography.hazmat.primitives import serialization as ser
from machine import command, ssh


def prepare(folder):
    assert (folder/'run.qcow2').is_file() or (folder/'docker-id').is_file()
    assert (folder/'identity').is_file()
    password=(folder/'test-password').read_bytes()
    authorized=[]
    for kind,key in [('ed25519',ed25519.Ed25519PrivateKey.generate()),
                     ('rsa',rsa.generate_private_key(65537,3072)),
                     ('ecdsa',ec.generate_private_key(ec.SECP256R1()))]:
        public=key.public_key().public_bytes(ser.Encoding.OpenSSH,ser.PublicFormat.OpenSSH)
        authorized.append(public)
        formats=[('openssh',ser.PrivateFormat.OpenSSH)]
        if kind!='ed25519':
            formats.append(('pem',ser.PrivateFormat.TraditionalOpenSSL))
        for label,fmt in formats:
            for encrypted in [True,False]:
                encryption=ser.BestAvailableEncryption(password) if encrypted else ser.NoEncryption()
                path=folder/(kind+'-'+label+('-locked' if encrypted else ''))
                (path.with_suffix('.pub')).write_bytes(public+b'\n')
                path.write_bytes(key.private_bytes(ser.Encoding.PEM,fmt,encryption))
                path.chmod(0o600)
    shutil.copyfile(folder/'certified.pub',folder/'expired.pub')
    command('/usr/bin/ssh-keygen','-q','-s',folder/'ca','-I','expired','-n','lab',
            '-V','-2d:-1d',folder/'expired.pub')
    ssh(folder,'umask 077; cat >> .ssh/authorized_keys',input=b'\n'+b'\n'.join(authorized)+b'\n')
    print('Prepared 10 private key fixtures, 3 algorithms and an expired user certificate.')


if __name__ == '__main__':
    os.umask(0o077)
    prepare(Path(sys.argv[1]).resolve())
