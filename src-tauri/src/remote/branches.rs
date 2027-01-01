use super::{query, Request};
use crate::{
    profiles,
    ssh::Sessions,
    storage::{Result, Storage},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use tauri::State;
use uuid::Uuid;

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Branch {
    pub name: String,
    pub local: Option<String>,
    pub remote: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub root: String,
    pub origin: String,
    pub current: Option<String>,
    pub head: String,
    pub primary: Option<String>,
    #[serde(default)]
    pub saved: Option<String>,
    #[serde(skip_deserializing)]
    pub defaults: super::workspace::RepositoryDefaults,
    pub branches: Vec<Branch>,
}

#[tauri::command]
pub async fn branches(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    path: String,
) -> Result<Listing> {
    let revision = sessions.draft(attempt, super::review::Draft::reset)?;
    let mut listing: Listing =
        query(&sessions, attempt, Request::Branches { path: path.clone() }).await?;
    if listing.root != path {
        return Err("The selected repository has changed.".into());
    }
    let id = sessions.server_id(attempt)?;
    listing.saved = preference(&storage, id, &path, sessions.target(attempt)?.user())?;
    let endpoint = super::history::Endpoint::current(&storage, &sessions, attempt)?;
    listing.defaults = super::workspace::repository_defaults(&storage, &endpoint, &path)?;
    sessions.draft(attempt, |draft| draft.select(revision, path))?;
    Ok(listing)
}

const FILE: &str = "bases.json";
type Choices = BTreeMap<String, String>;

fn key(storage: &Storage, id: Uuid, path: &str, run_as: Option<&str>) -> Result<String> {
    let server = profiles::read(storage)?
        .into_iter()
        .find(|item| item.id == id)
        .ok_or("Choose a saved server.")?;
    let profile = server.profile;
    if !path.starts_with('/') || path.len() > 16384 || path.contains(char::is_control) {
        return Err("Invalid repository path.".into());
    }
    let mut identity = format!(
        "{}@{}:{}\0{:?}\0{}",
        profile.username, profile.host, profile.port, profile.jump_hosts, path
    );
    if let Some(user) = run_as {
        identity.push('\0');
        identity.push_str(user);
    }
    Ok(format!("{id}/{:x}", Sha256::digest(identity)))
}

fn preference(
    storage: &Storage,
    id: Uuid,
    path: &str,
    run_as: Option<&str>,
) -> Result<Option<String>> {
    let choices: Choices = storage.read(FILE)?;
    Ok(choices.get(&key(storage, id, path, run_as)?).cloned())
}

fn set_base(
    storage: &Storage,
    id: Uuid,
    path: &str,
    run_as: Option<&str>,
    base: Option<String>,
) -> Result<()> {
    if !matches!(base.as_deref(), None | Some("main" | "master" | "trunk")) {
        return Err("Choose main, master or trunk.".into());
    }
    let name = key(storage, id, path, run_as)?;
    storage.change(FILE, |choices: &mut Choices| {
        choices.remove(&name);
        if let Some(branch) = base {
            choices.insert(name, branch);
        }
        Ok(())
    })
}

#[tauri::command]
pub fn save_base(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    path: String,
    base: Option<String>,
) -> Result<()> {
    set_base(
        &storage,
        sessions.server_id(attempt)?,
        &path,
        sessions.target(attempt)?.user(),
        base,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn t04_private_choice_uses_server_and_full_path() {
        let temp = tempfile::tempdir().unwrap();
        let store = Storage::open(temp.path().to_path_buf()).unwrap();
        let profile=serde_json::from_str(r#"{"host":"127.0.0.1","name":"Lab","username":"lab","port":2222,"authentication":"password"}"#).unwrap();
        let a = profiles::add(&store, profile).unwrap();
        let b = profiles::add(&store, a.profile.clone()).unwrap();
        set_base(&store, a.id, "/a/site", None, Some("master".into())).unwrap();
        let reopened = Storage::open(temp.path().to_path_buf()).unwrap();
        assert_eq!(
            preference(&reopened, a.id, "/a/site", None)
                .unwrap()
                .as_deref(),
            Some("master")
        );
        assert!(preference(&reopened, a.id, "/a/site", Some("ops"))
            .unwrap()
            .is_none());
        set_base(
            &reopened,
            a.id,
            "/a/site",
            Some("ops"),
            Some("trunk".into()),
        )
        .unwrap();
        assert_eq!(
            preference(&reopened, a.id, "/a/site", Some("ops"))
                .unwrap()
                .as_deref(),
            Some("trunk")
        );
        assert_eq!(
            preference(&reopened, a.id, "/a/site", None)
                .unwrap()
                .as_deref(),
            Some("master")
        );
        assert!(preference(&reopened, b.id, "/a/site", None)
            .unwrap()
            .is_none());
        assert!(preference(&reopened, a.id, "/b/site", None)
            .unwrap()
            .is_none());
        assert!(set_base(&store, a.id, "/a/site", None, Some("feature/a".into())).is_err());
        set_base(&store, a.id, "/a/site", None, None).unwrap();
        assert!(preference(&reopened, a.id, "/a/site", None)
            .unwrap()
            .is_none());
    }
}
