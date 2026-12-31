use super::{valid_host, Authentication, Profile, Server};
use crate::storage::{Result, Storage};
use std::path::Path;
use tauri::State;
use uuid::Uuid;

fn resolve_jump(input: &str, servers: &[Server]) -> Result<Uuid> {
    let (user, address) = input
        .rsplit_once('@')
        .map(|(u, a)| (Some(u), a))
        .unwrap_or((None, input));
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') || host.ends_with(']') => (
            host,
            Some(port.parse::<u16>().map_err(|_| "Invalid jump port.")?),
        ),
        _ => (address, None),
    };
    let host = host.trim_matches(['[', ']']);
    let mut choices = servers.iter().filter(|item| {
        let p = &item.profile;
        (p.host == host || p.alias.as_deref() == Some(host))
            && user.is_none_or(|value| value == p.username)
            && port.is_none_or(|value| value == p.port)
    });
    let id = choices
        .next()
        .ok_or("Save the jump server first. Then import this alias again.")?
        .id;
    if choices.next().is_some() {
        return Err("Several saved servers match a jump. Choose the hops manually.".into());
    }
    Ok(id)
}

pub fn parse(text: &str, alias: &str, servers: &[Server], home: &Path) -> Result<Profile> {
    if !valid_host(alias) || text.len() > 1_048_576 {
        return Err("Enter an exact host alias and select a small SSH configuration file.".into());
    }
    let mut selected = false;
    let mut found = false;
    let mut values = std::collections::HashMap::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let (key, rest) = line
            .split_once(|c: char| c.is_ascii_whitespace() || c == '=')
            .ok_or("Invalid SSH option.")?;
        let key = key.to_ascii_lowercase();
        let value = rest.trim().trim_start_matches('=').trim();
        if key == "host" {
            selected = value.split_whitespace().any(|name| name == alias);
            found |= selected;
            continue;
        }
        if key == "match" || key == "include" {
            return Err("Import a self-contained Host block without Match or Include.".into());
        }
        if !selected {
            continue;
        }
        if !matches!(
            key.as_str(),
            "hostname" | "port" | "user" | "identityfile" | "proxyjump" | "identitiesonly"
        ) {
            return Err("Unsupported SSH option. Import only the host, port, user, identity file and jump aliases.".into());
        }
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        if values.insert(key, value).is_some() {
            return Err("Use a single value per SSH option.".into());
        }
    }
    if !found {
        return Err("No matching Host alias in this file.".into());
    }
    let identity = values
        .get("identityfile")
        .map(|file| match file.strip_prefix("~/") {
            Some(relative) => home.join(relative).display().to_string(),
            None => (*file).to_string(),
        });
    if let Some(policy) = values.get("identitiesonly") {
        let supported = match policy.to_ascii_lowercase().as_str() {
            "yes" => identity.is_some(),
            "no" => identity.is_none(),
            _ => false,
        };
        if !supported {
            return Err(
                "Use IdentitiesOnly yes with one IdentityFile, or select a login method manually."
                    .into(),
            );
        }
    }
    let jumps = values
        .get("proxyjump")
        .filter(|value| **value != "none")
        .map(|value| {
            value
                .split(',')
                .map(|entry| resolve_jump(entry, servers))
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    let profile = Profile {
        name: alias.to_owned(),
        alias: Some(alias.to_owned()),
        host: values.get("hostname").copied().unwrap_or(alias).to_string(),
        port: values
            .get("port")
            .unwrap_or(&"22")
            .parse()
            .map_err(|_| "Invalid SSH port.")?,
        username: values
            .get("user")
            .ok_or("Include a User setting in the Host block.")?
            .to_string(),
        authentication: if identity.is_some() {
            Authentication::PrivateKey
        } else {
            Authentication::Automatic
        },
        identity_file: identity,
        agent_socket: None,
        certificate_file: None,
        certificate_agent: false,
        timeout: 60,
        provider_file: None,
        factors: Vec::new(),
        jump_hosts: jumps,
    };
    profile.validate()?;
    Ok(profile)
}

#[tauri::command]
pub fn import_alias(storage: State<'_, Storage>, alias: String) -> Result<Option<Profile>> {
    let Some(path) = rfd::FileDialog::new()
        .set_title("Choose the SSH config file")
        .pick_file()
    else {
        return Ok(None);
    };
    let meta = path.metadata().map_err(|_| "Cannot read SSH settings.")?;
    if !meta.is_file() || meta.len() > 1_048_576 {
        return Err("Select a configuration file under 1 MB.".into());
    }
    let text = std::fs::read_to_string(path).map_err(|_| "Cannot read the SSH configuration.")?;
    let home = std::env::home_dir().ok_or("Cannot locate the user directory.")?;
    parse(&text, &alias, &super::read(&storage)?, &home).map(Some)
}
