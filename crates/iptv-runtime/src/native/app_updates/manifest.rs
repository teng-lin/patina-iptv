//! The signed release manifest: `update.json` and `update.json.minisig`.
//!
//! The release workflow publishes both with every release once a key is
//! committed (`tools/ci/update_manifest.py`). The manifest names each package's
//! exact URL, length and SHA-256. It authorizes an in-app installation only
//! after the signature verifies against a compiled-in key, the trusted comment
//! names this purpose and the manifest's own version, and that version is not
//! older than the newest manifest this installation already accepted.
use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use iptv_import::FetchErrorKind;
use iptv_net::{NetClient, NetConfig};
use iptv_providers::HttpRequest;
use minisign_verify::{PublicKey, Signature};
use serde_json::Value;

use crate::update_model::Channel;

use super::selection::ReleaseVersion;

const PURPOSE: &str = "patina-update-manifest";
const SCHEMA: u64 = 1;
const RELEASES: &str = "https://github.com/teng-lin/patina-iptv/releases";
const MANIFEST: &str = "update.json";
const SIGNATURE: &str = "update.json.minisig";
const MAX_MANIFEST: usize = 64 * 1024;
const MAX_SIGNATURE: usize = 1024;
pub(super) const SUMMARY_LIMIT: usize = 600;
/// `tools/ci/update-manifest-keys.txt`: the current key, then its successor.
const EMBEDDED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/ci/update-manifest-keys.txt"
));

/// The public keys a manifest signature may come from.
#[derive(Clone, Default)]
pub struct Keys(Vec<PublicKey>);

impl Keys {
    /// The compiled-in keys, or a test fixture's in a test-support debug build.
    pub fn embedded() -> Self {
        #[cfg(all(feature = "test-support", debug_assertions))]
        if let Some(text) = std::env::var_os("IPTV_TEST_UPDATE_KEYS") {
            return text
                .into_string()
                .ok()
                .and_then(|text| Self::parse(&text))
                .unwrap_or_default();
        }
        Self::parse(EMBEDDED).unwrap_or_default()
    }

    /// One minisign public key per line; `#` lines and blank lines are
    /// ignored. More than two keys, or any unreadable one, is no key at all.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let keys = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| PublicKey::from_base64(line).ok())
            .collect::<Option<Vec<_>>>()?;
        (keys.len() <= 2).then_some(Self(keys))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Whether this build can authorize installations from a signed manifest.
pub fn enabled() -> bool {
    !Keys::embedded().is_empty()
}

/// Why no manifest was accepted.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Failure {
    /// No manifest could be read: the network, or a release without one.
    /// Discovery may fall back to the unauthenticated release check.
    Unreachable,
    /// A manifest was found but is not genuine, current or well formed.
    Rejected,
}

/// The manifest once its signature and exact trusted comment verify.
pub(super) fn verify(
    keys: &Keys,
    manifest: &[u8],
    signature: &[u8],
    channel: Channel,
) -> Result<Value, Failure> {
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(|text| Signature::decode(text).ok())
        .ok_or(Failure::Rejected)?;
    // Legacy (non-prehashed) signatures are refused: `allow_legacy` is false.
    if !keys
        .0
        .iter()
        .any(|key| key.verify(manifest, &signature, false).is_ok())
    {
        return Err(Failure::Rejected);
    }
    let value: Value = serde_json::from_slice(manifest).map_err(|_| Failure::Rejected)?;
    let version = value["version"].as_str().ok_or(Failure::Rejected)?;
    if value["schema"].as_u64() != Some(SCHEMA)
        || value["purpose"] != PURPOSE
        || super::selection::version_for_channel(version, channel).is_none()
        || value["tag"].as_str() != Some(&format!("v{version}"))
        || signature.trusted_comment() != format!("{PURPOSE} v{SCHEMA} {version}")
    {
        return Err(Failure::Rejected);
    }
    Ok(value)
}

