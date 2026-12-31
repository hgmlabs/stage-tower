"""Isolated Kerberos test realm. All material stays under a new private directory."""
import os
from pathlib import Path
import secrets
import subprocess
import sys
import base64

BASE=Path('/opt/homebrew/opt/krb5')
REALM='TOWER.TEST'
PORT=49988


def environment(root):
    return dict(os.environ,KRB5_CONFIG=str(root/'krb5.conf'),KRB5_KDC_PROFILE=str(root/'kdc.conf'),
                KRB5CCNAME='FILE:'+str(root/'ticket'),KRB5_KTNAME='FILE:'+str(root/'host.keytab'))


def run(root,name,*args,**kwargs):
    subprocess.run([BASE/name,*args],cwd=root,env=environment(root),
                   timeout=15,check=True,stdout=subprocess.DEVNULL,**kwargs)


def create(root):
    root.mkdir(mode=0o700)
    (root/'krb5.conf').write_text(f"""[libdefaults]
 default_realm = {REALM}
 dns_lookup_kdc = false
 dns_lookup_realm = false
 dns_canonicalize_hostname = false
 rdns = false
 forwardable = false
[realms]
 {REALM} = {{
  kdc = 127.0.0.1:{PORT}
 }}
[domain_realm]
 localhost = {REALM}
 127.0.0.1 = {REALM}
 tower-lab = {REALM}
""")
    (root/'kdc.conf').write_text(f"""[kdcdefaults]
 kdc_listen = 127.0.0.1:{PORT}
 kdc_tcp_listen = 127.0.0.1:{PORT}
[realms]
 {REALM} = {{
  database_name = {root}/local
  key_stash_file = {root}/stash
  acl_file = {root}/acl
 }}
[logging]
 kdc = FILE:{root}/kdc.log
""")
    master=secrets.token_urlsafe(24).encode()+b'\n'
    run(root,'sbin/kdb5_util','create','-s','-r',REALM,input=master*2,stderr=subprocess.DEVNULL)
    for principal in ['lab','host/localhost','host/127.0.0.1','host/tower-lab']:
        dest='lab.keytab' if principal=='lab' else 'host.keytab'
        run(root,'sbin/kadmin.local','-q',f'addprinc -randkey {principal}',stderr=subprocess.DEVNULL)
        run(root,'sbin/kadmin.local','-q',f'ktadd -k {root/dest} {principal}',stderr=subprocess.DEVNULL)


def server_files(root):
    return [
        dict(path='/etc/krb5.keytab',permissions='0600',encoding='b64',
             content=base64.b64encode((root/'host.keytab').read_bytes()).decode()),
        dict(path='/etc/krb5.conf',content=(root/'krb5.conf').read_text()),
        dict(path='/etc/ssh/sshd_config.d/01-gssapi-lab.conf',
             content='GSSAPIAuthentication yes\nGSSAPIStrictAcceptorCheck no\n')]


if __name__=='__main__':
    os.umask(0o077)
    root=Path(sys.argv[2]).resolve()
    if sys.argv[1]=='prepare':
        create(root)
    if sys.argv[1]=='start':
        os.execve(BASE/'sbin/krb5kdc',['krb5kdc','-n','-r',REALM],environment(root))
    if sys.argv[1] in ('login','expire'):
        duration='5s' if sys.argv[1]=='expire' else '4h'
        run(root,'bin/kinit','-l',duration,'-kt',root/'lab.keytab','lab@'+REALM)
        run(root,'bin/kvno','host/localhost','host/127.0.0.1')
