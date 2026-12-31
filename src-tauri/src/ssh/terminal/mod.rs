mod native;
use super::{client::NO_SESSION, dialog, identity, Sessions};
use crate::{
    profiles,
    remote::terminal::{Channel, Request},
    storage::{Result, Storage},
};
use native::Bounds;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{State, WebviewWindow};
use uuid::Uuid;

pub(super) struct Shell {
    id: Uuid,
    cancel: Arc<AtomicBool>,
    channel: Option<Channel>,
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if self.channel.is_some() {
            native::remove(self.id);
        }
    }
}

impl Sessions {
    pub(in crate::ssh) fn reserve_shell(
        &self,
        attempt: Uuid,
        id: Uuid,
    ) -> Result<(Request, Arc<AtomicBool>)> {
        let mut sessions = self.0.lock().map_err(|_| NO_SESSION)?;
        let item = sessions.get_mut(&attempt).ok_or(NO_SESSION)?;
        let target = item.target.as_ref().ok_or(NO_SESSION)?;
        if item.switching.is_some() || item.shell.is_some() || Arc::strong_count(target) != 1 {
            return Err("Wait for the current server operation to finish.".into());
        }
        let request = Request {
            socket: item.connection.as_ref().ok_or(NO_SESSION)?.socket(),
            switched: target.user().map(str::to_owned),
            folder: item.draft.terminal_folder(),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        item.shell = Some(Shell {
            id,
            cancel: cancel.clone(),
            channel: None,
        });
        Ok((request, cancel))
    }

    pub(in crate::ssh) fn release_shell(&self, attempt: Uuid, id: Uuid) -> Result<()> {
        let mut sessions = self.0.lock().map_err(|_| NO_SESSION)?;
        let Some(item) = sessions.get_mut(&attempt) else {
            return Ok(());
        };
        if item.shell.as_ref().is_some_and(|s| s.id == id) {
            item.shell = None;
        }
        Ok(())
    }
}

#[tauri::command]
pub async fn open_terminal(
    window: WebviewWindow,
    storage: State<'_, Storage>,
    sessions: State<'_, Sessions>,
    attempt: Uuid,
    id: Uuid,
    bounds: Bounds,
) -> Result<()> {
    bounds.validate()?;
    let server = sessions.server_id(attempt)?;
    let profile = profiles::read(&storage)?
        .into_iter()
        .find(|s| s.id == server)
        .ok_or(NO_SESSION)?
        .profile;
    let (request, cancel) = sessions.reserve_shell(attempt, id)?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let limits = dialog::Limits {
            deadline: Instant::now() + Duration::from_secs(profile.timeout.into()),
            cancel: &cancel,
        };
        let (channel, pipes) = request.open(&profile.username, &limits, |user| {
            let title = format!("Open terminal on {}", profile.host);
            identity::sudo_password(&title, &profile, user, &limits)
        })?;
        native::attach(window, attempt, id, bounds, channel, pipes, cancel)
    })
    .await
    .unwrap_or_else(|_| Err("Opening the terminal was interrupted.".into()));
    if result.is_err() {
        sessions.release_shell(attempt, id)?;
    }
    result
}

#[tauri::command]
pub fn resize_terminal(id: Uuid, bounds: Option<Bounds>) -> Result<()> {
    if let Some(frame) = bounds {
        frame.validate()?;
    }
    native::resize(id, bounds);
    Ok(())
}

#[tauri::command]
pub fn close_terminal(sessions: State<'_, Sessions>, attempt: Uuid, id: Uuid) -> Result<()> {
    sessions.release_shell(attempt, id)
}
