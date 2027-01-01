pub mod branches;
pub mod deploy;
pub mod history;
pub mod inspect;
pub mod progress;
pub mod review;
pub mod status;
pub(crate) mod sudo;
pub(crate) mod terminal;
pub(crate) mod transport;
pub mod workspace;
use crate::{ssh::Sessions, storage::Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
#[cfg(test)]
use std::path::Path;
use std::time::Duration;
use tauri::State;
use uuid::Uuid;

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub(crate) enum Request {
    Browse {
        path: String,
    },
    Resolve {
        path: String,
    },
    Branches {
        path: String,
    },
    Inspect {
        reference: inspect::Reference,
        view: inspect::View,
    },
    Review {
        selection: Box<review::Selection>,
    },
    Deploy {
        review: Box<review::Review>,
    },
    Acknowledge {
        id: Uuid,
        path: String,
        repository: String,
        head: String,
        branch: Option<String>,
        dirty: bool,
    },
    Status {
        id: Uuid,
        path: String,
        repository: String,
    },
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Directory {
    pub(crate) path: String,
    pub(crate) entries: Vec<FolderEntry>,
}

#[derive(Serialize, Deserialize, Debug)]
pub(crate) struct FolderEntry {
    pub name: String,
    pub repository: Option<RepositoryKind>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RepositoryKind {
    Checkout,
    Bare,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Repository {
    pub(crate) selected: String,
    pub(crate) root: String,
}

#[cfg(test)]
pub(crate) fn call<T: DeserializeOwned>(socket: &Path, request: Request) -> Result<T> {
    transport::execute(socket, &request, Duration::from_secs(100), |_| {
        Err("Unexpected server event.".into())
    })
}

async fn query<T: DeserializeOwned + Send + 'static>(
    sessions: &Sessions,
    attempt: Uuid,
    request: Request,
) -> Result<T> {
    let target = sessions.target(attempt)?;
    let reply = tauri::async_runtime::spawn_blocking(move || {
        target.execute(&request, Duration::from_secs(100), |_| {
            Err("Unexpected server event.".into())
        })
    })
    .await
    .map_err(|_| "Remote request interrupted.")??;
    sessions.target(attempt)?;
    Ok(reply)
}

#[tauri::command]
pub async fn browse(
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    path: String,
) -> Result<Directory> {
    sessions.draft(attempt, review::Draft::reset)?;
    query(&sessions, attempt, Request::Browse { path }).await
}

#[tauri::command]
pub async fn resolve_folder(
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    path: String,
) -> Result<Repository> {
    sessions.draft(attempt, review::Draft::reset)?;
    query(&sessions, attempt, Request::Resolve { path }).await
}
