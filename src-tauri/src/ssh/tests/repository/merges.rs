use super::*;

fn sequence(master: &Master, root: &str, names: &[&str]) -> Value {
    let inputs = selection(master, root, "main", "release", names, "update shop");
    let review = preview(master, inputs).unwrap();
    let before = fixture_step(root, INSPECT);
    let result = deploy(master, &review).unwrap();
    assert_eq!(result["git"], "succeeded", "{}", result["reason"]);
    assert_eq!(result["merges"].as_array().unwrap().len(), names.len());
    let mut parent = review.selection.base.commit.clone();
    for (index, name) in names.iter().enumerate() {
        let item = &result["merges"][index];
        let source = &review.selection.sources[index];
        assert_eq!(item["name"], *name);
        assert_eq!(item["commit"], source.commit);
        assert_eq!(item["before"], parent);
        let after = item["after"].as_str().unwrap();
        if item["outcome"] == "merged" {
            let parents = fixture_step(
                root,
                &format!("print(json.dumps(git(a,'show','-s','--format=%P','{after}').split()))"),
            );
            assert_eq!(parents, json!([parent, source.commit]));
        } else {
            assert_eq!(item["outcome"], "skipped");
            assert_eq!(after, parent);
        }
        parent = after.to_owned();
    }
    let after = fixture_step(root, INSPECT);
    assert_eq!(after["a"][0], parent);
    assert_eq!(after["a"][1], "release");
    assert_eq!(result["finalCommit"], parent);
    assert_eq!(after["a"][4], "");
    assert_eq!(before["b"], after["b"]);
    assert_eq!(before["origin"], after["origin"]);
    assert_eq!(run_record(root, &review), result);
    result
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t06_order_and_new_base_replace_prior_merges() {
    let (master, root) = fresh();
    let first = sequence(&master, &root, &["feature/cart", "fix/tax"]);
    fixture_step(
        &root,
        r#"
assert (a/'tax').is_file() and (a/'src/price').read_text()=='cart\n'
seed=root/'Seed A'
git(seed,'checkout','main')
(seed/'new-base').write_text('advanced')
git(seed,'add','new-base')
git(seed,'commit','-m','advance base')
git(bare,'fetch',str(seed),'refs/heads/main:refs/heads/main')
print('true')"#,
    );
    let second = sequence(&master, &root, &["feature/cart"]);
    assert_ne!(first["base"], second["base"]);
    assert_eq!(second["old"], first["finalCommit"]);
    fixture_step(
        &root,
        r#"
assert not (a/'tax').exists()
assert (a/'new-base').read_text()=='advanced'
assert (a/'src/price').read_text()=='cart\n'
print('true')"#,
    );
    let third = sequence(&master, &root, &["fix/tax", "feature/cart"]);
    assert_eq!(third["base"], second["base"]);
    assert_eq!(third["old"], second["finalCommit"]);
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t07_bad_sources_and_ancestor_skip() {
    let (master, root) = fresh();
    let before = fixture_step(&root, INSPECT);
    for names in [
        vec![],
        vec!["master"],
        vec!["trunk"],
        vec!["feature/cart", "feature/cart"],
    ] {
        let invalid = selection(&master, &root, "master", "trunk", &names, "update shop");
        assert!(preview(&master, invalid).is_err());
    }
    let mut local_only = selection(
        &master,
        &root,
        "master",
        "trunk",
        &["feature/cart"],
        "update shop",
    );
    local_only.sources[0].name = "release".into();
    assert!(preview(&master, local_only).is_err());
    assert_eq!(before, fixture_step(&root, INSPECT));
    let valid = sequence(&master, &root, &["fix/included"]);
    assert_eq!(valid["merges"][0]["outcome"], "skipped");
    assert_eq!(valid["finalCommit"], valid["base"]["commit"]);
    assert_eq!(valid["script"], "succeeded");
    assert_eq!(
        fixture_step(&root, INSPECT)["calls"]
            .as_str()
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t10_abort_second_merge_preserves_first_skips_rest() {
    let (master, root) = fresh();
    let inputs = selection(
        &master,
        &root,
        "main",
        "release",
        &["feature/cart", "fix/conflict", "feature/third"],
        "update shop",
    );
    let review = preview(&master, inputs).unwrap();
    let before = fixture_step(&root, INSPECT);
    let result = deploy(&master, &review).unwrap();
    assert_eq!(result["git"], "failed");
    assert_eq!(result["script"], "skipped");
    assert_eq!(result["manual"], true);
    assert_eq!(result["merges"].as_array().unwrap().len(), 2);
    assert_eq!(result["merges"][0]["outcome"], "merged");
    assert_eq!(result["merges"][1]["name"], "fix/conflict");
    assert_eq!(result["merges"][1]["conflicts"], json!(["src/price"]));
    assert_eq!(result["merges"][1]["outcome"], "aborted");
    assert_eq!(result["finalCommit"], result["merges"][0]["after"]);
    let after = fixture_step(&root, INSPECT);
    assert_eq!(after["a"][0], result["finalCommit"]);
    assert_eq!(after["a"][1], "release");
    assert_eq!(after["a"][4], "");
    assert_eq!(after["b"], before["b"]);
    assert_eq!(after["origin"], before["origin"]);
    assert_eq!(after["calls"], "");
    fixture_step(
        &root,
        r#"
assert (a/'src/price').read_text()=='cart\n'
assert not (a/'third').exists() and not (a/'.git/MERGE_HEAD').exists()
print('true')"#,
    );
}
