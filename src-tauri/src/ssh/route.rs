use super::{
    client::{option, Master},
    credential::Credential,
    prompts::Conversation,
};
use crate::{
    profiles::{Profile, Server},
    storage::Result,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{path::Path, process::Command, sync::atomic::AtomicBool};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TestProfile {
    pub project_id: Uuid,
    pub profile: Profile,
}

impl TestProfile {
    pub(super) fn prepare(
        self,
        servers: &mut Vec<Server>,
        server_id: Option<Uuid>,
    ) -> Result<(Uuid, bool)> {
        self.profile.validate()?;
        if let Some(id) = server_id {
            let saved = servers
                .iter_mut()
                .find(|server| server.id == id)
                .ok_or("Server no longer exists.")?;
            let previous = Credential::for_server(saved);
            saved.profile = self.profile;
            return Ok((id, previous == Credential::for_server(saved)));
        }
        let id = Uuid::new_v4();
        servers.push(Server {
            id,
            project_id: self.project_id,
            tags: Vec::new(),
            profile: self.profile,
        });
        Ok((id, false))
    }
}

pub fn resolve(servers: &[Server], id: Uuid) -> Result<Vec<Server>> {
    let find = |id| {
        servers
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or("Select a saved server.")
    };
    let target = find(id)?;
    let mut chain = Vec::new();
    for jump in &target.profile.jump_hosts {
        let server = find(*jump)?;
        if *jump == id
            || !server.profile.jump_hosts.is_empty()
            || chain.iter().any(|s: &Server| s.id == *jump)
        {
            return Err(
                "List each jump once. Choose direct profiles for the individual hops.".into(),
            );
        }
        chain.push(server);
    }
    chain.push(target);
    Ok(chain)
}

pub fn pin(chain: &[Server]) -> String {
    let mut binding = Sha256::new();
    for server in chain {
        binding.update(server.profile.host.as_bytes());
        binding.update([0]);
        binding.update(server.profile.port.to_be_bytes());
    }
    format!("tower-{:x}", binding.finalize())
}

pub fn forward(command: &mut Command, previous: &Master, target: &Server, alias: &str) {
    let address = format!("[{}]:{}", target.profile.host, target.profile.port);
    command
        .env("TOWER_UPSTREAM", previous.socket())
        .env("TOWER_DESTINATION", address);
    // A fixed OpenSSH stdio forward over the authenticated master. No profile
    // value is evaluated as a command, including imported ProxyJump options.
    option(
        command,
        r#"ProxyCommand=/usr/bin/ssh -F /dev/null -T -o BatchMode=yes -o ProxyCommand=false -S "$TOWER_UPSTREAM" -W "$TOWER_DESTINATION" -- localhost"#,
    );
    option(command, &format!("HostKeyAlias={alias}"));
}

pub fn login(
    chain: &[Server],
    known_hosts: &Path,
    cancel: &AtomicBool,
    mut configure: impl FnMut(usize, &mut Conversation),
) -> Result<Master> {
    let mut upstream = None;
    for (index, server) in chain.iter().enumerate() {
        let alias = pin(&chain[..=index]);
        let result = Master::open(
            server,
            known_hosts,
            cancel,
            |p| configure(index, p),
            upstream,
            &alias,
        );
        let master = result.map_err(|reason| {
            if chain.len() == 1 {
                return reason;
            }
            format!("Hop {} · {} — {}", index + 1, server.profile.name, reason)
        })?;
        upstream = Some(Box::new(master));
    }
    upstream.map(|m| *m).ok_or("Empty SSH route.".into())
}
