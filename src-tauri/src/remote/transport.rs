use crate::storage::Result;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

// Both the program and request travel on stdin. The remote command is a constant.
const BOOT: &str =
    "python3 -I -c 'import sys; f=sys.stdin.buffer; exec(f.read(int(f.readline())))'";
pub const SOURCE: &str = concat!(
    include_str!("../../remote/foundation.py"),
    "\n",
    include_str!("../../remote/branches.py"),
    "\n",
    include_str!("../../remote/inspect.py"),
    "\n",
    include_str!("../../remote/inventory.py"),
    "\n",
    include_str!("../../remote/review.py"),
    "\n",
    include_str!("../../remote/records.py"),
    "\n",
    include_str!("../../remote/preflight.py"),
    "\n",
    include_str!("../../remote/protection.py"),
    "\n",
    include_str!("../../remote/checkout.py"),
    "\n",
    include_str!("../../remote/merge.py"),
    "\n",
    include_str!("../../remote/scripts.py"),
    "\n",
    include_str!("../../remote/progress.py"),
    "\n",
    include_str!("../../remote/status.py"),
    "\n",
    include_str!("../../remote/entry.py")
);
pub(super) const LIMIT: u64 = 4 * 1024 * 1024;
const LOST: &str = "SSH connection lost. Reconnect to this server.";
const NO_REPLY: &str = "Invalid server reply. Check Python 3.10 or later and the SSH account.";

pub(super) fn read_output(output: impl Read, sender: mpsc::SyncSender<Result<Value>>) {
    let mut reader = BufReader::new(output);
    loop {
        let mut line = Vec::new();
        match (&mut reader).take(LIMIT + 1).read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(n) if n as u64 <= LIMIT && line.last() == Some(&b'\n') => {}
            _ => {
                let _ = sender.send(Err(NO_REPLY.into()));
                break;
            }
        }
        let frame = serde_json::from_slice(&line).map_err(|_| NO_REPLY.to_owned());
        if sender.send(frame).is_err() {
            break;
        }
    }
}

// Only a well-formed server error permits reuse of a switched user's channel.
// Protocol and transport failures must close the channel before any later request.
pub(super) enum Reply<T> {
    Value(T),
    Rejected(String),
}

impl<T> Reply<T> {
    pub(super) fn result(self) -> Result<T> {
        match self {
            Self::Value(value) => Ok(value),
            Self::Rejected(message) => Err(message),
        }
    }
}

pub(super) fn receive<T: DeserializeOwned>(
    frames: &mpsc::Receiver<Result<Value>>,
    deadline: Instant,
    mut event: impl FnMut(Value) -> Result<()>,
) -> Result<Reply<T>> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("Server operation timed out.".into());
        }
        let packet = match frames.recv_timeout(left) {
            Ok(frame) => frame?,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err("Server operation timed out.".into())
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(LOST.into()),
        };
        if packet.as_object().is_none_or(|fields| fields.len() != 1) {
            return Err(NO_REPLY.into());
        }
        if let Some(error) = packet.get("error").and_then(Value::as_str) {
            if error.is_empty() || error.len() > 1024 || error.contains(char::is_control) {
                return Err(NO_REPLY.into());
            }
            return Ok(Reply::Rejected(error.to_string()));
        }
        if let Some(item) = packet.get("event") {
            event(item.clone())?;
            continue;
        }
        let value = serde_json::from_value(packet.get("value").cloned().ok_or(NO_REPLY)?)
            .map_err(|_| NO_REPLY.to_owned())?;
        return Ok(Reply::Value(value));
    }
}

pub(super) fn channel(socket: &Path) -> Result<Child> {
    if !socket.exists() {
        return Err(LOST.into());
    }
    // Refuse a fresh direct login if the master exited during this request.
    Command::new("/usr/bin/ssh")
        .args(["-F", "/dev/null", "-T", "-S"])
        .arg(socket)
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ProxyCommand=false",
            "-o",
            "ForwardAgent=no",
            "-o",
            "StrictHostKeyChecking=yes",
            "--",
            "localhost",
            BOOT,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| LOST.to_owned())
}

pub fn execute<T: DeserializeOwned>(
    socket: &Path,
    request: &impl Serialize,
    timeout: Duration,
    event: impl FnMut(Value) -> Result<()>,
) -> Result<T> {
    let data = serde_json::to_vec(request).map_err(|_| "Invalid server request.")?;
    if data.len() as u64 > LIMIT {
        return Err("The review is too large.".into());
    }
    let mut child = channel(socket)?;
    let mut input = child.stdin.take().ok_or(LOST)?;
    let output = child.stdout.take().ok_or(LOST)?;
    let deadline = Instant::now() + timeout;
    let (sender, receiver) = mpsc::sync_channel(16);
    thread::spawn(move || read_output(output, sender));
    let writer = thread::spawn(move || -> std::io::Result<()> {
        writeln!(input, "{}", SOURCE.len())?;
        input.write_all(SOURCE.as_bytes())?;
        input.write_all(&data)
    });
    let reply = receive(&receiver, deadline, event)
        .and_then(Reply::result)
        .and_then(|value| {
            match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Err(mpsc::RecvTimeoutError::Disconnected) => Ok(value),
                Err(mpsc::RecvTimeoutError::Timeout) => Err("Server operation timed out.".into()),
                Ok(_) => Err(NO_REPLY.into()),
            }
        });
    if reply.is_err() || Instant::now() >= deadline {
        let _ = child.kill();
    }
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    if Instant::now() >= deadline {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| LOST)?;
    let wrote = matches!(writer.join(), Ok(Ok(())));
    if status.code() == Some(255) || !wrote {
        return Err(LOST.into());
    }
    if status.code() == Some(127) {
        return Err("The server needs Python 3.10 or later.".into());
    }
    reply
}
