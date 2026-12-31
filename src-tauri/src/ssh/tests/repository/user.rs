use super::*;
use crate::remote::{
    deploy::{Outcome, Record},
    history::{self as ledger, Endpoint},
    status::{self, Inspection},
    sudo::Target,
};
use crate::ssh::tests::switch::{no_prompt, switched};

fn as_deployer(program: &str) -> Value {
    let source = serde_json::to_string(program).unwrap();
    lab_call(
        format!(
            r#"import subprocess, sys
result = subprocess.run(['sudo','-n','-H','-u','deployer','--','/usr/bin/python3','-I','-'],
    input={source}.encode(),stdout=subprocess.PIPE,check=True,timeout=30)
sys.stdout.buffer.write(result.stdout)"#
        )
        .as_bytes(),
    )
}

fn workspace(sessions: &Sessions, server: &Server) -> Uuid {
    let master = login(server, &lab().join("known_hosts")).unwrap();
    let login_id = Uuid::new_v4();
    let cancel = sessions.start(server.id, login_id).unwrap();
    let account = switched(&master, "deployer", no_prompt).unwrap();
    sessions.finish(login_id, master, &cancel).unwrap();
    let (_, flag) = sessions.begin_change(login_id).unwrap();
    sessions
        .finish_change(login_id, &flag, Ok(Some(account)))
        .unwrap()
        .attempt
}

fn review_as(target: &Target, root: &str, script: &str) -> Review {
    let query = |request| {
        target
            .execute::<Value>(&request, Duration::from_secs(30), |_| {
                panic!("unexpected event")
            })
            .unwrap()
    };
    let folder = format!("{root}/Shop A");
    assert_eq!(
        query(Request::Resolve {
            path: folder.clone()
        })["root"],
        folder
    );
    let listing: Listing =
        serde_json::from_value(query(Request::Branches { path: folder })).unwrap();
    let selection = from_listing(
        listing,
        root,
        "master",
        "trunk",
        &["feature/cart", "fix/tax"],
        script,
    );
    let snapshot = serde_json::from_value(query(Request::Review {
        selection: Box::new(selection.clone()),
    }))
    .unwrap();
    Review {
        id: Uuid::new_v4(),
        selection,
        snapshot,
    }
}

fn check_run(interrupt: bool) {
    let fixture_data = as_deployer(include_str!("../../../../../tests/lab/repositories.py"));
    let root = fixture_data["root"].as_str().unwrap();
    assert!(
        root.starts_with("/home/deployer/tower-")
            && root
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/_-".contains(c))
    );
    let tmp = tempfile::tempdir().unwrap();
    let store = Storage::open(tmp.path().into()).unwrap();
    let server = profiles::add(&store, fixture().profile).unwrap();
    let sessions = Sessions::default();
    let attempt = workspace(&sessions, &server);
    let endpoint = Endpoint::current(&store, &sessions, attempt).unwrap();
    assert_eq!(endpoint.run_as.as_deref(), Some("deployer"));
    let login = Endpoint::get(&store, server.id).unwrap();
    assert!(serde_json::to_value(&login).unwrap().get("runAs").is_none());
    let target = sessions.target(attempt).unwrap();
    let review = review_as(
        &target,
        root,
        if interrupt { "slow" } else { "update shop" },
    );
    ledger::begin(&store, endpoint.clone(), &review).unwrap();
    let mut other = review.clone();
    other.id = Uuid::new_v4();
    assert!(ledger::available(&store, &login, &other).is_err());
    assert!(ledger::find(&store, &login, review.id).is_err());
    let mut started = false;
    let reply = target.execute::<Record>(
        &Request::Deploy {
            review: Box::new(review.clone()),
        },
        Duration::from_secs(30),
        |event| {
            assert!(sessions.begin_change(attempt).is_err());
            if event["text"] == "Update recorded." {
                started = true;
                let duplicate = target.execute::<Record>(
                    &Request::Deploy {
                        review: Box::new(review.clone()),
                    },
                    Duration::from_secs(1),
                    |_| unreachable!(),
                );
                assert!(duplicate
                    .unwrap_err()
                    .contains("Wait for the current server operation"));
                if interrupt {
                    sessions.close(attempt).unwrap();
                }
            }
            Ok(())
        },
    );
    assert!(started);
    if interrupt {
        assert!(reply.is_err());
    } else {
        let record = reply.unwrap();
        record.validate(&review).unwrap();
        assert!(matches!(record.outcome, Outcome::Succeeded));
        ledger::update(&store, &record).unwrap();
    }
    drop(target);
    sessions.close(attempt).unwrap();
    let id = workspace(&sessions, &server);
    let account = sessions.target(id).unwrap();
    let actual = Endpoint::current(&store, &sessions, id).unwrap();
    assert_eq!(actual, endpoint);
    let entry = ledger::find(&store, &actual, review.id).unwrap();
    assert_eq!(entry.pending(), interrupt);
    let end = Instant::now() + Duration::from_secs(18);
    loop {
        assert!(Instant::now() < end);
        let state: Inspection = account
            .execute(
                &status::request(&entry.record),
                Duration::from_secs(10),
                |_| unreachable!(),
            )
            .unwrap();
        if state.locked {
            thread::sleep(Duration::from_millis(200));
            continue;
        }
        assert!(!state.dirty && state.active.is_none());
        assert_eq!(state.branch.as_deref(), Some("trunk"));
        let record = state.record.unwrap();
        record.validate(&review).unwrap();
        assert!(matches!(record.outcome, Outcome::Succeeded));
        ledger::update(&store, &record).unwrap();
        break;
    }
    let inspect = as_deployer(&format!(
        r#"from pathlib import Path
import os, json, subprocess
root=Path({root:?})
assert (root/'.tower-fixture').exists()
calls=[json.loads(row) for row in (root/'calls.jsonl').read_text().splitlines()]
repo=root/'Shop A'
record=Path.home()/'.local/state/deploy-tower/runs/{}/status.json'
assert record.stat().st_uid==os.geteuid() and (repo/'.git/index').stat().st_uid==os.geteuid()
assert (repo/'.env').read_text()=='fixture-marker\n'
refs=subprocess.check_output(['git','for-each-ref','--format=%(refname:short) %(objectname)','refs/heads/'],cwd=root/'A.git',text=True)
print(json.dumps(dict(calls=calls,record=json.loads(record.read_text()),heads=dict(row.split() for row in refs.splitlines()))))"#,
        review.id
    ));
    let saved = ledger::find(&store, &actual, review.id).unwrap();
    assert!(!saved.pending());
    assert_eq!(
        inspect["record"],
        serde_json::to_value(&saved.record).unwrap()
    );
    assert_eq!(inspect["calls"].as_array().unwrap().len(), 1);
    assert_eq!(inspect["calls"][0]["user"], "deployer");
    assert_eq!(inspect["calls"][0]["home"], "/home/deployer");
    assert_eq!(
        inspect["calls"][0]["commit"],
        inspect["record"]["finalCommit"]
    );
    assert_eq!(inspect["heads"], fixture_data["a"]["heads"]);
}

#[test]
#[ignore = "requires disposable SSH lab prepared with --switch-users"]
fn t05_sudo_checkout_merge_script_and_history() {
    check_run(false);
}

#[test]
#[ignore = "requires disposable SSH lab prepared with --switch-users"]
fn t12_sudo_recovery_requires_original_user() {
    check_run(true);
}
