use super::{query, Request};
use crate::{ssh::Sessions, storage::Result};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Remote,
    Local,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub root: String,
    pub name: String,
    pub side: Side,
    pub tip: String,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum View {
    Commits { offset: u32 },
    Files { commit: String },
    Patch { commit: String, file: u32 },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Commit {
    id: String,
    author: String,
    date: String,
    subject: String,
    files: u32,
    additions: u64,
    deletions: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    status: String,
    path: String,
    previous: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Inspection {
    Commits {
        items: Vec<Commit>,
        more: bool,
    },
    Files {
        items: Vec<Change>,
        parents: Vec<String>,
    },
    Patch {
        text: String,
        binary: bool,
    },
}

#[tauri::command]
pub async fn inspect_branch(
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    reference: Reference,
    view: View,
) -> Result<Inspection> {
    let root = reference.root.clone();
    sessions.draft(attempt, |draft| draft.check_folder(&root))?;
    let result = query(&sessions, attempt, Request::Inspect { reference, view }).await?;
    sessions.draft(attempt, |draft| draft.check_folder(&root))?;
    Ok(result)
}
