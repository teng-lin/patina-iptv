use std::cmp::Ordering;

use serde_json::Value;

use crate::update_model::Channel;

/// Identity of a packaged build. An unknown format only receives release information.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    pub platform: &'static str,
    pub architecture: &'static str,
    pub format: Option<String>,
    pub version: &'static str,
    pub android_code: Option<u64>,
    /// Known minimum capabilities of this installation.
    pub minimum: Value,
}

impl InstalledPackage {
    /// A release build may stamp its direct package format. Linux identifies
    /// the package beside its executable because its four formats share a build.
    pub fn native(version: &'static str) -> Self {
        let platform = std::env::consts::OS;
        let architecture = match (platform, std::env::consts::ARCH) {
            ("android", "aarch64") => "arm64-v8a",
            ("android", "arm") => "armeabi-v7a",
            ("macos", "aarch64") => "arm64",
            (_, architecture) => architecture,
        };
        let minimum = match platform {
            "android" => serde_json::json!({"androidApi": 26}),
            "windows" => serde_json::json!({"windows": "10.0"}),
            "macos" => serde_json::json!({"macos": "14.0"}),
            _ => serde_json::json!({"glibc": "2.39", "gtk": "4.14"}),
        };
        Self {
            platform,
            architecture,
            format: match platform {
                "macos" => option_env!("PATINA_UPDATE_PACKAGE").map(str::to_owned),
                _ => None,
            },
            version,
            android_code: None,
            minimum,
        }
    }

    pub(super) fn packaged(mut self) -> Self {
        if matches!(self.platform, "linux" | "windows") && self.format.is_none() {
            self.format = std::env::current_exe()
                .ok()
                .and_then(|exe| std::fs::read_to_string(exe.parent()?.join("patina-package")).ok())
                .map(|s| s.trim().to_owned());
        }
        self
    }
}

/// Immutable package named by a verified release. Only the selector creates one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub(super) url: String,
    pub(super) sha256: String,
    pub(super) length: u64,
    android_code: Option<u64>,
}
impl ReleaseAsset {
    pub fn url(&self) -> &str {
        &self.url
    }
    /// The package's SHA-256, as the signed manifest gives it.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn android_code(&self) -> Option<u64> {
        self.android_code
    }
    /// The exact byte count the signed manifest names.
    pub fn length(&self) -> u64 {
        self.length
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum UpdateResult {
    Current,
    Available {
        version: String,
        notes: String,
        /// Plain-text release summary from the signed manifest.
        summary: String,
        preview: bool,
        asset: ReleaseAsset,
    },
    RequirementsUnconfirmed,
    NoCompatiblePackage,
    Unavailable,
}

/// Parsed Patina release version: `MAJOR.MINOR.PATCH` or `MAJOR.MINOR.PATCH-beta.N` (`N >= 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ReleaseVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// `None` for stable, `Some(n)` for `-beta.n` (`n >= 1`), or zero for an installed alpha.
    pub beta: Option<u32>,
}

impl ReleaseVersion {
    pub fn is_prerelease(self) -> bool {
        self.beta.is_some()
    }
}

impl Ord for ReleaseVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.beta, other.beta) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(&b),
            })
    }
}

impl PartialOrd for ReleaseVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_u32_no_leading_zeros(text: &str) -> Option<u32> {
    let value: u32 = text.parse().ok()?;
    (value.to_string() == text).then_some(value)
}

/// Parses `MAJOR.MINOR.PATCH` or `MAJOR.MINOR.PATCH-beta.N` (`N >= 1`).
pub(super) fn version(text: &str) -> Option<ReleaseVersion> {
    let (core, beta) = match text.split_once('-') {
        Some((core, pre)) => {
            let suffix = pre.strip_prefix("beta.")?;
            let n = parse_u32_no_leading_zeros(suffix)?;
            if n == 0 {
                return None;
            }
            (core, Some(n))
        }
        None => (text, None),
    };
    let mut parts = core.split('.');
    let major = parse_u32_no_leading_zeros(parts.next()?)?;
    let minor = parse_u32_no_leading_zeros(parts.next()?)?;
    let patch = parse_u32_no_leading_zeros(parts.next()?)?;
    parts.next().is_none().then_some(ReleaseVersion {
        major,
        minor,
        patch,
        beta,
    })
}

/// Parses a release version allowed on `channel`.
/// Stable accepts only `MAJOR.MINOR.PATCH`; beta accepts both stable and `-beta.N`.
pub(super) fn version_for_channel(text: &str, channel: Channel) -> Option<ReleaseVersion> {
    let parsed = version(text)?;
    match channel {
        Channel::Stable if parsed.is_prerelease() => None,
        Channel::Stable | Channel::Beta => Some(parsed),
    }
}

