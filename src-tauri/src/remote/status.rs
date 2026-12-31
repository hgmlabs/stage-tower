use super::{
    deploy::Record,
    history::{self, Endpoint},
    query, Request,
};
use crate::{
    ssh::Sessions,
    storage::{Result, Storage},
};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    pub record: Option<Record>,
    pub locked: bool,
    pub active: Option<Uuid>,
    pub branch: Option<String>,
    pub head: String,
    pub dirty: bool,
}

pub fn request(record: &Record) -> Request {
    Request::Status {
        id: record.id,
        path: record.root.clone(),
        repository: record.repository.clone(),
    }
}

#[tauri::command]
pub async fn run_status(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    id: Uuid,
) -> Result<Inspection> {
    let endpoint = Endpoint::current(&storage, &sessions, attempt)?;
    let entry = history::find(&storage, &endpoint, id)?;
    let response: Inspection = query(&sessions, attempt, request(&entry.record)).await?;
    if let Some(record) = &response.record {
        record.check(&entry.record)?;
        history::update(&storage, record)?;
    }
    Ok(response)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub id: Uuid,
    pub head: String,
    pub branch: Option<String>,
    pub dirty: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acknowledged {
    pub id: Uuid,
}

#[tauri::command]
pub async fn acknowledge_run(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    confirmation: Confirmation,
) -> Result<()> {
    let _guard = sessions.deployment_target(attempt)?;
    let endpoint = Endpoint::current(&storage, &sessions, attempt)?;
    let entry = history::find(&storage, &endpoint, confirmation.id)?;
    if !entry.pending() {
        return Err("This run is already resolved.".into());
    }
    let reply: Acknowledged = query(
        &sessions,
        attempt,
        Request::Acknowledge {
            id: confirmation.id,
            path: entry.record.root,
            repository: entry.record.repository,
            head: confirmation.head,
            branch: confirmation.branch,
            dirty: confirmation.dirty,
        },
    )
    .await?;
    if reply.id != confirmation.id {
        return Err("Run ID mismatch.".into());
    }
    history::mark_inspected(&storage, confirmation.id)
}
