mod github;
#[cfg(test)]
mod tests;

use crate::{ssh::Sessions, storage::Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

const INVALID: &str =
    "This release does not have a valid Apple Silicon update. Contact the release owner.";
const CHANGED: &str = "The release changed. Check for updates again.";
const SIGNATURE: &str =
    "The signature or version is invalid. Stage Tower did not install this update.";
const PACKAGE: &str = "Open the packaged Stage Tower app to install updates.";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    size: u64,
    state: String,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Offer {
    version: Version,
    package_id: u64,
    size: u64,
    manifest_id: u64,
    manifest_size: u64,
}

fn archive(version: &Version) -> String {
    format!("Stage-Tower-{version}-macos-arm64.app.tar.gz")
}

impl Release {
    fn stable(&self) -> Option<Version> {
        if self.draft || self.prerelease {
            return None;
        }
        let version = Version::parse(self.tag_name.strip_prefix('v')?).ok()?;
        (version.pre.is_empty() && version.build.is_empty()).then_some(version)
    }

    fn asset(&self, name: &str, limit: u64) -> Result<&Asset> {
        let mut found = self.assets.iter().filter(|asset| asset.name == name);
        let item = found.next().ok_or(INVALID)?;
        if found.next().is_some()
            || item.state != "uploaded"
            || item.id == 0
            || !(1..=limit).contains(&item.size)
        {
            return Err(INVALID.into());
        }
        Ok(item)
    }
}

fn select(data: &[u8], current: &Version) -> Result<Option<Offer>> {
    let releases: Vec<Release> = serde_json::from_slice(data).map_err(|_| INVALID)?;
    let latest = releases
        .iter()
        .filter_map(|release| Some((release.stable()?, release)))
        .filter(|(version, _)| version > current)
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((version, release)) = latest else {
        return Ok(None);
    };
    let package = release.asset(&archive(&version), 128 * 1024 * 1024)?;
    let manifest = release.asset("latest.json", 64 * 1024)?;
    Ok(Some(Offer {
        version,
        package_id: package.id,
        size: package.size,
        manifest_id: manifest.id,
        manifest_size: manifest.size,
    }))
}

fn restore(updater: &Updater, version: &Version, manifest: &[u8]) -> Result<Update> {
    let metadata = serde_json::from_slice(manifest).map_err(|_| INVALID)?;
    let update = updater
        .restore_update(metadata)
        .map_err(|_| INVALID)?
        .ok_or(CHANGED)?;
    let expected = format!(
        "https://github.com/hgmlabs/stage-tower/releases/download/v{version}/{}",
        archive(version)
    );
    if update.version != version.to_string()
        || update.download_url.as_str() != expected
        || update.signature.is_empty()
    {
        return Err(INVALID.into());
    }
    Ok(update)
}

fn packaged(executable: &Path) -> bool {
    executable.ends_with("Contents/MacOS/stage-tower")
        && executable
            .ancestors()
            .nth(3)
            .and_then(Path::extension)
            .is_some_and(|ext| ext == "app")
}

#[tauri::command]
pub async fn check_app_update(app: AppHandle) -> Result<Option<Offer>> {
    select(&github::releases().await?, &app.package_info().version)
}

#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    sessions: State<'_, Sessions>,
    offer: Offer,
) -> Result<()> {
    let _permit = sessions.reserve_update()?;
    if !packaged(&std::env::current_exe().map_err(|_| PACKAGE)?) {
        return Err(PACKAGE.into());
    }
    // Derive every download ID and size from a fresh GitHub response. Never use
    // a URL, signature or local installation path supplied by the web view.
    let current = check_app_update(app.clone()).await?.ok_or(CHANGED)?;
    if current != offer {
        return Err(CHANGED.into());
    }
    let data = github::asset(current.manifest_id, current.manifest_size).await?;
    let updater = app.updater().map_err(|_| PACKAGE)?;
    let update = restore(&updater, &current.version, &data)?;
    let bytes = github::asset(current.package_id, current.size).await?;
    tauri::async_runtime::spawn_blocking(move || {
        update.verify(&bytes).map_err(|_| SIGNATURE)?;
        update.install(bytes).map_err(|_| {
            "Cannot install this update. Check disk space and write access to the app."
        })
    })
    .await
    .map_err(|_| "The update was interrupted. Check the installed version.")??;
    app.restart()
}
