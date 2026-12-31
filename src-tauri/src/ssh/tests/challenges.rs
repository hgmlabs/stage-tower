use super::super::credential::{Credential, Secret};
use super::*;
use crate::profiles::{Authentication, Factor};

fn challenge(user: &str) -> Server {
    let mut server = fixture();
    server.profile.port = fs::read_to_string(lab().join("challenge-port"))
        .unwrap()
        .parse()
        .unwrap();
    server.profile.authentication = Authentication::KeyboardInteractive;
    server.profile.identity_file = None;
    server.profile.username = user.to_string();
    server.profile.timeout = 5;
    server
}

fn attempt(
    server: &Server,
    mut respond: impl FnMut(&str) -> Action + Send + 'static,
) -> Result<Master> {
    Master::login(
        server,
        &lab().join("challenge-hosts"),
        &AtomicBool::new(false),
        |prompts| {
            prompts.test = Some(Box::new(move |prompt| respond(&prompt.text)));
        },
    )
}

fn code() -> Action {
    Action::Secret(
        Secret::new(fs::read(lab().join("challenge-code")).unwrap()),
        false,
    )
}

#[test]
#[ignore = "requires challenges.py"]
fn s06_keyboard_challenges_cancel_and_reject() {
    let server = challenge("challenge");
    assert!(Credential::for_server(&server).is_none());
    let mut count = 0;
    let session = attempt(&server, move |text| {
        count += 1;
        if count == 1 {
            assert!(text.contains("Account password"));
            return Action::Secret(fixture_password(), false);
        }
        assert!(count == 2 && text.contains("One-time code"));
        code()
    })
    .unwrap();
    assert_eq!(session.home, "/home/disposable");
    drop(session);
    let canceled = attempt(&server, |text| {
        if text.contains("One-time code") {
            return Action::Reject;
        }
        Action::Secret(fixture_password(), false)
    });
    assert!(canceled.err().unwrap().contains("canceled"));
    let invalid = attempt(&server, |text| {
        if text.contains("One-time code") {
            return Action::Answer("invalid".into());
        }
        Action::Secret(fixture_password(), false)
    });
    assert!(invalid.is_err());
    let slow = attempt(&challenge("timeout"), |_| Action::Answer("request".into()));
    assert!(slow.err().unwrap().contains("timed out"));
}

fn key(name: &str) -> Factor {
    Factor::Key {
        file: lab().join(name).display().to_string(),
    }
}

#[test]
#[ignore = "requires the disposable VM and challenges.py"]
fn s07_key_plus_password_code_two_keys_and_incomplete_auth() {
    let mut server = fixture();
    let origin = server.profile.port;
    let hosts = lab().join("known_hosts");
    server.profile.authentication = Authentication::Multiple;
    server.profile.factors = vec![key("identity"), Factor::Password];
    assert!(Credential::for_server(&server).is_none());
    let error = login(&server, &hosts).err().unwrap();
    assert!(error.contains("required factors"), "{error}");
    server.profile.port = origin + 1;
    drop(password_login(&server, false, false).unwrap());
    assert!(login(&server, &hosts).is_err());
    server.profile.port = origin + 2;
    server.profile.factors = vec![key("identity"), key("second")];
    drop(login(&server, &hosts).unwrap());
    server.profile.factors = vec![key("identity"), key("identity")];
    assert!(login(&server, &hosts).is_err());
    server.profile.port = origin + 3;
    server.profile.factors = vec![key("identity"), Factor::Challenge];
    drop(
        Master::login(&server, &hosts, &AtomicBool::new(false), |prompts| {
            prompts.test = Some(Box::new(|_| Action::Secret(fixture_password(), false)));
        })
        .unwrap(),
    );
    let mut mfa = challenge("keycode");
    mfa.profile.authentication = Authentication::Multiple;
    mfa.profile.factors = vec![key("identity"), Factor::Challenge];
    drop(
        attempt(&mfa, |text| {
            assert!(text.contains("One-time code"));
            code()
        })
        .unwrap(),
    );
    assert!(attempt(&mfa, |_| Action::Answer("invalid".into())).is_err());
    mfa.profile.factors.reverse();
    assert!(attempt(&mfa, |_| code())
        .err()
        .unwrap()
        .contains("required factors"));
}

#[test]
#[ignore = "requires challenges.py"]
fn s07_approval_accept_reject_and_timeout() {
    for outcome in ["approve", "reject"] {
        let request = lab().join("approval-request");
        let prior = fs::read_to_string(&request).ok();
        let approver = thread::spawn(move || {
            for _ in 0..200 {
                let ticket = fs::read_to_string(&request).unwrap_or_default();
                if ticket.len() == 24
                    && ticket.bytes().all(|b| b.is_ascii_hexdigit())
                    && Some(&ticket) != prior.as_ref()
                {
                    fs::write(lab().join(format!("approval-{ticket}")), outcome).unwrap();
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            panic!("Approval request not delivered");
        });
        let result = attempt(&challenge("push"), |text| {
            assert!(text.contains("Request approval"));
            Action::Answer("request".into())
        });
        approver.join().unwrap();
        assert_eq!(result.is_ok(), outcome == "approve");
    }
    let timeout = attempt(&challenge("timeout"), |_| Action::Answer("request".into()));
    assert!(timeout.err().unwrap().contains("timed out"));
}
