//! Public release discovery, independent of authorization to install a package.
//!
//! A build with a committed manifest key discovers releases from the signed
//! manifest (`super::manifest`), with no API rate limit. It reads the release
//! GitHub labels "Latest", so the release workflow keeps that label on the
//! highest stable version (`tools/ci/publish-release.py`); a manifest older
//! than one already accepted is refused. When no manifest can be read, or
//! the build has no key, the GitHub releases API supplies release notes and
//! manual download links. Neither ever creates a [`super::ReleaseAsset`]: installing still
//! requires `Runtime::check_app_update` and the platform installer checks.

use std::{cmp::Ordering, time::Duration};

use iptv_import::FetchErrorKind;
use iptv_net::{NetClient, NetConfig};
use iptv_providers::HttpRequest;
use semver::Version;
use serde_json::Value;

use super::InstalledPackage;

const API: &str = "https://api.github.com/repos/teng-lin/patina-iptv/releases";
const RELEASES: &str = "https://github.com/teng-lin/patina-iptv/releases";
const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 10;
const MAX_BODY: usize = 2 << 20;
const DEADLINE: Duration = Duration::from_secs(45);

pub use crate::update_model::{CheckError, DownloadLink, ReleaseCheck, ReleaseInfo, ReleaseStatus};

impl crate::Runtime {
    /// Runs a bounded public GitHub check on this owner's worker. Provider
    /// cookies, headers, credentials and network configuration are never reused.
    pub async fn check_github_release(
        &self,
        installed: InstalledPackage,
    ) -> Result<ReleaseCheck, CheckError> {
        let floor = super::manifest::floor_path(self.data_dir());
        self.services()
            .spawn(async move {
                let keys = super::manifest::Keys::embedded();
                let manifest = super::manifest::latest(&keys, &floor).await;
                resolve(manifest, installed, discover).await
            })
            .await
            .map_err(|_| CheckError::Network)?
    }
}

/// A verified manifest decides; only an unreadable one falls back to the API.
async fn resolve<F: std::future::Future<Output = Result<ReleaseCheck, CheckError>>>(
    manifest: Result<Value, super::manifest::Failure>,
    installed: InstalledPackage,
    fallback: impl FnOnce(InstalledPackage) -> F,
) -> Result<ReleaseCheck, CheckError> {
    match manifest {
        Ok(release) => from_manifest(&release, installed),
        // A manifest that does not verify is an error, never a reason to
        // show unauthenticated release information instead.
        Err(super::manifest::Failure::Rejected) => Err(CheckError::Unverified),
        Err(super::manifest::Failure::Unreachable) => fallback(installed).await,
    }
}

/// Release information from a verified manifest. Its summary is the release
/// notes: devices without a browser cannot open the release page.
fn from_manifest(release: &Value, installed: InstalledPackage) -> Result<ReleaseCheck, CheckError> {
    let current = parse_version(installed.version).ok_or(CheckError::InvalidInstalledVersion)?;
    let installed = installed.packaged();
    let text = release["version"].as_str().ok_or(CheckError::Unverified)?;
    let latest = parse_version(text).ok_or(CheckError::Unverified)?;
    let tag = format!("v{latest}");
    let url = format!("{RELEASES}/tag/{tag}");
    let summary = release["summary"].as_str().ok_or(CheckError::Unverified)?;
    if release["notes"].as_str() != Some(&url)
        || summary.chars().count() > super::manifest::SUMMARY_LIMIT
    {
        return Err(CheckError::Unverified);
    }
    let published_at = release["released"].as_str().map(str::to_owned);
    let packages = release["packages"]
        .as_array()
        .ok_or(CheckError::Unverified)?;
    let download = match suffix(&installed) {
        Some(suffix) => {
            let name = format!("Patina-{latest}-{suffix}");
            let url = format!("{RELEASES}/download/{tag}/{name}");
            let mut matching = packages.iter().filter(|package| package["url"] == url);
            match (matching.next(), matching.next()) {
                (Some(package), None) => {
                    let size = package["length"].as_u64().ok_or(CheckError::Unverified)?;
                    if !(1..=2_147_483_648).contains(&size) {
                        return Err(CheckError::Unverified);
                    }
                    Some(DownloadLink { name, url, size })
                }
                (None, _) => None,
                (Some(_), Some(_)) => return Err(CheckError::Unverified),
            }
        }
        None => None,
    };
    let status = match current.cmp_precedence(&latest) {
        Ordering::Equal => ReleaseStatus::Current,
        Ordering::Greater => ReleaseStatus::Ahead,
        Ordering::Less if download.is_some() => ReleaseStatus::UpdateAvailable,
        Ordering::Less => ReleaseStatus::NoCompatiblePackage,
    };
    Ok(ReleaseCheck {
        installed_version: installed.version.into(),
        status,
        release: ReleaseInfo {
            version: latest.to_string(),
            notes: summary.to_owned(),
            published_at,
            url,
            download,
        },
    })
}

