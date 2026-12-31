use super::*;

#[test]
#[ignore = "requires disposable SSH lab"]
fn t11_success_exit_and_git_contract() {
    for (script, expected, code) in [
        ("update shop", "succeeded", 0),
        ("exit-seven", "failed", 7),
        ("change-git", "violation", 0),
    ] {
        let (master, root) = fresh();
        let invalid = selection(
            &master,
            &root,
            "master",
            "trunk",
            &["fix/tax"],
            "nonexecutable",
        );
        let before = fixture_step(&root, INSPECT);
        assert!(preview(&master, invalid).is_err());
        assert_eq!(before, fixture_step(&root, INSPECT));
        let inputs = selection(
            &master,
            &root,
            "master",
            "trunk",
            &["feature/cart", "fix/tax"],
            script,
        );
        let review = preview(&master, inputs).unwrap();
        let result = deploy(&master, &review).unwrap();
        assert_eq!(result["git"], "succeeded");
        assert_eq!(result["script"], expected, "{}", result["reason"]);
        assert_eq!(result["exitCode"], code);
        assert_eq!(result["outcome"] == "succeeded", expected == "succeeded");
        assert_eq!(result["gitCommit"], result["merges"][1]["after"]);
        assert!(
            result["scriptStartedAt"].as_u64().unwrap()
                <= result["scriptEndedAt"].as_u64().unwrap()
        );
        assert!(deploy(&master, &review).is_err());
        let after = fixture_step(&root, INSPECT);
        let calls = after["calls"].as_str().unwrap();
        assert_eq!(calls.lines().count(), 1);
        let call: Value = serde_json::from_str(calls).unwrap();
        assert_eq!(call["script"], script);
        assert_eq!(call["branch"], "trunk");
        assert_eq!(call["folder"], review.selection.root);
        assert_eq!(call["commit"], result["gitCommit"]);
        assert_eq!(call["commit"], after["a"][0]);
        assert_eq!(after["a"][4] != "", expected == "violation");
        assert_eq!(before["origin"], after["origin"]);
        assert_eq!(run_record(&root, &review), result);
    }
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t11_replace_after_merge_blocks_script() {
    let (master, root) = fresh();
    let review = approved(&master, &root);
    let result = interrupted_run(
        &root,
        &review,
        r#"
original=worker['execute_script']
def swap(run):
    with (root/'update shop').open('a') as f: f.write('# changed\n')
    original(run)
worker['execute_script']=swap"#,
    );
    assert_eq!(result["git"], "succeeded");
    assert_eq!(result["script"], "skipped");
    assert!(result["reason"]
        .as_str()
        .unwrap()
        .contains("Script changed"));
    assert_eq!(fixture_step(&root, INSPECT)["calls"], "");
}
