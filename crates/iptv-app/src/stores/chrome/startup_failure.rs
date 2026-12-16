//! The recovery state of a store that failed to open at startup
//! (`shell::startup_view`).

use iptv_presentation::library_recovery::{Cause as RecoveryCause, Recovery};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Cause {
    Corrupt,
    KeyUnavailable(&'static str),
    LinuxLibraryKey {
        message: &'static str,
        offer_file_key: bool,
    },
    Newer {
        found: u32,
        supported: u32,
    },
    RestartRequired(&'static str),
    Other(&'static str),
}

impl Cause {
    pub(crate) fn recovery_cause(&self) -> RecoveryCause {
        match self {
            Self::Corrupt => RecoveryCause::Corrupt,
            Self::KeyUnavailable(_) | Self::LinuxLibraryKey { .. } => RecoveryCause::KeyUnavailable,
            Self::Newer { .. } => RecoveryCause::NewerSchema,
            Self::RestartRequired(_) => RecoveryCause::RestartRequired,
            Self::Other(_) => RecoveryCause::Other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Notice {
    Message(&'static str),
    Rejection(iptv_runtime::backup::error::Rejection),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct StoreFailure {
    pub(crate) path: Option<std::path::PathBuf>,
    pub(crate) suppress_path_in_details: bool,
    pub(crate) cause: Cause,
    pub(crate) controls: Recovery,
    pub(crate) notice: Option<Notice>,
}
