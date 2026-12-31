use super::{client::option, preflight::output};
use crate::storage::Result;
use std::{fs, process::Command};

fn supported(settings: &[&str], expected: &str) -> Result<()> {
    let mut check = Command::new("/usr/bin/ssh");
    check.args(["-F", "/dev/null", "-T", "-G"]);
    for value in settings {
        option(&mut check, value)
    }
    let (ok, config) = output(check.arg("localhost"))?;
    if !ok || !config.lines().any(|line| line == expected) {
        return Err("The system SSH client does not support this enterprise login method.".into());
    }
    Ok(())
}

fn configure(command: &mut Command, settings: &[&str]) {
    for setting in [
        "IdentityAgent=none",
        "PubkeyAuthentication=no",
        "PasswordAuthentication=no",
        "KbdInteractiveAuthentication=no",
        "GSSAPIDelegateCredentials=no",
    ] {
        option(command, setting)
    }
    for value in settings {
        option(command, value)
    }
}

pub fn kerberos(command: &mut Command) -> Result<()> {
    let settings = [
        "GSSAPIAuthentication=yes",
        "PreferredAuthentications=gssapi-with-mic",
    ];
    supported(&settings, "gssapiauthentication yes")?;
    let (valid, _) = output(Command::new("/usr/bin/klist").arg("-t"))?;
    if !valid {
        return Err(
            "Kerberos ticket is missing or expired. Renew it on this Mac before connecting.".into(),
        );
    }
    configure(command, &settings);
    Ok(())
}

pub fn host_based(command: &mut Command) -> Result<()> {
    let settings = [
        "HostbasedAuthentication=yes",
        "EnableSSHKeysign=yes",
        "PreferredAuthentications=hostbased",
    ];
    supported(&settings, "hostbasedauthentication yes")?;
    let configured = fs::read_dir("/etc/ssh").is_ok_and(|files| {
        files.flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("ssh_host_") && name.ends_with("_key.pub")
        })
    });
    if !configured || !std::path::Path::new("/usr/libexec/ssh-keysign").is_file() {
        return Err("Host-based login requires a system host key, ssh-keysign and administrator-managed server trust.".into());
    }
    // ssh-keysign enforces the system-wide EnableSSHKeysign policy itself.
    configure(command, &settings);
    Ok(())
}
