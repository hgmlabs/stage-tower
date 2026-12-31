use super::*;
use crate::remote::inspect::{Inspection, Reference, Side, View};

fn read(master: &Master, reference: &Reference, view: View) -> Result<Value> {
    let response: Inspection = call(
        &master.socket(),
        Request::Inspect {
            reference: reference.clone(),
            view,
        },
    )?;
    Ok(serde_json::to_value(response).unwrap())
}

fn assert_stats(item: &Value, files: u32, additions: u64, deletions: u64) {
    assert_eq!(item["files"], files);
    assert_eq!(item["additions"], additions);
    assert_eq!(item["deletions"], deletions);
}

fn files(commit: &str) -> View {
    View::Files {
        commit: commit.into(),
    }
}

fn patch(commit: &str, file: u32) -> View {
    View::Patch {
        commit: commit.into(),
        file,
    }
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t03_commit_pages_local_remote_and_stale_tips_are_read_only() {
    let (master, root) = fresh();
    fixture_step(
        &root,
        "git(a,'branch','feature/cart','origin/trunk')\nprint('true')",
    );
    let listing: Listing = call(
        &master.socket(),
        Request::Branches {
            path: format!("{root}/Shop A"),
        },
    )
    .unwrap();
    let branch = listing
        .branches
        .iter()
        .find(|b| b.name == "feature/cart")
        .unwrap();
    let remote = Reference {
        root: listing.root,
        side: Side::Remote,
        name: branch.name.clone(),
        tip: branch.remote.clone().unwrap(),
    };
    let local = Reference {
        side: Side::Local,
        tip: branch.local.clone().unwrap(),
        ..remote.clone()
    };
    fixture_step(&root, DIRTY);
    let before = fixture_step(&root, INSPECT);
    let page = read(&master, &remote, View::Commits { offset: 0 }).unwrap();
    assert_eq!(page["more"], false);
    assert_eq!(page["items"][0]["id"], remote.tip);
    assert_eq!(page["items"][0]["author"], "Tower Lab");
    assert_eq!(page["items"][1]["subject"], "initial");
    assert_stats(&page["items"][0], 1, 1, 1);
    assert_stats(&page["items"][1], 3, 4, 0);
    assert_eq!(
        read(&master, &local, View::Commits { offset: 0 }).unwrap()["items"][0]["subject"],
        "trunk"
    );
    assert!(read(&master, &remote, files(&local.tip)).is_err());
    assert!(read(&master, &remote, files("--help")).is_err());
    assert!(read(&master, &remote, patch(&remote.tip, 1)).is_err());
    let initial = page["items"][1]["id"].as_str().unwrap();
    let first = read(&master, &remote, files(initial)).unwrap();
    assert_eq!(first["parents"], json!([]));
    assert_eq!(first["items"].as_array().unwrap().len(), 3);
    assert_eq!(first["items"][2]["path"], "src/price");
    assert!(read(&master, &remote, patch(initial, 2)).unwrap()["text"]
        .as_str()
        .unwrap()
        .contains("+original"));
    let change = read(&master, &remote, patch(&remote.tip, 0)).unwrap();
    assert!(change["text"]
        .as_str()
        .unwrap()
        .contains("-original\n+cart"));
    assert!(!change["text"].as_str().unwrap().contains("+change"));
    assert_eq!(before, fixture_step(&root, INSPECT));
    let new = fixture_step(
        &root,
        r#"
parent=git(a,'rev-parse','feature/cart')
for i in range(41):
    parent=git(a,'commit-tree','HEAD^{tree}','-p',parent,'-m','empty '+str(i))
git(a,'branch','-f','feature/cart',parent)
print(json.dumps(parent))"#,
    );
    assert!(read(&master, &local, View::Commits { offset: 0 })
        .unwrap_err()
        .contains("Refresh"));
    assert!(read(&master, &local, patch(&local.tip, 0)).is_err());
    let newer = Reference {
        tip: new.as_str().unwrap().into(),
        ..local
    };
    let first = read(&master, &newer, View::Commits { offset: 0 }).unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 40);
    assert_eq!(first["more"], true);
    for item in first["items"].as_array().unwrap() {
        assert_stats(item, 0, 0, 0);
    }
    assert_eq!(
        read(&master, &newer, files(&newer.tip)).unwrap()["items"],
        json!([])
    );
    let next = read(&master, &newer, View::Commits { offset: 40 }).unwrap();
    assert_eq!(next["items"][0]["subject"], "empty 0");
    assert_eq!(next["more"], false);
    assert_stats(&next["items"][0], 1, 0, 1);
    assert_stats(&next["items"][1], 1, 1, 0);
    assert_stats(&next["items"][2], 3, 4, 0);
    fixture_step(&root, "git(a,'branch','-D','feature/cart')\nprint('true')");
    assert!(read(&master, &newer, files(&newer.tip)).is_err());
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t13_commit_paths_binary_merges_and_large_diffs() {
    let (master, root) = fresh();
    let values = fixture_step(
        &root,
        r#"
git(a,'mv','readme','new name')
(a/'src'/'price').unlink()
(a/'src'/'price').mkdir()
(a/'src'/'price'/'value').write_text('new child price\n')
(a/'*.txt').write_text('literal <img>\x1b[0m\n')
(a/'other.txt').write_text('unrelated contents\n')
(a/'tab\tand\nnewline').write_text('a\nb\n')
(a/'binary').write_bytes(b'\0not text')
(a/'many').write_bytes(b'a\n'*5000)
(a/'large').write_bytes(b'x'*300000)
git(a,'add','-A')
git(a,'commit','-m','subject <script> \u202e')
changed=git(a,'rev-parse','HEAD')
git(a,'merge','--no-ff','-m','merge','origin/fix/tax')
git(a,'config','diff.external','false')
git(a,'config','diff.demo.textconv','false')
(a/'.git/info/attributes').write_text('*.txt diff=demo\n')
print(json.dumps([changed,git(a,'rev-parse','HEAD')]))"#,
    );
    let reference = Reference {
        root: format!("{root}/Shop A"),
        side: Side::Local,
        name: "main".into(),
        tip: values[1].as_str().unwrap().into(),
    };
    let before = fixture_step(&root, INSPECT);
    let page = read(&master, &reference, View::Commits { offset: 0 }).unwrap();
    assert!(!page.to_string().contains('\u{202e}'));
    assert_stats(&page["items"][0], 1, 1, 0);
    let edited = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == values[0])
        .unwrap();
    // The rename and binary count as one file each, without text changes.
    assert_stats(edited, 9, 5006, 1);
    let merge = read(&master, &reference, files(&reference.tip)).unwrap();
    assert_eq!(merge["parents"].as_array().unwrap().len(), 2);
    assert_eq!(merge["parents"][0], values[0]);
    assert_eq!(merge["items"].as_array().unwrap().len(), 1);
    assert_eq!(merge["items"][0]["path"], "tax");
    assert!(
        read(&master, &reference, patch(&reference.tip, 0)).unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("+tax")
    );
    let commit = values[0].as_str().unwrap();
    let changes = read(&master, &reference, files(commit)).unwrap();
    let items = changes["items"].as_array().unwrap();
    assert_eq!(items.len(), 9);
    let index = |name: &str| items.iter().position(|item| item["path"] == name).unwrap();
    let get = |name: &str| read(&master, &reference, patch(commit, index(name) as u32));
    assert_eq!(items[index("new name")]["previous"], "readme");
    assert_eq!(items[index("src/price")]["status"], "D");
    assert!(get("new name").unwrap()["text"]
        .as_str()
        .unwrap()
        .contains("rename from readme"));
    let deletion = get("src/price").unwrap();
    let text = deletion["text"].as_str().unwrap();
    assert!(text.contains("-original") && !text.contains("new child price"));
    assert!(get("src/price/value").unwrap()["text"]
        .as_str()
        .unwrap()
        .contains("+new child price"));
    assert_eq!(
        get("binary").unwrap(),
        json!({"kind":"patch","binary":true,"text":""})
    );
    assert!(get("many").unwrap_err().contains("4,000"));
    assert!(get("large").unwrap_err().contains("too large"));
    let literal = get("*.txt").unwrap();
    let text = literal["text"].as_str().unwrap();
    assert!(
        text.contains("+literal <img>") && !text.contains("unrelated") && !text.contains('\x1b')
    );
    assert_eq!(before, fixture_step(&root, INSPECT));
}
