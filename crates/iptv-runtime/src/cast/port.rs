//! Leaf cast port traits shared by `ports.rs` and `cast.rs`.
use super::pairing::PairingPrompt;
use crate::parental::gate::ExternalPlaybackAuthorization;
use iptv_core::{
    cast::{Command, Controls, Error, Receiver, RemoteState},
    playback::PlaySource,
};
use std::{any::Any, future::Future, pin::Pin, sync::Arc};

/// Whether the host cast port includes AirPlay receivers alongside Chromecast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirPlayMode {
    Disabled,
    Enabled,
}

/// The viewer's requested Chromecast transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoogleCastMode {
    PreferProvider,
    PreferStreaming,
    HttpRelay,
}

/// Verified information available without opening another provider connection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SourceFormat {
    #[default]
    Unknown,
    Dash,
}

pub struct Source {
    pub media: PlaySource,
    pub format: SourceFormat,
}

pub type Task<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Receives the receivers found so far while a scan is still running.
pub type DiscoveryProgress = Box<dyn Fn(Vec<Receiver>) + Send + Sync>;

pub trait Port: Send + Sync {
    fn configure_airplay(&self, _mode: AirPlayMode) {}
    fn configure_google_cast(&self, _mode: GoogleCastMode) {}
    fn last_peer_ip(&self) -> Option<String> {
        None
    }
    fn discover(&self) -> Task<'_, Vec<Receiver>>;
    /// Like [`discover`](Self::discover), reporting selectable receivers as
    /// they are found. The returned list is the scan's final result.
    fn discover_progress(&self, progress: DiscoveryProgress) -> Task<'_, Vec<Receiver>> {
        drop(progress);
        self.discover()
    }
    fn forget(&self, _receiver: Receiver) -> Task<'_, ()> {
        Box::pin(std::future::ready(Err(Error::Unsupported)))
    }
    /// Connects and prepares the handoff without opening the upstream.
    fn prepare(
        &self,
        receiver: Receiver,
        source: Source,
        configured_provider: bool,
        pairing: PairingPrompt,
    ) -> Task<'_, Box<dyn Prepared>>;
}

/// A system route picker is mounted by the host; its player remains owned by
/// this runtime's transport. The opaque view identity carries no media metadata.
pub trait NativePort: Send + Sync {
    fn view_id(&self) -> Option<u64>;
    fn prepare(&self, source: PlaySource) -> Task<'_, Box<dyn Prepared>>;
    fn cancel_pending(&self);
    /// Join queued player cleanup before local audio resumes after a failed handoff.
    fn flush(&self) -> Retirement<'_> {
        Box::pin(std::future::ready(()))
    }
}

pub trait Prepared: Send {
    /// Recheck policy and intent while a system picker waits for owner approval.
    fn guard(&mut self, _current: Box<dyn Fn() -> bool + Send + Sync>) {}
    /// Prepares the receiver without opening the provider input.
    fn load(&mut self) -> Task<'_, ()>;
    /// Open and settle under the grant, joining input retirement on denial.
    fn allow(self: Box<Self>, authorization: &Authorization) -> Task<'_, Admitted>;
}

/// Sealed marker implemented only by `store_service::Services` in `cast.rs`.
pub(super) trait AuthorizationServices: Any + Send + Sync {}

/// Monitors the playback grant while the receiver owns an unpublished relay.
pub struct Authorization {
    pub(super) grant: ExternalPlaybackAuthorization,
    pub(super) services: Box<dyn AuthorizationServices>,
}

pub struct Admitted {
    pub remote: Arc<dyn Remote>,
    pub paused: bool,
}

pub type Retirement<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

pub trait Remote: Send + Sync {
    fn command(&self, command: Command) -> Task<'_, ()>;
    /// Whether the receiver fetches the original stream from the provider.
    fn fetches_from_provider(&self) -> bool {
        false
    }
    /// The most recent session capabilities, available without making a network request.
    fn controls(&self) -> Option<Controls> {
        Some(Controls::ALL)
    }
    /// Reports the owned media session, or a transport error if its state is unknown.
    fn state(&self) -> Task<'_, RemoteState>;

    /// Whether a host playback control explicitly requested Stop.
    fn viewer_stopped(&self) -> bool {
        false
    }
    /// Joins upstream retirement before the account claim can be released.
    fn retire(&self) -> Retirement<'_>;
    /// Reports uncertainty when the receiver owns the provider connection.
    fn retire_checked(&self) -> Task<'_, ()> {
        Box::pin(async {
            self.retire().await;
            Ok(())
        })
    }
    /// A native receiver can keep its route for the immediately following channel.
    fn retire_for_replacement(&self) -> Retirement<'_> {
        self.retire()
    }
    /// Stop this media for a new load on the same receiver, which keeps the
    /// receiver application that the next load reuses.
    fn stop_for_replacement(&self) -> Task<'_, ()> {
        self.stop_checked()
    }
    /// Revoke relay access even when the control connection has been lost.
    fn stop(&self) -> Retirement<'_> {
        Box::pin(async {
            self.retire().await;
            let _ = self.command(Command::Stop).await;
        })
    }
    /// Joins retirement and tells the viewer if the remote outcome is uncertain.
    fn stop_checked(&self) -> Task<'_, ()> {
        Box::pin(async {
            self.stop().await;
            Ok(())
        })
    }
}
