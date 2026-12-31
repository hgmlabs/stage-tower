use super::*;
use serde_json::{json, Value};
use std::{fs, path::PathBuf, process::Command};
use tauri::test::{mock_builder, mock_context, noop_assets};

fn release(version: &str) -> Value {
    json!({"tag_name":format!("v{version}"),"prerelease":false,"draft":false,"assets":[
        {"id":5,"size":300,"name":"latest.json","state":"uploaded"},
        {"id":6,"size":4000,"name":format!("Stage-Tower-{version}-macos-arm64.app.tar.gz"),"state":"uploaded"}
    ]})
}

#[test]
fn select_only_newer_stable_versions_with_matching_assets() {
    let check = |list: Value| select(&serde_json::to_vec(&list).unwrap(), &Version::new(0, 1, 0));
    assert!(check(json!([])).unwrap().is_none());
    let mut draft = release("2.0.0");
    draft["draft"] = json!(true);
    let mut preview = release("1.9.0");
    preview["prerelease"] = json!(true);
    let skip = json!([
        draft,
        preview,
        release("0.2.0-rc.1"),
        release("0.1.0"),
        release("0.0.9")
    ]);
    assert!(check(skip).unwrap().is_none());
    let result = check(json!([
        release("0.2.0"),
        release("0.10.0"),
        release("0.3.0")
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(result.version, Version::new(0, 10, 0));
    assert_eq!(result.package_id, 6);
    assert_eq!(result.manifest_id, 5);
    for (key, value) in [
        ("size", json!(0)),
        ("size", json!(200_000_000)),
        ("state", json!("new")),
        ("name", json!("other.app.tar.gz")),
        ("id", json!(0)),
    ] {
        let mut broken = release("0.5.0");
        broken["assets"][1][key] = value;
        assert!(check(json!([broken])).is_err());
    }
    assert!(!packaged(Path::new("/temporary/target/debug/stage-tower")));
    assert!(packaged(Path::new(
        "/temporary/Stage Tower.app/Contents/MacOS/stage-tower"
    )));
}

// Use the installed CLI and a disposable key. No GitHub login, server or real app is involved.
fn fixture(folder: &Path, config: &mut Value, version: &Version) -> PathBuf {
    let key = folder.join("test.key");
    let binary = "Stage Tower.app/Contents/MacOS/stage-tower";
    fs::create_dir_all(folder.join(binary).parent().unwrap()).unwrap();
    fs::write(folder.join(binary), "replacement").unwrap();
    let artifact = folder.join(archive(version));
    let result = Command::new("/usr/bin/tar")
        .current_dir(folder)
        .env("COPYFILE_DISABLE", "1")
        .arg("-czf")
        .arg(&artifact)
        .arg("Stage Tower.app")
        .status()
        .unwrap();
    assert!(result.success());
    let cli = || {
        let mut command = Command::new("../node_modules/.bin/tauri");
        command
            .arg("signer")
            .env_remove("TAURI_SIGNING_PRIVATE_KEY")
            .env("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", "")
            .env_remove("TAURI_SIGNING_PRIVATE_KEY_PATH");
        command
    };
    assert!(cli()
        .args(["generate", "--ci", "-w"])
        .arg(&key)
        .output()
        .unwrap()
        .status
        .success());
    assert!(cli()
        .args(["sign", "-f"])
        .arg(key)
        .args(["--app-version", &version.to_string()])
        .arg(&artifact)
        .output()
        .unwrap()
        .status
        .success());
    config["pubkey"] = json!(fs::read_to_string(folder.join("test.key.pub"))
        .unwrap()
        .trim());
    let signature = fs::read_to_string(artifact.with_extension("gz.sig")).unwrap();
    let manifest = json!({"version":version,"platforms":{"darwin-aarch64":{
        "signature":signature.trim(),
        "url":format!("https://github.com/hgmlabs/stage-tower/releases/download/v{version}/{}",archive(version))
    }}});
    fs::write(
        folder.join("latest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    folder.to_owned()
}

#[test]
fn install_signed_update_in_disposable_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let version = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let settings: Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    let mut config = settings["plugins"]["updater"].clone();
    let release = std::env::var_os("STAGE_TOWER_RELEASE_DIR");
    let directory = release
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| fixture(temp.path(), &mut config, &version));
    let executable = temp.path().join("test.app/Contents/MacOS/stage-tower");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::write(&executable, "previous").unwrap();
    let mut context = mock_context(noop_assets());
    context.package_info_mut().version = Version::new(0, 0, 0);
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), config);
    let app = mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap();
    let updater = app
        .updater_builder()
        .executable_path(&executable)
        .build()
        .unwrap();
    let metadata = fs::read(directory.join("latest.json")).unwrap();
    let package = fs::read(directory.join(archive(&version))).unwrap();
    let update = restore(&updater, &version, &metadata).unwrap();
    update.verify(&package).unwrap();
    assert!(update.install(&package[1..]).is_err());
    let mut wrong: Value = serde_json::from_slice(&metadata).unwrap();
    wrong["platforms"]["darwin-aarch64"]["url"] = json!("https://example.invalid/other");
    assert!(restore(&updater, &version, &serde_json::to_vec(&wrong).unwrap()).is_err());
    wrong["version"] = json!("9.9.9");
    let mismatched = updater.restore_update(wrong).unwrap().unwrap();
    assert!(mismatched.install(&package).is_err());
    assert_eq!(fs::read_to_string(&executable).unwrap(), "previous");
    update.install(package).unwrap();
    if release.is_none() {
        assert_eq!(fs::read_to_string(executable).unwrap(), "replacement");
        return;
    }
    let bundle = temp.path().join("test.app");
    assert!(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep"])
        .arg(&bundle)
        .status()
        .unwrap()
        .success());
    let value = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw"])
        .arg(bundle.join("Contents/Info.plist"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(value.stdout).unwrap().trim(),
        version.to_string()
    );
}
