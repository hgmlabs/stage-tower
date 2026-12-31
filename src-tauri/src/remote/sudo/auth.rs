use crate::{
    ssh::{credential::Secret, dialog::Limits},
    storage::Result,
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout},
    sync::{atomic::Ordering, mpsc},
    thread,
    time::{Duration, Instant},
};

const LAUNCHER: &str = include_str!("../../../remote/sudo.py");
const DENIED: &str =
    "Cannot switch user. Check the server’s sudo permissions and Python installation.";
const REJECTED: &str = "The sudo password was rejected. Check the password and try again.";

pub fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 64
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

enum Notice {
    Password(String),
    Ready(BufReader<ChildStdout>),
    Refused(&'static str),
}

fn notices(output: ChildStdout, sender: mpsc::SyncSender<Notice>) {
    let mut reader = BufReader::new(output);
    for _ in 0..64 {
        let mut bytes = Vec::new();
        if !matches!(
            (&mut reader).take(4097).read_until(b'\n', &mut bytes),
            Ok(1..=4096)
        ) {
            return;
        }
        let line = String::from_utf8_lossy(&bytes);
        let message = line.trim_end_matches(['\r', '\n']);
        let notice = match message {
            "TOWER_AUTHORIZED" => {
                let _ = sender.send(Notice::Ready(reader));
                return;
            }
            "TOWER_NO_ACCOUNT" => Notice::Refused("This user does not exist on the server."),
            "TOWER_NO_SUDO" => Notice::Refused("This server needs sudo at /usr/bin/sudo."),
            text if text.contains("must have a tty") || text.contains("a terminal is required") =>
                Notice::Refused("The server requires a terminal for sudo. Ask the administrator about noninteractive access."),
            text if text.contains("incorrect password") => Notice::Refused(REJECTED),
            text if text.starts_with("TOWER_PASSWORD:") => {
                let account = &text["TOWER_PASSWORD:".len()..];
                if !valid_name(account) { return; }
                Notice::Password(account.to_owned())
            }
            _ => continue,
        };
        if sender.send(notice).is_err() {
            return;
        }
    }
}

fn answer(input: &mut ChildStdin, password: Secret) -> Result<()> {
    if password.is_empty() || password.iter().any(|b| matches!(b, 0 | b'\r' | b'\n')) {
        return Err("Enter a single-line sudo password.".into());
    }
    input
        .write_all(&password)
        .and_then(|_| input.write_all(b"\n"))
        .map_err(|_| DENIED.into())
}

pub fn authorize(
    child: &mut Child,
    target: &str,
    limits: &Limits,
    prompt: impl FnOnce(&str) -> Result<Secret>,
) -> Result<(ChildStdin, BufReader<ChildStdout>)> {
    let mut input = child.stdin.take().ok_or(DENIED)?;
    let output = child.stdout.take().ok_or(DENIED)?;
    let (sender, receiver) = mpsc::sync_channel(2);
    thread::spawn(move || notices(output, sender));
    writeln!(input, "{}\n{LAUNCHER}{target}", LAUNCHER.len()).map_err(|_| DENIED)?;
    let mut prompt = Some(prompt);
    while Instant::now() < limits.deadline {
        if limits.cancel.load(Ordering::Acquire) {
            return Err("User switch canceled.".into());
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Notice::Ready(output)) => return Ok((input, output)),
            Ok(Notice::Password(user)) => {
                let password = prompt.take().ok_or(REJECTED)?(&user)?;
                if limits.cancel.load(Ordering::Acquire) || Instant::now() >= limits.deadline {
                    return Err("User switch canceled.".into());
                }
                answer(&mut input, password)?;
            }
            Ok(Notice::Refused(reason)) => return Err(reason.into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(DENIED.into()),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
        }
    }
    Err("User switch timed out. Check noninteractive sudo access on the server.".into())
}
