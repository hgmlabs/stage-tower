use super::*;
use crate::remote::{
    deploy::{Outcome, Record},
    history::{self, Endpoint},
    status::{self, Inspection},
    transport,
};

fn interruption(stop: &str) {
    let (master, root) = fresh();
    let temp = tempfile::tempdir().unwrap();
    let reopen = || Storage::open(temp.path().to_path_buf()).unwrap();
    let store = reopen();
    let server = profiles::add(&store, fixture().profile).unwrap();
    let endpoint = Endpoint::get(&store, server.id).unwrap();
    let input = selection(
        &master,
        &root,
        "main",
        "release",
        &["feature/cart", "fix/tax"],
        "slow",
    );
    let review = preview(&master, input).unwrap();
    let mut other = review.clone();
    other.id = Uuid::new_v4();
    history::begin(&store, endpoint.clone(), &review).unwrap();
    assert!(history::begin(&store, endpoint.clone(), &other).is_err());
    let socket = master.socket();
    let mut connection = Some(master);
    let mut witnessed = false;
    let limit = if stop == "timeout" { 2 } else { 30 };
    let reply: Result<Record> = transport::execute(
        &socket,
        &Request::Deploy {
            review: Box::new(review.clone()),
        },
        Duration::from_secs(limit),
        |event| {
            if event["text"] == stop {
                witnessed = true;
                drop(connection.take());
            }
            Ok(())
        },
    );
    assert!(reply.is_err());
    if stop == "timeout" {
        assert!(reply.unwrap_err().contains("timed out"))
    } else {
        assert!(witnessed)
    }
    drop(connection);
    drop(store);

    let store = reopen();
    let entry = history::find(&store, &endpoint, review.id).unwrap();
    assert!(entry.pending());
    assert!(matches!(entry.record.outcome, Outcome::Unknown));
    let again = login(&server, &lab().join("known_hosts")).unwrap();
    let status = || call::<Inspection>(&again.socket(), status::request(&entry.record)).unwrap();
    let active = status();
    assert!(active.locked);
    assert_eq!(active.active, Some(review.id));
    assert!(matches!(active.record.unwrap().outcome, Outcome::Running));
    assert!(deploy(&again, &review)
        .unwrap_err()
        .contains("already exists"));
    assert!(deploy(&again, &other).unwrap()["reason"]
        .as_str()
        .unwrap()
        .contains("repository lock"));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(Instant::now() < deadline, "no final status for {stop}");
        let response = status();
        if response.locked {
            thread::sleep(Duration::from_millis(250));
            continue;
        }
        assert!(response.active.is_none());
        let record = response.record.unwrap();
        record.validate(&review).unwrap();
        assert!(matches!(record.outcome, Outcome::Succeeded));
        assert_eq!(response.branch.as_deref(), Some("release"));
        assert!(!response.dirty);
        assert_eq!(
            serde_json::to_value(&record).unwrap()["finalCommit"],
            response.head
        );
        history::update(&store, &record).unwrap();
        break;
    }
    assert!(!history::find(&reopen(), &endpoint, review.id)
        .unwrap()
        .pending());
    assert_eq!(
        fixture_step(&root, INSPECT)["calls"]
            .as_str()
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert!(deploy(&again, &review).is_err());
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t12_disconnect_in_live_merge() {
    interruption("merging")
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t12_disconnect_after_script_side_effect() {
    interruption("Update recorded.")
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t12_transport_timeout_after_script_start() {
    interruption("timeout")
}