/// Where this installation records the newest manifest version it accepted.
/// It sits beside the profile, so restoring a library cannot roll it back.
/// Stable and beta track independent floors so opting out of beta never trips
/// rollback rejection against an older stable release.
pub(super) fn floor_path(data_dir: &Path, channel: Channel) -> PathBuf {
    let file = match channel {
        Channel::Stable => "accepted.json",
        Channel::Beta => "accepted-beta.json",
    };
    crate::storage::sibling(data_dir, "app-update").join(file)
}

fn read_floor(path: &Path, channel: Channel) -> Option<ReleaseVersion> {
    let bytes = std::fs::read(path).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    if value["schema"].as_u64() != Some(SCHEMA) {
        return None;
    }
    super::selection::version_for_channel(value["version"].as_str()?, channel)
}

/// Refuse a manifest older than the newest one accepted, then remember it.
/// The same version is accepted again so an offer survives later checks.
///
/// An exclusive lock on `accepted.lock` beside the record serializes every
/// check, in this process and any other, from reading the floor to replacing
/// it, so a slower check can never write a lower version over a newer one.
pub(super) fn accept(path: &Path, version: &str, channel: Channel) -> io::Result<bool> {
    let offered = super::selection::version_for_channel(version, channel)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(directory)?;
    let lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let floor = read_floor(path, channel);
    if floor.is_some_and(|floor| offered < floor) {
        return Ok(false);
    }
    if floor != Some(offered) {
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(
            &mut temp,
            &serde_json::json!({"schema": SCHEMA, "version": version}),
        )?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|error| error.error)?;
        #[cfg(unix)]
        std::fs::File::open(directory)?.sync_all()?;
    }
    Ok(true)
}

fn releases() -> Option<(String, bool)> {
    // Absent from production packages; literal loopback addresses only.
    #[cfg(all(feature = "test-support", debug_assertions))]
    if let Some(value) = std::env::var_os("IPTV_TEST_UPDATE_RELEASES") {
        let value = value.into_string().ok()?;
        return super::github::fixture_endpoint(&value).then_some((value, false));
    }
    Some((RELEASES.into(), true))
}

/// GitHub answers a release download with a redirect to its asset host.
/// Redirects may go only there; the signature authenticates the bytes.
const REDIRECT_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

fn client(base: &str, public_only: bool) -> Option<NetClient> {
    let mut hosts: Vec<String> = REDIRECT_HOSTS
        .iter()
        .map(|host| (*host).to_owned())
        .collect();
    if !public_only {
        // A loopback test fixture may redirect to its own host only.
        hosts.push(url::Url::parse(base).ok()?.host_str()?.to_owned());
    }
    NetClient::new(NetConfig {
        user_agent: super::USER_AGENT.into(),
        allow_files: false,
        redirect_hosts: Some(hosts),
        max_redirects: 5,
        max_buffered_bytes: MAX_MANIFEST,
        max_streamed_bytes: MAX_MANIFEST as u64,
        connect_timeout: Duration::from_secs(10),
        read_timeout: Duration::from_secs(15),
        request_timeout: Duration::from_secs(15),
        ..Default::default()
    })
    .ok()
}

async fn get(
    client: &NetClient,
    url: String,
    public_only: bool,
    limit: usize,
) -> Result<Option<Vec<u8>>, Failure> {
    let mut request = HttpRequest::get(url);
    request.public_only = public_only;
    let response = client
        .fetch(request)
        .await
        .map_err(|error| match error.kind {
            // Too large, or redirected anywhere but GitHub's release hosts.
            FetchErrorKind::TooLarge | FetchErrorKind::Redirect => Failure::Rejected,
            _ => Failure::Unreachable,
        })?;
    match response.status {
        200 if response.body.len() <= limit => Ok(Some(response.body)),
        200 => Err(Failure::Rejected),
        404 => Ok(None),
        _ => Err(Failure::Unreachable),
    }
}

/// The latest release's verified manifest for `channel`, accepted against the floor.
pub(super) async fn latest(keys: &Keys, floor: &Path, channel: Channel) -> Result<Value, Failure> {
    if keys.is_empty() {
        return Err(Failure::Unreachable);
    }
    let (base, public_only) = releases().ok_or(Failure::Rejected)?;
    match channel {
        Channel::Stable => fetch_latest(&base, public_only, keys, floor).await,
        Channel::Beta => {
            let tag = super::github::latest_tag(Channel::Beta)
                .await
                .map_err(|_| Failure::Unreachable)?;
            fetch_tag(&base, public_only, &tag, keys, floor, Channel::Beta).await
        }
    }
}

