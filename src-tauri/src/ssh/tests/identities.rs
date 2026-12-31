use super::*;
use crate::profiles::Authentication;
use std::{
    os::unix::fs::PermissionsExt,
    process::{Child, Command, Stdio},
};
use tempfile::TempDir;

pub(super) fn file(name: &str) -> Option<String> {
    Some(lab().join(name).to_str().unwrap().into())
}

fn with_key(name: &str) -> Server {
    let mut server = fixture();
    server.profile.authentication = Authentication::PrivateKey;
    server.profile.identity_file = file(name);
    server
}

#[test]
#[ignore = "requires keys.py and the disposable SSH lab"]
fn s03_key_types_encryption_and_invalid_files() {
    let hosts = lab().join("known_hosts");
    for key in [
        "ed25519-openssh",
        "ecdsa-openssh",
        "rsa-openssh",
        "ecdsa-pem",
        "rsa-pem",
    ] {
        drop(login(&with_key(key), &hosts).unwrap_or_else(|e| panic!("{key} {e}")));
        let server = with_key(&format!("{key}-locked"));
        let master = Master::login(&server, &hosts, &AtomicBool::new(false), |prompts| {
            prompts.test = Some(Box::new(|prompt| {
                assert!(prompt.text.starts_with("Enter passphrase for key "));
                Action::Secret(fixture_password(), false)
            }));
        })
        .unwrap_or_else(|e| panic!("{key} locked {e}"));
        assert_eq!(master.home, "/home/lab");
    }
    let server = with_key("ed25519-openssh-locked");
    let bad = Master::login(&server, &hosts, &AtomicBool::new(false), |prompts| {
        prompts.test = Some(Box::new(|_| Action::Answer("incorrect test value".into())));
    });
    assert!(bad.is_err());
    assert!(login(&with_key("unavailable"), &hosts)
        .err()
        .unwrap()
        .contains("not found"));
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("bad");
    let mut invalid = with_key("identity");
    invalid.profile.identity_file = Some(path.display().to_string());
    fs::copy(lab().join("identity"), &path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(login(&invalid, &hosts)
        .err()
        .unwrap()
        .contains("permissions"));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&path, "different format").unwrap();
    assert!(login(&invalid, &hosts).err().unwrap().contains("format"));
    let key = super::super::credential::Credential::for_server(&server).unwrap();
    drop(
        Master::login(&server, &hosts, &AtomicBool::new(false), |prompts| {
            prompts.test = Some(Box::new(|_| Action::Secret(fixture_password(), true)));
        })
        .unwrap(),
    );
    assert!(key.read().unwrap().is_some());
    drop(login(&server, &hosts).unwrap());
    key.remove().unwrap();
}

pub(super) struct Agent {
    process: Child,
    directory: TempDir,
}

