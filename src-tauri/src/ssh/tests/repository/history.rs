use super::*;
use crate::remote::{
    deploy::{Outcome, Record},
    history::{self as ledger, Endpoint},
    status::{self, Inspection},
};

const CRASH: &str = r#"
execute=worker['deploy']
def stop(run):
    run.data.update(script='starting')
    run.step('scriptStarting')
    raise InterruptedError('test interruption')
def interrupt(approved):
    try:execute(approved)
    except InterruptedError:
        return json.loads((Path.home()/'.local/state/deploy-tower/runs'/approved['id']/'status.json').read_text())
worker['execute_script']=stop
worker['deploy']=interrupt"#;

#[test]
#[ignore = "requires disposable SSH lab"]
fn dt23_history_restart_and_unknown() {
    let temp = tempfile::tempdir().unwrap();
    let reopen = || Storage::open(temp.path().to_path_buf()).unwrap();
    let store = reopen();
    let mut profile = fixture().profile;
    profile.name = "Loopback lab".into();
    let server = profiles::add(&store, profile).unwrap();
    let endpoint = Endpoint::get(&store, server.id).unwrap();
    let mut checks = Vec::new();
    for (script, wanted) in [
        ("loud", "succeeded"),
        ("exit-seven", "failed"),
        ("update shop", "unknown"),
    ] {
        let (master, root) = fresh();
        let review = preview(
            &master,
            selection(
                &master,
                &root,
                "master",
                "trunk",
                &["feature/cart", "fix/tax"],
                script,
            ),
        )
        .unwrap();
        ledger::begin(&store, endpoint.clone(), &review).unwrap();
        if wanted == "unknown" {
            let interrupted = interrupted_run(&root, &review, CRASH);
            assert_eq!(interrupted["outcome"], "running");
            assert_eq!(interrupted["script"], "starting");
        } else {
            let receipt = deploy(&master, &review).unwrap();
            assert_eq!(receipt["outcome"], wanted);
            let record: Record = serde_json::from_value(receipt).unwrap();
            ledger::update(&store, &record).unwrap();
        }
        checks.push((root, review, wanted));
    }
    drop(store);
    let store = reopen();
    let entries = ledger::entries(&store).unwrap();
    assert_eq!(entries.len(), 3);
    let raw = fs::read_to_string(store.path("runs.json")).unwrap();
    for private in [
        "TEST_SECRET",
        "password=",
        "PRIVATE KEY",
        "Update recorded.",
        "identityFile",
        "output",
        "stdout",
        "<script>",
    ] {
        assert!(!raw.contains(private));
    }
    for (root, review, wanted) in &checks {
        let entry = ledger::find(&store, &endpoint, review.id).unwrap();
        let local = serde_json::to_value(&entry.record).unwrap();
        let server = run_record(root, review);
        assert_eq!(local["outcome"], *wanted);
        for key in [
            "id",
            "repository",
            "root",
            "sources",
            "base",
            "old",
            "target",
            "headBefore",
        ] {
            assert_eq!(local[key], server[key]);
        }
        if *wanted != "unknown" {
            assert_eq!(local, server);
        }
    }
    if std::env::var_os("DEPLOY_TOWER_EXPORT_HISTORY").is_some() {
        let path = lab().join("desktop-history");
        std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700)
            .create(&path)
            .unwrap();
        for name in ["servers.json", "runs.json"] {
            fs::copy(store.path(name), path.join(name)).unwrap();
        }
        fs::copy(lab().join("known_hosts"), path.join("known_hosts")).unwrap();
    }
    let unknown = &entries[0].record;
    assert!(matches!(unknown.outcome, Outcome::Unknown));
    let master = login(&server, &lab().join("known_hosts")).unwrap();
    let current = call::<Inspection>(&master.socket(), status::request(unknown)).unwrap();
    assert_eq!(current.active, Some(unknown.id));
    assert!(!current.locked);
    let mut next = checks[2].1.clone();
    next.id = Uuid::new_v4();
    assert!(ledger::available(&store, &endpoint, &next).is_err());
    assert!(deploy(&master, &next).unwrap()["reason"]
        .as_str()
        .unwrap()
        .contains("earlier run"));
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn dt23_manual_acknowledgement_never_replays() {
    let (master, root) = fresh();
    let review = approved(&master, &root);
    interrupted_run(&root, &review, CRASH);
    let unknown = Record::pending(&review, 0);
    let inspect = || call::<Inspection>(&master.socket(), status::request(&unknown)).unwrap();
    let current = inspect();
    let ack = |head: String| {
        call::<Value>(
            &master.socket(),
            Request::Acknowledge {
                id: review.id,
                path: unknown.root.clone(),
                repository: unknown.repository.clone(),
                branch: current.branch.clone(),
                head,
                dirty: current.dirty,
            },
        )
    };
    assert!(ack("0".repeat(40)).is_err());
    assert_eq!(inspect().active, Some(unknown.id));
    assert_eq!(ack(current.head).unwrap()["id"], review.id.to_string());
    assert!(inspect().active.is_none());
    assert!(deploy(&master, &review).is_err());
    assert_eq!(fixture_step(&root, INSPECT)["calls"], "");
}