/// Checks stable releases using semantic version precedence, not publication
/// order. Re-publishing an older maintenance release cannot offer a downgrade.
pub async fn discover(installed: InstalledPackage) -> Result<ReleaseCheck, CheckError> {
    let (endpoint, public_only) = endpoint()?;
    let client = NetClient::new(config()).map_err(|_| CheckError::Network)?;
    check(&client, &endpoint, public_only, installed, DEADLINE).await
}

fn config() -> NetConfig {
    NetConfig {
        user_agent: "Patina".into(),
        allow_files: false,
        max_redirects: 0,
        max_buffered_bytes: MAX_BODY,
        max_streamed_bytes: MAX_BODY as u64,
        connect_timeout: Duration::from_secs(10),
        read_timeout: Duration::from_secs(15),
        request_timeout: Duration::from_secs(15),
        ..Default::default()
    }
}

fn endpoint() -> Result<(String, bool), CheckError> {
    // This escape hatch is absent from production packages and accepts literal
    // loopback addresses only, so fixture tests exercise the actual HTTP path.
    #[cfg(all(feature = "test-support", debug_assertions))]
    if let Some(value) = std::env::var_os("IPTV_TEST_UPDATE_API") {
        let value = value
            .into_string()
            .map_err(|_| CheckError::InvalidResponse)?;
        if !fixture_endpoint(&value) {
            return Err(CheckError::InvalidResponse);
        }
        return Ok((value, false));
    }
    Ok((API.into(), true))
}

