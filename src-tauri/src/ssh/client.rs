use super::prompts::{Conversation, SOCKET};
use crate::{
    profiles::{Authentication, Server},
    storage::Result,
};
use std::{
    io::{BufRead, BufReader, Read},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub const NO_SESSION: &str = "SSH session ended. Connect again.";
const TIMEOUT: &str = "SSH connection timed out. Check the host and sign in again.";
const START_FAILED: &str = "Cannot start the system OpenSSH client.";

pub struct Master {
    child: Child,
    directory: TempDir,
    pub home: String,
    _upstream: Option<Box<Master>>,
}

pub(super) fn executable() -> Result<PathBuf> {
    #[cfg(test)]
    if let Some(binary) = std::env::var_os("DEPLOY_TOWER_TEST_EXECUTABLE") {
        return Ok(binary.into());
    }
    std::env::current_exe().map_err(|_| "Cannot find the SSH dialog helper.".into())
}

pub(super) fn classify(stderr: &str) -> &'static str {
    if stderr.contains("IDENTIFICATION HAS CHANGED") || stderr.contains("has changed") {
        return "Host key changed. Connection blocked. Verify the fingerprint with the administrator.";
    }
    if stderr.contains("Host key verification failed") {
        return "Host trust was not confirmed. Check the fingerprint before you connect.";
    }
    if stderr.contains("timed out") || stderr.contains("Timeout") {
        return TIMEOUT;
    }
    if stderr.contains("incorrect PIN") || stderr.contains("PIN verification failed") {
        return "Token PIN rejected. Check the remaining attempts before retrying.";
    }
    if [
        "provider",
        "PKCS#11",
        "pkcs11",
        "device not found",
        "device not present",
        "agent refused operation",
        "signing failed",
        "security key",
    ]
    .iter()
    .any(|error| stderr.contains(error))
    {
        return "Signing provider or token unavailable. Check the agent, device and provider.";
    }
    if stderr.contains("invalid format") || stderr.contains("error in libcrypto") {
        return "Invalid key. Check its format and passphrase.";
    }
    if stderr.contains("keysign") || stderr.contains("hostbased_sign") {
        return "Host signing failed. Ask the administrator to check system keys and EnableSSHKeysign.";
    }
    if stderr.contains("GSSAPI") || stderr.contains("Kerberos") {
        return "Kerberos login failed. Check your ticket and the server principal.";
    }
    if stderr.contains("Permission denied") || stderr.contains("authentication failures") {
        return "Authentication failed. Check the account and login method.";
    }
    if stderr.contains("resolve hostname") {
        return "SSH cannot resolve this host. Check the host name.";
    }
    if stderr.contains("Connection refused") {
        return "SSH connection refused. Check the host and port.";
    }
    "SSH connection failed. Check the network and server settings."
}

pub(super) fn option(command: &mut Command, value: &str) {
    command.args(["-o", value]);
}

fn open_command(
    server: &Server,
    root: &Path,
    known_hosts: &Path,
    upstream: Option<&Master>,
    alias: &str,
) -> Result<Command> {
    let profile = &server.profile;
    profile.validate()?;
    let hosts = known_hosts.to_str().ok_or("Invalid host trust path.")?;
    if hosts.contains(['"', '\\', '%', '$', '\n', '\r']) {
        return Err("Invalid host trust path.".into());
    }
    let mut command = Command::new("/usr/bin/ssh");
    command
        .args(["-F", "/dev/null", "-T", "-M", "-S"])
        .arg(root.join("master"));
    if let Some(master) = upstream {
        super::route::forward(&mut command, master, server, alias);
    }
    for setting in [
        "ForwardAgent=no",
        "ForwardX11=no",
        "PermitLocalCommand=no",
        "ControlPersist=no",
        "StrictHostKeyChecking=ask",
        "UpdateHostKeys=no",
        "VerifyHostKeyDNS=no",
        "HashKnownHosts=yes",
        "UseKeychain=no",
        "AddKeysToAgent=no",
        "BatchMode=no",
        "ServerAliveInterval=10",
        "ServerAliveCountMax=3",
        if matches!(
            profile.authentication,
            Authentication::SmartCard | Authentication::Multiple
        ) {
            "LogLevel=DEBUG1"
        } else {
            "LogLevel=ERROR"
        },
        "ConnectionAttempts=1",
        "NumberOfPasswordPrompts=3",
        "FingerprintHash=sha256",
        "RequestTTY=no",
    ] {
        option(&mut command, setting)
    }
    option(
        &mut command,
        &format!("UserKnownHostsFile=\"{hosts}\" ~/.ssh/known_hosts"),
    );
    option(&mut command, &format!("ConnectTimeout={}", profile.timeout));
    match profile.authentication {
        Authentication::Automatic => {
            if profile.identity_file.is_some() {
                super::keys::selected_key(&mut command, profile)?
            }
        }
        Authentication::PrivateKey => {
            super::keys::public_key_only(&mut command);
            super::keys::selected_key(&mut command, profile)?;
            option(&mut command, "PubkeyAcceptedAlgorithms=-*-cert-*");
        }
        Authentication::Certificate => {
            super::keys::public_key_only(&mut command);
            super::keys::certificate(&mut command, profile, root)?;
        }
        Authentication::Agent => {
            super::keys::public_key_only(&mut command);
            super::providers::select_agent(&mut command, profile)?;
        }
        Authentication::SecurityKey => super::providers::security_key(&mut command, profile)?,
        Authentication::SmartCard => super::providers::smart_card(&mut command, profile)?,
        Authentication::KeyboardInteractive | Authentication::Multiple => {
            super::factors::configure(&mut command, profile)?
        }
        Authentication::Password => {
            for setting in [
                "PreferredAuthentications=password",
                "PasswordAuthentication=yes",
                "PubkeyAuthentication=no",
                "KbdInteractiveAuthentication=no",
                "IdentityAgent=none",
            ] {
                option(&mut command, setting)
            }
        }
        Authentication::Gssapi => super::enterprise::kerberos(&mut command)?,
        Authentication::HostBased => super::enterprise::host_based(&mut command)?,
    }
    command
        .args([
            "-p",
            &profile.port.to_string(),
            "-l",
            &profile.username,
            "--",
            &profile.host,
            "printf '%s\\0' \"$HOME\"; cat >/dev/null",
        ])
        .env("SSH_ASKPASS", executable()?)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env("DISPLAY", "deploy-tower")
        .env(SOCKET, root.join("ask"))
        .env("LC_ALL", "C")
        .env_remove("SSH_ASKPASS_PROMPT")
        .env_remove("SSH_SK_PROVIDER")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    Ok(command)
}

