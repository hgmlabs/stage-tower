use super::*;

#[test]
#[ignore = "requires disposable SSH lab"]
fn t02_terminal_keeps_the_repo_and_revokes_staged_and_inflight_reviews() {
    let (master, root) = fresh();
    let mut review = approved(&master, &root);
    let folder = &review.selection.root;
    let mut draft = Draft::default();
    let revision = draft.reset().unwrap();
    draft.select(revision, folder.clone()).unwrap();
    review.id = draft.prepare(folder).unwrap();
    draft.stage(&review).unwrap();
    assert_eq!(draft.terminal_folder().as_ref(), Some(folder));
    draft.check_folder(folder).unwrap();
    assert!(draft.take(review.id).is_err());
    assert!(draft.stage(&review).is_err());
    review.id = draft.prepare(folder).unwrap();
    draft.stage(&review).unwrap();
    assert_eq!(draft.take(review.id).unwrap().id, review.id);
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t09_revalidate_before_writes_and_no_replay() {
    for (change, expected) in [
        (
            "git(bare,'update-ref','refs/heads/feature/cart','refs/heads/trunk')",
            "inputs changed",
        ),
        (
            "git(bare,'update-ref','refs/heads/master','refs/heads/trunk')",
            "inputs changed",
        ),
        (
            "with (root/'update shop').open('a') as f: f.write('# edited\\n')",
            "inputs changed",
        ),
        ("(root/'update shop').chmod(0o600)", "executable"),
        ("(a/'.git'/'rebase-merge').mkdir()", "operation is active"),
        ("git(a,'config','--unset','user.email')", "author"),
        (
            "git(a,'worktree','add','--quiet',str(root/'extra'),'release')",
            "another worktree",
        ),
        ("(a/'readme').write_text('other\\n')", "inputs changed"),
        (
            "(a/'notes'/'file one').write_text('other\\n')",
            "inputs changed",
        ),
        ("(a/'.env').write_text('changed\\n')", "inputs changed"),
        (
            "git(a,'branch','-f','release','origin/main')",
            "inputs changed",
        ),
    ] {
        let (master, root) = fresh();
        fixture_step(&root, DIRTY);
        let review = approved(&master, &root);
        fixture_step(&root, &format!("{change}\nprint('true')"));
        let before = fixture_step(&root, INSPECT);
        let result = deploy(&master, &review).unwrap();
        assert_eq!(result["outcome"], "failed", "{change}");
        assert_eq!(result["script"], "skipped");
        assert!(
            result["reason"].as_str().unwrap().contains(expected),
            "{change} yielded {}",
            result["reason"]
        );
        assert_eq!(result, run_record(&root, &review));
        assert!(deploy(&master, &review)
            .unwrap_err()
            .contains("already exists"));
        let after = fixture_step(&root, INSPECT);
        for key in ["b", "origin", "calls"] {
            assert_eq!(before[key], after[key]);
        }
        for index in [0, 1, 3, 4, 5] {
            assert_eq!(before["a"][index], after["a"][index]);
        }
        assert_eq!(after["calls"], "");
    }
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t09_shared_git_lock_and_invalidated_draft() {
    let (master, root) = fresh();
    fixture_step(&root, DIRTY);
    let mut review = approved(&master, &root);
    let mut draft = Draft::default();
    let revision = draft.reset().unwrap();
    draft
        .select(revision, review.selection.root.clone())
        .unwrap();
    review.id = draft.prepare(&review.selection.root).unwrap();
    draft.stage(&review).unwrap();
    let other = draft.reset().unwrap();
    draft.select(other, format!("{root}/Shop B")).unwrap();
    assert!(draft.take(review.id).is_err());
    let revision = draft.reset().unwrap();
    draft
        .select(revision, review.selection.root.clone())
        .unwrap();
    review.id = draft.prepare(&review.selection.root).unwrap();
    draft.stage(&review).unwrap();
    assert_eq!(draft.take(review.id).unwrap().id, review.id);
    assert!(draft.take(review.id).is_err());
    let before = fixture_step(&root, INSPECT);
    let owner = root.clone();
    let guard = thread::spawn(move || {
        fixture_step(
            &owner,
            r#"
import fcntl,time
common=os.open(a/'.git',os.O_DIRECTORY)
fcntl.flock(common,fcntl.LOCK_EX)
(root/'locked').touch()
for _ in range(200):
    if (root/'done').exists():break
    time.sleep(0.05)
os.close(common)
print('true')"#,
        )
    });
    for _ in 0..20 {
        if fixture_step(&root, "print(json.dumps((root/'locked').exists()))") == true {
            break;
        }
    }
    let result = deploy(&master, &review).unwrap();
    fixture_step(&root, "(root/'done').touch()\nprint('true')");
    guard.join().unwrap();
    assert!(result["reason"]
        .as_str()
        .unwrap()
        .contains("repository lock"));
    assert_eq!(before, fixture_step(&root, INSPECT));
}
