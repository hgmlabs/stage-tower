use super::{
    credential::{Credential, Secret},
    dialog,
};
use crate::{
    profiles::{Authentication, Server},
    storage::Result,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    time::Duration,
};

pub const SOCKET: &str = "DEPLOY_TOWER_ASKPASS";
const PROMPT_ERROR: &str = "SSH could not open the authentication dialog.";

#[derive(Deserialize, Serialize)]
pub struct Prompt {
    pub text: String,
    pub kind: String,
}

pub enum Action {
    Reject,
    Answer(String),
    Secret(Secret, bool),
}

#[cfg(test)]
type TestResponder = Box<dyn FnMut(&Prompt) -> Action + Send>;

pub struct Conversation {
    listener: UnixListener,
    account: String,
    method: Authentication,
    credential: Option<Credential>,
    pending: Option<Secret>,
    attempts: usize,
    #[cfg(test)]
    pub test: Option<TestResponder>,
    #[cfg(test)]
    pub denied: bool,
}

impl Conversation {
    pub fn bind(path: &Path, server: &Server) -> Result<Self> {
        let listener = UnixListener::bind(path).map_err(|_| PROMPT_ERROR)?;
        listener.set_nonblocking(true).map_err(|_| PROMPT_ERROR)?;
        let profile = &server.profile;
        let account = format!(
            "{}@{} · port {}",
            profile.username, profile.host, profile.port
        );
        Ok(Self {
            listener,
            account,
            method: profile.authentication.clone(),
            credential: Credential::for_server(server),
            pending: None,
            attempts: 0,
            #[cfg(test)]
            test: None,
            #[cfg(test)]
            denied: false,
        })
    }

    pub(super) fn disable_keychain(&mut self) {
        self.credential = None;
    }

    pub fn complete(&mut self) -> Result<()> {
        if let (Some(key), Some(value)) = (&self.credential, self.pending.take()) {
            key.save(&value)?;
        }
        Ok(())
    }

    fn load(&self) -> Result<Option<Secret>> {
        #[cfg(test)]
        if self.denied {
            return Err("Keychain access denied. Enter the credential manually.".into());
        }
        match &self.credential {
            Some(key) => key.read(),
            None => Ok(None),
        }
    }

    fn decide(&mut self, mut prompt: Prompt, limits: &dialog::Limits) -> Action {
        if let Some(message) = trust_message(&prompt) {
            #[cfg(test)]
            if let Some(decide) = self.test.as_mut() {
                return decide(&prompt);
            }
            let title = format!("Verify {}", self.account);
            if dialog::trust(&title, &message, limits) {
                return Action::Answer("yes".into());
            }
            return Action::Reject;
        }
        if prompt.text.is_empty()
            || !prompt.kind.is_empty()
            || prompt.text.starts_with("The authenticity of host ")
        {
            return Action::Reject;
        }
        let password = self.method == Authentication::Password
            && prompt.text.trim_end().ends_with("password:");
        let passphrase = matches!(
            self.method,
            Authentication::PrivateKey | Authentication::Certificate
        ) && prompt.text.starts_with("Enter passphrase for key ");
        let can_remember = (password || passphrase) && self.credential.is_some();
        self.attempts += 1;
        self.pending = None;
        if can_remember && self.attempts == 1 {
            match self.load() {
                Ok(Some(secret)) => return Action::Secret(secret, false),
                Err(message) => prompt.text = message,
                Ok(None) => {}
            }
        }
        if passphrase && self.attempts > 1 {
            prompt.text = "Passphrase rejected. Enter the key passphrase again.".into()
        }
        if password && self.attempts > 1 {
            prompt.text = "Password rejected. Enter the password again.".into()
        }
        #[cfg(test)]
        if let Some(decide) = self.test.as_mut() {
            return decide(&prompt);
        }
        let message: String = prompt
            .text
            .chars()
            .filter(|c| !c.is_control())
            .take(600)
            .collect();
        dialog::secret(
            &format!("Sign in to {}", self.account),
            &message,
            can_remember,
            limits,
        )
    }

    pub fn poll(&mut self, child: u32, limits: &dialog::Limits) -> Result<()> {
        let stream = match self.listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(_) => return Err(PROMPT_ERROR.into()),
        };
        if !dialog::from_child(&stream, child) {
            // OpenSSH terminates the touch notifier as soon as signing finishes.
            // Drop stale or foreign sockets without reading or answering them.
            // Only the authenticated SSH child can complete the login.
            return Ok(());
        }
        let accepted = self
            .handle(stream, limits)
            .map_err(|_| PROMPT_ERROR.to_owned())?;
        if !accepted && self.attempts > 0 {
            return Err("Authentication canceled.".into());
        }
        Ok(())
    }

    fn handle(&mut self, mut stream: UnixStream, limits: &dialog::Limits) -> std::io::Result<bool> {
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut line = String::new();
        BufReader::new((&stream).take(16384)).read_line(&mut line)?;
        if !line.ends_with('\n') {
            // The verified helper may have exited while writing its notification.
            return Ok(true);
        }
        let prompt: Prompt = serde_json::from_str(&line)?;
        if prompt.kind == "none" && prompt.text.to_lowercase().contains("presence") {
            self.attempts += 1;
            #[cfg(test)]
            if let Some(decide) = self.test.as_mut() {
                return Ok(!matches!(decide(&prompt), Action::Reject));
            }
            return Ok(dialog::touch(&self.account, &stream, limits));
        }
        let (response, remember) = match self.decide(prompt, limits) {
            Action::Reject => return Ok(false),
            Action::Answer(value) => (Secret::new(value.into_bytes()), false),
            Action::Secret(bytes, remember) => (bytes, remember),
        };
        if response.len() >= 1024 || response.iter().any(|c| matches!(c, 0 | 10 | 13)) {
            return Ok(false);
        }
        stream.write_all(&response)?;
        stream.write_all(b"\n")?;
        if remember {
            self.pending = Some(response)
        }
        Ok(true)
    }
}

pub(super) fn trust_message(prompt: &Prompt) -> Option<String> {
    if !prompt.text.starts_with("The authenticity of host ") {
        return None;
    }
    let fingerprint = regex::Regex::new("SHA256:[A-Za-z0-9+/]{43}")
        .ok()?
        .find(&prompt.text)?;
    Some(format!("{}\n\nCompare this fingerprint with the server administrator’s copy. Trust this host only if they match.",fingerprint.as_str()))
}
