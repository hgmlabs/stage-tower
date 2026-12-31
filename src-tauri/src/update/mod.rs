mod github;
#[cfg(test)]
mod tests;

use crate::{ssh::Sessions, storage::Result};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

const INVALID: &str =
    "This release does not have a valid Apple Silicon update. Contact the release owner.";
const CHANGED: &str = "The release changed. Check for updates again.";
const SIGNATURE: &str =
    "The signature or version is invalid. Stage Tower did not install this update.";
const PACKAGE: &str = "Open the packaged Stage Tower app to install updates.";

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Offer {
    version: Version,
    size: u64,
    manifest_hash: String,
}

fn archive(version: &Version) -> String {
    format!("Stage-Tower-{version}-macos-arm64.app.tar.gz")
}

fn restore(updater: &Updater, manifest: &[u8]) -> Result<Option<(Offer, Update)>> {
    let metadata = serde_json::from_slice(manifest).map_err(|_| INVALID)?;
    let Some(update) = updater.restore_update(metadata).map_err(|_| INVALID)? else {
        return Ok(None);
    };
    let version = Version::parse(&update.version).map_err(|_| INVALID)?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Ok(None);
    }
    let expected = format!(
        "https://github.com/hgmlabs/stage-tower/releases/download/v{version}/{}",
        archive(&version)
    );
    let size = update.raw_json["platforms"]["darwin-aarch64"]["size"]
        .as_u64()
        .filter(|size| (1..=128 * 1024 * 1024).contains(size))
        .ok_or(INVALID)?;
    if update.download_url.as_str() != expected || update.signature.trim().is_empty() {
        return Err(INVALID.into());
    }
    let offer = Offer {
        version,
        size,
        manifest_hash: format!("{:x}", Sha256::digest(manifest)),
    };
    Ok(Some((offer, update)))
}

async fn latest(app: &AppHandle) -> Result<Option<(Offer, Update)>> {
    let updater = app.updater().map_err(|_| PACKAGE)?;
    restore(&updater, &github::manifest().await?)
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
    Ok(latest(&app).await?.map(|(offer, _)| offer))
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
    // Re-read the public manifest after confirmation. Only use the URL, size
    // and signature from the validated release, never values from the web view.
    let (current, update) = latest(&app).await?.ok_or(CHANGED)?;
    if current != offer {
        return Err(CHANGED.into());
    }
    let bytes = github::package(update.download_url.as_str(), current.size).await?;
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
