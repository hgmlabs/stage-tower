use crate::storage::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub id: Uuid,
    pub sequence: u32,
    pub kind: String,
    pub text: String,
    pub position: Option<usize>,
}

pub struct Stream {
    id: Uuid,
    sequence: u32,
    sources: usize,
}

impl Stream {
    pub fn new(id: Uuid, sources: usize) -> Self {
        Self {
            id,
            sequence: 0,
            sources,
        }
    }

    pub fn next(&mut self, value: Value) -> Result<Progress> {
        let invalid = "Invalid deployment progress. Check the server record.";
        let mut item: Progress = serde_json::from_value(value).map_err(|_| invalid)?;
        if item.id != self.id
            || item.sequence != self.sequence + 1
            || item.sequence as usize > self.sources * 3 + 100
            || item
                .position
                .is_some_and(|index| index == 0 || index > self.sources)
        {
            return Err(invalid.into());
        }
        match item.kind.as_str() {
            "step"
                if matches!(
                    item.text.as_str(),
                    "preflight"
                        | "validated"
                        | "protect"
                        | "isolate"
                        | "cleanup"
                        | "clean"
                        | "checkout"
                        | "verifiedCheckout"
                        | "merge"
                        | "merging"
                        | "included"
                        | "merged"
                        | "gitComplete"
                        | "scriptStarting"
                        | "scriptRunning"
                        | "scriptExited"
                        | "complete"
                ) => {}
            "output" => {
                let lower = item.text.to_ascii_lowercase();
                if item.text.len() > 120
                    || !item
                        .text
                        .bytes()
                        .all(|c| c.is_ascii_alphabetic() || matches!(c, b' ' | b'.' | b'!'))
                    || [
                        "password",
                        "passphrase",
                        "secret",
                        "private",
                        "token",
                        "credential",
                        "authorization",
                        "bearer",
                        "pin ",
                    ]
                    .iter()
                    .any(|part| lower.contains(part))
                {
                    item.text = "Some output was hidden for privacy.".into();
                }
            }
            _ => return Err(invalid.into()),
        }
        self.sequence = item.sequence;
        Ok(item)
    }
}
