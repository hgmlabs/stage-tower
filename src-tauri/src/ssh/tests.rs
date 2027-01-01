mod challenges;
mod identities;
mod repository;
mod routes;
mod switch;
mod terminal;
use super::prompts::Action;
use super::*;
use crate::profiles::{Profile, Server};
use serde_json::json;
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn lab() -> PathBuf {
    let root = PathBuf::from(std::env::var_os("DEPLOY_TOWER_LAB").expect("Use tests/lab/run.sh"));
    assert!(root.join("run.qcow2").is_file() || root.join("docker-id").is_file());
    root
}

fn fixture() -> Server {
    let root = lab();
    let port = fs::read_to_string(root.join("port"))
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let profile: Profile = serde_json::from_value(json!({
        "name":"Fixture", "host":"127.0.0.1", "port":port,"username":"lab",
        "identityFile": root.join("identity"),"authentication":"automatic","timeout":8
    }))
    .unwrap();
    Server {
        id: Uuid::new_v4(),
        project_id: Uuid::new_v4(),
        tags: Vec::new(),
        profile,
    }
}

fn login(server: &Server, known: &Path) -> Result<Master> {
    Master::login(server, known, &AtomicBool::new(false), |prompts| {
        prompts.test = Some(Box::new(|_| Action::Reject));
    })
}

#[test]
#[ignore = "requires the disposable SSH lab"]
fn host_trust_reconnect_and_switch() {
    let state = tempfile::tempdir().unwrap();
    let hosts = state.path().join("known hosts");
    let mut server = fixture();
    let error = login(&server, &hosts).err().expect("untrusted host");
    assert!(error.contains("trust"), "{error}");
    let known_key = std::process::Command::new("/usr/bin/ssh-keygen")
        .args(["-l", "-f"])
        .arg(lab().join("host.pub"))
        .output()
        .unwrap();
    let fingerprint = String::from_utf8(known_key.stdout)
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned();
    let master = Master::login(&server, &hosts, &AtomicBool::new(false), |prompts| {
        prompts.test = Some(Box::new(move |prompt| {
            assert!(prompt.text.starts_with("The authenticity of host "));
            assert!(prompt.text.contains(&fingerprint));
            assert!(super::prompts::trust_message(prompt)
                .unwrap()
                .starts_with(&fingerprint));
            Action::Answer("yes".into())
        }));
    })
    .unwrap();
    let socket = master.socket();
    assert!(socket.exists());
    drop(master);
    assert!(!socket.exists());
    let sessions = Sessions::default();
    let attempt = Uuid::new_v4();
    let cancel = sessions.start(server.id, attempt).unwrap();
    sessions
        .finish(attempt, login(&server, &hosts).unwrap(), &cancel)
        .unwrap();
    sessions.close_server(server.id).unwrap();
    assert!(cancel.load(Ordering::Acquire));
    assert!(sessions.0.lock().unwrap().is_empty());
    server.id = Uuid::new_v4();
    server.profile.username = "alternate".into();
    drop(login(&server, &hosts).unwrap());
    let other_key = fs::read_to_string(lab().join("second.pub")).unwrap();
    fs::write(
        &hosts,
        format!("[127.0.0.1]:{} {other_key}", server.profile.port),
    )
    .unwrap();
    let error = login(&server, &hosts).err().expect("stale host pin");
    assert!(error.contains("Host key changed"), "{error}");
}

#[test]
#[ignore = "requires loopback sockets"]
fn connection_deadline_and_cancel() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut server = fixture();
    server.profile.port = listener.local_addr().unwrap().port();
    server.profile.timeout = 5;
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(250));
        signal.store(true, Ordering::Release);
    });
    let start = Instant::now();
    let error = Master::login(&server, &lab().join("known_hosts"), &cancel, |_| {})
        .err()
        .unwrap();
    assert!(error.contains("canceled") && start.elapsed().as_secs() < 3);
    let error = login(&server, &lab().join("known_hosts")).err().unwrap();
    assert!(error.contains("timed out"), "{error}");
    assert!(start.elapsed().as_secs() < 8);
}

