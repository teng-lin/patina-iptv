use std::{
    any::Any,
    fmt,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use tokio::{runtime::Handle, sync::Notify, time::Instant};
use tokio_util::task::AbortOnDropHandle;

use super::{
    Availability, Backend, BackendConnect, Connection, CredentialKey, CredentialStore, Delivery,
    Error, ErrorKind, Feature, Features, Pairing, PeerTrust, Stage,
    credentials::{CredentialBook, Forget, MemoryStore},
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

type Progress = Box<dyn Fn(Vec<Route>) + Send>;

/// Stable identifier for the backend of a route.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProtocolId(&'static str);

impl ProtocolId {
    #[cfg_attr(
        not(any(test, feature = "googlecast", feature = "airplay")),
        expect(dead_code, reason = "requires a backend")
    )]
    pub(crate) fn new(value: &'static str) -> Self {
        Self(value)
    }

    pub fn as_str(&self) -> &str {
        self.0
    }
}

/// An opaque, protocol-qualified route identity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RouteId(String);

impl RouteId {
    /// An opaque key for callers that represent a route selection as text.
    /// Its format is private. Store credential bytes using `CredentialKey`.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone)]
pub struct Route {
    id: RouteId,
    protocol: ProtocolId,
    candidate: Candidate,
    owner: Arc<()>,
}

impl fmt::Debug for Route {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Route")
            .field("id", &self.id)
            .field("protocol", &self.protocol)
            .finish_non_exhaustive()
    }
}

impl Route {
    pub fn id(&self) -> &RouteId {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.candidate.name
    }

    pub fn protocol(&self) -> &ProtocolId {
        &self.protocol
    }

    /// Whether discovery supplied an identifier the sender can resolve again.
    pub fn has_stable_identity(&self) -> bool {
        self.candidate.stable_id.is_some()
    }

    pub fn availability(&self, feature: Feature) -> Availability {
        self.candidate.hints.availability(feature)
    }

    #[cfg_attr(
        not(any(test, feature = "googlecast", feature = "airplay")),
        expect(dead_code, reason = "requires a backend")
    )]
    pub(crate) fn payload<T: Any>(&self) -> Option<&T> {
        self.candidate.payload.downcast_ref::<T>()
    }

    fn credential_key(&self) -> Option<CredentialKey> {
        self.candidate
            .stable_id
            .as_ref()
            .map(|_| CredentialKey::new(self.id.0.clone()))
    }
}

#[derive(Clone)]
pub(crate) struct Candidate {
    name: String,
    stable_id: Option<String>,
    payload: Arc<dyn Any + Send + Sync>,
    hints: Features,
}

impl Candidate {
    #[cfg_attr(
        not(any(test, feature = "googlecast", feature = "airplay")),
        expect(dead_code, reason = "requires a backend")
    )]
    pub(crate) fn new(
        name: String,
        stable_id: Option<String>,
        payload: impl Any + Send + Sync,
        hints: Features,
    ) -> Self {
        Self {
            name,
            stable_id: stable_id.filter(|identity| !identity.is_empty()),
            payload: Arc::new(payload),
            hints,
        }
    }

    fn into_route(self, protocol: ProtocolId, owner: Arc<()>) -> Route {
        static NEXT_EPHEMERAL: AtomicU64 = AtomicU64::new(0);
        let identity = match &self.stable_id {
            Some(identity) => format!("{}:stable:{}", protocol.as_str(), identity),
            None => format!(
                "{}:ephemeral:{}",
                protocol.as_str(),
                NEXT_EPHEMERAL.fetch_add(1, Ordering::Relaxed)
            ),
        };
        Route {
            id: RouteId(identity),
            protocol,
            candidate: self,
            owner,
        }
    }
}

#[derive(Clone)]
pub(crate) struct ScanSink(Arc<Mutex<Option<Vec<Candidate>>>>, Arc<Notify>);

impl ScanSink {
    #[cfg(all(test, feature = "airplay", target_os = "linux", feature = "avahi"))]
    pub(crate) fn new() -> Self {
        Self::notifying(Arc::new(Notify::new()))
    }

    fn notifying(changed: Arc<Notify>) -> Self {
        Self(Arc::new(Mutex::new(Some(Vec::new()))), changed)
    }

