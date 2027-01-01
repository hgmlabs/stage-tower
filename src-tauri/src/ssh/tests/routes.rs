use super::super::route;
use super::*;
use crate::profiles::{alias::parse, Authentication, Factor};
use std::{
    io::copy,
    net::{TcpListener, TcpStream},
};

#[test]
fn connection_tests_keep_drafts_private_and_reuse_only_matching_credentials() {
    let temp = tempfile::tempdir().unwrap();
    let storage = Storage::open(temp.path().into()).unwrap();
    let profile = serde_json::from_value(json!({
        "name":"Fixture", "host":"127.0.0.1", "port":22, "username":"lab",
        "authentication":"password", "timeout":8
    }))
    .unwrap();
    let saved = profiles::add(&storage, profile).unwrap();
    let draft = |profile| route::TestProfile {
        project_id: saved.project_id,
        profile,
    };
    let mut servers = profiles::read(&storage).unwrap();
    let mut form = saved.profile.clone();
    form.name = "Renamed".into();
    assert_eq!(
        draft(form.clone()).prepare(&mut servers, Some(saved.id)),
        Ok((saved.id, true))
    );
    form.port = 2201;
    assert_eq!(
        draft(form.clone()).prepare(&mut servers, Some(saved.id)),
        Ok((saved.id, false))
    );
    assert_eq!(route::resolve(&servers, saved.id).unwrap()[0].profile, form);
    let (new_id, reuse) = draft(form.clone()).prepare(&mut servers, None).unwrap();
    assert_ne!(new_id, saved.id);
    assert!(!reuse);
    form.jump_hosts = vec![new_id];
    draft(form.clone())
        .prepare(&mut servers, Some(new_id))
        .unwrap();
    assert!(route::resolve(&servers, new_id).is_err());
    form.port = 0;
    assert!(draft(form).prepare(&mut servers, None).is_err());
    assert_eq!(profiles::read(&storage).unwrap(), vec![saved]);
}

#[test]
fn structured_import_rejects_command_text() {
    for extra in [
        "ProxyCommand nc host 22",
        "LocalCommand echo test",
        "RemoteCommand uname",
        "Match exec true",
        "PermitLocalCommand yes",
        "HostName bad;date",
        "Include another",
        "IdentityFile $HOME/id",
        "Port 99999",
        "IdentitiesOnly yes",
        "IdentitiesOnly invalid",
        "IdentityFile ~/identity\n IdentitiesOnly no",
    ] {
        let config = format!("Host lab\n User test\n {extra}\n");
        assert!(parse(&config, "lab", &[], Path::new("/tmp")).is_err());
    }
}

fn chain_login(chain: &[Server], pins: &Path) -> Result<Master> {
    let key = std::process::Command::new("/usr/bin/ssh-keygen")
        .arg("-lf")
        .arg(lab().join("host.pub"))
        .output()
        .unwrap();
    let fingerprint = String::from_utf8(key.stdout)
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_string();
    route::login(chain, pins, &AtomicBool::new(false), |_, prompts| {
        let fingerprint = fingerprint.clone();
        prompts.test = Some(Box::new(move |prompt| {
            if prompt.text.contains(&fingerprint) {
                return Action::Answer("yes".into());
            }
            Action::Reject
        }));
    })
}

#[test]
#[ignore = "requires SSH lab"]
fn s11_alias_ip_custom_port_one_and_two_jumps() {
    let state = tempfile::tempdir().unwrap();
    let pins = state.path().join("known_hosts");
    let mut first = fixture();
    let config = format!(
        "Host outer\n HostName 127.0.0.1\n User lab\n Port {}\n IdentityFile ~/identity\n IdentitiesOnly yes",
        first.profile.port
    );
    first.profile = parse(&config, "outer", &[], &lab()).unwrap();
    drop(chain_login(&[first.clone()], &pins).unwrap());
    let mut hop = fixture();
    hop.profile.port = 2202;
    hop.profile.username = "alternate".into();
    hop.profile.alias = Some("inner".into());
    hop.profile.authentication = Authentication::Multiple;
    hop.profile.factors = ["identity", "second"]
        .iter()
        .map(|file| Factor::Key {
            file: lab().join(file).display().to_string(),
        })
        .collect();
    let mut target = fixture();
    target.profile.port = 22;
    let single = [first.clone(), target.clone()];
    assert_eq!(chain_login(&single, &pins).unwrap().home, "/home/lab");
    let hops = [first.clone(), hop.clone()];
    let config="Host nested\n HostName 127.0.0.1\n User lab\n IdentityFile ~/identity\n ProxyJump outer,alternate@inner:2202";
    target.profile = parse(config, "nested", &hops, &lab()).unwrap();
    let mut all = hops.to_vec();
    all.push(target.clone());
    let mut chain = route::resolve(&all, target.id).unwrap();
    assert_eq!(chain.len(), 3);
    drop(chain_login(&chain, &pins).unwrap());
    let missing = route::pin(&chain[..2]);
    let wrong = fs::read_to_string(lab().join("second.pub")).unwrap();
    fs::write(&pins, format!("{missing} {wrong}")).unwrap();
    let error = chain_login(&chain, &pins).err().unwrap();
    assert!(
        error.contains("Hop 2") && error.contains("changed"),
        "{error}"
    );
    chain[1].profile.jump_hosts = vec![target.id];
    assert!(route::resolve(&chain, target.id).is_err());
}

#[test]
#[ignore = "requires IPv6 loopback and SSH lab"]
fn s11_ipv6_loopback() {
    let mut server = fixture();
    let port = server.profile.port;
    let listener = TcpListener::bind("[::1]:0").unwrap();
    server.profile.host = "::1".into();
    server.profile.port = listener.local_addr().unwrap().port();
    let relay = thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut vm = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut input = client.try_clone().unwrap();
        let mut output = vm.try_clone().unwrap();
        let forward = thread::spawn(move || {
            let _ = copy(&mut input, &mut output);
            let _ = output.shutdown(std::net::Shutdown::Write);
        });
        let _ = copy(&mut vm, &mut client);
        forward.join().unwrap();
    });
    let state = tempfile::tempdir().unwrap();
    drop(chain_login(&[server], &state.path().join("pins")).unwrap());
    relay.join().unwrap();
}