fn meets(have: &Value, need: &Value) -> Option<bool> {
    for (name, required) in need.as_object()? {
        let actual = &have[name];
        if let Some(minimum) = required.as_u64() {
            if actual.as_u64().is_none_or(|v| v < minimum) {
                return Some(false);
            }
        } else {
            let parts = |s: &str| {
                s.split('.')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            };
            let required = parts(required.as_str()?)?;
            let Some(mut actual) = actual.as_str().and_then(parts) else {
                return Some(false);
            };
            actual.resize(actual.len().max(required.len()), 0);
            if actual < required {
                return Some(false);
            }
        }
    }
    Some(true)
}

/// Choose this installation's package from a verified release manifest
/// (`manifest::verify`). Anything inconsistent is `None`, never a package.
pub(super) fn select(
    release: &Value,
    installed: InstalledPackage,
    channel: Channel,
) -> Option<UpdateResult> {
    if release["schema"].as_u64()? != 1 || release["source"] != "github-release" {
        return None;
    }
    // An installed alpha precedes every beta of its core version. Remote
    // offers still use version_for_channel, which rejects all alphas.
    let current = match installed.version.split_once("-alpha.") {
        Some((core, suffix)) => {
            let stable = version(core)?;
            let n = parse_u32_no_leading_zeros(suffix)?;
            let expanded = (stable.major, stable.minor, stable.patch) >= (0, 3, 0);
            if stable.is_prerelease() || !(1..=if expanded { 99 } else { 1 }).contains(&n) {
                return None;
            }
            ReleaseVersion {
                beta: Some(0),
                ..stable
            }
        }
        None => version(installed.version)?,
    };
    let Some(format) = installed.format else {
        return Some(UpdateResult::NoCompatiblePackage);
    };
    let mut matches = release["packages"]
        .as_array()?
        .iter()
        .filter(|p| p["platform"] == installed.platform && p["format"] == format);
    let Some(package) = matches.next() else {
        return Some(UpdateResult::NoCompatiblePackage);
    };
    if matches.next().is_some() {
        return None;
    }
    if !package["architectures"]
        .as_array()?
        .iter()
        .any(|abi| abi == installed.architecture)
    {
        return Some(UpdateResult::NoCompatiblePackage);
    }
    let text = release["version"].as_str()?;
    let offered = version_for_channel(text, channel)?;
    if offered <= current {
        return Some(UpdateResult::Current);
    }
    if !meets(&installed.minimum, &package["minimum"])? {
        // Android reports the device API. Desktop stamps describe the oldest
        // supported host, so a higher floor needs a manual compatibility check.
        return Some(if installed.platform == "android" {
            UpdateResult::NoCompatiblePackage
        } else {
            UpdateResult::RequirementsUnconfirmed
        });
    }
    if installed.platform == "android"
        && installed
            .android_code
            .is_none_or(|n| package["versionCode"].as_u64().is_none_or(|code| code <= n))
    {
        return Some(UpdateResult::NoCompatiblePackage);
    }
    let notes = format!("https://github.com/teng-lin/patina-iptv/releases/tag/v{text}");
    let summary = release["summary"].as_str()?;
    if release["notes"] != notes
        || release["tag"].as_str() != Some(&format!("v{text}"))
        || summary.chars().count() > super::manifest::SUMMARY_LIMIT
    {
        return None;
    }
    let preview = match installed.platform {
        "windows" | "macos" => match package["signing"].as_str()? {
            "signed" => false,
            "preview" => true,
            _ => return None,
        },
        _ => false,
    };
    let suffix = match (installed.platform, format.as_str()) {
        ("android", "apk") if package["signing"] == "apk" => "android-tablet-tv.apk",
        ("windows", "exe") => "windows-x86_64-setup.exe",
        ("macos", "dmg") => "macos-arm64.dmg",
        ("linux", "appimage") => "linux-x86_64.AppImage",
        ("linux", "deb") => "linux-x86_64.deb",
        ("linux", "rpm") => "linux-x86_64.rpm",
        ("linux", "pacman") => "linux-x86_64.pkg.tar.zst",
        _ => return None,
    };
    let url = format!(
        "https://github.com/teng-lin/patina-iptv/releases/download/v{text}/Patina-{text}-{suffix}"
    );
    let sha256 = package["sha256"].as_str()?;
    let length = package["length"].as_u64()?;
    if package["url"] != url
        || !(1..=2_147_483_648).contains(&length)
        || sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let asset = ReleaseAsset {
        url,
        length,
        sha256: sha256.into(),
        android_code: package["versionCode"].as_u64(),
    };
    Some(UpdateResult::Available {
        version: text.to_owned(),
        notes,
        summary: summary.to_owned(),
        preview,
        asset,
    })
}
