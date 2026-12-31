use super::{sudo, transport};
use crate::{
    ssh::{credential::Secret, dialog::Limits},
    storage::Result,
};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout},
    sync::{atomic::Ordering, mpsc},
    thread,
    time::{Duration, Instant},
};

const PROGRAM: &str = include_str!("../../remote/terminal.py");
const LOST: &str = "Cannot open the remote shell. Check the connection and active account.";

pub struct Request {
    pub socket: PathBuf,
    pub switched: Option<String>,
    pub folder: Option<String>,
}

pub struct Channel(Child);

impl Drop for Channel {
    fn drop(&mut self) {
        // Stop only this multiplexed channel. The login master remains available.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub type Pipes = (ChildStdin, ChildStdout);

fn start(
    mut input: ChildStdin,
    mut output: BufReader<ChildStdout>,
    options: String,
) -> Result<Pipes> {
    writeln!(input, "{}\n{PROGRAM}{options}", PROGRAM.len()).map_err(|_| LOST)?;
    let mut notice = Vec::new();
    (&mut output)
        .take(64)
        .read_until(b'\n', &mut notice)
        .map_err(|_| LOST)?;
    match notice.as_slice() {
        b"TOWER_PTY_READY\n" if output.buffer().is_empty() => Ok((input, output.into_inner())),
        b"NO_SHELL\n" => Err(
            "This account has no interactive login shell. Switch to a user with shell access."
                .into(),
        ),
        b"NO_FOLDER\n" => Err("The current folder is unavailable. Choose another folder.".into()),
        _ => Err(LOST.into()),
    }
}

impl Request {
    pub fn open(
        self,
        login: &str,
        limits: &Limits,
        prompt: impl FnOnce(&str) -> Result<Secret>,
    ) -> Result<(Channel, Pipes)> {
        let mut channel = Channel(transport::channel(&self.socket)?);
        let child = &mut channel.0;
        let (input, output) = match &self.switched {
            Some(name) => sudo::authorize(child, name, limits, prompt)?,
            None => (
                child.stdin.take().ok_or(LOST)?,
                BufReader::new(child.stdout.take().ok_or(LOST)?),
            ),
        };
        let user = self.switched.as_deref().unwrap_or(login);
        let options = json!({"user": user, "folder": self.folder}).to_string();
        let (send, receive) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let _ = send.send(start(input, output, options));
        });
        while Instant::now() < limits.deadline {
            if limits.cancel.load(Ordering::Acquire) {
                return Err("Terminal closed.".into());
            }
            match receive.recv_timeout(Duration::from_millis(50)) {
                Ok(pipes) => return Ok((channel, pipes?)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(LOST.into()),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
            }
        }
        Err("Opening the remote terminal timed out.".into())
    }
}
