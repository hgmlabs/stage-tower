use super::*;

#[test]
#[ignore = "requires disposable SSH lab"]
fn t08_confirm_and_protect_untracked_and_ignored() {
    let (master, root) = fresh();
    fixture_step(&root, DIRTY);
    let review = approved(&master, &root);
    let before = fixture_step(&root, INSPECT);
    let result = deploy(&master, &review).unwrap();
    assert_eq!(result["outcome"], "succeeded", "{}", result["reason"]);
    assert!(result["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|step| step["name"] == "clean"));
    let after = fixture_step(&root, INSPECT);
    assert_eq!(after["a"][4], "");
    assert_eq!(before["b"], after["b"]);
    assert_eq!(before["origin"], after["origin"]);
    for path in [".env", "cache/ignored"] {
        assert_eq!(before["a"][5][path], after["a"][5][path]);
    }
    let backup = result["backup"].as_str().unwrap();
    assert_eq!(
        backup,
        format!(
            "/home/lab/.local/state/deploy-tower/runs/{}/untracked",
            review.id
        )
    );
    let ok = fixture_step(
        &root,
        &format!(
            r#"
backup=Path({backup:?})
assert (backup.stat().st_mode & 0o777)==0o700
assert (backup/'notes'/'file one').read_text()=='keep this\n'
assert not (a/'notes'/'file one').exists()
assert (a/'readme').read_text()=='A\n'
assert (a/'src'/'price').read_text() in ['original\n','cart\n']
print('true')"#
        ),
    );
    assert_eq!(ok, true);
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t08_block_file_and_directory_collisions() {
    for case in [
        "ignored",
        "file",
        "prefix",
        "directory",
        "parent",
        "empty",
        "current",
        "ignored_directory",
    ] {
        let (master, root) = fresh();
        fixture_step(&root, DIRTY);
        fixture_step(
            &root,
            &format!(
                r#"
case={case:?}
seed=root/'Seed A'
if case=='file':(a/'tax').write_text('ordinary')
if case=='directory':
    (a/'tax').mkdir()
    (a/'tax'/'extra').write_text('keep')
if case=='empty':(a/'tax').mkdir()
if case=='current':git(a,'rm','--cached','-f','readme')
if case in ['ignored','prefix','parent','ignored_directory']:
    git(seed,'checkout','fix/tax')
    path={{'ignored':'.env','prefix':'notes','parent':'extra/inside','ignored_directory':'cache/ignored'}}[case]
    if case=='parent':(a/'extra').write_text('ordinary file')
    (seed/path).parent.mkdir(parents=True,exist_ok=True)
    (seed/path).write_text('incoming')
    git(seed,'add','-f',path)
    git(seed,'commit','-m','collision')
    git(bare,'fetch',str(seed),'refs/heads/fix/tax:refs/heads/fix/tax')
print('true')"#
            ),
        );
        let review = approved(&master, &root);
        let before = fixture_step(&root, INSPECT);
        let result = deploy(&master, &review).unwrap();
        assert_eq!(result["outcome"], "failed", "{case}");
        assert!(
            result["reason"].as_str().unwrap().contains("collision"),
            "{case} {}",
            result["reason"]
        );
        assert_eq!(result["phase"], "protect");
        assert!(result["backup"].is_null());
        assert_eq!(before, fixture_step(&root, INSPECT), "{case}");
    }
}
