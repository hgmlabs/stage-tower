use super::{
    deploy::{Outcome, Record},
    review::Review,
};
use crate::{
    profiles,
    ssh::{route, Sessions},
    storage::{Result, Storage},
};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;
use uuid::Uuid;

const FILE: &str = "runs.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Endpoint {
    pub server: Uuid,
    host: String,
    username: String,
    port: u16,
    route: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_as: Option<String>,
}

impl Endpoint {
    pub fn current(store: &Storage, sessions: &Sessions, attempt: Uuid) -> Result<Self> {
        let mut endpoint = Self::get(store, sessions.server_id(attempt)?)?;
        endpoint.run_as = sessions.target(attempt)?.user().map(str::to_owned);
        Ok(endpoint)
    }

    pub fn get(store: &Storage, server: Uuid) -> Result<Self> {
        let chain = route::resolve(&profiles::read(store)?, server)?;
        let profile = &chain.last().ok_or("Connect to a saved server.")?.profile;
        Ok(Self {
            server,
            host: profile.host.clone(),
            username: profile.username.clone(),
            port: profile.port,
            route: route::pin(&chain),
            run_as: None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub endpoint: Endpoint,
    pub created_at: u64,
    pub record: Record,
    pub inspected_at: Option<u64>,
}

impl Entry {
    pub fn pending(&self) -> bool {
        self.inspected_at.is_none()
            && matches!(self.record.outcome, Outcome::Unknown | Outcome::Running)
    }
}

pub fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Check the Mac clock.")?
        .as_millis() as u64)
}

pub fn entries(store: &Storage) -> Result<Vec<Entry>> {
    store.read(FILE)
}

pub fn find(store: &Storage, endpoint: &Endpoint, id: Uuid) -> Result<Entry> {
    entries(store)?
        .into_iter()
        .find(|entry| entry.record.id == id && &entry.endpoint == endpoint)
        .ok_or("Connect to the same server and switch to the user who started this run.".into())
}

fn guard(entries: &[Entry], endpoint: &Endpoint, review: &Review) -> Result<()> {
    if entries.iter().any(|entry| {
        entry.record.id == review.id
            // Switching users cannot dismiss an unresolved operation in the same Git directory.
            || (entry.endpoint.route == endpoint.route
                && entry.record.repository == review.snapshot.repository
                && entry.pending())
    }) {
        return Err("Check the unresolved run in History before you start a new review.".into());
    }
    Ok(())
}

pub fn available(store: &Storage, endpoint: &Endpoint, review: &Review) -> Result<()> {
    guard(&entries(store)?, endpoint, review)
}

pub fn begin(store: &Storage, endpoint: Endpoint, review: &Review) -> Result<()> {
    store.change(FILE, |entries: &mut Vec<Entry>| {
        guard(entries, &endpoint, review)?;
        let created_at = now()?;
        entries.insert(
            0,
            Entry {
                endpoint,
                record: Record::pending(review, created_at),
                created_at,
                inspected_at: None,
            },
        );
        Ok(())
    })
}

pub fn update(store: &Storage, record: &Record) -> Result<()> {
    store.change(FILE, |entries: &mut Vec<Entry>| {
        let entry = entries
            .iter_mut()
            .find(|entry| entry.record.id == record.id)
            .ok_or("Cannot find this run.")?;
        record.check(&entry.record)?;
        if entry.pending() || matches!(record.outcome, Outcome::Succeeded | Outcome::Failed) {
            entry.record = record.clone();
        }
        Ok(())
    })
}

#[tauri::command]
pub fn unresolved_runs(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
) -> Result<Vec<Entry>> {
    let endpoint = Endpoint::current(&storage, &sessions, attempt)?;
    Ok(entries(&storage)?
        .into_iter()
        .filter(|entry| entry.endpoint == endpoint && entry.pending())
        .collect())
}

#[tauri::command]
pub fn list_runs(storage: State<'_, Storage>) -> Result<Vec<Entry>> {
    entries(&storage)
}

pub fn mark_inspected(store: &Storage, id: Uuid) -> Result<()> {
    store.change(FILE, |entries: &mut Vec<Entry>| {
        let entry = entries
            .iter_mut()
            .find(|entry| entry.record.id == id)
            .ok_or("Run no longer exists.")?;
        if entry.pending() {
            entry.inspected_at = Some(now()?);
            entry.record.outcome = Outcome::Unknown;
        }
        Ok(())
    })
}
