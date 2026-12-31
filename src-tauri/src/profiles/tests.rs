use super::*;
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt};

fn sample(port: u16) -> Profile {
    serde_json::from_value(json!({
        "name": format!("Lab {port}"), "host": "127.0.0.1", "port": port,
        "username": format!("test{port}"), "authentication": "automatic"
    }))
    .unwrap()
}

#[test]
fn saves_two_disconnected_profiles_offline() {
    let dir = tempfile::tempdir().unwrap();
    let store = Storage::open(dir.path().into()).unwrap();
    let one = add(&store, sample(2222)).unwrap();
    let two = add(&store, sample(2223)).unwrap();
    assert_ne!(one.id, two.id);
    assert_eq!(read(&store).unwrap(), vec![one, two]);
    let file = store.path(FILE);
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let raw = fs::read_to_string(file).unwrap();
    assert!(!["password", "secret", "connected", "passphrase", "token"]
        .iter()
        .any(|field| raw.contains(field)));
}

#[test]
fn rejects_invalid_settings_and_extra_fields() {
    let profile = serde_json::to_value(sample(22)).unwrap();
    for (key, bad) in [
        ("name", json!(" ")),
        ("username", json!("")),
        ("username", json!("-F")),
        ("host", json!("")),
        ("host", json!("192.168.1.999")),
        ("host", json!("value;date")),
        ("host", json!("a\nHost *")),
        ("port", json!(0)),
        ("port", json!(65536)),
        ("port", json!(-1)),
        ("port", json!(2.5)),
        ("port", json!("22")),
        ("password", json!("denied")),
        ("authentication", json!("unknown")),
    ] {
        let mut invalid = profile.clone();
        invalid[key] = bad;
        assert!(
            !serde_json::from_value::<Profile>(invalid).is_ok_and(|p| p.validate().is_ok()),
            "{key}"
        );
    }
    for host in [
        "localhost",
        "staging.example",
        "2001:db8::1",
        "::1",
        "127.0.0.1",
    ] {
        assert!(valid_host(host));
    }
    for port in [1, 65535] {
        sample(port).validate().unwrap();
    }
}

#[test]
fn invalid_storage_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Storage::open(dir.path().into()).unwrap();
    fs::write(store.path(FILE), "corrupt").unwrap();
    assert!(add(&store, sample(22)).is_err());
    assert_eq!(fs::read_to_string(store.path(FILE)).unwrap(), "corrupt");
}

#[test]
fn reopen_edit_one_remove_one_preserve_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let store = Storage::open(dir.path().into()).unwrap();
    let one = add(&store, sample(2222)).unwrap();
    let two = add(&store, sample(2223)).unwrap();
    drop(store);
    let fresh = Storage::open(dir.path().into()).unwrap();
    assert_eq!(read(&fresh).unwrap(), vec![one.clone(), two.clone()]);
    let changed = edit(&fresh, one.id, sample(2224)).unwrap();
    assert_eq!(one.id, changed.id);
    assert_eq!(read(&fresh).unwrap(), vec![changed, two.clone()]);
    remove(&fresh, one.id).unwrap();
    assert!(remove(&fresh, one.id).is_err());
    assert!(edit(&fresh, one.id, sample(22)).is_err());
    assert_eq!(read(&fresh).unwrap(), vec![two]);
}

#[test]
fn empty_projects_and_previous_connections_are_preserved_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = Storage::open(dir.path().into()).unwrap();
    assert!(Catalog::load(&store).unwrap().projects.is_empty());
    let id = Uuid::new_v4();
    let previous = json!([{"id": id, "profile": sample(2222)}]);
    store.write(FILE, &previous).unwrap();
    let bytes = fs::read(store.path(FILE)).unwrap();
    let catalog = Catalog::load(&store).unwrap();
    assert_eq!(catalog.projects[0].name, "Existing servers");
    assert_eq!(catalog.servers[0].id, id);
    assert_eq!(catalog.servers[0].profile, sample(2222));
    assert_eq!(catalog.servers[0].project_id, catalog.projects[0].id);
    for name in [
        "",
        "   ",
        "existing SERVERS",
        "line\nbreak",
        &"a".repeat(81),
    ] {
        assert!(Catalog::create(&store, name.into()).is_err());
    }
    assert_eq!(fs::read(store.path(FILE)).unwrap(), bytes);
    let created = Catalog::create(&store, "  Commerce  ".into()).unwrap();
    let reopened = Catalog::load(&Storage::open(dir.path().into()).unwrap()).unwrap();
    assert_eq!(reopened.projects.len(), 2);
    assert_eq!(reopened.projects[1].name, "Commerce");
    assert_eq!(reopened.projects[1], created);
    assert_eq!(reopened.projects[0], catalog.projects[0]);
    assert_eq!(reopened.servers, catalog.servers);
}

