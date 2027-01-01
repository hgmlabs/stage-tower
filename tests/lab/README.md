# Disposable SSH lab

Use this procedure only for new local guests. The integration tests change test files and branches, simulate interruptions and exercise the Mac Keychain with random test IDs. They do not push. They have no production server option.

## Docker

Use a local Docker engine with a Unix socket. Run the commands from the project root. The Docker build downloads Debian packages. Only the test files and two SSH source modules enter the build context. The runner creates test keys after the image is built.

For the host-based SSH check, install Python 3, OpenSSL and OpenSSH. This command also runs on Linux in GitHub Actions.

```sh
python3 tests/lab/docker_lab.py --host-only
```

Two containers use separate addresses and filesystems on an internal network. The client compiles the app's `enterprise.rs` and `preflight.rs` into a small test program. The program checks for missing client keys first. It then checks server rejection, a trusted login as the lab user, and rejection after trust is revoked. Only the test client enables host signing. The Linux result does not establish that a particular Mac permits host signing.

For the full run, use Apple Silicon macOS with the app build tools, Python 3.12, OpenSSL and MIT Kerberos at `/opt/homebrew/opt/krb5`. Reserve six consecutive local ports starting at 49550 and port 49988 for the private realm. Use `--port` to change the first SSH port.

```sh
python3.12 -m venv .venv
.venv/bin/python -m pip install -r tests/lab/requirements.txt
.venv/bin/python tests/lab/docker_lab.py
```

The full run uses the Mac SSH client against a Docker server. A relay publishes the six SSH ports on loopback. The server has no external route or host mounts. The lab server disables source penalties because all test accounts share one relay address. Cancellation and rejection cases must not prevent the next test from connecting.

The runner uses isolated Kerberos tickets, runs the integration suite twice with fresh repositories and repeats the enterprise check with an expired ticket. Use `--passes 1` for one diagnostic pass. It removes its containers, network, test profiles and private key files on exit. The build cache can remain. The FIDO2 and smart-card hardware checks still need physical devices.

## QEMU dependencies

Use Apple Silicon macOS with developer tools, Node, Rust, OpenSSH, Python 3.12, `hdiutil`, and an OpenSSL command that supports `passwd -6`. The lab uses QEMU with HVF, ARM64 EFI firmware and loopback port forwarding. It defaults to `/opt/podman/qemu`. Set `DEPLOY_TOWER_QEMU` to a compatible QEMU prefix if needed. The realm helper uses MIT Kerberos at `/opt/homebrew/opt/krb5`. Use an otherwise unused lab work directory and unused ports.

Get an official Ubuntu Noble ARM64 server cloud image in qcow2 format. Verify it against the signed checksums for its exact release. The tested image had SHA-256 `988fa609ca9078ab9374d7574adb0c86ff108340a1afd24e1131018dcf9fb6c5`. Updated images may differ. Keep the base image available and unchanged until the guests stop.

## Build the test environment

Run from the project root in a dedicated shell. Set `IMAGE` to the absolute verified image path first. Keep keys, test passwords, the raw configuration, console output and tickets private. Never attach them to the report.

```sh
umask 077
export WORK="$(mktemp -d /private/tmp/deploy-tower.XXXXXXXX)"
export DEPLOY_TOWER_LAB="$WORK/lab"
export CARGO_TARGET_DIR="$WORK/target"
python3.12 -m venv "$WORK/venv"
"$WORK/venv/bin/python" -m pip install -r tests/lab/requirements.txt
python3 tests/lab/machine.py prepare "$WORK/lab" --image "$IMAGE" --port 49550 --switch-users
python3 tests/lab/machine.py start "$WORK/lab" &
LAB_PID=$!
```

Wait for the guest to start. Retry the check if SSH is still starting. Require the user `lab`, Git, Python and completed cloud-init. The six ports are bound to 127.0.0.1. QEMU uses restricted networking and no host filesystem shares.

```sh
python3 tests/lab/machine.py check "$WORK/lab"
python3 tests/lab/machine.py seed "$WORK/lab" > "$WORK/fixtures.json"
"$WORK/venv/bin/python" tests/lab/keys.py "$WORK/lab"
"$WORK/venv/bin/python" tests/lab/challenges.py "$WORK/lab" &
CHALLENGE_PID=$!
```

The `--switch-users` option only changes the disposable guest. It provides a passwordless test account called deployer and a password-protected path to alternate. Both accounts have ordinary user permissions. Use this option on the primary VM to run the six account tests. Do not copy the test policy to a real server.

The seed command creates a unique folder each time. The lab uses test-only bare clones as remotes. The generated script records folder, branch, commit and its own file name. The application never receives fixture control commands.

## Isolate Kerberos

The test realm uses loopback port 49988 and private FILE caches. Do not use your normal Kerberos cache. Provision the second disposable VM with the test realm.

```sh
python3 tests/lab/kerberos.py prepare "$WORK/realm"
python3 tests/lab/kerberos.py start "$WORK/realm" &
KDC_PID=$!
python3 tests/lab/machine.py prepare "$WORK/enterprise" --realm "$WORK/realm" --image "$IMAGE" --port 49570
python3 tests/lab/machine.py start "$WORK/enterprise" &
ENTERPRISE_PID=$!
```

After startup, run the checks. Repeat the login step if the four-hour test ticket expires. The integration command builds the actual askpass executable and runs the ignored tests serially. Use the same environment and ports for both runs.

