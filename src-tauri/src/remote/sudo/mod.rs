mod auth;
pub(super) use auth::authorize;

use super::{transport, Request};
use crate::{
    ssh::{credential::Secret, dialog::Limits},
    storage::Result,
};
use parking_lot::Mutex;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Child,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const ACCOUNT: &str = include_str!("../../../remote/account.py");
const CLOSED: &str = "The sudo session ended. Return to the SSH user and switch again.";

pub enum Target {
    Login(PathBuf),
    Switched(Account),
}

impl Target {
    pub fn user(&self) -> Option<&str> {
        match self {
            Self::Login(_) => None,
            Self::Switched(account) => Some(&account.identity.user),
        }
    }

    pub fn execute<T: DeserializeOwned>(
        &self,
        request: &Request,
        timeout: Duration,
        event: impl FnMut(Value) -> Result<()>,
    ) -> Result<T> {
        match self {
            Self::Login(socket) => transport::execute(socket, request, timeout, event),
            Self::Switched(account) => account.execute(request, timeout, event),
        }
    }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Channel {
    _process: Process,
    input: mpsc::SyncSender<Vec<u8>>,
    frames: mpsc::Receiver<Result<Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    user: String,
    home: String,
}

pub struct Account {
    identity: Identity,
    channel: Mutex<Option<Channel>>,
}

impl Account {
    pub fn open(
        socket: &Path,
        name: &str,
        limits: &Limits,
        prompt: impl FnOnce(&str) -> Result<Secret>,
    ) -> Result<Self> {
        if !auth::valid_name(name) {
            return Err("Enter only a valid server username.".into());
        }
        let mut process = Process(transport::channel(socket)?);
        let (mut input, output) = auth::authorize(&mut process.0, name, limits, prompt)?;
        let (sender, frames) = mpsc::sync_channel(16);
        let (requests, queue) = mpsc::sync_channel::<Vec<u8>>(1);
        thread::spawn(move || transport::read_output(output, sender));
        thread::spawn(move || {
            let source = transport::SOURCE;
            let size = source.len() + 1 + ACCOUNT.len();
            if write!(input, "{size}\n{source}\n{ACCOUNT}").is_err() {
                return;
            }
            for request in queue {
                if input.write_all(&request).is_err() {
                    return;
                }
            }
        });
        let identity: Identity = transport::receive(&frames, limits.deadline, |_| {
            Err("Unexpected event during user switch.".into())
        })?
        .result()?;
        if identity.user != name
            || !identity.home.starts_with('/')
            || identity.home.len() > 4096
            || identity.home.contains(char::is_control)
        {
            return Err("The server did not confirm the selected account and home folder.".into());
        }
        Ok(Self {
            identity,
            channel: Mutex::new(Some(Channel {
                _process: process,
                input: requests,
                frames,
            })),
        })
    }

    pub fn home(&self) -> &str {
        &self.identity.home
    }

    fn execute<T: DeserializeOwned>(
        &self,
        request: &Request,
        timeout: Duration,
        event: impl FnMut(Value) -> Result<()>,
    ) -> Result<T> {
        let mut data = serde_json::to_vec(request).map_err(|_| "Invalid server request.")?;
        if data.len() as u64 > transport::LIMIT {
            return Err("The review is too large.".into());
        }
        data.push(b'\n');
        let deadline = Instant::now() + timeout;
        // Serialize navigation on the single user channel. Never queue an operator's confirmation.
        let mut slot = match request {
            Request::Browse { .. }
            | Request::Resolve { .. }
            | Request::Branches { .. }
            | Request::Inspect { .. }
            | Request::Review { .. } => self.channel.try_lock_until(deadline),
            _ => self.channel.try_lock(),
        }
        .ok_or("Wait for the current server operation to finish.")?;
        if Instant::now() >= deadline {
            return Err("Server operation timed out.".into());
        }
        // A timeout or a malformed frame disposes of the whole stream. Never replay under another user.
        let channel = slot.take().ok_or(CLOSED)?;
        channel.input.try_send(data).map_err(|_| CLOSED)?;
        let reply = transport::receive(&channel.frames, deadline, event)?;
        *slot = Some(channel);
        reply.result()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn account_names_are_data_only() {
        for name in ["deployer", "www-data", "ops_1", "web.user", "_service"] {
            assert!(super::auth::valid_name(name));
        }
        for name in [
            "",
            "-i",
            "#0",
            "../user",
            "guest\n",
            "a|b",
            "a b",
            "user;id",
            "$(id)",
            &"x".repeat(65),
        ] {
            assert!(!super::auth::valid_name(name));
        }
    }
}
