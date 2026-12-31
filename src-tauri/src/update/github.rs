use crate::storage::Result;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

const ACCESS: &str = "Cannot read Stage Tower releases. Check your network and sign in to GitHub CLI with access to hgmlabs/stage-tower.";
const INVALID: &str = "The update download was incomplete or too large. Check for updates again.";

// Let GitHub CLI authenticate private downloads. The app never asks for a token,
// passes one in its arguments, or forwards GitHub diagnostics to the web view.
async fn get(endpoint: &str, accept: &str, limit: u64, seconds: u64) -> Result<Vec<u8>> {
    let cli = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .ok_or("Install GitHub CLI and sign in to access private Stage Tower releases.")?;
    let mut command = Command::new(cli);
    command
        .args(["api", "--hostname", "github.com", "--method", "GET"])
        .arg(format!("repos/hgmlabs/stage-tower/releases{endpoint}"))
        .args(["--header", accept])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_FORCE_TTY")
        .env_remove("GH_DEBUG");
    timeout(Duration::from_secs(seconds), read(command, limit))
        .await
        .map_err(|_| "GitHub did not respond in time. Try again.")?
}

async fn read(mut command: Command, limit: u64) -> Result<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| ACCESS)?;
    let mut output = Vec::new();
    child
        .stdout
        .take()
        .ok_or(ACCESS)?
        .take(limit + 1)
        .read_to_end(&mut output)
        .await
        .map_err(|_| ACCESS)?;
    if output.len() as u64 > limit {
        return Err(INVALID.into());
    }
    if !child.wait().await.map_err(|_| ACCESS)?.success() {
        return Err(ACCESS.into());
    }
    Ok(output)
}

pub(super) async fn releases() -> Result<Vec<u8>> {
    get(
        "?per_page=100",
        "Accept: application/vnd.github+json",
        4 * 1024 * 1024,
        20,
    )
    .await
}

pub(super) async fn asset(id: u64, size: u64) -> Result<Vec<u8>> {
    let data = get(
        &format!("/assets/{id}"),
        "Accept: application/octet-stream",
        size,
        180,
    )
    .await?;
    if data.len() as u64 != size {
        return Err(INVALID.into());
    }
    Ok(data)
}

#[test]
fn bounded_output_and_private_errors() {
    tauri::async_runtime::block_on(async {
        let output = |value: &str| {
            let mut command = Command::new("/usr/bin/printf");
            command.args(["%s", value]);
            command
        };
        assert_eq!(read(output("abc"), 3).await.unwrap(), b"abc");
        assert_eq!(read(output("abcd"), 3).await.unwrap_err(), INVALID);
        assert_eq!(
            read(Command::new("/usr/bin/false"), 5).await.unwrap_err(),
            ACCESS
        );
    });
}