```sh
python3 tests/lab/machine.py check "$WORK/enterprise"
python3 tests/lab/kerberos.py login "$WORK/realm"
export KRB5_CONFIG="$WORK/realm/krb5.conf"
export KRB5CCNAME="FILE:$WORK/realm/ticket"
sh tests/lab/run.sh
sh tests/lab/run.sh
mkdir -m 700 "$WORK/expired"
cp "$WORK/realm/krb5.conf" "$WORK/realm/lab.keytab" "$WORK/expired/"
python3 tests/lab/kerberos.py expire "$WORK/expired"
sleep 6
KRB5CCNAME="FILE:$WORK/expired/ticket" sh tests/lab/run.sh s10_
```

The second pass uses new repository roots. Filters such as `sh tests/lab/run.sh t09_` run an individual group. The runner counts automated checks. A passing prerequisite check cannot verify a missing provider.

## Optional provider exercises

These exercises add coverage inside the hardware guard test. Use only temporary software tokens. Do not put real identities, devices or PINs in this lab.

- For the security-key test, build the vendor's `regress/misc/sk-dummy/sk-dummy.so` from a verified OpenSSH portable source archive. The tested version was 10.7p2. Build its openbsd-compat library first. Copy the test library to `$WORK/provider/test-key.so`. Create a temporary Ed25519-SK handle with `ssh-keygen -t ed25519-sk -w "$WORK/provider/test-key.so" -f "$WORK/provider/lab-sk" -N ''`. Authorize the public file only for the disposable lab user, never for alternate. Set `DEPLOY_TOWER_TEST_SK=1`. The test exercises 12 consecutive logins, a missing provider and an unauthorized account.
- For PKCS#11, use a private SoftHSM token store. Put the trusted library at `$WORK/provider/test-provider.so`. Configure `$WORK/provider/softhsm2.conf` to use a fresh private token directory. Use the temporary lab password file as the software token PIN through the library's API. Do not pass it on the command line. Create a new test RSA identity in that token. Add its public key to the test guest. Configure `$WORK/provider/empty.conf` with a separate empty token directory.
- To authorize a disposable public file, use the fixture's `machine.ssh` helper on the local guest. It uses the generated guest host pin and test key. Keep the lab keys out of user SSH configuration.

```sh
DEPLOY_TOWER_TEST_SK=1 DEPLOY_TOWER_TEST_SOFTHSM=softhsm2 \
SOFTHSM2_CONF="$WORK/provider/softhsm2.conf" sh tests/lab/run.sh identities::
DEPLOY_TOWER_TEST_SOFTHSM=empty \
SOFTHSM2_CONF="$WORK/provider/empty.conf" sh tests/lab/run.sh hardware_
```

The hardware matrix still requires an enrolled test security key, smart card and reader. To verify host-based login from the packaged app, use a provisioned test Mac and a separate trusting guest. Keep the current Mac's system signing policy unchanged.

## Check a switched account

Run `sh tests/lab/run.sh switch::` and `sh tests/lab/run.sh repository::user::`. The first group checks password, cancellation, denial, return, parallel reads and session replacement. The second group checks file ownership, Git, script identity, recovery and script count.

For the packaged test, create a separate guest with `--switch-users`. After startup, run `python3 tests/lab/machine.py seed "$WORK/final-lab" --switch-users`. Its unique path starts with /home/deployer/. Choose **Test connection** in **Edit server**. Close the dialog and click the server row to connect. Test cancellation with alternate. Switch to deployer and verify the home. Return to lab. Switch again and use the new fixture path for the two runs below. Check that each history entry includes the SSH user and the selected account. Check server status only after switching to the account that ran the script.

## Repeat the packaged test

Prepare a new `$WORK/final-lab` with the same image and port 49590. Use the same start, check and seed steps. Keep its process ID. Use the new seed's root, never a path from the evidence. Verify the fingerprint with `ssh-keygen -lf "$WORK/final-lab/host.pub"`. Launch the local release with its own data directory. Close other copies of Stage Tower first.

```sh
DEPLOY_TOWER_DATA_DIR="$WORK/packaged" "artifacts/Stage Tower.app/Contents/MacOS/stage-tower"
```

1. Follow the [operator guide](../../README.md). Use lab, 127.0.0.1, the new port and the generated identity file. Choose **Test connection** in **Add server**. Check that the result appears in the dialog. Save the server. Check that **Edit** and **Remove** open separate dialogs without connecting. Cancel each dialog. Click the server name to connect.
2. Select Shop A, then Shop B. Check the unique branch and remote default change.
3. In Shop B, click feature/cart. Check the two commits. The cart change shows 1 file, +1 and −1. The initial commit shows 3 files, +4 and −0. Open each. Check the price edit. In the initial commit, select readme and src/price separately. Close the diff. Use master as base and trunk as target. Add fix/tax then feature/cart using **+**. Drag the second grip above the first. Choose the seed root's `update shop` executable. Review the exact commit IDs, cancel, verify the files and repeat to confirm.
4. Check the final tip and the single script entry. Confirm that the bare refs did not change.
5. Switch to Shop A. Choose main and local release. Select feature/cart, fix/conflict and feature/third. Repeat with the same script.
6. Check that step two aborts at src/price. The first merge remains. Step three and the script must be skipped.
7. Restart with the same private directory. Match History against both private server records. Check the call count is still one.

## Close the lab

Quit the test app. Stop only the recorded lab processes, including the extra package test guest. Confirm each has stopped. Close the dedicated shell to release its environment. Remove the private temporary lab directory after saving nonsecret evidence. Never archive virtual disks, credential files, tickets or raw private logs.
