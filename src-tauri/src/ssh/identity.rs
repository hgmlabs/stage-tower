use super::{client::NO_SESSION, dialog, prompts::Action, Sessions};
use crate::{
    profiles,
    remote::sudo::{Account, Target},
    storage::{Result, Storage},
};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::State;
use uuid::Uuid;

pub(super) struct Change(Arc<AtomicBool>);

impl Drop for Change {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub attempt: Uuid,
    pub home: String,
    pub run_as: Option<String>,
}

impl Sessions {
    pub(super) fn begin_change(&self, id: Uuid) -> Result<(PathBuf, Arc<AtomicBool>)> {
        let mut sessions = self.0.lock().map_err(|_| NO_SESSION)?;
        let session = sessions.get_mut(&id).ok_or(NO_SESSION)?;
        let target = session.target.as_ref().ok_or(NO_SESSION)?;
        if session.switching.is_some() || session.shell.is_some() || Arc::strong_count(target) != 1
        {
            return Err("Wait for the current server operation to finish.".into());
        }
        let socket = session.connection.as_ref().ok_or(NO_SESSION)?.socket();
        let cancel = Arc::new(AtomicBool::new(false));
        session.switching = Some(Change(cancel.clone()));
        Ok((socket, cancel))
    }

    pub(super) fn finish_change(
        &self,
        id: Uuid,
        cancel: &Arc<AtomicBool>,
        result: Result<Option<Account>>,
    ) -> Result<Workspace> {
        let mut sessions = self.0.lock().map_err(|_| NO_SESSION)?;
        let session = sessions.get_mut(&id).ok_or(NO_SESSION)?;
        let change = session.switching.as_ref().ok_or(NO_SESSION)?;
        if !Arc::ptr_eq(cancel, &change.0) {
            return Err(NO_SESSION.into());
        }
        let canceled = cancel.load(Ordering::Acquire);
        session.switching = None;
        if canceled {
            return Err("User switch canceled.".into());
        }
        let master = session.connection.as_ref().ok_or(NO_SESSION)?;
        let (home, target) = match result? {
            Some(account) => (account.home().to_owned(), Target::Switched(account)),
            None => (master.home.clone(), Target::Login(master.socket())),
        };
        // A new ID invalidates every stale folder response, review and pending UI action.
        let workspace = Workspace {
            attempt: Uuid::new_v4(),
            home,
            run_as: target.user().map(str::to_owned),
        };
        session.target = Some(Arc::new(target));
        session.draft = Default::default();
        let item = sessions.remove(&id).ok_or(NO_SESSION)?;
        sessions.insert(workspace.attempt, item);
        Ok(workspace)
    }
}

#[tauri::command]
pub fn cancel_switch(sessions: State<'_, Sessions>, attempt: Uuid) -> Result<()> {
    let sessions = sessions.0.lock().map_err(|_| NO_SESSION)?;
    if let Some(change) = sessions.get(&attempt).and_then(|s| s.switching.as_ref()) {
        change.0.store(true, Ordering::Release);
    }
    Ok(())
}

pub(super) fn sudo_password(
    title: &str,
    profile: &profiles::Profile,
    user: &str,
    limits: &dialog::Limits,
) -> Result<super::credential::Secret> {
    let message = format!(
        "SSH login · {}@{} · port {}\nEnter the sudo password for {user}. It will not be saved.",
        profile.username, profile.host, profile.port
    );
    match dialog::secret(title, &message, false, limits) {
        Action::Secret(secret, false) => Ok(secret),
        _ => Err("Authorization canceled.".into()),
    }
}

#[tauri::command]
pub async fn switch_user(
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    username: Option<String>,
) -> Result<Workspace> {
    let id = sessions.server_id(attempt)?;
    let server = profiles::read(&storage)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or(NO_SESSION)?;
    let profile = server.profile;
    let selected = username.filter(|name| name != &profile.username);
    let (socket, cancel) = sessions.begin_change(attempt)?;
    let Some(name) = selected else {
        return sessions.finish_change(attempt, &cancel, Ok(None));
    };
    let pending = cancel.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let deadline = Instant::now() + Duration::from_secs(profile.timeout.into());
        let limits = dialog::Limits {
            deadline,
            cancel: &pending,
        };
        Account::open(&socket, &name, &limits, |user| {
            let title = format!("Switch to {name} on {}", profile.host);
            sudo_password(&title, &profile, user, &limits)
        })
        .map(Some)
    })
    .await
    .unwrap_or_else(|_| Err("User switch was interrupted.".into()));
    sessions.finish_change(attempt, &cancel, result)
}
