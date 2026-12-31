use crate::storage::Result;
use reqwest::{Client, Response, StatusCode};
use std::time::Duration;

pub(super) const MANIFEST: &str =
    "https://github.com/hgmlabs/stage-tower/releases/latest/download/latest.json";
const ACCESS: &str =
    "Cannot read the Stage Tower release. Check your network connection and try again.";
const INVALID: &str = "The update download was incomplete or too large. Check for updates again.";

async fn get(url: &str, seconds: u64) -> Result<Response> {
    Client::builder()
        .user_agent(concat!("StageTower/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .timeout(Duration::from_secs(seconds))
        .build()
        .map_err(|_| ACCESS)?
        .get(url)
        .send()
        .await
        .map_err(|_| ACCESS.into())
}

async fn bounded(mut response: Response, limit: u64) -> Result<Vec<u8>> {
    if response.status() != StatusCode::OK {
        return Err(ACCESS.into());
    }
    let length = response.content_length();
    if length.is_some_and(|size| size > limit) {
        return Err(INVALID.into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| INVALID)? {
        if (data.len() + chunk.len()) as u64 > limit {
            return Err(INVALID.into());
        }
        data.extend_from_slice(&chunk);
    }
    if data.is_empty() || length.is_some_and(|size| size != data.len() as u64) {
        return Err(INVALID.into());
    }
    Ok(data)
}

pub(super) async fn manifest() -> Result<Vec<u8>> {
    bounded(get(MANIFEST, 20).await?, 64 * 1024).await
}

pub(super) async fn package(url: &str, size: u64) -> Result<Vec<u8>> {
    let bytes = bounded(get(url, 180).await?, size).await?;
    if bytes.len() as u64 != size {
        return Err(INVALID.into());
    }
    Ok(bytes)
}

#[test]
fn require_a_complete_bounded_response_and_keep_http_errors_private() {
    use tauri::http::Response;
    tauri::async_runtime::block_on(async {
        let body = |status: u16, text: &'static str| {
            Response::builder()
                .status(status)
                .body(text)
                .unwrap()
                .into()
        };
        assert_eq!(bounded(body(200, "abc"), 3).await.unwrap(), b"abc");
        assert_eq!(bounded(body(200, ""), 3).await.unwrap_err(), INVALID);
        assert_eq!(bounded(body(200, "abcd"), 3).await.unwrap_err(), INVALID);
        assert_eq!(bounded(body(404, "missing"), 10).await.unwrap_err(), ACCESS);
        assert_eq!(bounded(body(206, "part"), 10).await.unwrap_err(), ACCESS);
        assert!(get("http://example.invalid/", 1).await.is_err());
    });
}