impl Agent {
    pub(super) fn new() -> Self {
        let directory = tempfile::Builder::new()
            .prefix("dt-test")
            .tempdir_in("/private/tmp")
            .unwrap();
        let process = Command::new("/usr/bin/ssh-agent")
            .arg("-D")
            .arg("-a")
            .arg(directory.path().join("socket"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let agent = Self { process, directory };
        for _ in 0..100 {
            if agent.socket().exists() {
                return agent;
            }
            thread::sleep(Duration::from_millis(15));
        }
        panic!("Test agent failed to start")
    }

    pub(super) fn socket(&self) -> PathBuf {
        self.directory.path().join("socket")
    }

    pub(super) fn add(&self, name: &str) {
        let path = self.directory.path().join(name);
        fs::copy(lab().join(name), &path).unwrap();
        let cert = format!("{name}-cert.pub");
        if lab().join(&cert).exists() {
            fs::copy(lab().join(&cert), self.directory.path().join(&cert)).unwrap();
        }
        let status = Command::new("/usr/bin/ssh-add")
            .env("SSH_AUTH_SOCK", self.socket())
            .arg("-q")
            .arg(&path)
            .stdin(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
#[ignore = "requires keys.py and the disposable SSH lab"]
fn s05_certificate_key_and_agent() {
    let hosts = lab().join("known_hosts");
    let mut server = with_key("certified");
    server.profile.authentication = Authentication::Certificate;
    server.profile.certificate_file = file("certified-cert.pub");
    drop(login(&server, &hosts).unwrap());
    server.profile.certificate_file = file("expired-cert.pub");
    assert!(login(&server, &hosts).is_err());
    server.profile.certificate_file = file("certified-cert.pub");
    server.profile.identity_file = file("identity");
    assert!(login(&server, &hosts).is_err());
    let agent = Agent::new();
    server.profile.certificate_agent = true;
    server.profile.agent_socket = Some(agent.socket().display().to_string());
    server.profile.identity_file = None;
    agent.add("identity");
    assert!(login(&server, &hosts).is_err());
    agent.add("certified");
    drop(login(&server, &hosts).unwrap());
    server.profile.certificate_file = file("expired-cert.pub");
    assert!(login(&server, &hosts).is_err());
}

#[test]
#[ignore = "requires the disposable lab and an isolated agent"]
fn s04_multiple_agent_keys_no_forwarding_locked_missing() {
    let hosts = lab().join("known_hosts");
    let mut server = fixture();
    server.profile.authentication = Authentication::Agent;
    server.profile.agent_socket = file("not-a-socket");
    assert!(login(&server, &hosts).err().unwrap().contains("missing"));
    let agent = Agent::new();
    server.profile.agent_socket = Some(agent.socket().display().to_string());
    assert!(login(&server, &hosts).err().unwrap().contains("locked"));
    agent.add("certified");
    agent.add("identity");
    server.profile.identity_file = file("certified.pub");
    assert!(
        login(&server, &hosts).is_err(),
        "Selected unauthorized bare key must not fall through"
    );
    server.profile.identity_file = file("identity.pub");
    let session = login(&server, &hosts).unwrap();
    let status = Command::new("/usr/bin/ssh")
        .args(["-F", "/dev/null", "-T", "-S"])
        .arg(session.socket())
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ProxyCommand=false",
            "--",
            "127.0.0.1",
            r#"test -z "$SSH_AUTH_SOCK""#,
        ])
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "unexpected remote agent socket");
    drop(session);
    let prompt = agent.directory.path().join("prompt");
    fs::write(
        &prompt,
        format!(
            "#!/bin/sh\ncat '{}'\n",
            lab().join("test-password").display()
        ),
    )
    .unwrap();
    fs::set_permissions(&prompt, fs::Permissions::from_mode(0o700)).unwrap();
    let locked = Command::new("/usr/bin/ssh-add")
        .arg("-x")
        .env("SSH_AUTH_SOCK", agent.socket())
        .env("DISPLAY", "test")
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env("SSH_ASKPASS", prompt)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(locked.success());
    assert!(login(&server, &hosts).err().unwrap().contains("locked"));
}

#[test]
#[ignore = "provider checks with optional software tokens, hardware still required"]
fn hardware_missing_provider_and_token_guard() {
    let hosts = lab().join("known_hosts");
    let mut server = fixture();
    server.profile.authentication = Authentication::SecurityKey;
    assert!(login(&server, &hosts).err().unwrap().contains("FIDO2"));
    if std::env::var_os("DEPLOY_TOWER_TEST_SK").is_some() {
        check_security_key(server.clone(), &hosts);
    }
    server.profile.authentication = Authentication::SmartCard;
    server.profile.provider_file = file("not-installed.dylib");
    assert!(login(&server, &hosts)
        .err()
        .unwrap()
        .contains("provider is missing"));
    assert!(super::super::credential::Credential::for_server(&server).is_none());
    if let Ok(token) = std::env::var("DEPLOY_TOWER_TEST_SOFTHSM") {
        check_software_token(server, &hosts, &token);
    }
}

// OpenSSH's fast test signer can end its touch notifier before the next poll.
fn check_security_key(mut server: Server, hosts: &Path) {
    let provider = lab().parent().unwrap().join("provider");
    server.profile.identity_file = Some(provider.join("lab-sk").display().to_string());
    server.profile.provider_file = Some(provider.join("test-key.so").display().to_string());
    assert!(super::super::credential::Credential::for_server(&server).is_none());
    let mut missing = server.clone();
    missing.profile.provider_file = Some(provider.join("not-installed.so").display().to_string());
    assert!(login(&missing, hosts)
        .err()
        .unwrap()
        .contains("provider is missing"));
    for _ in 0..12 {
        let master = Master::login(&server, hosts, &AtomicBool::new(false), |prompts| {
            prompts.test = Some(Box::new(|prompt| {
                assert_eq!(prompt.kind, "none");
                assert!(prompt.text.contains("presence"));
                Action::Answer(String::new())
            }));
        })
        .unwrap();
        assert_eq!(master.home, "/home/lab");
    }
    server.profile.username = "alternate".into();
    let denial = login(&server, hosts)
        .err()
        .expect("Test handle is not authorized for this account");
    assert!(denial.contains("Authentication failed"), "{denial}");
}

// Supplementary provider exercise. S09 still requires a physical card and reader.
fn check_software_token(mut server: Server, hosts: &Path, token: &str) {
    let provider = lab().parent().unwrap().join("provider");
    server.profile.identity_file = None;
    server.profile.provider_file = Some(provider.join("test-provider.so").display().to_string());
    assert_eq!(
        PathBuf::from(std::env::var_os("SOFTHSM2_CONF").unwrap()),
        provider.join(format!("{token}.conf"))
    );
    if token == "empty" {
        let error = login(&server, hosts).err().expect("Token is absent");
        assert!(error.contains("provider"), "{error}");
        return;
    }
    assert_eq!(token, "softhsm2");
    let connect = |correct: bool| {
        Master::login(&server, hosts, &AtomicBool::new(false), |prompts| {
            prompts.test = Some(Box::new(move |prompt| {
                assert!(prompt.text.to_ascii_lowercase().contains("pin"));
                if correct {
                    return Action::Secret(fixture_password(), false);
                }
                Action::Answer("invalid test response".into())
            }));
        })
    };
    assert_eq!(connect(true).unwrap().home, "/home/lab");
    assert!(login(&server, hosts).err().unwrap().contains("canceled"));
    assert!(connect(false).is_err());
    assert_eq!(connect(true).unwrap().home, "/home/lab");
    assert!(super::super::credential::Credential::for_server(&server).is_none());
}

#[test]
#[ignore = "requires permission to open a private Unix socket"]
fn foreign_and_closed_prompt_sockets_never_request_a_response() {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    let directory = tempfile::tempdir_in("/private/tmp").unwrap();
    let socket = directory.path().join("ask");
    let server = Server {
        id: Uuid::new_v4(),
        project_id: Uuid::new_v4(),
        tags: Vec::new(),
        profile: serde_json::from_value(json!({"name":"Local","host":"localhost",
            "username":"lab","port":22,"authentication":"password"}))
        .unwrap(),
    };
    let mut prompts = super::super::prompts::Conversation::bind(&socket, &server).unwrap();
    prompts.test = Some(Box::new(|_| {
        panic!("A foreign prompt cannot request credentials")
    }));
    let limits = super::super::dialog::Limits {
        deadline: Instant::now() + Duration::from_secs(1),
        cancel: &AtomicBool::new(false),
    };
    let closed = UnixStream::connect(&socket).unwrap();
    drop(closed);
    prompts.poll(u32::MAX, &limits).unwrap();
    let mut other = UnixStream::connect(&socket).unwrap();
    other
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    other
        .write_all(b"{\"text\":\"password:\",\"kind\":\"\"}\n")
        .unwrap();
    prompts.poll(u32::MAX, &limits).unwrap();
    let mut answer = [0_u8; 1];
    match other.read(&mut answer) {
        Ok(count) => assert_eq!(count, 0),
        Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset),
    }
}