    /// Replace everything this backend published in the current window.
    #[cfg_attr(
        not(feature = "googlecast"),
        expect(dead_code, reason = "used by the Google Cast backend")
    )]
    pub(crate) fn replace(&self, candidates: Vec<Candidate>) {
        if let Some(routes) = self.0.lock().unwrap().as_mut() {
            *routes = candidates;
            self.1.notify_one();
        }
    }

    fn stable(&self) -> Vec<Candidate> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .filter(|candidate| candidate.stable_id.is_some())
            .cloned()
            .collect()
    }

    #[cfg_attr(
        not(any(test, feature = "airplay")),
        expect(dead_code, reason = "used by the AirPlay backend")
    )]
    pub(crate) fn push(&self, candidate: Candidate) {
        let mut guard = self.0.lock().unwrap();
        let Some(routes) = guard.as_mut() else { return };
        if let Some(stable_id) = &candidate.stable_id
            && let Some(existing) = routes
                .iter_mut()
                .find(|entry| entry.stable_id.as_ref() == Some(stable_id))
        {
            *existing = candidate;
        } else {
            routes.push(candidate);
        }
        self.1.notify_one();
    }

    #[cfg_attr(
        not(any(test, feature = "airplay")),
        expect(dead_code, reason = "used by the AirPlay backend")
    )]
    pub(crate) fn remove(&self, stable_id: &str) {
        if let Some(routes) = self.0.lock().unwrap().as_mut() {
            routes.retain(|candidate| candidate.stable_id.as_deref() != Some(stable_id));
            self.1.notify_one();
        }
    }

    pub(crate) fn finish(&self) -> Vec<Candidate> {
        self.0.lock().unwrap().take().unwrap_or_default()
    }
}

struct ScanWindows(Vec<(ProtocolId, ScanSink)>);

impl Drop for ScanWindows {
    fn drop(&mut self) {
        for (_, sink) in &self.0 {
            sink.finish();
        }
    }
}

#[derive(Debug)]
pub struct Discovery {
    routes: Vec<Route>,
    issues: Vec<DiscoveryIssue>,
}

impl Discovery {
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    pub fn issues(&self) -> &[DiscoveryIssue] {
        &self.issues
    }
}

#[derive(Clone, Debug)]
pub struct DiscoveryIssue {
    protocol: ProtocolId,
    error: Error,
}

impl DiscoveryIssue {
    pub fn protocol(&self) -> &ProtocolId {
        &self.protocol
    }

    pub fn error(&self) -> &Error {
        &self.error
    }
}

#[non_exhaustive]
pub enum Connect {
    Ready(Connection),
    PinRequired(Pairing),
}

pub struct CastBuilder {
    credentials: CredentialBook,
    #[cfg(feature = "airplay")]
    airplay_enabled: bool,
    #[cfg(feature = "airplay")]
    airplay_timing_port: Option<std::num::NonZeroU16>,
    #[cfg(feature = "airplay")]
    airplay_timing_fallback: bool,
}

impl CastBuilder {
    pub fn credential_store(mut self, store: impl CredentialStore + 'static) -> Self {
        self.credentials = CredentialBook::new(store);
        self
    }

    /// Include the AirPlay backend in discovery. Enabled by default when compiled in.
    #[cfg(feature = "airplay")]
    pub fn airplay_enabled(mut self, enabled: bool) -> Self {
        self.airplay_enabled = enabled;
        self
    }

    /// Use a fixed UDP timing port for AirPlay. By default the OS selects it.
    #[cfg(feature = "airplay")]
    pub fn airplay_timing_port(mut self, port: Option<std::num::NonZeroU16>) -> Self {
        self.airplay_timing_port = port;
        self
    }

    /// Treat the AirPlay timing port as a preference: bind an OS-selected
    /// port when it is already in use.
    #[cfg(feature = "airplay")]
    pub fn airplay_timing_port_fallback(mut self, fallback: bool) -> Self {
        self.airplay_timing_fallback = fallback;
        self
    }

    /// Create a sender while entered in a live Tokio runtime with I/O and
    /// time enabled. Returns an error when there are no enabled backends.
    pub fn build(self) -> Result<Cast, Error> {
        let backends: Vec<Arc<dyn Backend>> = vec![
            #[cfg(feature = "googlecast")]
            Arc::new(crate::googlecast::adapter::GoogleCast::default()),
        ];
        #[cfg(feature = "airplay")]
        let backends = {
            let mut backends = backends;
            if self.airplay_enabled {
                backends.push(Arc::new(
                    crate::airplay::AirPlay::new(self.airplay_timing_port)
                        .with_timing_fallback(self.airplay_timing_fallback),
                ));
            }
            backends
        };
        self.build_with(backends)
    }

