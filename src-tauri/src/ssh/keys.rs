use super::client::option;
use crate::{profiles::Profile, storage::Result};
use std::{
    fs::{metadata, File},
    io::Read,
    os::unix::fs::{FileTypeExt, PermissionsExt},
    process::Command,
};
use zeroize::Zeroizing;

pub fn private_file(path: &str) -> Result<()> {
    let info = metadata(path).map_err(|_| "Private key not found. Select the key on this Mac.")?;
    if !info.is_file() || info.len() > 1_048_576 {
        return Err("Choose a private key file under 1 MB.".into());
    }
    if info.permissions().mode() & 0o077 != 0 {
        return Err("Unsafe key permissions. Only the owner may access this private key.".into());
    }
    let mut header = Zeroizing::new([0u8; 96]);
    let size = File::open(path)
        .and_then(|mut file| file.read(&mut *header))
        .map_err(|_| "Cannot read this private key.")?;
    let line = header[..size]
        .split(|byte| *byte == b'\n')
        .next()
        .unwrap_or_default();
    let supported = [
        "OPENSSH PRIVATE KEY",
        "EC PRIVATE KEY",
        "RSA PRIVATE KEY",
        "PRIVATE KEY",
        "ENCRYPTED PRIVATE KEY",
    ];
    if !supported
        .iter()
        .any(|kind| line == format!("-----BEGIN {kind}-----").as_bytes())
    {
        return Err("Unsupported key format. Choose an OpenSSH or PEM private key.".into());
    }
    Ok(())
}

pub fn selected_key(command: &mut Command, profile: &Profile) -> Result<()> {
    let identity = profile
        .identity_file
        .as_deref()
        .ok_or("Select a local private key.")?;
    private_file(identity)?;
    command.arg("-i").arg(identity);
    option(command, "IdentitiesOnly=yes");
    option(command, "IdentityAgent=none");
    Ok(())
}

pub fn agent(command: &mut Command, profile: &Profile) -> Result<String> {
    let socket = profile
        .agent_socket
        .clone()
        .or_else(|| std::env::var("SSH_AUTH_SOCK").ok())
        .ok_or("SSH agent missing. Start the agent or select a socket.")?;
    if !metadata(&socket).is_ok_and(|info| info.file_type().is_socket()) {
        return Err("SSH agent socket is missing. Start the selected agent.".into());
    }
    let (ok, identities) = super::preflight::output(
        Command::new("/usr/bin/ssh-add")
            .arg("-L")
            .env("SSH_AUTH_SOCK", &socket),
    )?;
    if !ok || identities.is_empty() {
        return Err(
            "SSH agent is locked, empty or unavailable. Unlock the agent and add an identity."
                .into(),
        );
    }
    command.env("SSH_AUTH_SOCK", socket);
    Ok(identities)
}

pub fn certificate(command: &mut Command, profile: &Profile, root: &std::path::Path) -> Result<()> {
    let certificate = profile
        .certificate_file
        .as_deref()
        .ok_or("Select a user certificate.")?;
    let info = metadata(certificate).map_err(|_| "SSH certificate file is missing.")?;
    if !info.is_file() || info.len() > 1_048_576 {
        return Err("Select an SSH user certificate.".into());
    }
    let public =
        std::fs::read_to_string(certificate).map_err(|_| "Cannot read the SSH certificate.")?;
    let kind = public.split_ascii_whitespace().next().unwrap_or_default();
    if !kind.ends_with("-cert-v01@openssh.com") && kind != "ssh-mldsa44-ed25519-cert" {
        return Err("Select an OpenSSH user certificate.".into());
    }
    // Present the certificate as the public half of this one identity. A separate
    // bare key would be discarded by OpenSSH's certificate-only algorithm filter.
    option(command, "IdentitiesOnly=yes");
    option(command, "CertificateFile=none");
    if profile.certificate_agent {
        let identities = agent(command, profile)?;
        let required = public
            .split_whitespace()
            .nth(1)
            .ok_or("Invalid SSH certificate.")?;
        if !identities
            .lines()
            .any(|line| line.split_whitespace().nth(1) == Some(required))
        {
            return Err(
                "Load the matching private key and its certificate into the SSH agent.".into(),
            );
        }
        command.arg("-i").arg(certificate);
    }
    if !profile.certificate_agent {
        let identity = profile
            .identity_file
            .as_deref()
            .ok_or("Choose the matching private key.")?;
        private_file(identity)?;
        let local = root.join("identity");
        std::os::unix::fs::symlink(identity, &local)
            .and_then(|_| std::os::unix::fs::symlink(certificate, local.with_extension("pub")))
            .map_err(|_| "Could not pair the SSH certificate with the key.")?;
        command.arg("-i").arg(local);
        option(command, "IdentityAgent=none");
    }
    // A plain public key must not authenticate after the certificate was refused.
    option(command, "PubkeyAcceptedAlgorithms=*-cert-*");
    Ok(())
}

pub fn public_key_only(command: &mut Command) {
    for setting in [
        "PreferredAuthentications=publickey",
        "PubkeyAuthentication=yes",
        "KbdInteractiveAuthentication=no",
        "PasswordAuthentication=no",
    ] {
        option(command, setting)
    }
}
