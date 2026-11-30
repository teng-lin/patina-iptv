//! Fetch the exact release asset selected from authenticated metadata.
//!
//! The bytes go to an [`UpdateSink`]: a private temporary file, or on Android
//! a `PackageInstaller` session. A sink is handed back only when the length and
//! SHA-256 match the manifest; dropping it abandons what it received.
use super::selection::ReleaseAsset;
use iptv_import::BodyStream;
use iptv_net::{NetClient, NetConfig};
use iptv_providers::HttpRequest;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, atomic::Ordering};
use tempfile::TempPath;

/// Receives a download's bytes in order, off the async workers.
pub trait UpdateSink: Send + 'static {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    /// Called once every byte arrived and matched, before the sink is returned.
    fn finish(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A private temporary file; dropping it deletes the file.
struct FileSink {
    file: std::fs::File,
    path: TempPath,
}

impl UpdateSink for FileSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.file.write_all(bytes)
    }

    fn finish(&mut self) -> std::io::Result<()> {
        self.file.flush()?;
        self.file.sync_all()
    }
}

impl crate::Runtime {
    /// The caller owns the temporary file. Dropping it cancels the handoff.
    pub async fn download_update(
        &self,
        asset: ReleaseAsset,
        directory: PathBuf,
    ) -> Option<TempPath> {
        let sink = tokio::task::spawn_blocking(move || file_sink(directory))
            .await
            .ok()??;
        self.stream_update(asset, sink).await.map(|sink| sink.path)
    }

    /// Streams the selected asset into `sink`. It comes back only when every
    /// byte arrived and the length and SHA-256 match; the caller then commits
    /// it. Cancellation, a network error or a mismatch drops (abandons) it.
    pub async fn stream_update<S: UpdateSink>(&self, asset: ReleaseAsset, sink: S) -> Option<S> {
        // Dropping the caller while its dialog closes must stop the background
        // request and let the sink's guard clean up.
        let (_cancel_on_drop, cancel) = tokio::sync::oneshot::channel::<()>();
        let (owned_download, progress, owner_cancel) = self.begin_update_download(asset.length);
        let result = self
            .services()
            .spawn(async move {
                tokio::select! {
                    biased;
                    _ = cancel => None,
                    _ = owner_cancel => None,
                    sink = fetch(asset, sink, progress) => sink,
                }
            })
            .await
            .ok()
            .flatten();
        // Cancellation or replacement can win after the worker sent its
        // result but before this caller resumed. Never publish that stale sink.
        if owned_download.is_current() {
            result
        } else {
            None
        }
    }
}

fn file_sink(directory: PathBuf) -> Option<FileSink> {
    let (file, path) = tempfile::Builder::new()
        .prefix("patina-update-")
        .suffix(if cfg!(target_os = "android") {
            ".apk"
        } else if cfg!(windows) {
            ".exe"
        } else {
            ".part"
        })
        .tempfile_in(directory)
        .ok()?
        .into_parts();
    Some(FileSink { file, path })
}

async fn fetch<S: UpdateSink>(
    asset: ReleaseAsset,
    sink: S,
    progress: Arc<super::pending::Progress>,
) -> Option<S> {
    let client = NetClient::new(NetConfig {
        user_agent: super::USER_AGENT.into(),
        allow_files: false,
        max_streamed_bytes: asset.length,
        ..Default::default()
    })
    .ok()?;
    let (url, public_only) = endpoint(&asset)?;
    let mut request = HttpRequest::get(url);
    request.public_only = public_only;
    let response = client.fetch_stream(request).await.ok()?;
    if response.status != 200
        || response
            .content_length
            .is_some_and(|len| len != asset.length)
    {
        return None;
    }
    receive_into(
        response.body,
        sink,
        asset.length,
        &asset.sha256,
        Some(progress),
    )
    .await
}

fn endpoint(asset: &ReleaseAsset) -> Option<(String, bool)> {
    // Test the real streaming/hash/cleanup path without changing the immutable
    // asset selected from authenticated metadata. Never present in a package.
    #[cfg(all(feature = "test-support", debug_assertions))]
    if let Some(value) = std::env::var_os("IPTV_TEST_UPDATE_DOWNLOAD_API") {
        let value = value.into_string().ok()?;
        return super::github::fixture_endpoint(&value).then_some((value, false));
    }
    Some((asset.url.clone(), true))
}

#[cfg(test)]
pub(super) async fn receive(
    body: impl BodyStream,
    directory: PathBuf,
    expected_length: u64,
    expected_digest: &str,
) -> Option<TempPath> {
    let sink = file_sink(directory)?;
    receive_into(body, sink, expected_length, expected_digest, None)
        .await
        .map(|sink| sink.path)
}

pub(super) async fn receive_into<S: UpdateSink>(
    mut body: impl BodyStream,
    mut sink: S,
    expected_length: u64,
    expected_digest: &str,
    progress: Option<Arc<super::pending::Progress>>,
) -> Option<S> {
    let mut hash = Sha256::new();
    let mut length = 0u64;
    while let Some(chunk) = body.next_chunk().await.ok()? {
        length = length.checked_add(chunk.len() as u64)?;
        if length > expected_length {
            return None;
        }
        hash.update(&chunk);
        // A failed write drops (abandons) the sink on the blocking thread.
        sink = tokio::task::spawn_blocking(move || sink.write(&chunk).ok().map(|()| sink))
            .await
            .ok()??;
        if let Some(progress) = &progress {
            progress.received.store(length, Ordering::Relaxed);
        }
    }
    if length != expected_length || format!("{:x}", hash.finalize()) != expected_digest {
        return None;
    }
    tokio::task::spawn_blocking(move || sink.finish().ok().map(|()| sink))
        .await
        .ok()?
}
