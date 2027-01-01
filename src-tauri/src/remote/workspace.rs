use crate::{
    remote::history::Endpoint,
    ssh::Sessions,
    storage::{Result, Storage},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use tauri::State;
use uuid::Uuid;

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    last_folder: Option<String>,
    #[serde(default)]
    repositories: BTreeMap<String, RepositoryDefaults>,
}

fn filename(endpoint: &Endpoint) -> Result<String> {
    let identity = serde_json::to_vec(endpoint).map_err(|_| "Cannot identify the workspace.")?;
    Ok(format!("workspace-{:x}.json", Sha256::digest(identity)))
}

fn validate_root(path: &str) -> Result<()> {
    if !path.starts_with('/') || path.len() > 16384 || path.contains(char::is_control) {
        return Err("Invalid repository path.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn last_folder(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
) -> Result<Option<String>> {
    let endpoint = Endpoint::current(&storage, &sessions, attempt)?;
    let prefs: Preferences = storage.read(&filename(&endpoint)?)?;
    if let Some(path) = &prefs.last_folder {
        validate_root(path)?;
    }
    Ok(prefs.last_folder)
}

#[tauri::command]
pub fn remember_folder(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    path: String,
) -> Result<()> {
    validate_root(&path)?;
    let endpoint = Endpoint::current(&storage, &sessions, attempt)?;
    storage.change(&filename(&endpoint)?, |prefs: &mut Preferences| {
        prefs.last_folder = Some(path);
        Ok(())
    })
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RepositoryDefaults {
    pub target: String,
    pub script: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    Target(String),
    Script(String),
}

pub fn repository_defaults(
    storage: &Storage,
    endpoint: &Endpoint,
    path: &str,
) -> Result<RepositoryDefaults> {
    let mut prefs: Preferences = storage.read(&filename(endpoint)?)?;
    Ok(prefs.repositories.remove(path).unwrap_or_default())
}

fn save_choice(storage: &Storage, endpoint: &Endpoint, path: String, choice: Choice) -> Result<()> {
    validate_root(&path)?;
    storage.change(&filename(endpoint)?, |prefs: &mut Preferences| {
        let defaults = prefs.repositories.entry(path).or_default();
        match choice {
            Choice::Target(name) if name.len() <= 16384 && !name.contains(char::is_control) => {
                defaults.target = name
            }
            Choice::Script(path) => {
                if !path.is_empty() {
                    validate_root(&path)?;
                }
                defaults.script = path;
            }
            _ => return Err("Invalid target branch name.".into()),
        }
        Ok(())
    })
}

#[tauri::command]
pub fn remember_choice(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    path: String,
    choice: Choice,
) -> Result<()> {
    let endpoint = Endpoint::current(&storage, &sessions, attempt)?;
    save_choice(&storage, &endpoint, path, choice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t04_workspace_choices_survive_restart_and_stay_scoped() {
        let temp = tempfile::tempdir().unwrap();
        let store = Storage::open(temp.path().to_owned()).unwrap();
        let endpoint: Endpoint = serde_json::from_value(serde_json::json!({
            "server": Uuid::new_v4(), "host": "localhost", "username": "lab",
            "port": 2222, "route": "test"
        }))
        .unwrap();
        let root = "/srv/shop";
        save_choice(
            &store,
            &endpoint,
            root.into(),
            Choice::Target("release".into()),
        )
        .unwrap();
        save_choice(
            &store,
            &endpoint,
            root.into(),
            Choice::Script("/ops/update shop".into()),
        )
        .unwrap();
        assert!(save_choice(
            &store,
            &endpoint,
            root.into(),
            Choice::Script("relative".into())
        )
        .is_err());
        let restarted = Storage::open(temp.path().to_owned()).unwrap();
        let read = |account, path| repository_defaults(&restarted, account, path).unwrap();
        assert_eq!(read(&endpoint, root).target, "release");
        assert_eq!(read(&endpoint, root).script, "/ops/update shop");
        assert_eq!(read(&endpoint, "/other/shop").target, "");
        let mut switched = endpoint.clone();
        switched.run_as = Some("ops".into());
        assert_eq!(read(&switched, root).script, "");
        let mut other = endpoint.clone();
        other.server = Uuid::new_v4();
        assert_eq!(read(&other, root).target, "");
        save_choice(
            &store,
            &endpoint,
            root.into(),
            Choice::Script(String::new()),
        )
        .unwrap();
        assert_eq!(read(&endpoint, root).script, "");
        assert_eq!(read(&endpoint, root).target, "release");
    }
}
