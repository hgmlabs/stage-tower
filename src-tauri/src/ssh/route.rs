use super::{
    client::{option, Master},
    prompts::Conversation,
};
use crate::{profiles::Server, storage::Result};
use sha2::{Digest, Sha256};
use std::{path::Path, process::Command, sync::atomic::AtomicBool};
use uuid::Uuid;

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