/// Fetches and verifies the signed manifest for an already-discovered `tag` on `channel`.
pub(super) async fn latest_for_tag(
    keys: &Keys,
    floor: &Path,
    tag: &str,
    channel: Channel,
) -> Result<Value, Failure> {
    if keys.is_empty() {
        return Err(Failure::Unreachable);
    }
    let (base, public_only) = releases().ok_or(Failure::Rejected)?;
    fetch_tag(&base, public_only, tag, keys, floor, channel).await
}

/// [`latest`] for the stable channel from the releases at `base`.
pub(super) async fn fetch_latest(
    base: &str,
    public_only: bool,
    keys: &Keys,
    floor: &Path,
) -> Result<Value, Failure> {
    let client = client(base, public_only).ok_or(Failure::Unreachable)?;
    let manifest = get(
        &client,
        format!("{base}/latest/download/{MANIFEST}"),
        public_only,
        MAX_MANIFEST,
    )
    .await?
    // The latest release predates manifests: nothing to verify yet.
    .ok_or(Failure::Unreachable)?;
    // Untrusted until verified; it only chooses which signature to fetch.
    let tag = serde_json::from_slice::<Value>(&manifest)
        .ok()
        .and_then(|value| value["tag"].as_str().map(str::to_owned))
        .filter(|tag| {
            tag.strip_prefix('v').is_some_and(|version| {
                super::selection::version_for_channel(version, Channel::Stable).is_some()
            })
        })
        .ok_or(Failure::Rejected)?;
    verify_and_accept(
        &client,
        base,
        public_only,
        &tag,
        &manifest,
        keys,
        floor,
        Channel::Stable,
    )
    .await
}

/// Fetches and verifies the signed manifest for an explicit `tag` on `channel`.
pub(super) async fn fetch_tag(
    base: &str,
    public_only: bool,
    tag: &str,
    keys: &Keys,
    floor: &Path,
    channel: Channel,
) -> Result<Value, Failure> {
    if !tag
        .strip_prefix('v')
        .is_some_and(|v| super::selection::version_for_channel(v, channel).is_some())
    {
        return Err(Failure::Rejected);
    }
    let client = client(base, public_only).ok_or(Failure::Unreachable)?;
    let manifest = get(
        &client,
        format!("{base}/download/{tag}/{MANIFEST}"),
        public_only,
        MAX_MANIFEST,
    )
    .await?
    // The release predates manifests: nothing to verify yet.
    .ok_or(Failure::Unreachable)?;
    verify_and_accept(
        &client,
        base,
        public_only,
        tag,
        &manifest,
        keys,
        floor,
        channel,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn verify_and_accept(
    client: &NetClient,
    base: &str,
    public_only: bool,
    tag: &str,
    manifest: &[u8],
    keys: &Keys,
    floor: &Path,
    channel: Channel,
) -> Result<Value, Failure> {
    let signature = get(
        client,
        format!("{base}/download/{tag}/{SIGNATURE}"),
        public_only,
        MAX_SIGNATURE,
    )
    .await?
    // A manifest without its signature is never trusted.
    .ok_or(Failure::Rejected)?;
    let value = verify(keys, manifest, &signature, channel)?;
    if value["tag"].as_str() != Some(tag) {
        return Err(Failure::Rejected);
    }
    let floor = floor.to_owned();
    let version = value["version"].as_str().unwrap_or_default().to_owned();
    let accepted = tokio::task::spawn_blocking(move || accept(&floor, &version, channel))
        .await
        // The manifest was read: failing to record it is an error, never a
        // reason to fall back to unauthenticated release information.
        .map_err(|_| Failure::Rejected)?
        .map_err(|_| Failure::Rejected)?;
    if !accepted {
        return Err(Failure::Rejected);
    }
    Ok(value)
}

#[cfg(test)]
mod tests;
