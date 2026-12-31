use super::{branches::Branch, query, Request};
use crate::{ssh::Sessions, storage::Result};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub name: String,
    pub commit: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub root: String,
    pub origin: String,
    pub base: Pin,
    pub target: Branch,
    pub sources: Vec<Pin>,
    pub script: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    pub repository: String,
    pub checkout: String,
    pub current: Option<String>,
    pub head: String,
    pub script: String,
    pub script_id: String,
    pub lost: Vec<String>,
    pub staged: Vec<String>,
    pub unstaged: Vec<String>,
    pub untracked: Vec<String>,
    pub ignored: usize,
    pub changes: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Review {
    pub id: Uuid,
    pub selection: Selection,
    pub snapshot: Snapshot,
}

const EXPIRED: &str = "The selection changed. Review this folder again.";

#[derive(Default)]
pub struct Draft {
    folder: Option<String>,
    revision: Uuid,
    pending: Option<Box<Review>>,
}

impl Draft {
    fn invalidate_review(&mut self) {
        self.pending = None;
        self.revision = Uuid::new_v4();
    }

    pub fn terminal_folder(&mut self) -> Option<String> {
        self.invalidate_review();
        self.folder.clone()
    }

    pub fn reset(&mut self) -> Result<Uuid> {
        *self = Self {
            revision: Uuid::new_v4(),
            ..Default::default()
        };
        Ok(self.revision)
    }

    pub fn select(&mut self, revision: Uuid, root: String) -> Result<()> {
        if self.revision != revision {
            return Err(EXPIRED.into());
        }
        self.folder = Some(root);
        Ok(())
    }

    pub fn check_folder(&self, folder: &str) -> Result<()> {
        if self.folder.as_deref() != Some(folder) {
            return Err(EXPIRED.into());
        }
        Ok(())
    }

    pub fn prepare(&mut self, folder: &str) -> Result<Uuid> {
        self.check_folder(folder)?;
        self.invalidate_review();
        Ok(self.revision)
    }

    pub fn stage(&mut self, review: &Review) -> Result<()> {
        if self.revision != review.id || self.folder.as_ref() != Some(&review.selection.root) {
            return Err(EXPIRED.into());
        }
        self.pending = Some(Box::new(review.clone()));
        Ok(())
    }

    pub fn take(&mut self, id: Uuid) -> Result<Box<Review>> {
        if self.revision != id {
            return Err(EXPIRED.into());
        }
        let review = self.pending.take().ok_or(EXPIRED)?;
        self.reset()?;
        Ok(review)
    }

    pub fn cancel(&mut self, id: Uuid) -> Result<()> {
        if self.revision == id {
            self.invalidate_review();
        }
        Ok(())
    }
}

#[tauri::command]
pub async fn review(
    storage: State<'_, crate::storage::Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    selection: Selection,
) -> Result<Review> {
    let _guard = sessions.deployment_target(attempt)?;
    let id = sessions.draft(attempt, |draft| draft.prepare(&selection.root))?;
    let snapshot: Snapshot = query(
        &sessions,
        attempt,
        Request::Review {
            selection: Box::new(selection.clone()),
        },
    )
    .await?;
    let review = Review {
        id,
        selection,
        snapshot,
    };
    let endpoint = super::history::Endpoint::current(&storage, &sessions, attempt)?;
    super::history::available(&storage, &endpoint, &review)?;
    sessions.draft(attempt, |draft| draft.stage(&review))?;
    Ok(review)
}

#[tauri::command]
pub fn cancel_review(sessions: State<'_, Sessions>, attempt: Uuid, id: Uuid) -> Result<()> {
    sessions.draft(attempt, |draft| draft.cancel(id))
}