    pub(crate) fn build_with(self, backends: Vec<Arc<dyn Backend>>) -> Result<Cast, Error> {
        let runtime = Handle::try_current().map_err(|_| {
            Error::new(
                ErrorKind::Unavailable,
                Stage::Configuration,
                Delivery::NotSent,
            )
        })?;
        if backends.is_empty() {
            return Err(Error::new(
                ErrorKind::Unavailable,
                Stage::Configuration,
                Delivery::NotSent,
            ));
        }
        let runtime = Runtime::capture(runtime);
        let service = Cast {
            inner: Arc::new(CastInner {
                backends,
                owner: Arc::new(()),
                credentials: self.credentials,
                runtime,
            }),
        };
        Ok(service)
    }
}

#[derive(Clone)]
pub struct Cast {
    inner: Arc<CastInner>,
}

struct CastInner {
    backends: Vec<Arc<dyn Backend>>,
    owner: Arc<()>,
    credentials: CredentialBook,
    runtime: Runtime,
}

struct RuntimeState {
    lifetime: Weak<()>,
    shutdown: tokio_util::sync::CancellationToken,
}

impl Drop for RuntimeState {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

#[derive(Clone)]
pub(crate) struct Runtime {
    pub(crate) handle: Handle,
    state: Arc<RuntimeState>,
}

impl Runtime {
    fn capture(handle: Handle) -> Self {
        let lifetime = Arc::new(());
        let shutdown = tokio_util::sync::CancellationToken::new();
        let state = Arc::new(RuntimeState {
            lifetime: Arc::downgrade(&lifetime),
            shutdown: shutdown.clone(),
        });
        // The runtime owns the strong marker, including when the task is
        // retired without ever being polled.
        handle.spawn(async move {
            let _lifetime = lifetime;
            shutdown.cancelled().await;
        });
        Self { handle, state }
    }

    pub(crate) fn check(&self, stage: Stage) -> Result<(), Error> {
        if self.state.lifetime.strong_count() == 0 {
            return Err(Error::new(ErrorKind::Unavailable, stage, Delivery::NotSent));
        }
        Ok(())
    }
}

impl Cast {
    /// Resolve the selected route for a direct stream without launching a
    /// receiver app. The returned endpoint has the same identity checks as
    /// a media connection.
    #[cfg(feature = "googlecast-streaming")]
    pub async fn streaming_address(&self, route: &Route) -> Result<std::net::SocketAddr, Error> {
        self.verify_owner(route, Stage::Connect)?;
        self.inner.runtime.check(Stage::Connect)?;
        let inner = self.inner.clone();
        let route = route.clone();
        let worker = self.inner.runtime.handle.spawn(async move {
            inner
                .backend(&route)
                .ok_or_else(|| connect_error(ErrorKind::Unsupported))?
                .streaming_address(&route)
                .await
        });
        AbortOnDropHandle::new(worker)
            .await
            .map_err(|_| connect_error(ErrorKind::Unavailable))?
    }

    pub fn builder() -> CastBuilder {
        CastBuilder {
            credentials: CredentialBook::new(MemoryStore::default()),
            #[cfg(feature = "airplay")]
            airplay_enabled: true,
            #[cfg(feature = "airplay")]
            airplay_timing_port: None,
            #[cfg(feature = "airplay")]
            airplay_timing_fallback: false,
        }
    }

    pub async fn discover(&self, window: Duration) -> Result<Discovery, Error> {
        self.scan(window, None).await
    }

    /// Like [`discover`](Self::discover), and also reports the stable-identity
    /// routes found so far whenever that set changes during the window. A
    /// reported route can be connected before the scan finishes. The returned
    /// snapshot is authoritative and may also contain scan-local routes.
    pub async fn discover_with_progress(
        &self,
        window: Duration,
        progress: impl Fn(Vec<Route>) + Send + 'static,
    ) -> Result<Discovery, Error> {
        self.scan(window, Some(Box::new(progress))).await
    }

