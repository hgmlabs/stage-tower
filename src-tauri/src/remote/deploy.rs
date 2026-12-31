use super::{
    history::{self, Endpoint},
    progress::{Progress, Stream},
    review::{Pin, Review},
    Request,
};
use crate::{
    ssh::Sessions,
    storage::{Result, Storage},
};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::State;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Running,
    Succeeded,
    Failed,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Pending,
    Starting,
    Running,
    Skipped,
    Failed,
    Succeeded,
    Violation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    name: String,
    at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    branch: String,
    commit: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Merge {
    name: String,
    branch: String,
    commit: String,
    before: String,
    after: Option<String>,
    outcome: String,
    conflicts: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Record {
    pub id: Uuid,
    pub repository: String,
    approval: String,
    pub root: String,
    pub base: Pin,
    pub target: String,
    pub sources: Vec<Pin>,
    pub old: Option<String>,
    head_before: String,
    git_commit: Option<String>,
    final_commit: Option<String>,
    current: Option<String>,
    checkout: Option<Position>,
    backup: Option<String>,
    merges: Vec<Merge>,
    steps: Vec<Step>,
    started_at: u64,
    finished_at: Option<u64>,
    pub outcome: Outcome,
    phase: String,
    reason: Option<String>,
    manual: bool,
    git: Stage,
    script: Stage,
    script_started_at: Option<u64>,
    script_ended_at: Option<u64>,
    exit_code: Option<i32>,
}

impl Record {
    pub fn pending(review: &Review, started_at: u64) -> Self {
        let selection = &review.selection;
        Self {
            id: review.id,
            repository: review.snapshot.repository.clone(),
            approval: String::new(),
            root: selection.root.clone(),
            base: selection.base.clone(),
            target: selection.target.name.clone(),
            sources: selection.sources.clone(),
            old: selection.target.local.clone(),
            head_before: review.snapshot.head.clone(),
            git_commit: None,
            final_commit: None,
            current: None,
            checkout: None,
            backup: None,
            merges: Vec::new(),
            steps: Vec::new(),
            started_at,
            finished_at: None,
            outcome: Outcome::Unknown,
            phase: "submitted".to_string(),
            reason: None,
            manual: false,
            git: Stage::Pending,
            script: Stage::Pending,
            script_started_at: None,
            script_ended_at: None,
            exit_code: None,
        }
    }

    pub fn validate(&self, review: &Review) -> Result<()> {
        self.check(&Self::pending(review, 0))
    }

    pub fn check(&self, expected: &Self) -> Result<()> {
        let matches = self.id == expected.id
            && self.repository == expected.repository
            && self.root == expected.root
            && self.base == expected.base
            && self.target == expected.target
            && self.old == expected.old
            && self.sources == expected.sources
            && self.head_before == expected.head_before
            && (expected.approval.is_empty() || self.approval == expected.approval);
        if !matches {
            return Err("Server record differs from the confirmed run. Inspect the run ID.".into());
        }
        if matches!(self.outcome, Outcome::Succeeded)
            && (!matches!(self.git, Stage::Succeeded)
                || !matches!(self.script, Stage::Succeeded)
                || self.exit_code != Some(0)
                || self.current.as_ref() != Some(&self.target)
                || self.git_commit.is_none()
                || self.git_commit != self.final_commit
                || self.merges.len() != self.sources.len()
                || self.finished_at.is_none())
        {
            return Err(
                "Incomplete final record. Inspect the server before starting a new run.".into(),
            );
        }
        Ok(())
    }
}

#[tauri::command]
pub async fn deploy(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    id: Uuid,
    progress: tauri::ipc::Channel<Progress>,
) -> Result<Record> {
    let target = sessions.deployment_target(attempt)?;
    let review = sessions.draft(attempt, |draft| draft.take(id))?;
    let endpoint = Endpoint::current(&storage, &sessions, attempt)?;
    history::begin(&storage, endpoint, &review)?;
    let result: Result<Record> = tauri::async_runtime::spawn_blocking(move || {
        let mut events = Stream::new(id, review.selection.sources.len());
        let record: Record = target.execute(
            &Request::Deploy {
                review: review.clone(),
            },
            Duration::from_secs(1200),
            |value| {
                let event = events.next(value)?;
                // The server record remains authoritative if the view closes.
                let _ = progress.send(event);
                Ok(())
            },
        )?;
        record.validate(&review)?;
        Ok(record)
    })
    .await
    .map_err(|_| "Deployment interrupted. Check the run ID.")?;
    let record = result?;
    history::update(&storage, &record)?;
    Ok(record)
}