fn password_account() -> Server {
    let mut server = fixture();
    server.profile.authentication = profiles::Authentication::Password;
    server.profile.identity_file = None;
    server.profile.timeout = 30;
    server
}

fn fixture_password() -> super::credential::Secret {
    super::credential::Secret::new(fs::read(lab().join("test-password")).unwrap())
}

fn password_login(server: &Server, remember: bool, denied: bool) -> Result<Master> {
    let expected = server.profile.username.clone();
    Master::login(
        server,
        &lab().join("known_hosts"),
        &AtomicBool::new(false),
        |prompts| {
            prompts.denied = denied;
            prompts.test = Some(Box::new(move |prompt| {
                assert!(if denied {
                    prompt.text.contains("denied")
                } else {
                    prompt.text.contains(&expected)
                });
                Action::Secret(fixture_password(), remember)
            }));
        },
    )
}

#[test]
#[ignore = "uses the disposable SSH lab and an app-owned Keychain item"]
fn s01_two_accounts_and_cleanup() {
    use super::credential::Credential;
    let temp = tempfile::tempdir().unwrap();
    let storage = Storage::open(temp.path().into()).unwrap();
    let first = profiles::add(&storage, password_account().profile).unwrap();
    let mut other = fixture().profile;
    other.username = "alternate".into();
    other.port += 4;
    let second = profiles::add(&storage, other).unwrap();
    let fresh = Storage::open(temp.path().into()).unwrap();
    assert_eq!(
        profiles::read(&fresh).unwrap(),
        vec![first.clone(), second.clone()]
    );
    let mut changed = first.profile.clone();
    changed.name = "Updated".into();
    let first = profiles::edit(&fresh, first.id, changed).unwrap();
    let key = Credential::for_server(&first).unwrap();
    drop(password_login(&first, true, false).unwrap());
    assert!(key.read().unwrap().is_some());
    let project = profiles::projects::Catalog::create(&fresh, "Reporting".into()).unwrap();
    let moved = profiles::update(
        &fresh,
        first.id,
        first.profile.clone(),
        project.id,
        vec!["api".into()],
    )
    .unwrap();
    assert_eq!(moved.id, first.id);
    assert_eq!(moved.project_id, project.id);
    assert!(Credential::for_server(&moved)
        .unwrap()
        .read()
        .unwrap()
        .is_some());
    profiles::remove(&fresh, first.id).unwrap();
    assert!(key.read().unwrap().is_none());
    drop(login(&second, &lab().join("known_hosts")).unwrap());
    assert_eq!(profiles::read(&fresh).unwrap(), vec![second]);
}

#[test]
#[ignore = "uses the disposable SSH lab and an app-owned Keychain item"]
fn s02_keychain_opt_in_denial_cancel_and_wrong_password() {
    use super::credential::Credential;
    let server = password_account();
    let key = Credential::for_server(&server).unwrap();
    let hosts = lab().join("known_hosts");
    drop(password_login(&server, false, false).unwrap());
    assert!(key.read().unwrap().is_none());
    let rejected = Master::login(&server, &hosts, &AtomicBool::new(false), |prompts| {
        prompts.test = Some(Box::new(|_| {
            Action::Secret(
                super::credential::Secret::new(b"deliberately invalid".to_vec()),
                true,
            )
        }));
    })
    .err()
    .unwrap();
    assert!(rejected.contains("Authentication failed"), "{rejected}");
    assert!(key.read().unwrap().is_none());
    assert!(login(&server, &hosts).err().unwrap().contains("canceled"));
    drop(password_login(&server, true, false).unwrap());
    assert!(key.read().unwrap().is_some());
    let session = login(&server, &hosts).unwrap();
    assert_eq!(session.home, "/home/lab");
    let observed = std::process::Command::new("/bin/ps")
        .args(["-p", &session.pid().to_string(), "-o", "command="])
        .output()
        .unwrap();
    assert!(observed.status.success());
    let secret = fixture_password();
    assert!(!observed
        .stdout
        .windows(secret.len())
        .any(|w| w == secret.as_slice()));
    let serialized = serde_json::to_vec(&server).unwrap();
    assert!(!serialized
        .windows(secret.len())
        .any(|w| w == secret.as_slice()));
    drop(session);
    drop(password_login(&server, false, true).unwrap());
    key.remove().unwrap();
    assert!(key.read().unwrap().is_none());
    assert!(login(&server, &hosts).is_err());
    drop(password_login(&server, false, false).unwrap());
}