impl Master {
    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    #[cfg(test)]
    pub fn login(
        server: &Server,
        known_hosts: &Path,
        cancel: &AtomicBool,
        prepare: impl FnOnce(&mut Conversation),
    ) -> Result<Self> {
        Self::open(server, known_hosts, cancel, prepare, None, "")
    }
    pub(super) fn open(
        server: &Server,
        known_hosts: &Path,
        cancel: &AtomicBool,
        prepare: impl FnOnce(&mut Conversation),
        upstream: Option<Box<Master>>,
        alias: &str,
    ) -> Result<Self> {
        let folder = tempfile::Builder::new()
            .prefix("dt-")
            .tempdir_in("/private/tmp")
            .map_err(|_| "Cannot create private SSH sockets.")?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "Cannot protect private SSH sockets.")?;
        let mut prompts = Conversation::bind(&folder.path().join("ask"), server)?;
        prepare(&mut prompts);
        let mut command = open_command(
            server,
            folder.path(),
            known_hosts,
            upstream.as_deref(),
            alias,
        )?;
        let mut child = command.spawn().map_err(|_| START_FAILED)?;
        let errors = child.stderr.take().ok_or(START_FAILED)?;
        let output = child.stdout.take().ok_or(START_FAILED)?;
        let (home_tx, home_rx) = std::sync::mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut home = Vec::new();
            let mut reader = BufReader::new(output.take(4097));
            if reader.read_until(0, &mut home).is_ok() && home.pop() == Some(0) {
                let _ = home_tx.send(String::from_utf8(home).ok());
            }
        });
        let card = server.profile.authentication == Authentication::SmartCard;
        let detail = super::factors::Report::watch(errors, card);
        let mut master = Self {
            child,
            directory: folder,
            home: String::new(),
            _upstream: upstream,
        };
        let deadline = Instant::now() + Duration::from_secs(server.profile.timeout.into());
        while Instant::now() < deadline {
            if cancel.load(Ordering::Acquire) {
                return Err("Connection canceled.".into());
            }
            if master.child.try_wait().map_err(|_| START_FAILED)?.is_some() {
                return Err(detail.error());
            }
            prompts.poll(
                master.child.id(),
                &super::dialog::Limits { deadline, cancel },
            )?;
            if let Ok(home) = home_rx.try_recv() {
                master.home = home
                    .filter(|s| s.starts_with('/') && !s.contains(char::is_control))
                    .ok_or("SSH returned an invalid home folder.")?;
                if !master.socket().exists() {
                    return Err("SSH multiplexing is unavailable.".into());
                }
                if cancel.load(Ordering::Acquire) {
                    return Err("Connection canceled.".into());
                }
                detail.verify(&server.profile)?;
                prompts.complete()?;
                return Ok(master);
            }
            thread::sleep(Duration::from_millis(25));
        }
        Err(TIMEOUT.into())
    }

    pub fn socket(&self) -> PathBuf {
        self.directory.path().join("master")
    }
}

impl Drop for Master {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            // The master and its askpass children have their own process group.
            unsafe {
                libc::kill(-(self.child.id() as i32), libc::SIGKILL);
            }
        }
        let _ = self.child.wait();
    }
}
