pub mod alias;
pub mod projects;
use crate::storage::{Result, Storage};
use projects::Catalog;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use tauri::State;
use uuid::Uuid;

const FILE: &str = "servers.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Authentication {
    Automatic,
    Password,
    PrivateKey,
    Agent,
    Certificate,
    KeyboardInteractive,
    Multiple,
    SecurityKey,
    SmartCard,
    Gssapi,
    HostBased,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Factor {
    Key { file: String },
    Password,
    Challenge,
}

impl Factor {
    pub fn method(&self) -> &'static str {
        match self {
            Self::Key { .. } => "publickey",
            Self::Password => "password",
            Self::Challenge => "keyboard-interactive",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub authentication: Authentication,
    #[serde(default = "default_timeout")]
    pub timeout: u16,
    #[serde(default)]
    pub identity_file: Option<String>,
    #[serde(default)]
    pub certificate_file: Option<String>,
    #[serde(default)]
    pub certificate_agent: bool,
    #[serde(default)]
    pub agent_socket: Option<String>,
    #[serde(default)]
    pub provider_file: Option<String>,
    #[serde(default)]
    pub factors: Vec<Factor>,
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub jump_hosts: Vec<Uuid>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Server {
    pub id: Uuid,
    pub project_id: Uuid,
    pub tags: Vec<String>,
    pub profile: Profile,
}

fn default_timeout() -> u16 {
    60
}

pub fn valid_host(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let dns = host.strip_suffix('.').unwrap_or(host);
    dns.len() <= 253
        && !dns.chars().all(|c| c == '.' || c.is_ascii_digit())
        && dns.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
}

impl Profile {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.name.contains(char::is_control)
        {
            return Err("Enter a server name of up to 128 bytes.".into());
        }
        if self.jump_hosts.len() > 8 || self.alias.as_ref().is_some_and(|alias| !valid_host(alias))
        {
            return Err("Check the alias and choose at most eight jump hosts.".into());
        }
        if !valid_host(&self.host) {
            return Err("Enter a host name or an IPv4 or IPv6 address.".into());
        }
        if !(5..=300).contains(&self.timeout) {
            return Err("Choose a connection timeout from 5 to 300 seconds.".into());
        }
        for path in [
            &self.identity_file,
            &self.certificate_file,
            &self.agent_socket,
            &self.provider_file,
        ]
        .into_iter()
        .flatten()
        {
            if !path.starts_with('/')
                || path.len() > 1024
                || path.contains(char::is_control)
                || path.contains(['%', '$', '"', '\\'])
            {
                return Err("Select a valid absolute SSH file path.".into());
            }
        }
        if self.authentication == Authentication::Certificate && self.certificate_file.is_none() {
            return Err("Select a user certificate.".into());
        }
        if (self.authentication == Authentication::PrivateKey
            || self.authentication == Authentication::Certificate && !self.certificate_agent)
            && self.identity_file.is_none()
        {
            return Err("Select a private key file.".into());
        }
        if self.authentication == Authentication::SmartCard && self.provider_file.is_none() {
            return Err("Select the installed PKCS#11 provider.".into());
        }
        if self.authentication == Authentication::SecurityKey && self.identity_file.is_none() {
            return Err("Select the FIDO2 key handle.".into());
        }
        if self.authentication == Authentication::Multiple {
            if !(2..=6).contains(&self.factors.len()) {
                return Err(
                    "Select two to six factors in the order required by the server.".into(),
                );
            }
            for (index, factor) in self.factors.iter().enumerate() {
                if self.factors[..index].contains(factor) {
                    return Err("Choose a different key or method for each factor.".into());
                }
                if let Factor::Key { file } = factor {
                    if !file.starts_with('/')
                        || file.len() > 1024
                        || file.contains(char::is_control)
                        || file.contains(['%', '$'])
                    {
                        return Err("Choose a valid key file for each key factor.".into());
                    }
                }
            }
        }
        if self.port == 0 {
            return Err("Enter a port from 1 to 65535.".into());
        }
        if self.username.is_empty()
            || self.username.len() > 128
            || self.username.starts_with('-')
            || !self
                .username
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-@+".contains(&c))
        {
            return Err("Enter a valid SSH username.".into());
        }
        Ok(())
    }
}

fn validate(servers: &[Server]) -> Result<()> {
    let mut identities = std::collections::HashSet::new();
    for server in servers {
        server.profile.validate()?;
        projects::validate_tags(&server.tags)?;
        if !server.profile.jump_hosts.is_empty() {
            crate::ssh::route::resolve(servers, server.id)?;
        }
        if !identities.insert(server.id) {
            return Err("Duplicate server identifier in settings.".into());
        }
    }
    Ok(())
}

pub fn read(storage: &Storage) -> Result<Vec<Server>> {
    Ok(Catalog::load(storage)?.servers)
}

#[cfg(test)]
pub(crate) fn add(storage: &Storage, profile: Profile) -> Result<Server> {
    let id = match Catalog::load(storage)?.projects.first() {
        Some(project) => project.id,
        None => Catalog::create(storage, "SSH lab".into())?.id,
    };
    add_to(storage, id, profile, Vec::new())
}

fn add_to(
    storage: &Storage,
    project_id: Uuid,
    profile: Profile,
    tags: Vec<String>,
) -> Result<Server> {
    profile.validate()?;
    Catalog::change(storage, |catalog| {
        let server = Server {
            id: Uuid::new_v4(),
            project_id,
            tags,
            profile,
        };
        catalog.servers.push(server.clone());
        Ok(server)
    })
}

#[tauri::command]
pub fn list_servers(storage: State<'_, Storage>) -> Result<Catalog> {
    Catalog::load(&storage)
}

#[tauri::command]
pub fn add_server(
    storage: State<'_, Storage>,
    project_id: Uuid,
    profile: Profile,
    tags: Vec<String>,
) -> Result<Server> {
    add_to(&storage, project_id, profile, tags)
}

#[cfg(test)]
pub(crate) fn edit(storage: &Storage, id: Uuid, profile: Profile) -> Result<Server> {
    let current = read(storage)?
        .into_iter()
        .find(|server| server.id == id)
        .ok_or("Server no longer exists.")?;
    update(storage, id, profile, current.project_id, current.tags)
}

pub(crate) fn update(
    storage: &Storage,
    id: Uuid,
    profile: Profile,
    project_id: Uuid,
    tags: Vec<String>,
) -> Result<Server> {
    use crate::ssh::credential::Credential;
    profile.validate()?;
    Catalog::change(storage, |catalog| {
        let items = &mut catalog.servers;
        let saved = items
            .iter_mut()
            .find(|server| server.id == id)
            .ok_or("Server no longer exists.")?;
        let prior = saved.clone();
        saved.profile = profile;
        saved.project_id = project_id;
        saved.tags = tags;
        let changed = saved.clone();
        catalog.validate()?;
        if Credential::for_server(&prior) != Credential::for_server(&changed) {
            crate::ssh::credential::forget(&prior)?;
        }
        Ok(changed)
    })
}

pub(crate) fn remove(storage: &Storage, id: Uuid) -> Result<()> {
    Catalog::change(storage, |catalog| {
        let items = &mut catalog.servers;
        let index = items
            .iter()
            .position(|server| server.id == id)
            .ok_or("Server no longer exists.")?;
        if items
            .iter()
            .any(|server| server.profile.jump_hosts.contains(&id))
        {
            return Err("Remove this server from the saved jump routes first.".into());
        }
        crate::ssh::credential::forget(&items[index])?;
        items.remove(index);
        Ok(())
    })
}

#[tauri::command]
pub fn edit_server(
    sessions: State<'_, crate::ssh::Sessions>,
    storage: State<'_, Storage>,
    id: Uuid,
    profile: Profile,
    project_id: Uuid,
    tags: Vec<String>,
) -> Result<Server> {
    sessions.close_server(id)?;
    update(&storage, id, profile, project_id, tags)
}

#[tauri::command]
pub fn remove_server(
    sessions: State<'_, crate::ssh::Sessions>,
    storage: State<'_, Storage>,
    id: Uuid,
) -> Result<()> {
    sessions.close_server(id)?;
    remove(&storage, id)
}

#[tauri::command]
pub fn forget_credential(storage: State<'_, Storage>, id: Uuid) -> Result<()> {
    let server = read(&storage)?
        .into_iter()
        .find(|item| item.id == id)
        .ok_or("Select a saved server.")?;
    crate::ssh::credential::forget(&server)
}

#[cfg(test)]
mod tests;

#[tauri::command]
pub fn select_identity_file() -> Result<Option<String>> {
    rfd::FileDialog::new()
        .set_title("Select an SSH file")
        .pick_file()
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|_| "Choose a file with a readable path.".to_owned())
        })
        .transpose()
}
