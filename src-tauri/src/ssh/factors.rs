use super::{
    client::{classify, option},
    keys,
};
use crate::{
    profiles::{Authentication, Factor, Profile},
    storage::Result,
};
use std::{
    io::{BufRead, BufReader, Read},
    process::{ChildStderr, Command},
    sync::mpsc::Receiver,
    thread::{self, JoinHandle},
    time::Duration,
};
use zeroize::Zeroizing;

pub fn configure(command: &mut Command, profile: &Profile) -> Result<()> {
    let mut methods = Vec::new();
    for factor in &profile.factors {
        if !methods.contains(&factor.method()) {
            methods.push(factor.method())
        }
        if let Factor::Key { file } = factor {
            keys::private_file(file)?;
            command.arg("-i").arg(file);
        }
    }
    if profile.authentication == Authentication::KeyboardInteractive {
        methods = vec!["keyboard-interactive"];
    }
    option(
        command,
        &format!("PreferredAuthentications={}", methods.join(",")),
    );
    option(command, "IdentityAgent=none");
    option(command, "IdentitiesOnly=yes");
    option(command, "CertificateFile=none");
    option(command, "KbdInteractiveAuthentication=yes");
    if !methods.contains(&"publickey") {
        option(command, "PubkeyAuthentication=no")
    }
    if !methods.contains(&"password") {
        option(command, "PasswordAuthentication=no")
    }
    Ok(())
}

fn observed(line: &str) -> Option<(&str, bool)> {
    let text = line.trim_end();
    if let Some(factor) = text
        .strip_prefix("Authenticated using \"")
        .and_then(|s| s.strip_suffix("\" with partial success."))
    {
        return Some((factor, false));
    }
    if text.starts_with("Authenticated to ") {
        let (_, end) = text.rsplit_once(" using \"")?;
        return Some((end.strip_suffix("\".")?, true));
    }
    None
}

pub struct Report {
    result: JoinHandle<&'static str>,
    order: Receiver<Vec<String>>,
}

impl Report {
    // Keep a bounded, in-memory diagnostic prefix. Only fixed errors and the accepted
    // method names leave this worker. Never persist OpenSSH debug messages.
    pub fn watch(errors: ChildStderr, card: bool) -> Self {
        let (tx, order) = std::sync::mpsc::sync_channel(1);
        let result = thread::spawn(move || {
            let mut reader = BufReader::new(errors);
            let mut bytes = Zeroizing::new(Vec::new());
            let mut steps = Vec::new();
            while bytes.len() < 65536 {
                let start = bytes.len();
                if !matches!(
                    (&mut reader)
                        .take(65536 - start as u64)
                        .read_until(b'\n', &mut bytes),
                    Ok(1..)
                ) {
                    break;
                }
                let line = String::from_utf8_lossy(&bytes[start..]);
                if let Some((method, done)) = observed(&line) {
                    steps.push(method.to_string());
                    if done {
                        let _ = tx.try_send(steps.clone());
                    }
                }
            }
            let _ = std::io::copy(&mut reader, &mut std::io::sink());
            let error = String::from_utf8_lossy(&bytes);
            if card && error.contains("Permission denied") && !error.contains("Offering public key")
            {
                return "No key from the smart card provider. Insert the token and check the provider.";
            }
            classify(&error)
        });
        Self { result, order }
    }

    pub fn error(self) -> String {
        self.result
            .join()
            .unwrap_or("SSH connection failed.")
            .into()
    }

    pub fn verify(&self, profile: &Profile) -> Result<()> {
        if profile.authentication != Authentication::Multiple {
            return Ok(());
        }
        let expected = profile
            .factors
            .iter()
            .map(Factor::method)
            .collect::<Vec<_>>();
        let observed = self
            .order
            .recv_timeout(Duration::from_millis(500))
            .unwrap_or_default();
        if observed != expected {
            return Err(
                "SSH did not confirm all required factors in order. Check the server policy."
                    .into(),
            );
        }
        Ok(())
    }
}
