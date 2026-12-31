use super::{client::option, keys, preflight};
use crate::{profiles::Profile, storage::Result};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

pub fn select_agent(command: &mut Command, profile: &Profile) -> Result<()> {
    let identities = keys::agent(command, profile)?;
    let Some(path) = &profile.identity_file else {
        option(command, "IdentityFile=none");
        return Ok(());
    };
    let missing = "Select the public key of an identity in this SSH agent.";
    let info = fs::metadata(path).map_err(|_| missing)?;
    if !info.is_file() || info.len() > 1_048_576 {
        return Err(missing.into());
    }
    let public = fs::read_to_string(path).map_err(|_| missing)?;
    let wanted = public.split_whitespace().nth(1).ok_or(missing)?;
    if !identities
        .lines()
        .any(|line| line.split_whitespace().nth(1) == Some(wanted))
    {
        return Err(missing.into());
    }
    command.arg("-i").arg(path);
    option(command, "IdentitiesOnly=yes");
    option(command, "CertificateFile=none");
    Ok(())
}

fn library(path: &str) -> Result<()> {
    let info = fs::metadata(path)
        .map_err(|_| "The selected provider is missing. Install it or select its library.")?;
    if !info.is_file()
        || info.permissions().mode() & 0o022 != 0
        || !(path.ends_with(".dylib") || path.ends_with(".so"))
    {
        return Err("Choose a trusted provider library that other users cannot change.".into());
    }
    Ok(())
}

pub fn security_key(command: &mut Command, profile: &Profile) -> Result<()> {
    keys::public_key_only(command);
    keys::selected_key(command, profile)?;
    let identity = profile
        .identity_file
        .as_deref()
        .ok_or("Select a FIDO2 key handle.")?;
    let (ok, details) =
        preflight::output(Command::new("/usr/bin/ssh-keygen").args(["-lf", identity]))?;
    if !ok || !details.contains("-SK)") {
        return Err("Select a FIDO2 security key handle. Connect the matching token.".into());
    }
    let (ok, keys) = preflight::output(Command::new("/usr/bin/ssh").args(["-Q", "key"]))?;
    if !ok || !keys.lines().any(|s| s.starts_with("sk-")) {
        return Err("This OpenSSH client lacks security key support.".into());
    }
    option(command, "PubkeyAcceptedAlgorithms=sk-*");
    if let Some(path) = &profile.provider_file {
        library(path)?;
        option(command, &format!("SecurityKeyProvider=\"{path}\""));
    }
    Ok(())
}

pub fn smart_card(command: &mut Command, profile: &Profile) -> Result<()> {
    let path = profile
        .provider_file
        .as_deref()
        .ok_or("Select the installed PKCS#11 provider.")?;
    library(path)?;
    keys::public_key_only(command);
    option(command, "IdentityAgent=none");
    option(command, "IdentityFile=none");
    option(command, &format!("PKCS11Provider=\"{path}\""));
    Ok(())
}