    async fn scan(&self, window: Duration, progress: Option<Progress>) -> Result<Discovery, Error> {
        self.inner.runtime.check(Stage::Discovery)?;
        let now = self.inner.runtime.handle.enter();
        let deadline = Instant::now()
            .checked_add(window)
            .filter(|_| !window.is_zero());
        drop(now);
        let deadline = deadline.ok_or_else(|| discovery_error(ErrorKind::InvalidInput))?;
        let inner = self.inner.clone();
        let scan = self
            .inner
            .runtime
            .handle
            .spawn(async move { inner.scan(deadline, progress).await });
        AbortOnDropHandle::new(scan)
            .await
            .map_err(|_| discovery_error(ErrorKind::Unavailable))?
    }

    pub async fn connect(&self, route: &Route) -> Result<Connect, Error> {
        self.verify_owner(route, Stage::Connect)?;
        self.inner.runtime.check(Stage::Connect)?;
        let inner = self.inner.clone();
        let route = route.clone();
        let started = Arc::new(AtomicBool::new(false));
        let worker_started = started.clone();
        let connect = self
            .inner
            .runtime
            .handle
            .spawn(async move { inner.connect(route, &worker_started).await });
        AbortOnDropHandle::new(connect)
            .await
            .map_err(|_| connect_interrupted(ErrorKind::Unavailable, &started))?
    }

    pub async fn forget(&self, route: &Route) -> Result<(), Error> {
        self.verify_owner(route, Stage::Store)?;
        if !self
            .inner
            .backend(route)
            .is_some_and(|backend| backend.uses_credentials())
        {
            return Ok(());
        }
        let Some(key) = route.credential_key() else {
            return Ok(());
        };
        self.inner.runtime.check(Stage::Store)?;
        // Once initiated, finish a forget even if its caller stops waiting.
        let credentials = self.inner.credentials.clone();
        let forgetting: Forget = credentials.begin_forget(&key);
        self.inner
            .runtime
            .handle
            .spawn(async move { credentials.forget(key, forgetting).await })
            .await
            .map_err(|_| Error::new(ErrorKind::Unavailable, Stage::Store, Delivery::NotSent))?
    }

    fn verify_owner(&self, route: &Route, stage: Stage) -> Result<(), Error> {
        if Arc::ptr_eq(&self.inner.owner, &route.owner) {
            Ok(())
        } else {
            Err(Error::new(
                ErrorKind::InvalidInput,
                stage,
                Delivery::NotSent,
            ))
        }
    }
}

impl CastInner {
    fn backend(&self, route: &Route) -> Option<&dyn Backend> {
        self.backends
            .iter()
            .find(|backend| backend.protocol() == route.protocol)
            .map(Arc::as_ref)
    }

    async fn scan(
        &self,
        deadline: Instant,
        progress: Option<Progress>,
    ) -> Result<Discovery, Error> {
        let changed = Arc::new(Notify::new());
        let windows = ScanWindows(
            self.backends
                .iter()
                .map(|backend| (backend.protocol(), ScanSink::notifying(changed.clone())))
                .collect(),
        );
        let mut scans = FuturesUnordered::new();
        for (i, backend) in self.backends.iter().enumerate() {
            let scan = backend.discover(deadline, windows.0[i].1.clone());
            scans.push(async move { (i, scan.await) });
        }
        let mut statuses: Vec<_> = (0..self.backends.len()).map(|_| None).collect();
        let timeout = tokio::time::sleep_until(deadline);
        tokio::pin!(timeout);
        let mut reported = Vec::new();
        loop {
            tokio::select! {
                biased;
                result = scans.next() => match result {
                    Some((i, status)) => statuses[i] = Some(status),
                    None => break,
                },
                _ = &mut timeout => break,
                () = changed.notified(), if progress.is_some() => {
                    let routes: Vec<Route> = windows
                        .0
                        .iter()
                        .flat_map(|(protocol, sink)| {
                            sink.stable().into_iter().map(|candidate| {
                                candidate.into_route(protocol.clone(), self.owner.clone())
                            })
                        })
                        .collect();
                    let ids: Vec<RouteId> = routes.iter().map(|route| route.id.clone()).collect();
                    if ids != reported
                        && let Some(progress) = &progress
                    {
                        reported = ids;
                        progress(routes);
                    }
                }
            }
        }
        drop(scans);
        let mut routes = Vec::new();
        let mut issues = Vec::new();
        for ((protocol, sink), status) in windows.0.iter().zip(statuses) {
            for candidate in sink.finish() {
                routes.push(candidate.into_route(protocol.clone(), self.owner.clone()));
            }
            let status = status.unwrap_or_else(|| Err(discovery_error(ErrorKind::TimedOut)));
            if let Err(error) = status {
                issues.push(DiscoveryIssue {
                    protocol: protocol.clone(),
                    error,
                });
            }
        }
        if issues.len() == self.backends.len() && routes.is_empty() {
            return Err(Error::discovery(issues));
        }
        Ok(Discovery { routes, issues })
    }