#[test]
fn tags_and_projects_save_offline_and_reject_invalid_input() {
    let dir = tempfile::tempdir().unwrap();
    let store = Storage::open(dir.path().into()).unwrap();
    let a = Catalog::create(&store, "Commerce".into()).unwrap();
    let b = Catalog::create(&store, "Operations".into()).unwrap();
    let first = add_to(
        &store,
        a.id,
        sample(2222),
        vec!["Blue".into(), "API".into()],
    )
    .unwrap();
    let second = add_to(
        &store,
        b.id,
        sample(2223),
        vec!["Blue".into(), "Avrupa".into()],
    )
    .unwrap();
    assert_ne!(first.project_id, second.project_id);
    assert_eq!(first.tags, ["Blue", "API"]);
    let prior = fs::read(store.path(FILE)).unwrap();
    assert!(add_to(&store, Uuid::new_v4(), sample(22), vec![]).is_err());
    for bad in [
        vec!["".into()],
        vec!["a".repeat(33)],
        vec![" api".into()],
        vec!["api,blue".into()],
        vec!["TEST".into(), "Test".into()],
        vec!["x\nx".into()],
        (0..21).map(|i| i.to_string()).collect(),
    ] {
        assert!(add_to(&store, a.id, sample(2224), bad).is_err());
    }
    assert_eq!(fs::read(store.path(FILE)).unwrap(), prior);
    assert_eq!(
        read(&Storage::open(dir.path().into()).unwrap()).unwrap(),
        vec![first, second]
    );
}

#[test]
fn move_edit_and_remove_only_empty_projects() {
    let dir = tempfile::tempdir().unwrap();
    let store = Storage::open(dir.path().into()).unwrap();
    let a = Catalog::create(&store, "Commerce".into()).unwrap();
    let b = Catalog::create(&store, "Operations".into()).unwrap();
    let one = add_to(&store, a.id, sample(2222), vec!["stage".into()]).unwrap();
    let two = add_to(&store, b.id, sample(2223), vec!["ops".into()]).unwrap();
    let bytes = fs::read(store.path(FILE)).unwrap();
    assert!(Catalog::remove(&store, a.id).is_err());
    assert!(Catalog::rename(&store, b.id, "commerce".into()).is_err());
    assert!(update(&store, one.id, one.profile.clone(), Uuid::new_v4(), vec![]).is_err());
    assert!(update(&store, one.id, one.profile.clone(), b.id, vec!["".into()]).is_err());
    assert_eq!(fs::read(store.path(FILE)).unwrap(), bytes);
    let moved = update(
        &store,
        one.id,
        one.profile.clone(),
        b.id,
        vec!["frontend".into()],
    )
    .unwrap();
    assert_eq!(moved.project_id, b.id);
    assert_eq!(moved.id, one.id);
    assert_eq!(moved.profile, one.profile);
    assert_eq!(moved.tags, ["frontend"]);
    let renamed = Catalog::rename(&store, b.id, "Platform".into()).unwrap();
    Catalog::remove(&store, a.id).unwrap();
    assert!(Catalog::remove(&store, a.id).is_err());
    assert!(Catalog::remove(&store, b.id).is_err());
    let new = Catalog::load(&Storage::open(dir.path().into()).unwrap()).unwrap();
    assert_eq!(new.projects, [renamed]);
    assert_eq!(new.servers, [moved, two]);
}
