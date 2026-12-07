//! Portable release and update status values. Package authorization stays native.

/// An explicitly selected package link, not a verified installation asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadLink {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// Semantic version without the optional tag's `v` prefix.
    pub version: String,
    /// Plain release body; views must not execute embedded HTML or remote media.
    pub notes: String,
    pub published_at: Option<String>,
    pub url: String,
    pub download: Option<DownloadLink>,
}

impl ReleaseInfo {
    /// Whether this release is a pre-release (e.g. `0.3.0-beta.1`).
    pub fn is_prerelease(&self) -> bool {
        self.version.contains('-')
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseStatus {
    Current,
    /// A development or newer installation must never be offered a downgrade.
    Ahead,
    UpdateAvailable,
    /// A newer release exists, but this installation has no matching package.
    NoCompatiblePackage,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseCheck {
    pub installed_version: String,
    pub release: ReleaseInfo,
    pub status: ReleaseStatus,
}

/// Deliberately contains no server body, URL, or provider credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    InvalidInstalledVersion,
    Network,
    Timeout,
    RateLimited,
    Http(u16),
    InvalidResponse,
    NoStableRelease,
    TooManyReleases,
    /// A signed release manifest was found, but it did not verify or is
    /// older than one this installation already accepted.
    Unverified,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

impl Channel {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "beta" => Self::Beta,
            _ => Self::Stable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Frequency {
    Never,
    #[default]
    OnLaunch,
    Daily,
    Weekly,
    Monthly,
}

impl Frequency {
    pub fn from_setting(value: &str) -> Self {
        match value {
            "never" => Self::Never,
            "on_launch" => Self::OnLaunch,
            "daily" => Self::Daily,
            "weekly" => Self::Weekly,
            "monthly" => Self::Monthly,
            _ => Self::OnLaunch,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Manual,
    Startup,
    /// A foreground timer or resume observation, including a long-running app.
    Automatic,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub checking: bool,
    pub cached: Option<ReleaseCheck>,
    pub error: Option<CheckError>,
    pub notice: Option<ReleaseCheck>,
    pub last_success: Option<i64>,
    pub last_attempt: Option<i64>,
    pub retry_after: Option<i64>,
    pub skipped_version: Option<String>,
}
