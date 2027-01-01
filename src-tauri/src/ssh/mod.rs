mod client;
pub mod credential;
pub mod dialog;
mod enterprise;
mod factors;
pub mod identity;
mod keys;
mod preflight;
pub mod prompts;
mod providers;
pub mod route;
pub mod terminal;
#[cfg(test)]
mod tests;

use crate::{
    profiles,
    storage::{Result, Storage},
};
use client::Master;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

struct Attempt {
    server: Uuid,
    cancel: Arc<AtomicBool>,
    connection: Option<Master>,
    draft: crate::remote::review::Draft,
    target: Option<Arc<crate::remote::sudo::Target>>,
    switching: Option<identity::Change>,
    shell: Option<terminal::Shell>,
}

#[derive(Default)]
pub struct Sessions(Mutex<HashMap<Uuid, Attempt>>, AtomicBool);

pub struct UpdatePermit<'a>(&'a AtomicBool);

impl Drop for UpdatePermit<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Sessions {
    // Reserve installation under the same lock that admits a new SSH login.
    pub fn reserve_update(&self) -> Result<UpdatePermit<'_>> {
        let sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        if !sessions.is_empty() {
            return Err("Disconnect from the server before installing an update.".into());
        }
        if self.1.swap(true, Ordering::AcqRel) {
            return Err("An update is already in progress.".into());
        }
        Ok(UpdatePermit(&self.1))
    }

    fn start(&self, server: Uuid, attempt: Uuid) -> Result<Arc<AtomicBool>> {
        let mut sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        if self.1.load(Ordering::Acquire) {
            return Err("Wait for the app update to finish.".into());
        }
        if sessions.contains_key(&attempt) {
            return Err("This connection is already open.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        sessions.insert(
            attempt,
            Attempt {
                server,
                cancel: cancel.clone(),
                connection: None,
                target: None,
                switching: None,
                shell: None,
                draft: Default::default(),
            },
        );
        Ok(cancel)
    }

    fn finish(&self, id: Uuid, master: Master, cancel: &Arc<AtomicBool>) -> Result<()> {
        let mut sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        let session = sessions.get_mut(&id).ok_or("Connection canceled.")?;
        if !Arc::ptr_eq(&session.cancel, cancel) {
            return Err("Connection replaced.".into());
        }
        session.target = Some(Arc::new(crate::remote::sudo::Target::Login(
            master.socket(),
        )));
        session.connection = Some(master);
        Ok(())
    }

    pub fn close(&self, id: Uuid) -> Result<()> {
        let mut sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        if let Some(session) = sessions.remove(&id) {
            session.cancel.store(true, Ordering::Release);
        }
        Ok(())
    }

    pub fn close_server(&self, id: Uuid) -> Result<()> {
        let mut sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        sessions.retain(|_, session| {
            if session.server != id {
                return true;
            }
            session.cancel.store(true, Ordering::Release);
            false
        });
        Ok(())
    }

    pub fn draft<T>(
        &self,
        attempt: Uuid,
        apply: impl FnOnce(&mut crate::remote::review::Draft) -> Result<T>,
    ) -> Result<T> {
        let mut sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        let item = sessions
            .get_mut(&attempt)
            .filter(|item| item.connection.is_some())
            .ok_or(client::NO_SESSION)?;
        apply(&mut item.draft)
    }

    pub fn server_id(&self, attempt: Uuid) -> Result<Uuid> {
        let sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        sessions
            .get(&attempt)
            .filter(|item| item.connection.is_some())
            .map(|item| item.server)
            .ok_or(client::NO_SESSION.into())
    }

    pub fn target(&self, attempt: Uuid) -> Result<Arc<crate::remote::sudo::Target>> {
        self.checked_target(attempt, false)
    }

    // Keep this Arc for the full operation. reserve_shell checks the reference
    // count under the same lock, including while the terminal is hidden.
    pub fn deployment_target(&self, attempt: Uuid) -> Result<Arc<crate::remote::sudo::Target>> {
        self.checked_target(attempt, true)
    }

    fn checked_target(
        &self,
        attempt: Uuid,
        require_closed_terminal: bool,
    ) -> Result<Arc<crate::remote::sudo::Target>> {
        let sessions = self.0.lock().map_err(|_| client::NO_SESSION)?;
        let item = sessions.get(&attempt).ok_or(client::NO_SESSION)?;
        if item.switching.is_some() {
            return Err("Wait for the user switch to finish.".into());
        }
        if require_closed_terminal && item.shell.is_some() {
            return Err(
                "Close the terminal before reviewing, deploying or confirming a run.".into(),
            );
        }
        item.target.clone().ok_or(client::NO_SESSION.into())
    }

    pub fn shutdown(&self) {
        if let Ok(mut sessions) = self.0.lock() {
            for session in sessions.values() {
                session.cancel.store(true, Ordering::Release);
            }
            sessions.clear();
        }
    }
}

#[tauri::command]
pub async fn connect(
    app: AppHandle,
    server_id: Option<Uuid>,
    attempt: Uuid,
    test_only: bool,
    draft: Option<route::TestProfile>,
) -> Result<Option<String>> {
    let store = app.state::<Storage>();
    let sessions = app.state::<Sessions>();
    let mut servers = profiles::read(&store)?;
    let (server_id, use_keychain) = match draft {
        Some(form) if test_only => form.prepare(&mut servers, server_id)?,
        Some(_) => return Err("Save the server before connecting.".into()),
        None => (server_id.ok_or("Select a saved server.")?, true),
    };
    let chain = route::resolve(&servers, server_id)?;
    let known_hosts: PathBuf = store.path("known_hosts");
    let cancel = sessions.start(server_id, attempt)?;
    let pending = cancel.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        route::login(&chain, &known_hosts, &pending, |index, prompts| {
            // Saved jump hosts keep their own credentials during a draft test.
            if !use_keychain && index + 1 == chain.len() {
                prompts.disable_keychain();
            }
        })
    })
    .await;
    let result = outcome
        .map_err(|_| "SSH login was interrupted.".to_string())
        .and_then(|result| result);
    if result.is_err() || test_only {
        sessions.close(attempt)?;
        return result.map(|_| None);
    }
    let connection = result?;
    let home = connection.home.clone();
    sessions.finish(attempt, connection, &cancel)?;
    Ok(Some(home))
}

#[tauri::command]
pub fn disconnect(sessions: State<'_, Sessions>, attempt: Uuid) -> Result<()> {
    sessions.close(attempt)
}
