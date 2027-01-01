use super::*;
mod checkout;
mod guards;
mod history;
mod inspect;
mod merges;
mod progress;
mod protection;
mod recovery;
mod scripts;
mod user;
use crate::remote::{call, Directory, Repository, Request};
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

// Keep the fixture control channel separate from the app session under test.
// One authenticated connection per test thread also avoids simultaneous key exchange.
thread_local! {
    static LAB_CONTROL:Master=login(&fixture(),&lab().join("known_hosts")).unwrap();
}

fn lab_call(input: &[u8]) -> Value {
    let socket = LAB_CONTROL.with(Master::socket);
    let mut child = Command::new("/usr/bin/ssh")
        .args(["-F", "/dev/null", "-T", "-S"])
        .arg(socket)
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ProxyCommand=false",
            "--",
            "localhost",
            "python3 -I -",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    serde_json::from_slice(&result.stdout).unwrap()
}

fn fresh() -> (Master, String) {
    let root = lab_call(include_bytes!("../../../../tests/lab/repositories.py"))["root"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(root.starts_with("/home/lab/tower-"));
    (login(&fixture(), &lab().join("known_hosts")).unwrap(), root)
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t02_remote_folders_and_errors() {
    use crate::remote::RepositoryKind;
    let (master, root) = fresh();
    fixture_step(&root, "git(a,'worktree','add','--detach',str(root/'Linked tree'))\n(root/'fake.git').mkdir()\n(root/'fake.git'/'.git').write_text('broken pointer')\nprint('true')");
    let browse =
        |path: &str| call::<Directory>(&master.socket(), Request::Browse { path: path.into() });
    let resolve =
        |path: &str| call::<Repository>(&master.socket(), Request::Resolve { path: path.into() });
    assert!(browse(&master.home)
        .unwrap()
        .entries
        .iter()
        .any(|entry| entry.name == root.trim_start_matches("/home/lab/")));
    let listing = browse(&root).unwrap();
    assert_eq!(listing.path, root);
    let kind = |name: &str| {
        listing
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap()
            .repository
            .as_ref()
    };
    assert_eq!(kind("Shop A"), Some(&RepositoryKind::Checkout));
    assert_eq!(kind("Linked tree"), Some(&RepositoryKind::Checkout));
    assert_eq!(kind("A.git"), Some(&RepositoryKind::Bare));
    assert_eq!(kind("fake.git"), None);
    assert_eq!(kind("not a repository"), None);
    assert_eq!(kind("unreadable"), None);
    assert!(browse(&format!("{root}/unreadable"))
        .unwrap_err()
        .contains("Permission denied"));
    assert!(resolve(&format!("{root}/not a repository"))
        .unwrap_err()
        .contains("Git working folder"));
    assert!(resolve("relative").is_err());
    let repo = format!("{root}/Shop A");
    let children = browse(&repo).unwrap().entries;
    assert!(children
        .iter()
        .any(|entry| entry.name == "src" && entry.repository.is_none()));
    assert!(!children.iter().any(|entry| entry.name == ".git"));
    let child = resolve(&format!("{repo}/src")).unwrap();
    assert_eq!(child.root, repo);
    assert_ne!(child.root, child.selected);
    assert_eq!(resolve(&repo).unwrap().root, repo);
    assert_eq!(browse(&format!("{repo}/..")).unwrap().path, root);
}

fn fixture_step(root: &str, body: &str) -> Value {
    assert!(root
        .strip_prefix("/home/lab/tower-")
        .is_some_and(|suffix| !suffix.is_empty()
            && suffix
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')));
    let code=format!("{}\nroot=Path({root:?})\nassert (root/'.tower-fixture').is_file()\na=root/'Shop A'\nb=root/'Shop B'\nbare=root/'A.git'\n{body}\n",include_str!("../../../../tests/lab/repositories.py").split("if __name__ ==").next().unwrap());
    lab_call(code.as_bytes())
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t01_git_access_and_t03_branches() {
    use crate::remote::branches::Listing;
    let (master, root) = fresh();
    let list = |name| {
        call::<Listing>(
            &master.socket(),
            Request::Branches {
                path: format!("{root}/Shop {name}"),
            },
        )
    };
    let a = list("A").unwrap();
    let b = list("B").unwrap();
    assert_eq!(a.current.as_deref(), Some("main"));
    assert_eq!(b.primary.as_deref(), Some("master"));
    assert!(a
        .branches
        .iter()
        .any(|branch| branch.name == "feature/only-a"));
    assert!(!b
        .branches
        .iter()
        .any(|branch| branch.name == "feature/only-a"));
    assert!(!a.branches.iter().any(|branch| branch.name == "HEAD"));
    fixture_step(
        &root,
        r#"
git(bare,'update-ref','-d','refs/heads/feature/only-a')
git(a,'tag','fixture-tag')
git(a,'branch','feature/cart','origin/trunk')
print('true')"#,
    );
    let after = list("A").unwrap();
    assert!(!after
        .branches
        .iter()
        .any(|item| matches!(item.name.as_str(), "feature/only-a" | "fixture-tag")));
    let paired = after
        .branches
        .iter()
        .find(|b| b.name == "feature/cart")
        .unwrap();
    assert!(paired.local.is_some() && paired.remote.is_some() && paired.local != paired.remote);
    fixture_step(&root, "bare.chmod(0)\nprint('true')");
    assert!(list("A").unwrap_err().contains("Git cannot fetch"));
    assert!(list("B").is_ok());
    fixture_step(&root, "bare.chmod(0o700)\nprint('true')");
}

#[test]
#[ignore = "requires disposable SSH lab"]
fn t04_primary_defaults_and_missing_base() {
    use crate::remote::branches::Listing;
    let (master, root) = fresh();
    let list = || {
        call::<Listing>(
            &master.socket(),
            Request::Branches {
                path: format!("{root}/Shop A"),
            },
        )
        .unwrap()
    };
    for name in ["main", "master", "trunk", "feature/cart", "missing"] {
        fixture_step(
            &root,
            &format!("git(bare,'symbolic-ref','HEAD','refs/heads/{name}')\nprint('true')"),
        );
        let result = list();
        let expected = matches!(name, "main" | "master" | "trunk").then_some(name);
        assert_eq!(result.primary.as_deref(), expected);
    }
    fixture_step(&root, "for name in ['main','trunk','master']:\n    git(bare,'update-ref','-d','refs/heads/'+name)\nprint('true')");
    let missing = list();
    assert!(missing.primary.is_none());
    assert!(
        !missing.branches.iter().any(|branch| branch.remote.is_some()
            && matches!(branch.name.as_str(), "main" | "master" | "trunk"))
    );
}

use crate::remote::branches::Listing;
use crate::remote::review::{Draft, Pin, Review, Selection, Snapshot};

fn selection(
    master: &Master,
    root: &str,
    base: &str,
    target: &str,
    names: &[&str],
    script: &str,
) -> Selection {
    let listing: Listing = call(
        &master.socket(),
        Request::Branches {
            path: format!("{root}/Shop A"),
        },
    )
    .unwrap();
    from_listing(listing, root, base, target, names, script)
}

fn from_listing(
    listing: Listing,
    root: &str,
    base: &str,
    target: &str,
    names: &[&str],
    script: &str,
) -> Selection {
    let branch = |name: &str| {
        listing
            .branches
            .iter()
            .find(|b| b.name == name)
            .unwrap()
            .clone()
    };
    let pin = |name: &str| Pin {
        name: name.to_string(),
        commit: branch(name).remote.unwrap(),
    };
    Selection {
        root: listing.root,
        origin: listing.origin,
        base: pin(base),
        target: branch(target),
        sources: names.iter().map(|s| pin(s)).collect(),
        script: format!("{root}/{script}"),
    }
}

fn preview(master: &Master, selection: Selection) -> Result<Review> {
    let snapshot: Snapshot = call(
        &master.socket(),
        Request::Review {
            selection: Box::new(selection.clone()),
        },
    )?;
    Ok(Review {
        id: Uuid::new_v4(),
        selection,
        snapshot,
    })
}

const DIRTY: &str = r#"
(a/'readme').write_text('staged\n')
git(a,'add','readme')
(a/'readme').write_text('local\n')
(a/'src'/'price').write_text('change\n')
(a/'notes').mkdir()
(a/'notes'/'file one').write_text('keep this\n')
(a/'cache').mkdir()
(a/'cache'/'ignored').write_text('private\n')
print('true')"#;

const INSPECT: &str = r#"
import hashlib
def files(repo):
    return {str(p.relative_to(repo)):hashlib.sha256(p.read_bytes()).hexdigest() for p in repo.rglob('*')
            if '.git' not in p.parts and p.is_file()}
def inspect(repo):
    return [git(repo,'rev-parse','HEAD'),git(repo,'branch','--show-current'),git(repo,'show-ref'),
            git(repo,'ls-files','--stage'),git(repo,'status','--porcelain'),files(repo)]
print(json.dumps(dict(a=inspect(a),b=inspect(b),origin=git(bare,'show-ref'),calls=(root/'calls.jsonl').read_text())))"#;

#[test]
#[ignore = "requires disposable SSH lab"]
fn t08_cancel_review_keeps_files_index_and_branches() {
    let (master, root) = fresh();
    fixture_step(&root, DIRTY);
    let before = fixture_step(&root, INSPECT);
    let chosen = selection(
        &master,
        &root,
        "master",
        "trunk",
        &["feature/cart", "fix/tax"],
        "update shop",
    );
    let mut review = preview(&master, chosen.clone()).unwrap();
    assert_eq!(review.selection.base.name, "master");
    assert_eq!(review.selection.target.name, "trunk");
    assert_ne!(
        review.selection.target.remote.as_ref(),
        Some(&review.selection.base.commit)
    );
    assert_eq!(review.snapshot.staged, ["readme"]);
    assert_eq!(review.snapshot.unstaged, ["readme", "src/price"]);
    assert_eq!(review.snapshot.untracked, ["notes/file one"]);
    assert_eq!(review.snapshot.ignored, 2);
    let mut draft = Draft::default();
    let revision = draft.reset().unwrap();
    draft.select(revision, chosen.root.clone()).unwrap();
    review.id = draft.prepare(&chosen.root).unwrap();
    draft.stage(&review).unwrap();
    draft.cancel(review.id).unwrap();
    assert!(draft.stage(&review).is_err());
    let mut existing = chosen.clone();
    existing.target = selection(
        &master,
        &root,
        "master",
        "release",
        &["feature/cart"],
        "update shop",
    )
    .target;
    let existing = preview(&master, existing).unwrap();
    assert_eq!(
        existing.snapshot.lost,
        vec![existing.selection.target.local.unwrap()]
    );
    for script in [
        "relative".into(),
        format!("{root}/nonexecutable"),
        format!("{root}/missing"),
        format!("{root}/Shop A"),
    ] {
        let mut invalid = chosen.clone();
        invalid.script = script;
        assert!(preview(&master, invalid).is_err());
    }
    let after = fixture_step(&root, INSPECT);
    assert_eq!(before, after);
}

fn deploy(master: &Master, review: &Review) -> Result<Value> {
    let receipt: crate::remote::deploy::Record = crate::remote::transport::execute(
        &master.socket(),
        &Request::Deploy {
            review: Box::new(review.clone()),
        },
        Duration::from_secs(120),
        |_| Ok(()),
    )?;
    receipt.validate(review)?;
    Ok(serde_json::to_value(receipt).unwrap())
}

fn run_record(root: &str, review: &Review) -> Value {
    fixture_step(root,&format!("record=Path.home()/'.local/state/deploy-tower/runs/{}/status.json'\nassert record.stat().st_mode & 0o777 == 0o600\nassert record.parent.stat().st_mode & 0o777 == 0o700\nprint(record.read_text())",review.id))
}

fn approved(master: &Master, root: &str) -> Review {
    preview(
        master,
        selection(
            master,
            root,
            "master",
            "release",
            &["feature/cart", "fix/tax"],
            "update shop",
        ),
    )
    .unwrap()
}

// Fault injection stays in the test binary and is restricted to a marked VM fixture.
fn interrupted_run(root: &str, review: &Review, setup: &str) -> Value {
    assert_eq!(review.selection.root, format!("{root}/Shop A"));
    let program = serde_json::to_string(crate::remote::transport::SOURCE).unwrap();
    let approved = serde_json::to_string(&serde_json::to_string(review).unwrap()).unwrap();
    fixture_step(
        root,
        &format!(
            r#"
os.umask(0o077)
worker={{'__name__':'test'}}
exec({program},worker)
worker['send']=lambda value: None
review=json.loads({approved})
assert review['selection']['root']==str(a)
{setup}
print(json.dumps(worker['deploy'](review)))"#
        ),
    )
}
