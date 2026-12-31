use super::*;
use crate::remote::{
    sudo::{Account, Target},
    Directory, Request,
};
use crate::ssh::credential::Secret;

pub(super) fn switched(
    master: &Master,
    name: &str,
    prompt: impl FnOnce(&str) -> Result<Secret>,
) -> Result<Account> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let limits = dialog::Limits {
        cancel: &AtomicBool::new(false),
        deadline,
    };
    Account::open(&master.socket(), name, &limits, prompt)
}

fn list(target: &Target, path: &str) -> Result<Directory> {
    target.execute(
        &Request::Browse { path: path.into() },
        Duration::from_secs(10),
        |_| panic!("unexpected event"),
    )
}

pub(super) fn no_prompt(_: &str) -> Result<Secret> {
    panic!("unexpected password prompt")
}

#[test]
#[ignore = "requires disposable SSH lab prepared with --switch-users"]
fn t02_passwordless_account_and_return() {
    let master = login(&fixture(), &lab().join("known_hosts")).unwrap();
    let sessions = Sessions::default();
    let first = Uuid::new_v4();
    let cancel = sessions.start(Uuid::new_v4(), first).unwrap();
    let account = switched(&master, "deployer", no_prompt).unwrap();
    sessions.finish(first, master, &cancel).unwrap();
    let active = sessions.target(first).unwrap();
    assert!(sessions.begin_change(first).is_err());
    assert!(list(&active, "/home/deployer").is_err());
    drop(active);
    let old = sessions
        .draft(first, |draft| {
            let revision = draft.reset()?;
            draft.select(revision, "/home/lab/old".into())?;
            draft.prepare("/home/lab/old")
        })
        .unwrap();
    let (_, flag) = sessions.begin_change(first).unwrap();
    assert!(sessions.begin_change(first).is_err());
    assert!(sessions.target(first).is_err());
    let changed = sessions
        .finish_change(first, &flag, Ok(Some(account)))
        .unwrap();
    assert_eq!(changed.home, "/home/deployer");
    assert_eq!(changed.run_as.as_deref(), Some("deployer"));
    assert!(sessions.target(first).is_err());
    assert!(sessions.draft(changed.attempt, |d| d.take(old)).is_err());
    assert!(sessions
        .draft(changed.attempt, |d| d.prepare("/home/lab/old"))
        .is_err());
    let target = sessions.target(changed.attempt).unwrap();
    assert!(list(&target, "/home/lab").is_err());
    assert_eq!(list(&target, &changed.home).unwrap().path, changed.home);
    drop(target);
    let (_, flag) = sessions.begin_change(changed.attempt).unwrap();
    let back = sessions
        .finish_change(changed.attempt, &flag, Ok(None))
        .unwrap();
    assert!(back.run_as.is_none());
    assert_eq!(back.home, "/home/lab");
    assert!(sessions.target(changed.attempt).is_err());
    let target = sessions.target(back.attempt).unwrap();
    assert!(list(&target, "/home/deployer").is_err());
    assert_eq!(list(&target, &back.home).unwrap().path, back.home);
}

#[test]
#[ignore = "requires disposable SSH lab prepared with --switch-users"]
fn s12_sudo_password_denial_and_cancellation() {
    let master = login(&fixture(), &lab().join("known_hosts")).unwrap();
    assert!(switched(&master, "x;id", no_prompt)
        .err()
        .unwrap()
        .contains("username"));
    assert!(switched(&master, "tower_missing_account", no_prompt)
        .err()
        .unwrap()
        .contains("does not exist"));
    let canceled = switched(&master, "alternate", |user| {
        assert_eq!(user, "lab");
        Err("canceled".into())
    });
    assert_eq!(canceled.err().unwrap(), "canceled");
    let wrong = switched(&master, "alternate", |_| {
        Ok(Secret::new(b"invalid".to_vec()))
    });
    assert!(wrong.err().unwrap().contains("rejected"));
    let denied = switched(&master, "nobody", |_| Ok(fixture_password()));
    assert!(denied.err().unwrap().contains("permissions"));
    let account = switched(&master, "alternate", |user| {
        assert_eq!(user, "lab");
        Ok(fixture_password())
    })
    .unwrap();
    assert_eq!(account.home(), "/home/alternate");
    let target = Target::Switched(account);
    assert!(list(&target, "/home/lab").is_err());
    for _ in 0..3 {
        assert_eq!(
            list(&target, "/home/alternate").unwrap().path,
            "/home/alternate"
        );
    }
    drop(target);
    assert_eq!(
        switched(&master, "alternate", |_| Err("asked again".into()))
            .err()
            .unwrap(),
        "asked again"
    );
    assert!(list(&Target::Login(master.socket()), "/home/lab").is_ok());
}

#[test]
#[ignore = "requires disposable SSH lab prepared with --switch-users"]
fn t03_overlapping_reads_share_the_same_worker_without_mixups() {
    let master = login(&fixture(), &lab().join("known_hosts")).unwrap();
    let target = Target::Switched(switched(&master, "deployer", no_prompt).unwrap());
    let barrier = std::sync::Barrier::new(4);
    thread::scope(|scope| {
        for path in ["/", "/home", "/home/deployer", "/tmp"] {
            let barrier = &barrier;
            let target = &target;
            scope.spawn(move || {
                barrier.wait();
                assert_eq!(list(target, path).unwrap().path, path);
            });
        }
    });
}

#[test]
#[ignore = "requires disposable SSH lab prepared with --switch-users"]
fn s12_rejected_or_interrupted_switch_never_changes_the_active_account() {
    let master = login(&fixture(), &lab().join("known_hosts")).unwrap();
    let account = switched(&master, "deployer", no_prompt).unwrap();
    let sessions = Sessions::default();
    let original = Uuid::new_v4();
    let cancel = sessions.start(Uuid::new_v4(), original).unwrap();
    sessions.finish(original, master, &cancel).unwrap();
    let (_, token) = sessions.begin_change(original).unwrap();
    let other = sessions
        .finish_change(original, &token, Ok(Some(account)))
        .unwrap()
        .attempt;
    let (_, token) = sessions.begin_change(other).unwrap();
    assert!(sessions
        .finish_change(other, &token, Err("permission denied".into()))
        .is_err());
    assert_eq!(sessions.target(other).unwrap().user(), Some("deployer"));
    let (_, token) = sessions.begin_change(other).unwrap();
    token.store(true, Ordering::Release);
    assert!(sessions.finish_change(other, &token, Ok(None)).is_err());
    assert_eq!(sessions.target(other).unwrap().user(), Some("deployer"));
    assert!(list(&sessions.target(other).unwrap(), "/home/deployer").is_ok());
    let (_, token) = sessions.begin_change(other).unwrap();
    sessions.close(other).unwrap();
    assert!(token.load(Ordering::Acquire));
    assert!(sessions.finish_change(other, &token, Ok(None)).is_err());
    assert!(sessions.target(other).is_err());
}