#[cfg(all(feature = "test-support", debug_assertions))]
pub(super) fn fixture_endpoint(value: &str) -> bool {
    let Ok(url) = url::Url::parse(value) else {
        return false;
    };
    let loopback = url
        .host_str()
        .and_then(|host| {
            host.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .ok()
        })
        .is_some_and(|address| address.is_loopback());
    url.scheme() == "http"
        && loopback
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

async fn check(
    client: &NetClient,
    endpoint: &str,
    public_only: bool,
    installed: InstalledPackage,
    deadline: Duration,
) -> Result<ReleaseCheck, CheckError> {
    let current = parse_version(installed.version).ok_or(CheckError::InvalidInstalledVersion)?;
    let installed = installed.packaged();
    tokio::time::timeout(deadline, async {
        let mut latest: Option<(Version, Value)> = None;
        for page in 1..=MAX_PAGES {
            let mut request =
                HttpRequest::get(format!("{endpoint}?per_page={PAGE_SIZE}&page={page}"))
                    .with_header("Accept", "application/vnd.github+json")
                    .with_header("X-GitHub-Api-Version", "2022-11-28");
            request.public_only = public_only;
            let response = client
                .fetch(request)
                .await
                .map_err(|error| match error.kind {
                    FetchErrorKind::Timeout | FetchErrorKind::Deadline => CheckError::Timeout,
                    FetchErrorKind::TooLarge => CheckError::InvalidResponse,
                    _ => CheckError::Network,
                })?;
            match response.status {
                200 => (),
                403 | 429 => return Err(CheckError::RateLimited),
                status => return Err(CheckError::Http(status)),
            }
            let values: Value =
                serde_json::from_slice(&response.body).map_err(|_| CheckError::InvalidResponse)?;
            let releases = values.as_array().ok_or(CheckError::InvalidResponse)?;
            if releases.len() > PAGE_SIZE {
                return Err(CheckError::InvalidResponse);
            }
            for release in releases {
                let draft = release["draft"]
                    .as_bool()
                    .ok_or(CheckError::InvalidResponse)?;
                let prerelease = release["prerelease"]
                    .as_bool()
                    .ok_or(CheckError::InvalidResponse)?;
                if draft || prerelease {
                    continue;
                }
                let tag = release["tag_name"]
                    .as_str()
                    .ok_or(CheckError::InvalidResponse)?;
                let Some(version) = parse_version(tag).filter(|version| version.pre.is_empty())
                else {
                    continue;
                };
                if latest.as_ref().is_none_or(|(previous, _)| {
                    version.cmp_precedence(previous) == Ordering::Greater
                }) {
                    latest = Some((version, release.clone()));
                }
            }
            if releases.len() < PAGE_SIZE {
                let (version, release) = latest.ok_or(CheckError::NoStableRelease)?;
                return describe(current, version, release, &installed);
            }
        }
        // Do not report "up to date" after truncating a repository's history.
        Err(CheckError::TooManyReleases)
    })
    .await
    .map_err(|_| CheckError::Timeout)?
}

fn parse_version(value: &str) -> Option<Version> {
    Version::parse(value.strip_prefix('v').unwrap_or(value)).ok()
}

fn describe(
    current: Version,
    latest: Version,
    release: Value,
    installed: &InstalledPackage,
) -> Result<ReleaseCheck, CheckError> {
    let tag = release["tag_name"]
        .as_str()
        .ok_or(CheckError::InvalidResponse)?;
    let url = format!("{RELEASES}/tag/{tag}");
    if release["html_url"].as_str() != Some(&url) {
        return Err(CheckError::InvalidResponse);
    }
    let notes = match &release["body"] {
        Value::Null => String::new(),
        Value::String(body) => body.clone(),
        _ => return Err(CheckError::InvalidResponse),
    };
    let published_at = match &release["published_at"] {
        Value::Null => None,
        Value::String(date) => Some(date.clone()),
        _ => return Err(CheckError::InvalidResponse),
    };
    let assets = release["assets"]
        .as_array()
        .ok_or(CheckError::InvalidResponse)?;
    let name = suffix(installed).map(|suffix| format!("Patina-{latest}-{suffix}"));
    let mut matching = assets.iter().filter(|asset| {
        // A failed GitHub upload can leave an empty starter entry. It is not
        // a downloadable package and must not hide the release's notes.
        asset["state"] != "starter"
            && name
                .as_deref()
                .is_some_and(|name| asset["name"].as_str() == Some(name))
    });
    let download = if let Some(asset) = matching.next() {
        if matching.next().is_some() {
            return Err(CheckError::InvalidResponse);
        }
        let name = name.ok_or(CheckError::InvalidResponse)?;
        let url = format!("{RELEASES}/download/{tag}/{name}");
        let size = asset["size"].as_u64().ok_or(CheckError::InvalidResponse)?;
        if asset["browser_download_url"].as_str() != Some(&url)
            || !(1..=2_147_483_648).contains(&size)
        {
            return Err(CheckError::InvalidResponse);
        }
        Some(DownloadLink { name, url, size })
    } else {
        None
    };
    let status = match current.cmp_precedence(&latest) {
        Ordering::Equal => ReleaseStatus::Current,
        Ordering::Greater => ReleaseStatus::Ahead,
        Ordering::Less if download.is_some() => ReleaseStatus::UpdateAvailable,
        Ordering::Less => ReleaseStatus::NoCompatiblePackage,
    };
    Ok(ReleaseCheck {
        installed_version: installed.version.into(),
        status,
        release: ReleaseInfo {
            version: latest.to_string(),
            notes,
            published_at,
            url,
            download,
        },
    })
}

fn suffix(installed: &InstalledPackage) -> Option<&'static str> {
    let format = installed.format.as_deref();
    match (installed.platform, installed.architecture, format) {
        // A matching CPU does not establish a direct APK installation channel.
        // Store/unknown builds must not be offered another channel's package.
        ("android", "arm64-v8a" | "armeabi-v7a", Some("apk")) => Some("android-tablet-tv.apk"),
        ("macos", "arm64", None | Some("dmg")) => Some("macos-arm64.dmg"),
        ("windows", "x86_64", None | Some("exe")) => Some("windows-x86_64-setup.exe"),
        ("linux", "x86_64", Some("appimage")) => Some("linux-x86_64.AppImage"),
        ("linux", "x86_64", Some("deb")) => Some("linux-x86_64.deb"),
        ("linux", "x86_64", Some("rpm")) => Some("linux-x86_64.rpm"),
        ("linux", "x86_64", Some("pacman")) => Some("linux-x86_64.pkg.tar.zst"),
        _ => None,
    }
}

#[cfg(test)]
pub(super) mod tests;
