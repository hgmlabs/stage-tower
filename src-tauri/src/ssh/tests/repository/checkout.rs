use super::*;

#[test]
#[ignore = "requires disposable SSH lab"]
fn t05_verified_base_for_local_and_remote_only_targets() {
    for (base, target) in [("master", "trunk"), ("main", "main"), ("master", "release")] {
        let (master, root) = fresh();
        let selection = selection(
            &master,
            &root,
            base,
            target,
            &["feature/cart"],
            "update shop",
        );
        if target == "trunk" {
            assert!(selection.target.local.is_none());
            assert_ne!(
                selection.target.remote.as_ref(),
                Some(&selection.base.commit)
            );
        } else {
            assert!(selection.target.local.is_some());
        }
        let review = preview(&master, selection).unwrap();
        let before = fixture_step(&root, INSPECT);
        let result = deploy(&master, &review).unwrap();
        assert_eq!(
            result["outcome"], "succeeded",
            "{base} -> {target} {}",
            result["reason"]
        );
        assert_eq!(result["checkout"]["branch"], target);
        assert_eq!(result["checkout"]["commit"], review.selection.base.commit);
        if let Some(first) = result["merges"].as_array().unwrap().first() {
            assert_eq!(first["before"], review.selection.base.commit);
            assert_eq!(first["branch"], target);
        }
        let after = fixture_step(&root, INSPECT);
        assert_eq!(after["a"][1], target);
        assert_eq!(before["origin"], after["origin"]);
        assert_eq!(before["b"], after["b"]);
        fixture_step(
            &root,
            &format!(
                r#"
assert (a/'master-only').exists() == ({base:?}=='master')
assert not (a/'trunk-only').exists()
for name in ['main','release']:
    if name=={target:?}:continue
    expected='origin/main' if name=='main' else 'origin/trunk'
    assert git(a,'rev-parse',name)==git(a,'rev-parse',expected)
print('true')"#
            ),
        );
    }
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t05_wrong_branch_or_commit_stops_first_merge() {
    for (fault, expected) in [
        (
            "git(a,'checkout','-q','--detach','HEAD')",
            "Wrong checkout branch",
        ),
        (
            "git(a,'reset','--hard','origin/trunk')",
            "Unexpected target commit",
        ),
    ] {
        let (_master, root) = fresh();
        let review = approved(&_master, &root);
        let result = interrupted_run(
            &root,
            &review,
            &format!(
                r#"
original=worker['verify_position']
def intercept(folder,target,commit):
    if target=='release':
        {fault}
    return original(folder,target,commit)
worker['verify_position']=intercept"#
            ),
        );
        assert_eq!(result["outcome"], "failed");
        assert!(result["reason"].as_str().unwrap().contains(expected));
        assert!(result["merges"].as_array().unwrap().is_empty());
        assert_eq!(fixture_step(&root, INSPECT)["calls"], "");
    }
}