#[test]
#[ignore = "requires the disposable SSH lab"]
fn s12_concurrent_prompts_and_session_shutdown() {
    let first = password_account();
    let mut second = password_account();
    second.profile.username = "alternate".into();
    second.profile.port += 4;
    let sessions = Sessions::default();
    let mut ids = Vec::new();
    let mut workers = Vec::new();
    for account in [first, second] {
        let attempt = Uuid::new_v4();
        let token = sessions.start(account.id, attempt).unwrap();
        ids.push((attempt, token));
        workers.push(thread::spawn(move || {
            password_login(&account, false, false).unwrap()
        }));
    }
    let mut sockets = Vec::new();
    for (i, worker) in workers.into_iter().enumerate() {
        let master = worker.join().unwrap();
        sockets.push(master.socket());
        sessions.finish(ids[i].0, master, &ids[i].1).unwrap();
    }
    assert_ne!(sockets[0], sockets[1]);
    sessions.close(ids[0].0).unwrap();
    assert!(!sockets[0].exists() && sockets[1].exists());
    assert!(ids[0].1.load(Ordering::Acquire) && !ids[1].1.load(Ordering::Acquire));
    sessions.shutdown();
    assert!(!sockets[1].exists());
}

#[test]
#[ignore = "uses only the isolated Kerberos realm and second VM"]
fn s10_kerberos_and_host_prerequisites() {
    let folder = lab().parent().unwrap().join("enterprise");
    let root = folder.parent().unwrap();
    let ticket = std::env::var("KRB5CCNAME").expect("Set the private realm cache");
    let mut server = fixture();
    server.profile.host = "localhost".into();
    server.profile.authentication = profiles::Authentication::Gssapi;
    server.profile.identity_file = None;
    server.profile.port = fs::read_to_string(folder.join("port"))
        .unwrap()
        .parse()
        .unwrap();
    let hosts = folder.join("known-local");
    if ticket == format!("FILE:{}/expired/ticket", root.display()) {
        assert!(login(&server, &hosts).err().unwrap().contains("expired"));
        return;
    }
    assert_eq!(ticket, format!("FILE:{}/realm/ticket", root.display()));
    let session = login(&server, &hosts).unwrap();
    assert_eq!(session.home, "/home/lab");
    let status = std::process::Command::new("/usr/bin/ssh")
        .args(["-F", "/dev/null", "-T", "-S"])
        .arg(session.socket())
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ProxyCommand=false",
            "--",
            "localhost",
            r#"test -z "$KRB5CCNAME""#,
        ])
        .stdin(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let mut client = std::process::Command::new("/usr/bin/ssh");
    if let Err(message) = super::enterprise::host_based(&mut client) {
        assert!(message.contains("system host key") || message.contains("support"));
    }
}

#[test]
fn updates_and_logins_cannot_overlap() {
    let sessions = Sessions::default();
    let id = Uuid::new_v4();
    sessions.start(Uuid::new_v4(), id).unwrap();
    assert!(sessions.reserve_update().is_err());
    sessions.close(id).unwrap();
    let reservation = sessions.reserve_update().unwrap();
    assert!(sessions.reserve_update().is_err());
    assert!(sessions.start(Uuid::new_v4(), id).is_err());
    drop(reservation);
    sessions.start(Uuid::new_v4(), id).unwrap();
}