    async fn connect(&self, route: Route, started: &AtomicBool) -> Result<Connect, Error> {
        let backend = self
            .backend(&route)
            .ok_or_else(|| connect_error(ErrorKind::Unsupported))?;
        let attempt = route
            .credential_key()
            .filter(|_| backend.uses_credentials())
            .map(|key| self.credentials.begin_pair(key))
            .transpose()?;
        let interrupted = |kind| connect_interrupted(kind, started);
        let connect = async {
            let credential = if let Some(attempt) = &attempt {
                self.credentials.load(attempt).await?
            } else {
                None
            };
            started.store(true, Ordering::Relaxed);
            let result = tokio::time::timeout(CONNECT_TIMEOUT, backend.connect(&route, credential))
                .await
                .map_err(|_| interrupted(ErrorKind::TimedOut))??;
            Ok::<_, Error>(result)
        };
        let result = tokio::select! {
            biased;
            _ = super::credentials::attempt_cancelled(attempt.as_ref()) => {
                return Err(interrupted(ErrorKind::Cancelled));
            }
            result = connect => result?,
        };
        if super::credentials::attempt_is_cancelled(attempt.as_ref()) {
            match result {
                BackendConnect::Ready(mut driver) => driver.close().await,
                BackendConnect::PinRequired(mut driver) => driver.cancel().await,
            }
            return Err(interrupted(ErrorKind::Cancelled));
        }
        let needs_verification = attempt
            .as_ref()
            .is_some_and(|attempt| attempt.has_credential());
        match result {
            BackendConnect::Ready(mut driver)
                if needs_verification && driver.peer_trust() != PeerTrust::VerifiedPairing =>
            {
                driver.close().await;
                Err(connect_error(ErrorKind::IdentityMismatch))
            }
            BackendConnect::Ready(driver) => Ok(Connect::Ready(Connection::new(
                driver,
                self.runtime.clone(),
            ))),
            BackendConnect::PinRequired(mut driver) if needs_verification => {
                driver.cancel().await;
                Err(connect_error(ErrorKind::IdentityMismatch))
            }
            BackendConnect::PinRequired(driver) => Ok(Connect::PinRequired(Pairing::start(
                driver,
                self.runtime.clone(),
                self.credentials.clone(),
                attempt,
            ))),
        }
    }
}

fn discovery_error(kind: ErrorKind) -> Error {
    Error::new(kind, Stage::Discovery, Delivery::NotSent)
}

fn connect_error(kind: ErrorKind) -> Error {
    Error::new(kind, Stage::Connect, Delivery::NotSent)
}

fn connect_interrupted(kind: ErrorKind, started: &AtomicBool) -> Error {
    let delivery = if started.load(Ordering::Relaxed) {
        Delivery::MayHaveReachedReceiver
    } else {
        Delivery::NotSent
    };
    Error::new(kind, Stage::Connect, delivery)
}

#[cfg(all(test, feature = "airplay"))]
#[tokio::test]
async fn app_can_disable_airplay_without_changing_the_compiled_protocols() {
    let standalone = Cast::builder().build().unwrap();
    assert!(
        standalone
            .inner
            .backends
            .iter()
            .any(|backend| backend.protocol().as_str() == "airplay")
    );
    let opt_out = Cast::builder().airplay_enabled(false).build();
    #[cfg(feature = "googlecast")]
    {
        let cast = opt_out.unwrap();
        assert_eq!(cast.inner.backends.len(), 1);
        assert_eq!(cast.inner.backends[0].protocol().as_str(), "googlecast");
    }
    #[cfg(not(feature = "googlecast"))]
    assert_eq!(opt_out.err().unwrap().kind(), ErrorKind::Unavailable);
}
