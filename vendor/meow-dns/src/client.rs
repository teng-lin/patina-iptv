//! Internal DNS client transports — UDP, TCP, DoT, DoH.
//!
//! Sockets are created through a pluggable [`SocketFactory`] so the caller
//! (e.g. an Android VPN service) can intercept fd creation and call
//! `protect()` before the socket is used. This is the reason the project
//! ships its own DNS client instead of relying on `hickory-resolver`.

use crate::cache::QueryFamilies;
#[cfg(feature = "quic-dns")]
use crate::quic::{QuicMode, QuicUpstream};
use hickory_proto::op::{Message, MessageType, OpCode, Query, ResponseCode};
use hickory_proto::rr::{Name, RData, Record, RecordType};
use hickory_proto::serialize::binary::{BinDecodable, BinEncodable};
use std::collections::{hash_map::Entry, HashMap, HashSet};
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::Mutex as AsyncMutex;

use meow_common::atomic::{AtomicU, Uint};
use std::sync::atomic::Ordering;

#[cfg(feature = "encrypted")]
use meow_transport::tls::{TlsConfig, TlsLayer};

/// Default per-query timeout (matches the hickory-resolver value previously
/// used in `Resolver::build_*`).
pub const DEFAULT_QUERY_TIMEOUT: Duration = Duration::from_secs(5);

tokio::task_local! {
    /// The earliest active DNS query deadline enclosing this task.
    static QUERY_DEADLINE: tokio::time::Instant;
}

/// The deadline of the DNS query this task is answering, if one is active.
/// Nested lookups take the earliest enclosing deadline rather than extending
/// the caller's budget.
pub(crate) fn active_query_deadline() -> Option<tokio::time::Instant> {
    QUERY_DEADLINE.try_with(|deadline| *deadline).ok()
}

/// Run `fut` with this query's deadline visible to nested bootstrap lookups.
/// The timeout future itself still enforces the budget; the task-local only
/// propagates it across adapter boundaries the timeout cannot name.
pub(crate) async fn query_deadline_scope<F: Future>(timeout: Duration, fut: F) -> F::Output {
    // tokio::time::timeout treats an overflowing deadline as "no timer".
    // Not installing a new scope preserves the same meaning here — and keeps
    // any earlier enclosing deadline visible instead of extending it.
    let Some(own) = tokio::time::Instant::now().checked_add(timeout) else {
        return fut.await;
    };
    query_deadline_at_scope(
        active_query_deadline().map_or(own, |outer| outer.min(own)),
        fut,
    )
    .await
}

/// Run `fut` under a query timeout whose timer and task-local deadline are
/// the same instant. Sharing the first computed instant means the race's
/// deadline is never later than the cancellation timer; `Timeout` polls the
/// inner future first, so a system race can return a retained upstream error
/// reply instead of having the timer drop the exchange.
pub(crate) async fn query_timeout_scope<F: Future>(
    timeout: Duration,
    fut: F,
) -> Result<F::Output, tokio::time::error::Elapsed> {
    let own = tokio::time::Instant::now().checked_add(timeout);
    let timer = match own {
        Some(deadline) => tokio::time::timeout_at(deadline, fut),
        None => tokio::time::timeout(timeout, fut),
    };
    let Some(own) = own else {
        return timer.await;
    };
    query_deadline_at_scope(
        active_query_deadline().map_or(own, |outer| outer.min(own)),
        timer,
    )
    .await
}

/// Run `fut` under an already-computed query deadline. QUIC driver tasks use
/// this to restore the deadline carried by the query that started a new
/// connection generation; the long-lived task itself must not inherit it.
///
/// This stays a plain future adapter rather than an `async fn`: the extra
/// state-machine layer is pure overhead at every call site, and debug builds
/// materialize that nesting as native stack while the config parser polls
/// its startup future chain.
pub(crate) fn query_deadline_at_scope<F: Future>(
    deadline: tokio::time::Instant,
    fut: F,
) -> impl Future<Output = F::Output> {
    QUERY_DEADLINE.scope(deadline, fut)
}

/// Maximum number of *idle* pooled `tcp://` streams per [`DnsClient`].
///
/// This bounds only the keep-alive pool: a stream is pushed on return
/// only while the pool is below this size (see [`Pool::push`]).
/// Concurrent exchanges are **not** capped by this value — a `tcp://`
/// nameserver can be a user's primary resolver (a common way to dodge
/// UDP truncation/pollution), and capping concurrent exchanges at the
/// pool size would queue bursts into the 5 s outer timeout and
/// reintroduce intermittent DNS timeouts (issue #460). Every
/// concurrent exchange beyond the pool simply opens its own
/// connection, and surplus validated streams are closed on return
/// instead of being pooled.
///
/// Tuning note (review N1): with this design the reuse benefit applies
/// to queries that arrive while an idle stream exists — a fully
/// concurrent burst larger than this capacity pays a fresh connect (and,
/// on Android, a `protect(fd)` call) per query. Raising the idle
/// capacity to match real burst concurrency (16–32) restores reuse for
/// bursts; the cost is a few more long-lived sockets per `tcp://`
/// upstream. Left at 4 for the maintainer to tune.
const TCP_POOL_CAPACITY: usize = 4;
/// How long a pooled `tcp://` stream may sit idle before it is closed rather
/// than reused.
///
/// A pooled stream can be dropped by an upstream or a NAT without an RST or a
/// FIN ever reaching us: the write still succeeds and the peer simply never
/// answers, so the reuse attempt burns its whole read deadline before falling
/// back to a fresh connect. Reaping on an idle clock keeps that worst case out
/// of the common path — queries arriving while a stream is still inside this
/// window can reuse it (staggered bursts share connections), while a stream
/// idle past this window is closed and the next query pays only a normal
/// connect. Note a *fully concurrent* burst larger than [`TCP_POOL_CAPACITY`]
/// dials fresh by design — reuse there would require capping concurrency,
/// which is exactly what this PR removes (see [`TCP_POOL_CAPACITY`]). RFC
/// 7766 §6.2.3 recommends clients close idle connections well inside typical
/// server timeouts; 30 s stays under the shortest of those while still
/// covering the bursts pooling exists to serve.
const TCP_POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum number of *idle* pooled DoT/DoH sessions per [`DnsClient`].
/// Same doctrine as [`TCP_POOL_CAPACITY`]: bounds only the keep-alive
/// pool; concurrent exchanges are never capped — a burst dials fresh
/// conns and surplus validated sessions close at push.
#[cfg(feature = "encrypted")]
const TLS_POOL_CAPACITY: usize = 4;

/// Idle window for pooled DoT/DoH sessions — the same 30 s rationale as
/// [`TCP_POOL_IDLE_TIMEOUT`]: servers drop long-idle conns anyway, and
/// RFC 7766 §6.2.3 asks clients to close well inside server timeouts.
#[cfg(feature = "encrypted")]
const TLS_POOL_IDLE_TIMEOUT: Duration = TCP_POOL_IDLE_TIMEOUT;

/// Floor of a reused TLS conn's exchange deadline. The reuse attempt runs
/// under `min(timeout/2, max(4×est_rtt, REUSED_TLS_MIN_BUDGET))` — see
/// [`tls_reuse_budget`] for the full rule including the viability skip: a
/// silently half-closed conn (NAT/upstream dropped the socket — write
/// succeeds, peer never answers) must be discovered fast enough to leave
/// a full fresh-dial budget, while proxied DoH RTTs that legitimately
/// exceed a flat cap still get `4×` their proven exchange time.
#[cfg(feature = "encrypted")]
const REUSED_TLS_MIN_BUDGET: Duration = Duration::from_millis(250);

/// Budget for the best-effort `close_notify` a pooled TLS conn gets when
/// the pool discards it in an async context — pure politeness, so it is
/// capped hard and failure is ignored.
#[cfg(feature = "encrypted")]
const POLITE_CLOSE_BUDGET: Duration = Duration::from_millis(100);

/// Process-wide generation of pooled upstream connections (issue #695).
///
/// Every pooled `tcp://` stream records the generation current *before* its
/// socket was created; [`reset_pooled_connections`] bumps it, after which
/// stale streams are never handed to a query again nor returned to a pool.
/// Process-wide on purpose: the outbound-interface binding that makes a
/// pre-existing socket stale (`meow_common::outbound_iface`) is itself
/// process-global, and pools live in resolvers the tunnel cannot reach (the
/// `proxy-server-nameserver` host hook, a retained standalone DNS server).
static CONNECTION_GENERATION: AtomicU = AtomicU::new(0);

fn connection_generation() -> Uint {
    CONNECTION_GENERATION.load(Ordering::Acquire)
}

/// Retire every pooled DNS upstream connection in the process so the next
/// query dials a fresh socket — reaches pools in resolvers nobody holds a
/// handle to (e.g. the `proxy-server-nameserver` host hook).
///
/// Lock-free and non-blocking. Idle streams are closed lazily, on their
/// pool's next checkout (eagerly through [`DnsClient::reset_connections`] /
/// `Resolver::reset_connections`); an in-flight exchange finishes on the
/// stream it already holds — bounded by the per-query timeout — and then
/// closes it instead of pooling it.
pub fn reset_pooled_connections() {
    CONNECTION_GENERATION.fetch_add(1, Ordering::AcqRel);
}

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Factory that creates the raw sockets the DNS client transports run on.
///
/// Implementations may call platform-specific hooks (Android `protect()`,
/// Linux `SO_MARK`, …) before returning the socket so DNS traffic bypasses
/// the local VPN tunnel.
pub trait SocketFactory: Send + Sync + 'static {
    /// Bind an unconnected UDP socket. Implementations typically bind to
    /// `0.0.0.0:0`; a single-family socket like that must be paired with a
    /// [`bind_udp_for_peer`](Self::bind_udp_for_peer) override or upstreams
    /// of the other family stay unreachable.
    fn bind_udp(&self) -> BoxFuture<'_, io::Result<UdpSocket>>;

    /// Bind for a known upstream. The socket is `connect()`ed to the
    /// canonical form of `peer` — an IPv4-mapped peer dials plain IPv4 —
    /// so its family must match the canonical `peer`'s: an IPv4-bound
    /// socket can never reach a native IPv6 peer, and an IPv6-bound
    /// socket cannot be relied on to take a plain `sockaddr_in` either
    /// (dual-stack Linux happens to translate a mapped connect; the
    /// contract is deliberately stricter than that leniency). A factory
    /// whose [`bind_udp`](Self::bind_udp) yields a single-family socket
    /// **must** override this to bind in the canonical `peer`'s family —
    /// without that override mismatched upstreams still fail, the bug
    /// this hook fixes.
    ///
    /// The default delegates to [`bind_udp`](Self::bind_udp), so custom
    /// factories keep their socket creation and protection hooks, then
    /// refuses a family-mismatched pairing up front with
    /// `AddrNotAvailable` instead of a late, opaque `connect()` failure.
    fn bind_udp_for_peer(&self, peer: IpAddr) -> BoxFuture<'_, io::Result<UdpSocket>> {
        Box::pin(async move {
            let socket = self.bind_udp().await?;
            if socket.local_addr()?.is_ipv4() != peer.to_canonical().is_ipv4() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrNotAvailable,
                    "SocketFactory::bind_udp returned a socket whose family \
                     cannot reach the peer; override bind_udp_for_peer",
                ));
            }
            Ok(socket)
        })
    }

    /// Open an outbound TCP connection to `addr`. Call sites pass the
    /// [`meow_common::canonical_socket_addr`] of the upstream, so the
    /// IPv4-mapped form never reaches the impl — an implementation that
    /// picks its socket family from `addr.is_ipv6()` sees the real dial
    /// family.
    fn connect_tcp(&self, addr: SocketAddr) -> BoxFuture<'_, io::Result<TcpStream>>;
}

/// Tokio default factory: routes through [`meow_common::bind_udp`] /
/// [`meow_common::connect_tcp`] so the Android `VpnService.protect(fd)`
/// hook (when installed) covers DNS upstream sockets too.
struct DefaultSocketFactory;

impl SocketFactory for DefaultSocketFactory {
    fn bind_udp(&self) -> BoxFuture<'_, io::Result<UdpSocket>> {
        Box::pin(meow_common::bind_udp(SocketAddr::from(([0u8; 4], 0))))
    }

    fn bind_udp_for_peer(&self, peer: IpAddr) -> BoxFuture<'_, io::Result<UdpSocket>> {
        Box::pin(meow_common::bind_udp_for_peer(peer))
    }

    fn connect_tcp(&self, addr: SocketAddr) -> BoxFuture<'_, io::Result<TcpStream>> {
        Box::pin(async move { meow_common::connect_tcp(addr).await })
    }
}

static SOCKET_FACTORY: OnceLock<Arc<dyn SocketFactory>> = OnceLock::new();
static DEFAULT_FACTORY: DefaultSocketFactory = DefaultSocketFactory;

/// Install a custom [`SocketFactory`]. Can only be called once; subsequent
/// calls return the supplied factory unchanged so the caller can detect the
/// programming error. A UDP exchange already in flight keeps its original
/// factory for any TCP fallback.
pub fn set_socket_factory(factory: Arc<dyn SocketFactory>) -> Result<(), Arc<dyn SocketFactory>> {
    SOCKET_FACTORY.set(factory)
}

fn factory() -> &'static dyn SocketFactory {
    match SOCKET_FACTORY.get() {
        Some(f) => f.as_ref(),
        None => &DEFAULT_FACTORY,
    }
}

/// All errors produced by the internal DNS client.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ClientError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("dns proto: {0}")]
    Proto(#[from] hickory_proto::ProtoError),
    #[error("dns decode: {0}")]
    Decode(#[from] hickory_proto::serialize::binary::DecodeError),
    #[error("query timed out after {0:?}")]
    Timeout(Duration),
    #[error("invalid response: {0}")]
    Protocol(&'static str),
    #[error("tls: {0}")]
    Tls(String),
    #[error("upstream returned rcode {0:?}")]
    Rcode(hickory_proto::op::ResponseCode),
    /// A validated upstream response carrying an error rcode. Unlike a
    /// transport failure, this is DNS wire evidence the server can relay:
    /// its sections travel with the error instead of being replaced by a
    /// locally synthesized empty SERVFAIL.
    #[error("upstream returned rcode {:?}", .0.metadata.response_code)]
    UpstreamErrorResponse(Arc<Message>),
}

impl ClientError {
    /// The validated upstream error response, when this failure is one.
    pub(crate) fn upstream_error_message(&self) -> Option<&Arc<Message>> {
        match self {
            Self::UpstreamErrorResponse(message) => Some(message),
            _ => None,
        }
    }

    /// True when this failure carries a concrete OS errno (e.g. `EMFILE`
    /// opening the upstream socket). That errno is the signal
    /// `is_local_resource_error` uses to keep local resource exhaustion
    /// from dead-marking healthy proxy members, so it must survive the
    /// resolver boundary (#682).
    pub(crate) fn is_errno_backed(&self) -> bool {
        // `OutOfMemory` parity with `MeowError::io_errno_backed`: an
        // errno-less allocation failure is still local resource
        // pressure and must not lose `prefer_errno` ordering.
        matches!(self, Self::Io(e) if e.raw_os_error().is_some()
            || e.kind() == io::ErrorKind::OutOfMemory)
    }

    /// Re-express as `io::Error`, preserving `raw_os_error` when one
    /// exists. Used where a lookup failure must cross an `io::Result`
    /// boundary (`Resolver::resolve_ips`), including single-flight
    /// subscribers reconstructing an owned error from the broadcast's
    /// shared `Arc<ClientError>`.
    pub(crate) fn to_io(&self) -> io::Error {
        match self {
            Self::Io(e) => match e.raw_os_error() {
                Some(errno) => io::Error::from_raw_os_error(errno),
                None => io::Error::new(e.kind(), e.to_string()),
            },
            Self::Timeout(_) => io::Error::new(io::ErrorKind::TimedOut, self.to_string()),
            _ => io::Error::other(self.to_string()),
        }
    }
}

/// Multi-candidate error accumulator, mirroring
/// `MeowError::prefer_errno`: an errno-backed failure outranks a
/// context-only one, because it is the concrete local cause the caller's
/// error classifier must see (#682). A validated upstream error response
/// outranks timeouts and other context-only transport failures — it is DNS
/// wire evidence the server can relay — but still yields to an errno.
pub(crate) fn prefer_errno(
    prev: Option<ClientError>,
    next: Option<ClientError>,
) -> Option<ClientError> {
    let Some(next) = next else { return prev };
    let Some(prev_err) = prev else {
        return Some(next);
    };
    if prev_err.is_errno_backed() && !next.is_errno_backed() {
        return Some(prev_err);
    }
    if prev_err.upstream_error_message().is_some()
        && next.upstream_error_message().is_none()
        && !next.is_errno_backed()
    {
        return Some(prev_err);
    }
    Some(next)
}

/// Optional proxy adapter for routing DNS queries through. When set, the
/// TCP exchange is performed via `proxy.dial_tcp` instead of
/// `factory().connect_tcp` — see ADR-0012 (issue #67 phase 2).
pub type DnsProxy = Arc<dyn meow_common::Proxy>;

/// A single DNS upstream the resolver can query.
pub struct DnsClient {
    transport: Transport,
    timeout: Duration,
    proxy: Option<DnsProxy>,
    /// The `(hostname, port)` a proxied exchange must ask the adapter to
    /// dial — set when the upstream's address is a hostname, which is left
    /// to the proxy for *remote* resolution (mihomo `newDNSDialer`
    /// semantics). `None` means the transport's `SocketAddr` is the dial
    /// target. See [`Resolver::build_single_resolver_with_proxy`].
    proxy_target: Option<(Arc<str>, u16)>,
    /// Extra CA roots (DER) for the DoT/DoH TLS handshake — empty in
    /// production; test code injects a self-signed chain here instead of
    /// disabling verification. See [`Self::with_tls_additional_roots`].
    #[cfg(feature = "encrypted")]
    tls_extra_roots: Vec<Vec<u8>>,
    label: Option<Arc<str>>,
    /// Idle direct `tcp://` connections. Streams are checked out for the whole
    /// exchange and returned only after the DNS response is fully validated.
    tcp_pool: Pool<TcpStream>,
    /// Idle DoT/DoH TLS sessions, pooled exactly like `tcp_pool`: one
    /// upstream-bound conn type (`TlsConn`) covers direct and `?proxy=`
    /// dials, checked out for the whole exchange so response-ID matching
    /// can never cross packets. A pooled `?proxy=` conn keeps the group
    /// member selected at dial time — reuse bypasses Selector/URLTest
    /// re-selection until the conn dies (self-healing trade-off).
    #[cfg(feature = "encrypted")]
    tls_pool: Pool<PooledTls>,
    /// `with_tls_pool_disabled` escape hatch (debug/test builds only —
    /// written nowhere else). The mutation control proving the reuse
    /// assertions measure real pooling: when set, every query pays the
    /// full dial + handshake.
    #[cfg(feature = "encrypted")]
    tls_pool_disabled: bool,
    /// DoH only: coordinates TLS negotiation and shares the resulting
    /// HTTP/2 session. Concurrent queries each open an independent stream.
    #[cfg(feature = "doh-h2")]
    doh_h2: parking_lot::Mutex<DohH2Slot>,
    /// Pooled conns rejected by the pre-checkout liveness probe —
    /// test/debug instrumentation separating "the probe caught the dead
    /// conn" from "the exchange-time EOF did": identical at accept-count
    /// granularity, distinguishable here (review M4).
    #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
    probe_dead: std::sync::atomic::AtomicUsize,
    /// The QUIC connection for `quic://` / `prefer-h3` entries. `None` for
    /// every other transport; the driver task is spawned on first use and
    /// re-dials by itself, so one client owns one connection per upstream.
    #[cfg(feature = "quic-dns")]
    quic: Option<Arc<QuicUpstream>>,
    /// The HTTP/2 / HTTP/1.1 DoH client a `prefer-h3` entry falls back to
    /// when the QUIC exchange fails. Built at construction so the fallback keeps its
    /// own TLS session pool, proxy tag and certificate roots.
    #[cfg(feature = "quic-dns")]
    doh_h1: Option<Box<DnsClient>>,
}

/// What the pool does to an element it discards while an async context
/// exists (push-side overflow, take-side reaping): bare `Drop` is the
/// baseline; [`PooledTls`] adds a best-effort `close_notify`. Sync discard
/// paths (`close_idle`, `reset`) always drop bare — spawning shutdown
/// tasks for politeness is rejected.
trait PoolElement: Send + 'static {
    /// Best-effort graceful close, internally bounded. Default is a no-op:
    /// the element is dropped bare, exactly like today.
    fn polite_close(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

impl PoolElement for TcpStream {}

/// A bounded keep-alive pool of upstream conns checked out for one whole
/// exchange at a time — `tcp://` sockets and (under `encrypted`) DoT/DoH
/// TLS sessions share this machinery. `E` is the bare element; the
/// generation stamp and the idle timestamp are tracked by the pool.
struct Pool<E: PoolElement> {
    /// Idle elements paired with the instant they were returned to the pool.
    /// Pushed and popped at the end, so the freshest conn is reused first
    /// and the staler ones age out instead of being handed to a query.
    idle: AsyncMutex<Vec<(PoolEntry<E>, Instant)>>,
    /// Upper bound on *idle* entries — enforced at [`Pool::push`], never a
    /// cap on concurrent exchanges (see [`TCP_POOL_CAPACITY`]).
    capacity: usize,
    idle_timeout: Duration,
    /// This pool's own generation, bumped by [`DnsClient::reset_connections`]
    /// — the per-client counterpart of [`CONNECTION_GENERATION`].
    generation: AtomicU,
}

/// The pool generation a conn was created under: stale once either the
/// process-wide or the pool-local counter moves (issue #695).
#[derive(Clone, Copy, PartialEq, Eq)]
struct PoolGeneration {
    global: Uint,
    local: Uint,
}

/// A pooled element plus the [`PoolGeneration`] captured before its conn
/// was created.
struct PoolEntry<E> {
    element: E,
    generation: PoolGeneration,
}

/// A negotiated DoT/DoH session ready for an exchange. Direct dials are
/// boxed `TcpStream`s via the `ProxyConn` blanket impl, proxied dials are
/// the adapter's own `ProxyConn` — one boxed element type covers both, so
/// pooled reuse skips the per-query `dial_tcp`/`protect(fd)` entirely.
#[cfg(feature = "encrypted")]
type TlsConn = Pin<Box<tokio_boring::SslStream<Box<dyn meow_common::ProxyConn>>>>;

/// A pooled TLS conn plus the conn's own last successful exchange
/// duration, recorded at push: it bounds the *next* reuse attempt's
/// deadline — proxied DoH RTTs legitimately exceed a flat 250 ms cap, so
/// the cap scales with the conn's proven RTT instead.
#[cfg(feature = "encrypted")]
struct PooledTls {
    stream: TlsConn,
    est_rtt: Duration,
}

#[cfg(feature = "encrypted")]
impl PoolElement for PooledTls {
    fn polite_close(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            // Pure politeness: a bounded `close_notify` where an async
            // context exists anyway; failure and timeout are ignored.
            let _ = tokio::time::timeout(POLITE_CLOSE_BUDGET, self.stream.shutdown()).await;
        })
    }
}

#[cfg(feature = "doh-h2")]
#[derive(Default)]
enum DohH2Slot {
    #[default]
    Empty,
    /// The dialing query owns the sender. It signals HTTP/1.1 fallback
    /// with `true`. Dropping it wakes waiters to recheck the slot, even
    /// if the handshake failed or the dialing query was canceled.
    Dialing(PoolGeneration, tokio::sync::watch::Receiver<bool>),
    /// Share already-negotiated h2 while the first exchanges are in
    /// flight. If they all fail or are canceled, the last one to drop
    /// its reference closes the connection.
    Provisional(std::sync::Weak<DohH2Conn>),
    Ready(Arc<DohH2Conn>),
}

#[cfg(feature = "doh-h2")]
impl DohH2Slot {
    fn current(&mut self, generation: PoolGeneration) -> Option<Arc<DohH2Conn>> {
        let conn = match self {
            Self::Provisional(conn) => conn.upgrade(),
            Self::Ready(conn) => Some(Arc::clone(conn)),
            _ => return None,
        };
        if let Some(conn) = conn.filter(|conn| conn.reusable(generation, Instant::now())) {
            return Some(conn);
        }
        *self = Self::Empty;
        None
    }

    fn holds(&self, conn: &Arc<DohH2Conn>) -> bool {
        match self {
            Self::Provisional(current) => std::ptr::eq(current.as_ptr(), Arc::as_ptr(conn)),
            Self::Ready(current) => Arc::ptr_eq(current, conn),
            _ => false,
        }
    }
}

#[cfg(feature = "doh-h2")]
enum DohH2Checkout {
    Shared(Arc<DohH2Conn>),
    Dial(PoolGeneration, tokio::sync::watch::Sender<bool>),
    Http1Fallback,
}

/// A DoH upstream's shared HTTP/2 connection. Every query clones the
/// `Arc` for the length of its stream; the connection task is aborted
/// when the last clone drops, so retiring it from
/// [`DnsClient::doh_h2`] never cuts a stream already in flight.
#[cfg(feature = "doh-h2")]
struct DohH2Conn {
    send: h2::client::SendRequest<bytes::Bytes>,
    /// The task driving the connection's frames. Finished means the
    /// connection is gone (GOAWAY, reset, I/O error).
    driver: tokio::task::AbortHandle,
    /// The pool generation captured before the conn was dialed, so
    /// [`reset_pooled_connections`] and [`DnsClient::reset_connections`]
    /// retire it like a pooled TLS conn (issue #695).
    generation: PoolGeneration,
    use_state: parking_lot::Mutex<DohH2Use>,
}

#[cfg(feature = "doh-h2")]
#[derive(Clone, Copy)]
struct DohH2Use {
    /// End of the last successful exchange: past [`TLS_POOL_IDLE_TIMEOUT`]
    /// the conn is dropped rather than reused, like an idle pooled conn.
    last_used: Instant,
    /// The last successful exchange's duration, the input to
    /// [`tls_reuse_budget`]. Absent while no answer has validated.
    est_rtt: Option<Duration>,
}

#[cfg(feature = "doh-h2")]
impl DohH2Conn {
    fn reusable(&self, generation: PoolGeneration, now: Instant) -> bool {
        !self.driver.is_finished()
            && self.generation == generation
            && now.duration_since(self.use_state.lock().last_used) < TLS_POOL_IDLE_TIMEOUT
    }

    fn est_rtt(&self) -> Option<Duration> {
        self.use_state.lock().est_rtt
    }

    /// Return whether this is the first validated exchange.
    fn record_exchange(&self, est_rtt: Duration) -> bool {
        let mut state = self.use_state.lock();
        let first = state.est_rtt.is_none();
        *state = DohH2Use {
            last_used: Instant::now(),
            est_rtt: Some(est_rtt),
        };
        first
    }
}

#[cfg(feature = "doh-h2")]
impl Drop for DohH2Conn {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

impl<E: PoolElement> Pool<E> {
    fn new(capacity: usize, idle_timeout: Duration) -> Self {
        Self {
            idle: AsyncMutex::new(Vec::with_capacity(capacity)),
            capacity,
            idle_timeout,
            generation: AtomicU::new(0),
        }
    }

    fn generation(&self) -> PoolGeneration {
        PoolGeneration {
            global: connection_generation(),
            local: self.generation.load(Ordering::Acquire),
        }
    }

    /// Retire every conn this pool handed out or holds — idle ones close
    /// now, checked-out ones on return. Returns the idle conns closed.
    fn reset(&self) -> usize {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.close_idle()
    }

    /// Return a validated conn to the idle pool, closing it instead when
    /// the pool is already at capacity or [`reset_pooled_connections`]
    /// retired its generation while it was checked out.
    ///
    /// The size bound is enforced *here*, on the push side — it is not an
    /// emergent property of the exchange path — so any future caller
    /// (e.g. a background reaper returning conns) cannot silently grow
    /// the pool beyond `capacity`.
    async fn push(&self, mut pooled: PoolEntry<E>) {
        {
            let mut idle = self.idle.lock().await;
            if idle.len() < self.capacity && pooled.generation == self.generation() {
                idle.push((pooled, Instant::now()));
                return;
            }
        }
        // Overflow/retired: close politely — an async context exists.
        pooled.element.polite_close().await;
    }

    /// Pop the freshest reusable conn, closing every idle-expired or
    /// generation-retired one on the way. Reaped conns get their
    /// [`PoolElement::polite_close`] after the lock is released.
    async fn take(&self) -> Option<PoolEntry<E>> {
        let generation = self.generation();
        let mut reaped = Vec::new();
        let taken = {
            let mut idle = self.idle.lock().await;
            reaped.extend(
                idle.extract_if(.., |(pooled, _)| pooled.generation != generation)
                    .map(|(entry, _)| entry),
            );
            take_fresh(&mut idle, Instant::now(), self.idle_timeout, &mut reaped)
        };
        for mut entry in reaped {
            entry.element.polite_close().await;
        }
        taken
    }

    /// Close every idle conn now, without waiting for the lock: a
    /// contended pool is mid-checkout and [`Self::take`] / [`Self::push`]
    /// drop retired conns on their own. Returns the number closed.
    fn close_idle(&self) -> usize {
        self.idle.try_lock().map_or(0, |mut idle| {
            let closed = idle.len();
            idle.clear();
            closed
        })
    }
}

/// Close every conn idle past `idle_timeout` and hand back the freshest
/// survivor, or `None` when the pool has nothing reusable. Expired
/// elements are moved into `reaped` for the caller to close (a sync drop
/// is all a plain socket needs; a TLS conn gets a `close_notify`).
///
/// Split out from the exchange so the reaping rule is testable without a
/// socket or a clock.
fn take_fresh<T>(
    idle: &mut Vec<(T, Instant)>,
    now: Instant,
    idle_timeout: Duration,
    reaped: &mut Vec<T>,
) -> Option<T> {
    reaped.extend(
        idle.extract_if(.., |(_, returned_at)| {
            now.duration_since(*returned_at) >= idle_timeout
        })
        .map(|(element, _)| element),
    );
    idle.pop().map(|(element, _)| element)
}

/// The exchange deadline for a reused pooled TLS conn — `None` when the
/// conn provably cannot answer inside the cap, sending the query
/// straight to the fresh dial.
///
/// `min(timeout/2, max(4×est_rtt, REUSED_TLS_MIN_BUDGET))`: the `t/2`
/// ceiling is what guarantees the fresh fallback its own `≥t/2` — a
/// failed reuse attempt can never burn more than half the query budget.
/// But a conn whose proven RTT already meets or exceeds that ceiling is
/// a *certain* miss that still spends the whole `t/2`, leaving
/// dial+handshake+exchange `≤t/2` — the systematic timeout a cold dial
/// would not have hit (review M2). The attempt is skipped instead, so
/// both branches stay reachable: a healthy conn answers inside its
/// budget, an answerable fresh path keeps the full `timeout`.
#[cfg(feature = "encrypted")]
fn tls_reuse_budget(timeout: Duration, est_rtt: Duration) -> Option<Duration> {
    let budget = (timeout / 2).min(est_rtt.saturating_mul(4).max(REUSED_TLS_MIN_BUDGET));
    // The attempt needs ~est_rtt inside `budget`; `est_rtt >= budget`
    // cannot win — the deadline fires first — so don't spend it.
    (est_rtt < budget).then_some(budget)
}

pub(crate) struct IpLookupResult {
    pub(crate) ips: Vec<IpAddr>,
    pub(crate) ttl: Duration,
    /// Preserve the per-family result for the BOTH path. The aggregate IP list
    /// is sufficient for callers that only need addresses, but the resolver
    /// cache also needs to retain NXDOMAIN versus NODATA.
    pub(crate) v4: Option<FamilyAnswer>,
    pub(crate) v6: Option<FamilyAnswer>,
}

pub(crate) enum FamilyLookupResult {
    Response(IpLookupResult),
    /// Authoritative "name does not exist". Carries the RFC 2308 negative
    /// cache TTL — `min(SOA.TTL, SOA.MINIMUM)` from the authority section, or
    /// `0` when the upstream omitted the SOA (the resolver's clamp floor
    /// still gives it a short cache lifetime).
    NxDomain(Duration),
}

/// One family's answer within a [`FamilySet`]. The resolver/cache consume this
/// unified shape so the per-family and "all enabled families" lookup paths
/// share one pipeline (review issue J). TTLs are the raw upstream values; the
/// resolver clamps them once before use.
#[derive(Clone, Debug)]
pub(crate) enum FamilyAnswer {
    /// NOERROR with at least one address record of this family.
    Answer { ips: Vec<IpAddr>, ttl: Duration },
    /// NOERROR with zero address records of this family (NODATA). Carries the
    /// upstream TTL so the cache can expire the negative on its own schedule.
    NoData(Duration),
    /// The upstream authoritatively said the name does not exist. Carries the
    /// RFC 2308 negative cache TTL (SOA-derived) so the cache can serve the
    /// NXDOMAIN rcode from cache for that family until its own expiry fires,
    /// damping DGA/retry-loop load (aligns with mihomo `putMsgToCache`).
    NxDomain(Duration),
    /// A network/timeout failure for this family — not a definitive answer.
    Failed,
}

/// A client's resolution result across the requested family set. `None` for a
/// family means "not queried" (e.g. the prefer-IPv4 path skips AAAA once A has
/// addresses); the resolver treats that as a cache miss for the family and
/// re-queries on demand.
#[derive(Clone, Debug)]
pub(crate) struct FamilySet {
    pub(crate) v4: Option<FamilyAnswer>,
    pub(crate) v6: Option<FamilyAnswer>,
    pub(crate) source: String,
}

enum Transport {
    #[cfg(test)]
    TimedA {
        address: std::net::Ipv4Addr,
        delay: Duration,
    },
    System,
    Udp {
        addr: SocketAddr,
    },
    Tcp {
        addr: SocketAddr,
    },
    #[cfg(feature = "encrypted")]
    Dot {
        addr: SocketAddr,
        sni: Arc<str>,
    },
    #[cfg(feature = "encrypted")]
    Doh {
        addr: SocketAddr,
        sni: Arc<str>,
        path: Arc<str>,
    },
    /// DNS over QUIC (RFC 9250).
    #[cfg(feature = "quic-dns")]
    Doq {
        addr: SocketAddr,
        sni: Arc<str>,
    },
    /// DNS over HTTPS over HTTP/3 — mihomo `prefer-h3`, with the HTTP/2 /
    /// HTTP/1.1 DoH path as the fallback (`self.doh_h1`).
    #[cfg(feature = "quic-dns")]
    Doh3 {
        addr: SocketAddr,
        sni: Arc<str>,
        path: Arc<str>,
    },
    RCode {
        code: ResponseCode,
    },
}

impl Transport {
    /// The socket address a *direct* dial (or an IP-literal proxy dial)
    /// would target. A hostname upstream routed via proxy stores a
    /// placeholder here — `proxy_dial` consults `proxy_target` first and
    /// never reaches this.
    fn dial_addr(&self) -> SocketAddr {
        match self {
            Self::Udp { addr } | Self::Tcp { addr } => *addr,
            #[cfg(feature = "encrypted")]
            Self::Dot { addr, .. } | Self::Doh { addr, .. } => *addr,
            #[cfg(feature = "quic-dns")]
            Self::Doq { addr, .. } | Self::Doh3 { addr, .. } => *addr,
            #[cfg(test)]
            Self::TimedA { .. } => unreachable!("synthetic upstream has no dial address"),
            Self::System | Self::RCode { .. } => {
                unreachable!("transport has no dial address")
            }
        }
    }
}

impl DnsClient {
    /// DNS over the recursive servers supplied by the platform or host.
    pub(crate) fn system() -> Self {
        // System exchanges share the UDP wire path, with no persistent
        // connection of their own.
        let mut client = Self::udp(SocketAddr::from(([0, 0, 0, 0], 0)));
        client.transport = Transport::System;
        client
    }

    /// In-memory upstream for paused-clock tests. Only A queries complete.
    #[cfg(test)]
    pub(crate) fn timed_a(address: std::net::Ipv4Addr, delay: Duration) -> Self {
        let mut client = Self::rcode(ResponseCode::NoError);
        client.transport = Transport::TimedA { address, delay };
        client
    }

    /// Plain DNS over UDP.
    pub fn udp(addr: SocketAddr) -> Self {
        Self {
            transport: Transport::Udp { addr },
            timeout: DEFAULT_QUERY_TIMEOUT,
            proxy: None,
            proxy_target: None,
            #[cfg(feature = "encrypted")]
            tls_extra_roots: Vec::new(),
            label: None,
            tcp_pool: Pool::new(TCP_POOL_CAPACITY, TCP_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool: Pool::new(TLS_POOL_CAPACITY, TLS_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool_disabled: false,
            #[cfg(feature = "doh-h2")]
            doh_h2: parking_lot::Mutex::default(),
            #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
            probe_dead: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(feature = "quic-dns")]
            quic: None,
            #[cfg(feature = "quic-dns")]
            doh_h1: None,
        }
    }

    /// Plain DNS over TCP (RFC 7766 length-prefixed framing).
    pub fn tcp(addr: SocketAddr) -> Self {
        Self {
            transport: Transport::Tcp { addr },
            timeout: DEFAULT_QUERY_TIMEOUT,
            proxy: None,
            proxy_target: None,
            #[cfg(feature = "encrypted")]
            tls_extra_roots: Vec::new(),
            label: None,
            tcp_pool: Pool::new(TCP_POOL_CAPACITY, TCP_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool: Pool::new(TLS_POOL_CAPACITY, TLS_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool_disabled: false,
            #[cfg(feature = "doh-h2")]
            doh_h2: parking_lot::Mutex::default(),
            #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
            probe_dead: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(feature = "quic-dns")]
            quic: None,
            #[cfg(feature = "quic-dns")]
            doh_h1: None,
        }
    }

    /// Synthetic DNS response with a fixed response code and no answers.
    pub fn rcode(code: ResponseCode) -> Self {
        Self {
            transport: Transport::RCode { code },
            timeout: DEFAULT_QUERY_TIMEOUT,
            proxy: None,
            proxy_target: None,
            #[cfg(feature = "encrypted")]
            tls_extra_roots: Vec::new(),
            label: None,
            tcp_pool: Pool::new(TCP_POOL_CAPACITY, TCP_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool: Pool::new(TLS_POOL_CAPACITY, TLS_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool_disabled: false,
            #[cfg(feature = "doh-h2")]
            doh_h2: parking_lot::Mutex::default(),
            #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
            probe_dead: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(feature = "quic-dns")]
            quic: None,
            #[cfg(feature = "quic-dns")]
            doh_h1: None,
        }
    }

    /// DNS over TLS (RFC 7858).
    #[cfg(feature = "encrypted")]
    pub fn dot(addr: SocketAddr, sni: &str) -> Self {
        Self {
            transport: Transport::Dot {
                addr,
                sni: Arc::from(sni),
            },
            timeout: DEFAULT_QUERY_TIMEOUT,
            proxy: None,
            proxy_target: None,
            #[cfg(feature = "encrypted")]
            tls_extra_roots: Vec::new(),
            label: None,
            tcp_pool: Pool::new(TCP_POOL_CAPACITY, TCP_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool: Pool::new(TLS_POOL_CAPACITY, TLS_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool_disabled: false,
            #[cfg(feature = "doh-h2")]
            doh_h2: parking_lot::Mutex::default(),
            #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
            probe_dead: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(feature = "quic-dns")]
            quic: None,
            #[cfg(feature = "quic-dns")]
            doh_h1: None,
        }
    }

    /// DNS over HTTPS (RFC 8484) — `POST application/dns-message` over the
    /// ALPN-negotiated version: HTTP/2 when the server picks it, HTTP/1.1
    /// otherwise.
    #[cfg(feature = "encrypted")]
    pub fn doh(addr: SocketAddr, sni: &str, path: &str) -> Self {
        Self {
            transport: Transport::Doh {
                addr,
                sni: Arc::from(sni),
                path: Arc::from(path),
            },
            timeout: DEFAULT_QUERY_TIMEOUT,
            proxy: None,
            proxy_target: None,
            #[cfg(feature = "encrypted")]
            tls_extra_roots: Vec::new(),
            label: None,
            tcp_pool: Pool::new(TCP_POOL_CAPACITY, TCP_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool: Pool::new(TLS_POOL_CAPACITY, TLS_POOL_IDLE_TIMEOUT),
            #[cfg(feature = "encrypted")]
            tls_pool_disabled: false,
            #[cfg(feature = "doh-h2")]
            doh_h2: parking_lot::Mutex::default(),
            #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
            probe_dead: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(feature = "quic-dns")]
            quic: None,
            #[cfg(feature = "quic-dns")]
            doh_h1: None,
        }
    }

    /// DNS over QUIC (RFC 9250) — `quic://host[:port][#sni]`.
    ///
    /// One bidi stream per query, length-prefixed per RFC 9250 §4.2, with the
    /// DNS transaction ID zeroed on the wire (the peer MUST answer with ID 0;
    /// the caller's ID is restored before validation).
    #[cfg(feature = "quic-dns")]
    pub fn doq(addr: SocketAddr, sni: &str) -> Self {
        Self::with_quic(
            Transport::Doq {
                addr,
                sni: Arc::from(sni),
            },
            QuicMode::Doq,
            addr,
            sni,
            None,
        )
    }

    /// DNS over HTTPS over HTTP/3 — the `prefer-h3` form of a `https://`
    /// entry.
    ///
    /// The DoH client built here is the fallback: when the QUIC exchange
    /// fails (no h3 support, UDP blocked, connection loss) the exchange is
    /// retried over it — HTTP/2 or HTTP/1.1 as its own ALPN negotiates — and
    /// a failed handshake parks h3 for this upstream so the next query does
    /// not pay a second timeout. The fallback shares this client's timeout,
    /// proxy tag, certificate roots and TLS session pool.
    #[cfg(feature = "quic-dns")]
    pub fn doh3(addr: SocketAddr, sni: &str, path: &str) -> Self {
        let h1 = DnsClient::doh(addr, sni, path);
        Self::with_quic(
            Transport::Doh3 {
                addr,
                sni: Arc::from(sni),
                path: Arc::from(path),
            },
            QuicMode::Doh3 {
                path: Arc::from(path),
            },
            addr,
            sni,
            Some(Box::new(h1)),
        )
    }

    /// DoH3 in mihomo's per-entry form (`?h3=true`): HTTP/3 only, with no
    /// DoH fallback. A failure is reported as-is.
    #[cfg(feature = "quic-dns")]
    pub fn doh3_force(addr: SocketAddr, sni: &str, path: &str) -> Self {
        Self::with_quic(
            Transport::Doh3 {
                addr,
                sni: Arc::from(sni),
                path: Arc::from(path),
            },
            QuicMode::Doh3 {
                path: Arc::from(path),
            },
            addr,
            sni,
            None,
        )
    }

    /// Shared tail of the two QUIC constructors.
    #[cfg(feature = "quic-dns")]
    fn with_quic(
        transport: Transport,
        mode: QuicMode,
        addr: SocketAddr,
        sni: &str,
        doh_h1: Option<Box<DnsClient>>,
    ) -> Self {
        Self {
            transport,
            timeout: DEFAULT_QUERY_TIMEOUT,
            proxy: None,
            proxy_target: None,
            tls_extra_roots: Vec::new(),
            label: None,
            tcp_pool: Pool::new(TCP_POOL_CAPACITY, TCP_POOL_IDLE_TIMEOUT),
            tls_pool: Pool::new(TLS_POOL_CAPACITY, TLS_POOL_IDLE_TIMEOUT),
            tls_pool_disabled: false,
            #[cfg(feature = "doh-h2")]
            doh_h2: parking_lot::Mutex::default(),
            #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
            probe_dead: std::sync::atomic::AtomicUsize::new(0),
            quic: Some(Arc::new(QuicUpstream::new(mode, addr, Arc::from(sni)))),
            doh_h1,
        }
    }

    /// Override the per-query timeout.
    pub fn with_timeout(mut self, t: Duration) -> Self {
        self.timeout = t;
        #[cfg(feature = "quic-dns")]
        if let Some(h1) = self.doh_h1.as_mut() {
            h1.timeout = t;
        }
        self
    }

    /// Route this client's exchanges through `proxy` (issue #67 phase 2).
    ///
    /// When set:
    /// - TCP exchanges use `proxy.dial_tcp` instead of opening a direct
    ///   TCP connection.
    /// - DoT / DoH exchanges dial `proxy.dial_tcp` and run the TLS
    ///   handshake over the returned [`meow_common::ProxyConn`] via
    ///   [`TlsLayer::connect_typed`].
    /// - Literal-address UDP exchanges use the adapter's datagram support
    ///   when available. TCP-only adapters and hostname upstreams retain
    ///   TCP-over-proxy; explicit TCP entries always remain TCP.
    /// - A validated truncated UDP answer retries through the same proxy's
    ///   TCP transport under the original query deadline.
    pub fn with_proxy(mut self, proxy: DnsProxy) -> Self {
        #[cfg(feature = "quic-dns")]
        {
            if let Some(quic) = self.quic.as_ref() {
                quic.set_proxy(Arc::clone(&proxy));
            }
            if let Some(h1) = self.doh_h1.as_mut() {
                h1.proxy = Some(Arc::clone(&proxy));
            }
        }
        self.proxy = Some(proxy);
        self
    }

    /// Set the `(host, port)` pair a proxied exchange asks the adapter to
    /// dial — used when the upstream's configured address is a hostname:
    /// the proxy performs the *remote* resolution, so no local bootstrap
    /// lookup of the upstream name is needed (mihomo `newDNSDialer`
    /// semantics). Only meaningful together with [`Self::with_proxy`].
    pub(crate) fn with_proxy_target(mut self, host: Arc<str>, port: u16) -> Self {
        #[cfg(feature = "quic-dns")]
        {
            if let Some(quic) = self.quic.as_ref() {
                quic.set_proxy_target(Arc::clone(&host), port);
            }
            if let Some(h1) = self.doh_h1.as_mut() {
                h1.proxy_target = Some((Arc::clone(&host), port));
            }
        }
        self.proxy_target = Some((host, port));
        self
    }

    /// Trust `der`-encoded CA certificates *in addition to* the webpki
    /// roots for the DoT/DoH handshake — test hook so in-process TLS
    /// upstreams can present a self-signed chain without disabling
    /// verification.
    ///
    /// Compiled only into test and debug builds: `#[doc(hidden)]` alone
    /// still shipped the widening hook in release binaries, where nothing
    /// may extend the DoT/DoH trust set (r15 review M2). Integration
    /// tests call it under `debug_assertions`; release strips it.
    #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
    #[doc(hidden)]
    pub fn with_tls_additional_roots(mut self, der: Vec<u8>) -> Self {
        #[cfg(feature = "quic-dns")]
        {
            // The QUIC handshake uses the same trust set, so a test upstream
            // that presents a self-signed chain is reachable over DoQ/DoH3
            // too. Adding a root retires the live connection (it was
            // verified against the old store).
            if let Some(quic) = self.quic.as_ref() {
                quic.add_extra_root(der.clone());
            }
            if let Some(h1) = self.doh_h1.as_mut() {
                h1.tls_extra_roots.push(der.clone());
            }
        }
        self.tls_extra_roots.push(der);
        self
    }

    /// Disable the DoT/DoH session pool — every query pays a full dial +
    /// TLS handshake. Mutation control for the pooling tests: the
    /// accept/dial counters of a pool-disabled client prove the reuse
    /// assertions measure real reuse and not a silent no-op. Compiled
    /// only into test and debug builds, like
    /// [`Self::with_tls_additional_roots`].
    #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
    #[doc(hidden)]
    pub fn with_tls_pool_disabled(mut self) -> Self {
        self.tls_pool_disabled = true;
        #[cfg(feature = "quic-dns")]
        if let Some(h1) = self.doh_h1.as_mut() {
            h1.tls_pool_disabled = true;
        }
        self
    }

    /// Pooled TLS conns rejected by the pre-checkout liveness probe —
    /// instrumentation separating "the probe caught the dead conn" from
    /// "the exchange-time EOF did": identical at accept-count
    /// granularity, so this counter is what makes probe removal a
    /// testable mutation (review M4). Compiled only into test and debug
    /// builds, like [`Self::with_tls_pool_disabled`].
    #[cfg(all(feature = "encrypted", any(test, debug_assertions)))]
    #[doc(hidden)]
    pub fn tls_probe_rejections(&self) -> usize {
        self.probe_dead.load(Ordering::Relaxed)
    }

    /// Override the API/UI label used to report this upstream in DNS results.
    pub fn with_upstream_label(mut self, label: impl Into<String>) -> Self {
        let label: Arc<str> = Arc::from(label.into());
        #[cfg(feature = "quic-dns")]
        if let Some(h1) = self.doh_h1.as_mut() {
            h1.label = Some(Arc::clone(&label));
        }
        self.label = Some(label);
        self
    }

    /// Whether this client's exchanges are routed through a proxy adapter
    /// (`with_proxy`). Exposed so config-layer tests can assert that
    /// `#PROXY`-tagged nameserver entries actually got their adapter wired.
    pub fn is_proxied(&self) -> bool {
        self.proxy.is_some()
    }

    /// The adapter this client's exchanges route through, if any. Exposed
    /// for tests asserting the captured adapter stays bound to a retained
    /// dialer-registry generation across resolver republishes.
    pub fn proxy(&self) -> Option<&DnsProxy> {
        self.proxy.as_ref()
    }

    /// Drop this client's pooled upstream connections — `tcp://` sockets
    /// and, under `encrypted`, DoT/DoH TLS sessions — so the next query
    /// dials fresh (issue #695). Idle conns close now unless the pool is
    /// mid-checkout, in which case they close on the next checkout; a conn
    /// an in-flight query holds finishes that query (bounded by the
    /// per-query timeout) and is then closed instead of pooled.
    /// Non-blocking. Returns the idle conns closed now. UDP opens a socket
    /// per query and pools nothing.
    pub fn reset_connections(&self) -> usize {
        // The QUIC driver re-dials on its next query; the connection itself
        // is closed by the task, so this stays non-blocking.
        #[cfg(feature = "quic-dns")]
        if let Some(quic) = self.quic.as_ref() {
            quic.mark_stale();
        }
        // A DoH3 client's own pools are unused — the fallback's DoH TLS
        // sessions are what carries a parked h3 entry, so a reset must reach
        // them too (network change, proxy switch, `Resolver::reset_connections`).
        #[cfg(feature = "quic-dns")]
        let quic_fallback_reset = self.doh_h1.as_ref().map_or(0, |h1| h1.reset_connections());
        #[cfg(feature = "encrypted")]
        {
            // Keep checkout and publication ordered against the local
            // generation bump and the removal of the shared h2 slot.
            #[cfg(feature = "doh-h2")]
            let mut h2_slot = self.doh_h2.lock();
            let pool_reset = self.tcp_pool.reset() + self.tls_pool.reset();
            #[cfg(feature = "doh-h2")]
            let h2_reset =
                usize::from(matches!(std::mem::take(&mut *h2_slot), DohH2Slot::Ready(_)));
            #[cfg(not(feature = "doh-h2"))]
            let h2_reset = 0;
            #[cfg(feature = "quic-dns")]
            {
                pool_reset + h2_reset + quic_fallback_reset
            }
            #[cfg(not(feature = "quic-dns"))]
            {
                pool_reset + h2_reset
            }
        }
        #[cfg(not(feature = "encrypted"))]
        {
            self.tcp_pool.reset()
        }
    }

    /// Human-readable upstream identifier for API/UI surfaces.
    pub fn upstream_label(&self) -> String {
        let mut label = if let Some(label) = &self.label {
            label.to_string()
        } else {
            match &self.transport {
                Transport::Udp { addr } | Transport::Tcp { addr } => match &self.proxy_target {
                    // Hostname upstream via proxy: the placeholder
                    // `addr` is meaningless — report the real target.
                    Some((host, port)) => {
                        if *port == 53 {
                            host.to_string()
                        } else {
                            format!("{host}:{port}")
                        }
                    }
                    None => socket_label(*addr, 53),
                },
                #[cfg(test)]
                Transport::TimedA { .. } => "timed-a".to_owned(),
                Transport::System => "system".to_owned(),
                Transport::RCode { code } => format!("rcode:{code:?}"),
                #[cfg(feature = "encrypted")]
                Transport::Dot { addr, sni, .. } => {
                    if sni.is_empty() {
                        format!("tls://{}", socket_label(*addr, 853))
                    } else if addr.port() == 853 {
                        format!("tls://{sni}")
                    } else {
                        format!("tls://{sni}:{}", addr.port())
                    }
                }
                #[cfg(feature = "encrypted")]
                Transport::Doh {
                    addr, sni, path, ..
                } => doh_label(addr, sni, path),
                #[cfg(feature = "quic-dns")]
                Transport::Doq { addr, sni, .. } => {
                    if sni.is_empty() {
                        format!("quic://{}", socket_label(*addr, 853))
                    } else if addr.port() == 853 {
                        format!("quic://{sni}")
                    } else {
                        format!("quic://{sni}:{}", addr.port())
                    }
                }
                // A DoH3 entry is the same URL as its DoH fallback, so
                // the label stays `https://…` — the transport is an
                // implementation detail of one upstream, not its identity.
                #[cfg(feature = "quic-dns")]
                Transport::Doh3 {
                    addr, sni, path, ..
                } => doh_label(addr, sni, path),
            }
        };
        if let Some(proxy) = &self.proxy {
            // Spelling-agnostic suffix: `#PROXY` would echo the plain-form
            // spelling onto `?proxy=` entries. `via <name>` also reports
            // the adapter actually dialed (r15 review I4).
            label.push_str(" via ");
            label.push_str(proxy.name());
        }
        label
    }

    /// Send a query for `(name, record_type)` and return the parsed response
    /// `Message`. The response transaction ID, message type, opcode, and
    /// question must match the request before any response flags or records
    /// are used.
    pub async fn query(&self, name: &str, record_type: RecordType) -> Result<Message, ClientError> {
        let parsed: Name = name
            .parse()
            .map_err(|_| ClientError::Protocol("invalid query name"))?;
        self.query_name(&parsed, record_type).await
    }

    /// `query` with an already-decoded `Name` — the generic relay forwards
    /// the wire-faithful name from the client's question. Re-rendering it
    /// to text and re-parsing would re-split labels containing a literal
    /// '.' and mangle non-UTF-8 bytes.
    pub async fn query_name(
        &self,
        name: &Name,
        record_type: RecordType,
    ) -> Result<Message, ClientError> {
        query_timeout_scope(
            self.timeout,
            self.query_parsed(Query::query(name.clone(), record_type)),
        )
        .await
        .map_err(|_| ClientError::Timeout(self.timeout))?
    }

    async fn query_inner(
        &self,
        name: &str,
        record_type: RecordType,
    ) -> Result<Message, ClientError> {
        let parsed: Name = name
            .parse()
            .map_err(|_| ClientError::Protocol("invalid query name"))?;
        self.query_parsed(Query::query(parsed, record_type)).await
    }

    async fn query_parsed(&self, query: Query) -> Result<Message, ClientError> {
        let id: u16 = rand::random();
        let mut msg = Message::new(id, MessageType::Query, OpCode::Query);
        msg.metadata.recursion_desired = true;
        if let Transport::RCode { code } = &self.transport {
            let mut resp = Message::new(id, MessageType::Response, OpCode::Query);
            resp.metadata.recursion_desired = true;
            resp.metadata.recursion_available = true;
            resp.metadata.response_code = *code;
            resp.add_query(query);
            return Ok(resp);
        }
        msg.add_query(query.clone());
        let wire = msg.to_bytes()?;
        let expected = ExpectedResponse { id, query };
        self.exchange(&wire, &expected).await
    }

    /// Convenience: resolve every enabled address for `name`. A and AAAA are
    /// queried **concurrently** (IPv4 ordered first in the result) under one
    /// overall timeout; AAAA is skipped entirely when `ipv6_enabled` is
    /// false. Returns the addresses and minimum answer TTL.
    pub async fn lookup_ip(&self, name: &str) -> Result<(Vec<IpAddr>, Duration), ClientError> {
        let result = self.lookup_ip_with_ipv6(name, true).await?;
        Ok((result.ips, result.ttl))
    }

    pub(crate) async fn lookup_ip_with_ipv6(
        &self,
        name: &str,
        ipv6_enabled: bool,
    ) -> Result<IpLookupResult, ClientError> {
        query_deadline_scope(self.timeout, async {
            // The scope above has folded any enclosing tier/query deadline
            // into the task-local. The family collector must finish at that
            // earliest deadline itself: an outer tier boundary can then
            // harvest a completed positive family instead of dropping the
            // whole joined lookup while the other family is silent.
            let deadline = active_query_deadline();
            self.lookup_ip_with_ipv6_inner(name, ipv6_enabled, self.timeout, deadline)
                .await
        })
        .await
    }

    pub(crate) async fn lookup_family(
        &self,
        name: &str,
        record_type: RecordType,
    ) -> Result<FamilyLookupResult, ClientError> {
        let queried = QueryFamilies::from_record_type(record_type);
        if queried.is_empty() {
            return Err(ClientError::Protocol(
                "address family query must be A or AAAA",
            ));
        }
        let message = self.query(name, record_type).await?;
        match message.metadata.response_code {
            ResponseCode::NoError => {}
            ResponseCode::NXDomain => {
                // RFC 2308: a negative response's cache lifetime is
                // `min(SOA.TTL, SOA.MINIMUM)` from the authority section. Cache
                // it so repeat queries for a bogus name don't re-query upstream
                // on every attempt (DGA / retry loops). `0` when no SOA is
                // present; the resolver clamp floor still yields a short life.
                let ttl = negative_ttl(&message);
                return Ok(FamilyLookupResult::NxDomain(ttl));
            }
            _ => {
                return Err(ClientError::UpstreamErrorResponse(Arc::new(message)));
            }
        }
        let (ips, answer_ttl) = relevant_ip_answers(&message);
        let ttl = if ips.is_empty() {
            // RFC 2308: NODATA uses the SOA negative TTL, not a CNAME or
            // address-answer TTL accidentally found in the response.
            negative_ttl(&message)
        } else {
            Duration::from_secs(u64::from(answer_ttl.unwrap_or(0)))
        };
        Ok(FamilyLookupResult::Response(IpLookupResult {
            ips,
            ttl,
            v4: None,
            v6: None,
        }))
    }

    /// Unified entry point for the resolver pipeline (review issue J). For a
    /// single family (`IPV4`/`IPV6`) this is a per-family query that preserves
    /// the NXDOMAIN/NODATA distinction the DNS server needs; for `BOTH` it
    /// queries A and AAAA concurrently and returns every enabled address
    /// (IPv4 first) for `resolve_ips`, so `DirectAdapter` retains IPv6
    /// fallback when IPv4 connectivity fails. `Err` means the client could
    /// not produce *any* answer for the requested set (e.g. both families
    /// timed out); the resolver keeps racing the remaining clients.
    pub(crate) async fn lookup_set(
        &self,
        name: &str,
        want: QueryFamilies,
        ipv6_enabled: bool,
    ) -> Result<FamilySet, ClientError> {
        let source = self.upstream_label();
        if want == QueryFamilies::BOTH {
            let result = self.lookup_ip_with_ipv6(name, ipv6_enabled).await?;
            return Ok(family_set_from_ip_lookup(&result, source));
        }
        let family = if want == QueryFamilies::IPV4 {
            QueryFamilies::IPV4
        } else if want == QueryFamilies::IPV6 {
            QueryFamilies::IPV6
        } else {
            return Err(ClientError::Protocol(
                "lookup_set requires a single family or BOTH",
            ));
        };
        let record_type = match family {
            QueryFamilies::IPV4 => RecordType::A,
            _ => RecordType::AAAA,
        };
        let answer = match self.lookup_family(name, record_type).await {
            Ok(FamilyLookupResult::Response(r)) => {
                let ttl = r.ttl;
                if r.ips.is_empty() {
                    FamilyAnswer::NoData(ttl)
                } else {
                    FamilyAnswer::Answer { ips: r.ips, ttl }
                }
            }
            Ok(FamilyLookupResult::NxDomain(ttl)) => FamilyAnswer::NxDomain(ttl),
            // A failure must propagate: folding it into `FamilyAnswer::Failed`
            // would erase either the transport errno (#682) or the validated
            // upstream error message the DNS server can relay.
            Err(e) => return Err(e),
        };
        let (v4, v6) = if family == QueryFamilies::IPV4 {
            (Some(answer), None)
        } else {
            (None, Some(answer))
        };
        Ok(FamilySet { v4, v6, source })
    }

    async fn lookup_ip_with_ipv6_inner(
        &self,
        name: &str,
        ipv6_enabled: bool,
        timeout: Duration,
        deadline: Option<tokio::time::Instant>,
    ) -> Result<IpLookupResult, ClientError> {
        // Query A and AAAA in parallel when IPv6 is enabled so callers
        // (notably `resolve_ips` → `DirectAdapter::dial_tcp`) receive *both*
        // address families and can fall back to IPv6 when IPv4 connectivity
        // fails. IPv4 addresses are placed first in the result list to
        // preserve prefer-IPv4 ordering — `dial_tcp` iterates in list order,
        // so IPv4 is tried before IPv6.
        //
        // Per-family answers are retained because the aggregate IP list
        // alone cannot distinguish NODATA from NXDOMAIN when it is later
        // written to the shared cache.
        if !ipv6_enabled {
            // IPv4-only path: a single A query, no AAAA.
            let query = self.query_inner(name, RecordType::A);
            let answer = match deadline {
                Some(deadline) => tokio::time::timeout_at(deadline, query).await,
                None => tokio::time::timeout(timeout, query).await,
            };
            let (message, answer) = match answer {
                Ok(Ok(message)) => {
                    let classified = classify_family_message(&message);
                    (message, classified)
                }
                Ok(Err(error)) => return Err(error),
                Err(_) => return Err(ClientError::Timeout(timeout)),
            };
            let (ips, ttl) = match &answer {
                FamilyAnswer::Answer { ips, ttl } => (ips.clone(), *ttl),
                FamilyAnswer::NoData(ttl) | FamilyAnswer::NxDomain(ttl) => (Vec::new(), *ttl),
                FamilyAnswer::Failed => {
                    return Err(ClientError::UpstreamErrorResponse(Arc::new(message)));
                }
            };
            return Ok(IpLookupResult {
                ips,
                ttl,
                v4: Some(answer),
                v6: None,
            });
        }

        // Dual-stack path: race A and AAAA concurrently. Keep any positive
        // family answer that arrived before the shared deadline even when the
        // other family never answers; cancelling the whole joined future
        // would discard that usable partial answer.
        let v4_query = self.query_inner(name, RecordType::A);
        let v6_query = self.query_inner(name, RecordType::AAAA);
        tokio::pin!(v4_query);
        tokio::pin!(v6_query);
        let timer = match deadline {
            Some(deadline) => tokio::time::timeout_at(deadline, std::future::pending::<()>()),
            None => tokio::time::timeout(timeout, std::future::pending::<()>()),
        };
        tokio::pin!(timer);
        let mut v4_result = None;
        let mut v6_result = None;
        loop {
            if v4_result.is_some() && v6_result.is_some() {
                break;
            }
            tokio::select! {
                result = &mut v4_query, if v4_result.is_none() => v4_result = Some(result),
                result = &mut v6_query, if v6_result.is_none() => v6_result = Some(result),
                _ = &mut timer => break,
            }
        }
        let v4_result = v4_result.unwrap_or(Err(ClientError::Timeout(timeout)));
        let v6_result = v6_result.unwrap_or(Err(ClientError::Timeout(timeout)));
        merge_family_results(v4_result, v6_result)
    }

    /// Send a direct `tcp://` query through a bounded keep-alive pool.
    /// Checked-out streams stay local to this future, so cancellation drops a
    /// partially consumed stream instead of returning it to the pool.
    ///
    /// Concurrency is **not** capped: each in-flight exchange either reuses a
    /// pooled stream or opens its own connection, and validated streams are
    /// returned to the pool only while it is below
    /// [`TCP_POOL_CAPACITY`] (see [`Pool::push`]); surplus streams are
    /// closed. The async mutex only guards the idle-slot pop/push.
    ///
    /// The pooled (reused) attempt runs under a *short* read deadline — at
    /// most half the per-query timeout, and never more than 250 ms: a
    /// healthy reused stream answers in about one RTT, so a longer budget
    /// only helps a stream that has been idle-half-closed by an upstream or
    /// NAT (write succeeds, peer never answers). Capping the deadline keeps
    /// a stale-reuse discovery from cutting the fresh-connect retry budget
    /// in half. RST/EOF still fail fast; only the silent half-close case is
    /// bounded here. That deadline is the second line of defence:
    /// [`TCP_POOL_IDLE_TIMEOUT`] closes a stream before it has been idle
    /// long enough to be silently dropped, so the common path after a quiet
    /// period is a plain connect rather than a reuse attempt that has to
    /// time out first. DoT/DoH use the encrypted counterpart,
    /// [`Self::tls_exchange_pooled`], which adds a pre-checkout liveness
    /// probe and an RTT-scaled deadline (proxied DoH legitimately exceeds
    /// a flat 250 ms).
    /// Test hook: shorten the pooled-stream idle window so reaping can be
    /// exercised without sleeping for the production timeout.
    #[cfg(test)]
    fn with_tcp_idle_timeout(mut self, idle_timeout: Duration) -> Self {
        self.tcp_pool.idle_timeout = idle_timeout;
        self
    }

    async fn tcp_exchange_pooled(
        &self,
        addr: SocketAddr,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<Message, ClientError> {
        let pooled = self.tcp_pool.take().await;
        // A reused stream should answer within about one RTT; anything
        // slower is presumed a silently half-closed stream. Bounding the
        // discovery attempt to at most half the query timeout (and 250 ms)
        // preserves a full budget for the fresh connect + exchange below.
        let pooled_budget = self.timeout / 2;
        let pooled_budget = pooled_budget.min(Duration::from_millis(250));

        if let Some(mut pooled) = pooled {
            let attempt = tcp_message_exchange(&mut pooled.element, wire, expected);
            if let Ok(Ok(response)) = tokio::time::timeout(pooled_budget, attempt).await {
                self.tcp_pool.push(pooled).await;
                return Ok(response);
            }
            // Timeout or error: drop the (possibly desynced/half-closed)
            // stream and reconnect. Do not return a timed-out reused stream
            // to the pool.
        }

        // Same canonicalisation as `udp_exchange`: a v4-mapped `tcp://`
        // upstream is dialed as plain IPv4 — the mapped form fails
        // connect() where a fresh v6 socket defaults to v6-only.
        let addr = meow_common::canonical_socket_addr(addr);
        // Captured before the socket exists: a reset racing the connect
        // must retire this stream too (issue #695).
        let generation = self.tcp_pool.generation();
        let mut stream = factory().connect_tcp(addr).await?;
        let response = tcp_message_exchange(&mut stream, wire, expected).await?;
        self.tcp_pool
            .push(PoolEntry {
                element: stream,
                generation,
            })
            .await;
        Ok(response)
    }

    /// Open one proxied TCP stream to this client's dial target.
    ///
    /// The [`Metadata`] carries the canonical DNS-via-proxy shape: for an
    /// IP upstream `host` is the address string and `dst_ip` is `Some`;
    /// for a hostname upstream ([`Self::with_proxy_target`]) `host` is the
    /// domain and `dst_ip` is `None` so the adapter forwards the domain to
    /// the remote side (mihomo `newDNSDialer` semantics).
    ///
    /// The whole `dial_tcp` runs inside
    /// [`meow_common::socket_protect::IN_DNS_VIA_PROXY_DIAL`]: a
    /// resolver-injected adapter (`DirectAdapter` with `resolve_ips`) that
    /// resolves its own dial target inside this dial re-enters
    /// `Resolver::resolve_ips`. The fence lets that lookup use hosts,
    /// cache and unproxied nameservers without waiting on the outer query.
    async fn proxy_dial(
        &self,
        proxy: &DnsProxy,
    ) -> Result<Box<dyn meow_common::ProxyConn>, ClientError> {
        let network = self.proxy_dial_network();
        self.proxy_dial_as(proxy, network).await
    }

    /// The `NETWORK` the rule engine should see for this upstream's own
    /// transport: a UDP nameserver reads as UDP even when the adapter only
    /// offers a TCP tunnel — the same split mihomo's
    /// `DNSDialer.DialContext(ctx, network, addr)` makes.
    fn proxy_dial_network(&self) -> meow_common::Network {
        match &self.transport {
            Transport::Udp { .. } => meow_common::Network::Udp,
            #[cfg(feature = "quic-dns")]
            Transport::Doq { .. } => meow_common::Network::Udp,
            _ => meow_common::Network::Tcp,
        }
    }

    /// [`Self::proxy_dial`] with the advertised `NETWORK` chosen by the
    /// caller: the truncated-UDP TCP retry dials as TCP because that is the
    /// transport the exchange actually uses — mihomo redials with
    /// `network = "tcp"` so the TCP rule chain, not the UDP one, picks the
    /// adapter.
    async fn proxy_dial_as(
        &self,
        proxy: &DnsProxy,
        network: meow_common::Network,
    ) -> Result<Box<dyn meow_common::ProxyConn>, ClientError> {
        use meow_common::{ConnType, Metadata};
        let (host, dst_ip, dst_port) = match &self.proxy_target {
            Some((host, port)) => (smol_str::SmolStr::from(host.as_ref()), None, *port),
            None => {
                let addr = meow_common::canonical_socket_addr(self.transport.dial_addr());
                (
                    smol_str::SmolStr::from(addr.ip().to_string()),
                    Some(addr.ip()),
                    addr.port(),
                )
            }
        };
        let metadata = Metadata {
            network,
            conn_type: ConnType::Inner,
            host,
            dst_ip,
            dst_port,
            // DNS-via-proxy exchanges are resolver housekeeping — a `lazy`
            // group serving this dial must not count it as use.
            internal: true,
            ..Default::default()
        };
        meow_common::socket_protect::dns_via_proxy_dial_scope(proxy.dial_tcp(&metadata))
            .await
            // `into_io_error` keeps the innermost `Io` verbatim: an
            // errno-bearing dial failure (EMFILE under local fd pressure)
            // must not be flattened into a context-only `Other` before it
            // reaches the resolver's classifier (#682) — and
            // `Unsupported` refusals keep their kind.
            .map_err(|e| ClientError::Io(e.into_io_error("dns-via-proxy dial")))
    }

    /// One plain-TCP-over-proxy exchange (UDP proxied upstreams also land
    /// here — see [`Self::with_proxy`]).
    async fn proxy_tcp_exchange(
        &self,
        proxy: &DnsProxy,
        wire: &[u8],
    ) -> Result<Vec<u8>, ClientError> {
        let mut stream = self.proxy_dial(proxy).await?;
        write_lp(&mut stream, wire).await?;
        read_lp(&mut stream).await
    }

    /// Run the TLS handshake for a DoT/DoH exchange over `inner` — a
    /// direct `TcpStream` or a proxied `ProxyConn` — and pin the result.
    /// `Pin<Box<_>>` keeps the `Unpin` bound regardless of whether
    /// `tokio_boring::SslStream<S>` itself is `Unpin`.
    #[cfg(feature = "encrypted")]
    async fn tls_connect_pinned<S>(
        &self,
        tls: &TlsLayer,
        inner: S,
    ) -> Result<Pin<Box<tokio_boring::SslStream<S>>>, ClientError>
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
    {
        tls.connect_typed(inner)
            .await
            .map(Box::pin)
            .map_err(tls_connect_error::<S>)
    }

    /// Open the raw conn a DoT/DoH session is built over: the adapter's
    /// `ProxyConn` under `?proxy=` (the dial keeps its `internal:true`
    /// housekeeping metadata), a boxed `TcpStream` otherwise — one
    /// `Box<dyn ProxyConn>` either way, so the pool stores a single type.
    #[cfg(feature = "encrypted")]
    async fn dial_tls_inner(&self) -> Result<Box<dyn meow_common::ProxyConn>, ClientError> {
        if let Some(proxy) = self.proxy.as_ref() {
            self.proxy_dial(proxy).await
        } else {
            // Same canonicalisation as `tcp_exchange_pooled`: a
            // v4-mapped `tls://`/`https://` upstream is dialed as plain
            // IPv4 — the mapped form fails connect() on a v6-only socket.
            let addr = meow_common::canonical_socket_addr(self.transport.dial_addr());
            let tcp = factory().connect_tcp(addr).await?;
            Ok(Box::new(tcp))
        }
    }

    /// Dial and TLS-handshake a fresh DoT/DoH conn — the cold path every
    /// query took before pooling.
    #[cfg(feature = "encrypted")]
    async fn tls_dial_handshake(&self) -> Result<TlsConn, ClientError> {
        let (sni, alpn): (&str, &[&str]) = match &self.transport {
            Transport::Dot { sni, .. } => (sni.as_ref(), &["dot"]),
            // Both, as mihomo offers them (`DefaultHTTPVersions`): the
            // server picks. Some answer only over h2 although they accept
            // `http/1.1` (Yandex DNS closes every HTTP/1.1 request), and
            // the negotiated ALPN, not this list, picks the framing.
            #[cfg(feature = "doh-h2")]
            Transport::Doh { sni, .. } => (sni.as_ref(), &["h2", "http/1.1"]),
            // Without `doh-h2` (the `minimal` bundle, ADR-0007 size caps)
            // there is no HTTP/2 client to speak it, so `h2` is not offered.
            #[cfg(not(feature = "doh-h2"))]
            Transport::Doh { sni, .. } => (sni.as_ref(), &["http/1.1"]),
            _ => unreachable!("tls_dial_handshake on a non-TLS transport"),
        };
        let conn = self.dial_tls_inner().await?;
        let tls = tls_layer(sni, alpn, &self.tls_extra_roots)?;
        self.tls_connect_pinned(&tls, conn).await
    }

    /// One DNS exchange over an established TLS conn, returning the
    /// validated response and whether the conn may return to the pool.
    /// DoT is always reusable after a clean exchange; DoH defers to the
    /// response's own framing verdict — a `Connection: close` or
    /// close-delimited answer is still a correct answer, just not a
    /// reusable conn.
    #[cfg(feature = "encrypted")]
    async fn tls_message_exchange(
        &self,
        stream: &mut TlsConn,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<(Message, bool), ClientError> {
        match &self.transport {
            Transport::Dot { .. } => {
                write_lp(stream, wire).await?;
                let body = read_lp(stream).await?;
                Ok((decode_validated_response(&body, expected)?, true))
            }
            Transport::Doh { sni, path, .. } => {
                let (body, reusable) = doh_http_exchange(stream, sni, path, wire).await?;
                Ok((decode_validated_response(&body, expected)?, reusable))
            }
            _ => unreachable!("tls_message_exchange on a non-TLS transport"),
        }
    }

    /// A DoT/DoH query through a bounded keep-alive pool of TLS sessions —
    /// the encrypted counterpart of [`Self::tcp_exchange_pooled`], sharing
    /// its doctrine: exclusive checkout (no pipelining — a checked-out
    /// conn runs exactly one exchange, so response-ID matching cannot
    /// cross packets), concurrency never capped by the pool size, surplus
    /// conns closed at push.
    ///
    /// On top of the TCP flow it adds two TLS-specific defences:
    ///
    /// - a free pre-checkout liveness probe ([`tls_conn_alive`]) — a
    ///   half-open conn is discarded and redialed at zero query cost;
    /// - an RTT-scaled reuse deadline, `min(timeout/2, max(4×est_rtt,
    ///   250ms))` ([`tls_reuse_budget`]): a flat 250 ms cap would make
    ///   every proxied-DoH reuse self-defeating (deadline burns, redial
    ///   anyway), while silent-drop discovery only needs to outlive the
    ///   conn's own proven RTT. The `t/2` ceiling reserves the fresh
    ///   path its `≥t/2` floor — and a conn whose proven RTT already
    ///   exceeds it is never attempted at all (review M2).
    ///
    /// The retry whitelist is `{Io error, reuse deadline elapsed}` only —
    /// a `Protocol`/`Tls`/validation failure on a pooled conn cannot be
    /// staleness (only fully validated conns are ever pushed) and is
    /// returned verbatim, never retried, never pooled. A fresh attempt's
    /// error is authoritative and returned as-is.
    #[cfg(feature = "encrypted")]
    async fn tls_exchange_pooled(
        &self,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<Message, ClientError> {
        #[cfg(feature = "doh-h2")]
        let mut allow_h2_checkout = true;
        #[cfg(feature = "doh-h2")]
        if matches!(self.transport, Transport::Doh { .. }) && !self.tls_pool_disabled {
            let conn = {
                let mut slot = self.doh_h2.lock();
                slot.current(self.tls_pool.generation())
            };
            if let Some(conn) = conn {
                if let Some(response) = self.doh_h2_reuse(&conn, wire, expected).await? {
                    return Ok(response);
                }
                allow_h2_checkout = false;
            }
        }

        if !self.tls_pool_disabled {
            if let Some(mut pooled) = self.tls_pool.take().await {
                // `Some(budget)` only for a conn that is both alive at
                // the probe and able to answer inside its capped reuse
                // deadline — anything else falls straight through to
                // the fresh dial below with the full timeout in hand.
                let viable = if tls_conn_alive(&mut pooled.element.stream).await {
                    match tls_reuse_budget(self.timeout, pooled.element.est_rtt) {
                        Some(budget) => {
                            tracing::debug!(
                                upstream = %self.upstream_label(),
                                "dns tls pool: reusing pooled conn"
                            );
                            Some(budget)
                        }
                        None => {
                            tracing::debug!(
                                upstream = %self.upstream_label(),
                                est_rtt = ?pooled.element.est_rtt,
                                "dns tls pool: proven RTT cannot meet the reuse cap; dialing fresh"
                            );
                            None
                        }
                    }
                } else {
                    #[cfg(any(test, debug_assertions))]
                    self.probe_dead.fetch_add(1, Ordering::Relaxed);
                    tracing::debug!(
                        upstream = %self.upstream_label(),
                        "dns tls pool: pooled conn dead at liveness probe; dialing fresh"
                    );
                    None
                };
                if let Some(budget) = viable {
                    let started = Instant::now();
                    let attempt =
                        self.tls_message_exchange(&mut pooled.element.stream, wire, expected);
                    match tokio::time::timeout(budget, attempt).await {
                        Ok(Ok((response, reusable))) => {
                            pooled.element.est_rtt = started.elapsed();
                            if reusable {
                                self.tls_pool.push(pooled).await;
                            }
                            return Ok(response);
                        }
                        Ok(Err(ClientError::Io(err))) => {
                            tracing::debug!(
                                upstream = %self.upstream_label(),
                                error = %err,
                                "dns tls pool: pooled conn failed mid-exchange; retrying fresh"
                            );
                        }
                        // `Protocol`/`Tls`/validation errors cannot be
                        // staleness — propagate verbatim, no retry.
                        Ok(Err(err)) => return Err(err),
                        Err(_elapsed) => {
                            tracing::debug!(
                                upstream = %self.upstream_label(),
                                budget = ?budget,
                                "dns tls pool: pooled conn missed its reuse deadline; retrying fresh"
                            );
                        }
                    }
                }
                // Dead/failed pooled conn drops here — never re-pooled.
            } else {
                tracing::debug!(
                    upstream = %self.upstream_label(),
                    "dns tls pool: no idle connection"
                );
            }
        }

        // Capture the generation before dialing so a reset racing the
        // call retires its connection (issue #695).
        #[cfg(feature = "doh-h2")]
        let (generation, dial) = if allow_h2_checkout
            && matches!(self.transport, Transport::Doh { .. })
            && !self.tls_pool_disabled
        {
            match self.doh_h2_checkout().await {
                DohH2Checkout::Shared(conn) => {
                    if let Some(response) = self.doh_h2_reuse(&conn, wire, expected).await? {
                        return Ok(response);
                    }
                    // Give the retry its own connection and stream
                    // capacity after a shared attempt fails.
                    (self.tls_pool.generation(), None)
                }
                DohH2Checkout::Dial(generation, signal) => (generation, Some(signal)),
                DohH2Checkout::Http1Fallback => (self.tls_pool.generation(), None),
            }
        } else {
            (self.tls_pool.generation(), None)
        };
        #[cfg(not(feature = "doh-h2"))]
        let generation = self.tls_pool.generation();

        let mut stream = self.tls_dial_handshake().await?;
        // Only a DoH conn can carry h2. DoT offers dot alone.
        #[cfg(feature = "doh-h2")]
        if matches!(self.transport, Transport::Doh { .. })
            && stream.ssl().selected_alpn_protocol() == Some(b"h2")
        {
            let conn = self.doh_h2_connect(stream, generation).await?;
            if !self.tls_pool_disabled {
                self.doh_h2_publish(&conn, dial.is_some());
            }
            drop(dial);
            return self.doh_h2_exchange(&conn, wire, expected).await;
        }
        #[cfg(feature = "doh-h2")]
        if let Some(dial) = dial {
            // HTTP/1.1 cannot share concurrent requests. Release the
            // other dials before starting this connection's exchange.
            let _ = dial.send(true);
        }

        let started = Instant::now();
        let (response, reusable) = self
            .tls_message_exchange(&mut stream, wire, expected)
            .await?;
        let est_rtt = started.elapsed();
        if reusable && !self.tls_pool_disabled {
            self.tls_pool
                .push(PoolEntry {
                    element: PooledTls { stream, est_rtt },
                    generation,
                })
                .await;
        }
        Ok(response)
    }

    /// Join a shared connection, wait for the pending TLS negotiation,
    /// or claim the next dial. The signal is owned by the dialing future,
    /// so neither cancellation nor a failed dial strands the waiters.
    #[cfg(feature = "doh-h2")]
    async fn doh_h2_checkout(&self) -> DohH2Checkout {
        loop {
            let (generation, mut pending) = {
                let mut slot = self.doh_h2.lock();
                let generation = self.tls_pool.generation();
                if let Some(conn) = slot.current(generation) {
                    return DohH2Checkout::Shared(conn);
                }

                match &*slot {
                    DohH2Slot::Dialing(active_generation, pending)
                        if *active_generation == generation && pending.has_changed().is_ok() =>
                    {
                        (generation, pending.clone())
                    }
                    _ => {
                        let (signal, pending) = tokio::sync::watch::channel(false);
                        *slot = DohH2Slot::Dialing(generation, pending);
                        return DohH2Checkout::Dial(generation, signal);
                    }
                }
            };
            let _ = pending.changed().await;
            if *pending.borrow() && generation == self.tls_pool.generation() {
                return DohH2Checkout::Http1Fallback;
            }
        }
    }

    #[cfg(feature = "doh-h2")]
    fn doh_h2_publish(&self, conn: &Arc<DohH2Conn>, owns_dial: bool) {
        let mut slot = self.doh_h2.lock();
        let generation = self.tls_pool.generation();
        if conn.generation != generation {
            return;
        }
        let dialing = matches!(&*slot,
            DohH2Slot::Dialing(active_generation, pending)
                if *active_generation == generation && pending.has_changed().is_ok()
        );
        if (owns_dial || !dialing) && slot.current(generation).is_none() {
            *slot = DohH2Slot::Provisional(Arc::downgrade(conn));
        }
    }

    #[cfg(feature = "doh-h2")]
    async fn doh_h2_exchange(
        &self,
        conn: &Arc<DohH2Conn>,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<Message, ClientError> {
        let started = Instant::now();
        let body = self.doh_h2_request(conn, wire).await?;
        let response = decode_validated_response(&body, expected)?;
        if conn.record_exchange(started.elapsed()) && !self.tls_pool_disabled {
            let mut slot = self.doh_h2.lock();
            if slot.holds(conn) && conn.generation == self.tls_pool.generation() {
                *slot = DohH2Slot::Ready(Arc::clone(conn));
            }
        }
        Ok(response)
    }

    /// Send a query on a shared h2 session. Bound the retryable attempt
    /// by the same budget as the TLS pool. While no RTT is known, give
    /// concurrent streams up to half the query timeout before trying
    /// another connection.
    #[cfg(feature = "doh-h2")]
    async fn doh_h2_reuse(
        &self,
        conn: &Arc<DohH2Conn>,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<Option<Message>, ClientError> {
        let est_rtt = conn.est_rtt();
        let budget = est_rtt.map_or(Some(self.timeout / 2), |rtt| {
            tls_reuse_budget(self.timeout, rtt)
        });
        if let Some(budget) = budget {
            match tokio::time::timeout(budget, self.doh_h2_exchange(conn, wire, expected)).await {
                Ok(Ok(response)) => return Ok(Some(response)),
                Ok(Err(ClientError::Io(err))) => {
                    tracing::debug!(
                        upstream = %self.upstream_label(),
                        error = %err,
                        "dns doh h2: shared conn failed mid-exchange; retrying fresh"
                    );
                }
                Ok(Err(err)) => return Err(err),
                Err(_elapsed) => {
                    tracing::debug!(
                        upstream = %self.upstream_label(),
                        budget = ?budget,
                        "dns doh h2: shared conn missed its reuse deadline; retrying fresh"
                    );
                }
            }
        } else {
            tracing::debug!(
                upstream = %self.upstream_label(),
                ?est_rtt,
                "dns doh h2: proven RTT cannot meet the reuse cap; dialing fresh"
            );
        }

        // Retire only the failed connection. A stream that started
        // without a proven RTT cannot evict the session if another
        // stream has since validated. In-flight streams retain their
        // own references either way.
        let mut slot = self.doh_h2.lock();
        if slot.holds(conn) {
            let state = conn.use_state.lock();
            if est_rtt.is_some() || state.est_rtt.is_none() {
                *slot = DohH2Slot::Empty;
            }
        }
        Ok(None)
    }

    /// Run the HTTP/2 handshake on a fresh conn that negotiated `h2` and
    /// spawn the task that drives its frames. Server push is refused: a
    /// DoH client has no use for it.
    #[cfg(feature = "doh-h2")]
    async fn doh_h2_connect(
        &self,
        stream: TlsConn,
        generation: PoolGeneration,
    ) -> Result<Arc<DohH2Conn>, ClientError> {
        let (send, connection) = h2::client::Builder::new()
            .enable_push(false)
            .handshake::<_, bytes::Bytes>(stream)
            .await
            .map_err(|e| doh_h2_error(&e))?;
        let upstream = self.upstream_label();
        let driver = tokio::spawn(async move {
            if let Err(err) = connection.await {
                tracing::debug!(%upstream, error = %err, "dns doh h2: connection ended");
            }
        })
        .abort_handle();
        Ok(Arc::new(DohH2Conn {
            send,
            driver,
            generation,
            use_state: parking_lot::Mutex::new(DohH2Use {
                last_used: Instant::now(),
                est_rtt: None,
            }),
        }))
    }

    /// One DoH exchange as a `POST` stream on `conn` (RFC 8484 §4.1),
    /// returning the response body. The body is capped at
    /// [`MAX_DOH_RESPONSE_BYTES`], as on HTTP/1.1. Dropping the future
    /// (a deadline) resets the stream, not the connection.
    #[cfg(feature = "doh-h2")]
    async fn doh_h2_request(&self, conn: &DohH2Conn, wire: &[u8]) -> Result<Vec<u8>, ClientError> {
        let Transport::Doh { sni, path, .. } = &self.transport else {
            unreachable!("doh_h2_request on a non-DoH transport");
        };
        let request = http::Request::builder()
            .method(http::Method::POST)
            .version(http::Version::HTTP_2)
            .uri(doh_h2_uri(sni, path))
            .header(http::header::USER_AGENT, "meow-rs")
            .header(http::header::ACCEPT, "application/dns-message")
            // As on HTTP/1.1 (`doh_http_exchange`): no coding is decoded,
            // so ask for none and refuse one a server applies anyway.
            .header(http::header::ACCEPT_ENCODING, "identity")
            .header(http::header::CONTENT_TYPE, "application/dns-message")
            .header(http::header::CONTENT_LENGTH, wire.len())
            .body(())
            .map_err(|_| ClientError::Protocol("doh: invalid request URI"))?;
        let mut send = conn
            .send
            .clone()
            .ready()
            .await
            .map_err(|e| doh_h2_error(&e))?;
        let (response, mut request_body) = send
            .send_request(request, false)
            .map_err(|e| doh_h2_error(&e))?;
        request_body
            .send_data(bytes::Bytes::copy_from_slice(wire), true)
            .map_err(|e| doh_h2_error(&e))?;
        let response = response.await.map_err(|e| doh_h2_error(&e))?;
        if response.status() != http::StatusCode::OK {
            return Err(ClientError::Protocol("doh: non-200 status"));
        }
        if response
            .headers()
            .get_all(http::header::CONTENT_ENCODING)
            .iter()
            .any(|coding| !coding.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err(ClientError::Protocol("doh: unsupported content-encoding"));
        }
        let mut body = response.into_body();
        let mut out = Vec::new();
        while let Some(chunk) = body.data().await {
            let chunk = chunk.map_err(|e| doh_h2_error(&e))?;
            let _ = body.flow_control().release_capacity(chunk.len());
            if out.len() + chunk.len() > MAX_DOH_RESPONSE_BYTES {
                return Err(ClientError::Protocol("doh: response exceeds maximum size"));
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }

    async fn exchange(
        &self,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<Message, ClientError> {
        if matches!(self.transport, Transport::System) {
            if self.proxy.is_some() {
                return Err(ClientError::Protocol(
                    "system nameservers use the system network and cannot be proxied",
                ));
            }
            let servers = crate::system::nameservers().await;
            let deadline = active_query_deadline()
                .or_else(|| tokio::time::Instant::now().checked_add(self.timeout));
            return exchange_system(&servers, wire, expected, deadline, self.timeout).await;
        }
        if let Some(proxy) = self.proxy.as_ref() {
            if let Transport::Udp { addr } = &self.transport {
                // The UDP-associate path is only safe for a hostname upstream
                // when no bare domain target can reach the adapter. The
                // respect-rules sentinel qualifies because its dialer resolves
                // the name before the rule scan, so adapters always see a
                // pinned address. An explicitly tagged upstream carries the
                // domain as its write target, which adapters without a domain
                // UDP form (TrustTunnel, VLESS-mux, WireGuard) reject — those
                // entries used TCP framing before, and keep it here.
                let domain_safe =
                    self.proxy_target.is_none() || proxy.name() == crate::RESPECT_RULES_PROXY;
                if proxy.support_udp() && domain_safe {
                    return proxy_udp_exchange(self, proxy, *addr, wire, expected).await;
                }
            }
            match &self.transport {
                Transport::Udp { .. } | Transport::Tcp { .. } => {
                    let response = self.proxy_tcp_exchange(proxy, wire).await?;
                    return decode_validated_response(&response, expected);
                }
                #[cfg(test)]
                Transport::TimedA { .. } => unreachable!("synthetic upstream cannot be proxied"),
                Transport::System | Transport::RCode { .. } => {
                    return Err(ClientError::Protocol(
                        "unexpected transport in proxied exchange",
                    ));
                }
                #[cfg(feature = "encrypted")]
                Transport::Dot { .. } | Transport::Doh { .. } => {
                    return self.tls_exchange_pooled(wire, expected).await;
                }
                // A `?proxy=` QUIC entry dials the adapter's own datagram
                // association, so it takes the same path as a direct one.
                #[cfg(feature = "quic-dns")]
                Transport::Doq { .. } => return self.quic_exchange(wire, expected).await,
                #[cfg(feature = "quic-dns")]
                Transport::Doh3 { .. } => return self.doh3_exchange(wire, expected).await,
            }
        }
        match &self.transport {
            #[cfg(test)]
            Transport::TimedA { address, delay } => {
                if expected.query.query_type != RecordType::A {
                    return std::future::pending().await;
                }
                tokio::time::sleep(*delay).await;
                let mut reply = Message::new(expected.id, MessageType::Response, OpCode::Query);
                reply.add_query(expected.query.clone());
                reply.add_answer(Record::from_rdata(
                    expected.query.name.clone(),
                    60,
                    RData::A(hickory_proto::rr::rdata::A(*address)),
                ));
                Ok(reply)
            }
            Transport::Udp { addr } => udp_exchange(*addr, wire, expected).await,
            Transport::Tcp { addr } => self.tcp_exchange_pooled(*addr, wire, expected).await,
            Transport::System | Transport::RCode { .. } => Err(ClientError::Protocol(
                "unexpected transport in single-server exchange",
            )),
            #[cfg(feature = "encrypted")]
            Transport::Dot { .. } | Transport::Doh { .. } => {
                self.tls_exchange_pooled(wire, expected).await
            }
            #[cfg(feature = "quic-dns")]
            Transport::Doq { .. } => self.quic_exchange(wire, expected).await,
            #[cfg(feature = "quic-dns")]
            Transport::Doh3 { .. } => self.doh3_exchange(wire, expected).await,
        }
    }

    /// One DoQ exchange through the per-upstream connection driver.
    #[cfg(feature = "quic-dns")]
    async fn quic_exchange(
        &self,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<Message, ClientError> {
        let upstream = self.quic.as_ref().ok_or(ClientError::Protocol(
            "QUIC transport without an upstream driver",
        ))?;
        let response = upstream.exchange(wire).await?;
        decode_validated_response(&response, expected)
    }

    /// One DoH3 exchange, falling back to the plain DoH path — the
    /// semantics `prefer-h3` names: h3 is preferred, not required.
    #[cfg(feature = "quic-dns")]
    async fn doh3_exchange(
        &self,
        wire: &[u8],
        expected: &ExpectedResponse,
    ) -> Result<Message, ClientError> {
        let upstream = self.quic.as_ref().ok_or(ClientError::Protocol(
            "prefer-h3 transport without an upstream driver",
        ))?;
        if upstream.h3_available() {
            // Half the budget. A hung QUIC handshake must leave the DoH
            // fallback enough time to answer, or `prefer-h3` would turn a
            // dead UDP path into a dead resolver.
            let budget = self.timeout / 2;
            let exchange = query_deadline_scope(budget, upstream.exchange(wire));
            let failure = match tokio::time::timeout(budget, exchange).await {
                Ok(Ok(response)) => {
                    upstream.park_h3(false);
                    return decode_validated_response(&response, expected);
                }
                // A certificate failure is a verdict, not a transport
                // preference: the fallback would fail identically and the
                // silent retry would only hide it.
                Ok(Err(err @ ClientError::Tls(_))) => return Err(err),
                Ok(Err(err)) => err,
                Err(_elapsed) => ClientError::Timeout(budget),
            };
            // `?h3=true` (mihomo's per-entry form) means HTTP/3 only: there
            // is no fallback client to retry on.
            let Some(h1) = self.doh_h1.as_ref() else {
                return Err(failure);
            };
            tracing::debug!(
                upstream = %self.upstream_label(),
                error = %failure,
                "DoH3 exchange failed; retrying over the DoH fallback"
            );
            // Park only for connectivity/handshake verdicts. A per-query
            // protocol answer on a healthy HTTP/3 connection (non-200 status,
            // empty body, peer reset) is not evidence that the server lacks
            // HTTP/3, and parking would send the next ten minutes of queries
            // over the DoH fallback for no reason.
            if matches!(failure, ClientError::Io(_) | ClientError::Timeout(_)) {
                upstream.park_h3(true);
            }
            // Boxed: `exchange` recursing through this helper would otherwise
            // make the async fn infinitely sized. The fallback client is a
            // plain DoH client, so the recursion is one level deep.
            return Box::pin(h1.exchange(wire, expected)).await;
        }
        let Some(h1) = self.doh_h1.as_ref() else {
            // Parked HTTP/3 on a force-only entry: the cooldown is
            // meaningless without a fallback, so retry QUIC instead of
            // failing a query that a fresh connection could answer.
            upstream.park_h3(false);
            let response = upstream.exchange(wire).await?;
            return decode_validated_response(&response, expected);
        };
        Box::pin(h1.exchange(wire, expected)).await
    }
}

struct ExpectedResponse {
    id: u16,
    query: Query,
}

fn decode_validated_response(
    wire: &[u8],
    expected: &ExpectedResponse,
) -> Result<Message, ClientError> {
    let response = Message::from_bytes(wire)?;
    validate_response(&response, expected)?;
    Ok(response)
}

async fn tcp_message_exchange(
    stream: &mut TcpStream,
    wire: &[u8],
    expected: &ExpectedResponse,
) -> Result<Message, ClientError> {
    write_lp(stream, wire).await?;
    let response = read_lp(stream).await?;
    decode_validated_response(&response, expected)
}

fn validate_response(response: &Message, expected: &ExpectedResponse) -> Result<(), ClientError> {
    if response.metadata.id != expected.id {
        return Err(ClientError::Protocol("response ID mismatch"));
    }
    if response.metadata.message_type != MessageType::Response {
        return Err(ClientError::Protocol("received DNS query as response"));
    }
    if response.metadata.op_code != OpCode::Query {
        return Err(ClientError::Protocol("response opcode mismatch"));
    }
    let [question] = response.queries.as_slice() else {
        return Err(ClientError::Protocol("response question count mismatch"));
    };
    if !question.name.eq_ignore_root(&expected.query.name) {
        return Err(ClientError::Protocol("response question name mismatch"));
    }
    if question.query_type != expected.query.query_type {
        return Err(ClientError::Protocol("response question type mismatch"));
    }
    if question.query_class != expected.query.query_class {
        return Err(ClientError::Protocol("response question class mismatch"));
    }
    Ok(())
}

/// `https://host[:port][path]` — the label DoH and its HTTP/3 form share,
/// since both name the same upstream URL.
#[cfg(feature = "encrypted")]
fn doh_label(addr: &SocketAddr, sni: &str, path: &str) -> String {
    if sni.is_empty() {
        format!("https://{}", socket_label(*addr, 443))
    } else if path == "/dns-query" {
        if addr.port() == 443 {
            format!("https://{sni}")
        } else {
            format!("https://{sni}:{}", addr.port())
        }
    } else if addr.port() == 443 {
        format!("https://{sni}{path}")
    } else {
        format!("https://{sni}:{}{path}", addr.port())
    }
}

fn socket_label(addr: SocketAddr, default_port: u16) -> String {
    let default = addr.port() == default_port;
    match addr {
        SocketAddr::V4(addr) => {
            if default {
                addr.ip().to_string()
            } else {
                addr.to_string()
            }
        }
        SocketAddr::V6(addr) => {
            let ip = if addr.scope_id() == 0 {
                addr.ip().to_string()
            } else {
                format!("{}%{}", addr.ip(), addr.scope_id())
            };
            if default {
                ip
            } else {
                format!("[{ip}]:{}", addr.port())
            }
        }
    }
}

#[cfg(feature = "encrypted")]
fn tls_connect_error<S>(err: meow_transport::tls::ConnectTypedError<S>) -> ClientError {
    // `into_transport` keeps `Handshake`'s inner io error (raw errno)
    // intact — ENOBUFS/EMFILE at the socket layer must reach the
    // resolver's local-resource classification (#680/#682) instead of
    // being flattened into a context-less `Tls` string.
    match err.into_transport() {
        meow_transport::TransportError::Io(io_err) => ClientError::Io(io_err),
        other => ClientError::Tls(other.to_string()),
    }
}

/// The packet association belongs to this query future. Dropping an exchange
/// on success, error, timeout or caller cancellation always signals close.
struct DnsPacket(Box<dyn meow_common::ProxyPacketConn>);

impl Drop for DnsPacket {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}

async fn proxy_udp_exchange(
    client: &DnsClient,
    proxy: &DnsProxy,
    addr: SocketAddr,
    wire: &[u8],
    expected: &ExpectedResponse,
) -> Result<Message, ClientError> {
    use meow_common::{ConnType, Metadata, Network};
    // A hostname upstream keeps its name: the adapter resolves it remotely
    // and encodes the domain as the UDP write target (SOCKS5 / UoT form), so
    // the `addr` argument is advisory and replies cannot be verified against
    // a literal. An IP upstream keeps today's exact behaviour.
    let (host, dst_ip, dst_port) = match &client.proxy_target {
        Some((host, port)) => (smol_str::SmolStr::from(host.as_ref()), None, *port),
        None => {
            // Same canonicalization as proxy_dial: an adapter dialing dst_ip
            // verbatim (DirectAdapter) fails on v4-mapped IPv6 nameservers.
            let addr = meow_common::canonical_socket_addr(addr);
            (
                smol_str::SmolStr::from(addr.ip().to_string()),
                Some(addr.ip()),
                addr.port(),
            )
        }
    };
    let metadata = Metadata {
        network: Network::Udp,
        conn_type: ConnType::Inner,
        host,
        dst_ip,
        dst_port,
        internal: true,
        ..Default::default()
    };
    // The peer argument is only consulted by adapters without a write target
    // (IP upstreams); a domain target's peer is advisory by contract.
    let expected_peer = dst_ip.map(|ip| SocketAddr::new(ip, dst_port));
    let packet = DnsPacket(
        meow_common::socket_protect::dns_via_proxy_dial_scope(proxy.dial_udp(&metadata))
            .await
            .map_err(|e| e.into_io_error("dns-via-proxy UDP dial"))?,
    );
    let advisory_peer = SocketAddr::from(([0, 0, 0, 0], dst_port));
    let written = packet
        .0
        .write_packet(wire, expected_peer.as_ref().unwrap_or(&advisory_peer))
        .await
        .map_err(|e| e.into_io_error("dns-via-proxy UDP send"))?;
    if written != wire.len() {
        return Err(ClientError::Protocol("short DNS datagram write"));
    }
    // mihomo's UDP exchange buffer (`UDPSize: 4096` in dns/client.go), and
    // the size the direct path below uses too: a conformant upstream caps
    // its UDP answer at the query's advertised EDNS size — 512 octets when,
    // as here, the query carries no EDNS at all — so 4096 already holds any
    // legitimate reply, and a larger one would arrive truncated with its
    // header (and TC flag) intact either way. Sizing per exchange matters:
    // this allocation is made for every single query.
    let mut buf = vec![0u8; 4096];
    loop {
        let (n, peer) = packet
            .0
            .read_packet(&mut buf)
            .await
            .map_err(|e| e.into_io_error("dns-via-proxy UDP receive"))?;
        // Bound transports may report an unspecified source by contract.
        // For per-packet transports verify both address and port, accepting
        // equivalent IPv4-mapped IPv6 representations. A hostname upstream has
        // no literal to verify against — its write target owns the peer.
        if let Some(expected) = expected_peer {
            if !peer.ip().to_canonical().is_unspecified()
                && (peer.ip().to_canonical() != expected.ip().to_canonical()
                    || peer.port() != expected.port())
            {
                continue;
            }
        }
        let Some(bytes) = buf.get(..n) else {
            return Err(ClientError::Protocol("oversized DNS datagram read"));
        };
        let Ok(response) = decode_validated_response(bytes, expected) else {
            continue;
        };
        if response.metadata.truncation {
            // Release the UDP association before the explicit DNS TCP retry,
            // through the same proxy and under the query's original deadline.
            // The retry is a real TCP exchange, so its dial advertises
            // `Network::Tcp` — mihomo redials truncated UDP answers with
            // `network = "tcp"` (dns/client.go), and the TCP rule chain is
            // what must pick this adapter.
            drop(packet);
            let mut stream = client
                .proxy_dial_as(proxy, meow_common::Network::Tcp)
                .await?;
            write_lp(&mut stream, wire).await?;
            let response = read_lp(&mut stream).await?;
            return decode_validated_response(&response, expected);
        }
        return Ok(response);
    }
}

fn ip_from_record(rec: &Record) -> Option<IpAddr> {
    match &rec.data {
        RData::A(a) => Some(IpAddr::V4(a.0)),
        RData::AAAA(a) => Some(IpAddr::V6(a.0)),
        _ => None,
    }
}

fn canonical_name(name: &Name) -> Name {
    let mut canonical = name.to_lowercase();
    canonical.set_fqdn(true);
    canonical
}

/// RFC 2308 negative-cache TTL for an NXDOMAIN/NODATA response: the minimum of
/// the SOA record's own TTL and its MINIMUM field, taken from the authority
/// (`authorities`) section. Returns `0` when no SOA is present — the
/// resolver's clamp floor still gives such a negative a short cache life.
/// Mirrors mihomo's `minimalTTL(concat(Answer, Ns, Extra))` for negative
/// responses (the SOA lives in the authority section).
fn negative_ttl(message: &Message) -> Duration {
    let mut best: Option<u32> = None;
    for record in &message.authorities {
        let RData::SOA(soa) = &record.data else {
            continue;
        };
        let ttl = record.ttl.min(soa.minimum);
        best = Some(best.map_or(ttl, |b| b.min(ttl)));
    }
    Duration::from_secs(u64::from(best.unwrap_or(0)))
}

fn classify_family_message(message: &Message) -> FamilyAnswer {
    match message.metadata.response_code {
        ResponseCode::NoError => {
            let (ips, ttl) = relevant_ip_answers(message);
            if ips.is_empty() {
                // NODATA uses the SOA negative TTL even when the response
                // contains a CNAME with its own TTL but no terminal address.
                FamilyAnswer::NoData(negative_ttl(message))
            } else {
                FamilyAnswer::Answer {
                    ips,
                    ttl: Duration::from_secs(u64::from(ttl.unwrap_or(0))),
                }
            }
        }
        ResponseCode::NXDomain => FamilyAnswer::NxDomain(negative_ttl(message)),
        _ => FamilyAnswer::Failed,
    }
}

/// Merge the concurrent A and AAAA exchange results of the dual-stack
/// `lookup_ip_with_ipv6_inner` path into one [`IpLookupResult`].
///
/// Verdict precedence (#682): a positive `Answer` on either family wins
/// over a sibling transport failure — an `Err` cannot veto dialable
/// addresses (name-authoritative NXDOMAIN can — see below).
/// NXDOMAIN is name-authoritative and settles the whole lookup (the
/// missing/errored sibling is reported as NXDOMAIN too, matching the
/// historical A-side propagation). Only when *no* usable answer exists —
/// the remaining verdicts are `NoData`/`Failed`, which say nothing about
/// the family whose exchange never completed — does an observed
/// transport failure surface as `Err`, with `prefer_errno` keeping the
/// errno-bearing one. This is what stops a one-sided `EMFILE` from being
/// reported as "host unresolvable" and dead-marking a healthy member.
fn merge_family_results(
    v4_result: Result<Message, ClientError>,
    v6_result: Result<Message, ClientError>,
) -> Result<IpLookupResult, ClientError> {
    let v4 = v4_result.as_ref().ok().map(classify_family_message);
    let v6 = v6_result.as_ref().ok().map(classify_family_message);

    // NXDOMAIN from A means the name does not exist at all — propagate
    // to both families (mirrors the old sequential behaviour).
    if let Some(FamilyAnswer::NxDomain(ttl)) = &v4 {
        return Ok(IpLookupResult {
            ips: Vec::new(),
            ttl: *ttl,
            v4: v4.clone(),
            v6: Some(FamilyAnswer::NxDomain(*ttl)),
        });
    }
    // Symmetric arm: a v6 NXDOMAIN is equally name-authoritative. When the
    // A exchange *errored* it still settles the lookup — an unknown family
    // state cannot resurrect a nonexistent name. (When v4 produced a
    // verdict, it is kept verbatim below.)
    if v4.is_none() {
        if let Some(FamilyAnswer::NxDomain(ttl)) = &v6 {
            return Ok(IpLookupResult {
                ips: Vec::new(),
                ttl: *ttl,
                v4: Some(FamilyAnswer::NxDomain(*ttl)),
                v6: v6.clone(),
            });
        }
    }

    // Collect addresses with IPv4 first (prefer-IPv4 ordering).
    let mut addrs = Vec::new();
    let mut min_ttl: Option<Duration> = None;
    if let Some(FamilyAnswer::Answer { ips, ttl }) = &v4 {
        addrs.extend_from_slice(ips);
        min_ttl = Some(*ttl);
    }
    if let Some(FamilyAnswer::Answer { ips, ttl }) = &v6 {
        addrs.extend_from_slice(ips);
        min_ttl = Some(min_ttl.map_or(*ttl, |current| current.min(*ttl)));
    }

    if addrs.is_empty() {
        if v4_result.is_err() || v6_result.is_err() {
            // No usable answer and at least one family's exchange failed —
            // the lookup is *unproven*, not unresolvable (#682).
            return Err(prefer_errno(v4_result.err(), v6_result.err()).expect("gated by is_err"));
        }
        // An upstream error response (SERVFAIL / REFUSED / ...) with zero
        // usable addresses is a failure, not a negative answer — returning
        // `Ok(ips: [])` would trigger `query_pool_set`'s 300 ms negative grace
        // period and cut off healthy slower upstreams.
        if matches!(v4, Some(FamilyAnswer::Failed)) {
            return Err(ClientError::UpstreamErrorResponse(Arc::new(
                v4_result.expect("v4_result is Ok when v4 is Some"),
            )));
        }
        if matches!(v6, Some(FamilyAnswer::Failed)) {
            return Err(ClientError::UpstreamErrorResponse(Arc::new(
                v6_result.expect("v6_result is Ok when v6 is Some"),
            )));
        }
    }
    Ok(IpLookupResult {
        ips: addrs,
        ttl: min_ttl.unwrap_or(Duration::ZERO),
        v4,
        v6,
    })
}

struct CnameLink {
    target: Name,
    ttl: u32,
    ambiguous: bool,
}

fn relevant_ip_answers(message: &Message) -> (Vec<IpAddr>, Option<u32>) {
    let Some(question) = message.queries.first() else {
        return (Vec::new(), None);
    };
    if !matches!(question.query_type, RecordType::A | RecordType::AAAA) {
        return (Vec::new(), None);
    }

    // Index CNAME links once, then walk the single chain from QNAME. Besides
    // making answer order irrelevant, this keeps hostile reverse-ordered
    // chains linear instead of repeatedly rescanning every answer.
    let mut cname_links = HashMap::new();
    for record in &message.answers {
        if record.dns_class != question.query_class {
            continue;
        }
        let RData::CNAME(target) = &record.data else {
            continue;
        };
        let owner = canonical_name(&record.name);
        let target = canonical_name(&target.0);
        match cname_links.entry(owner) {
            Entry::Vacant(entry) => {
                entry.insert(CnameLink {
                    target,
                    ttl: record.ttl,
                    ambiguous: false,
                });
            }
            Entry::Occupied(mut entry) => {
                let link = entry.get_mut();
                if link.target == target {
                    link.ttl = link.ttl.min(record.ttl);
                } else {
                    // Multiple canonical names for one owner violate the
                    // CNAME rules. Do not pick an attacker-controlled branch.
                    link.ambiguous = true;
                }
            }
        }
    }

    let mut reachable = HashSet::new();
    let mut current = canonical_name(&question.name);
    let mut cname_ttl: Option<u32> = None;
    loop {
        if !reachable.insert(current.clone()) {
            // A CNAME loop has no usable terminal address.
            return (Vec::new(), None);
        }
        let Some(link) = cname_links.get(&current) else {
            break;
        };
        if link.ambiguous {
            return (Vec::new(), None);
        }
        cname_ttl = Some(cname_ttl.map_or(link.ttl, |ttl| ttl.min(link.ttl)));
        current = link.target.clone();
    }

    let mut addrs = Vec::new();
    let mut min_ttl = cname_ttl;
    for record in &message.answers {
        if record.dns_class != question.query_class
            || !reachable.contains(&canonical_name(&record.name))
        {
            continue;
        }
        let matches_query = matches!(
            (&record.data, question.query_type),
            (RData::A(_), RecordType::A) | (RData::AAAA(_), RecordType::AAAA)
        );
        if matches_query {
            addrs.extend(ip_from_record(record));
            min_ttl = Some(min_ttl.map_or(record.ttl, |ttl| ttl.min(record.ttl)));
        }
    }
    (addrs, min_ttl)
}

/// Convert the prefer-IPv4 A-then-AAAA result into a [`FamilySet`]. The
/// family answers retain NXDOMAIN versus NODATA so the shared cache cannot
/// downgrade the upstream RCODE.
fn family_set_from_ip_lookup(result: &IpLookupResult, source: String) -> FamilySet {
    FamilySet {
        v4: result.v4.clone(),
        v6: result.v6.clone(),
        source,
    }
}

async fn udp_exchange(
    addr: SocketAddr,
    wire: &[u8],
    expected: &ExpectedResponse,
) -> Result<Message, ClientError> {
    let factory = factory();
    // A loopback upstream (e.g. the resolver's own `dns.listen` socket,
    // which some subscriptions name in `proxy-server-nameserver`) must be
    // dialed from a loopback-bound socket, not the wildcard the factory
    // binds for internet upstreams. Inside an iOS packet-tunnel extension
    // the process's wildcard-bound sockets are scoped to the physical
    // interface so they bypass the tunnel, and a scoped route lookup for
    // 127.0.0.1 fails at once — the query never reaches the listener.
    // Binding to the loopback address selects `lo0` explicitly; it also
    // needs no VPN `protect()` on Android because loopback is never routed
    // into the tunnel.
    let addr = meow_common::canonical_socket_addr(addr);
    let sock = if addr.ip().is_loopback() {
        let local: SocketAddr = match addr {
            SocketAddr::V4(_) => SocketAddr::from(([127, 0, 0, 1], 0)),
            SocketAddr::V6(_) => SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 0)),
        };
        UdpSocket::bind(local).await?
    } else {
        factory.bind_udp_for_peer(addr.ip()).await?
    };
    sock.connect(addr).await?;
    sock.send(wire).await?;
    let mut buf = vec![0u8; 4096];
    loop {
        let n = sock.recv(&mut buf).await?;
        let Ok(response) = decode_validated_response(&buf[..n], expected) else {
            // A connected UDP socket only filters the peer tuple. Ignore
            // malformed or unrelated datagrams and keep waiting under the
            // query's original overall timeout.
            continue;
        };
        if response.metadata.truncation {
            // RFC 7766 §0: retry a truncated UDP answer over TCP with a
            // one-off connection (the truncation fallback is intentionally
            // not pooled).
            let mut stream = factory.connect_tcp(addr).await?;
            return tcp_message_exchange(&mut stream, wire, expected).await;
        }
        return Ok(response);
    }
}

fn no_system_dns_servers() -> ClientError {
    ClientError::Io(io::Error::new(
        io::ErrorKind::NotFound,
        "no system DNS servers available",
    ))
}

async fn exchange_system(
    servers: &[SocketAddr],
    wire: &[u8],
    expected: &ExpectedResponse,
    deadline: Option<tokio::time::Instant>,
    timeout: Duration,
) -> Result<Message, ClientError> {
    use futures::stream::FuturesUnordered;

    match servers {
        [] => return Err(no_system_dns_servers()),
        [addr] => return udp_exchange(*addr, wire, expected).await,
        _ => {}
    }

    let pending: FuturesUnordered<_> = servers
        .iter()
        .map(|&addr| udp_exchange(addr, wire, expected))
        .collect();
    return race_system_exchanges(pending, deadline, timeout).await;
}

/// Shared body of the multi-system-server race, split from socket creation
/// so the expiry/error-selection contract can be exercised with
/// deterministic simulated transport failures.
async fn race_system_exchanges<F>(
    mut pending: futures::stream::FuturesUnordered<F>,
    deadline: Option<tokio::time::Instant>,
    timeout: Duration,
) -> Result<Message, ClientError>
where
    F: std::future::Future<Output = Result<Message, ClientError>>,
{
    use futures::stream::StreamExt;

    let expiry = match deadline {
        Some(deadline) => futures::future::Either::Left(tokio::time::sleep_until(deadline)),
        None => futures::future::Either::Right(std::future::pending::<()>()),
    };
    tokio::pin!(expiry);
    let mut last_error = None;
    let mut error_reply = None;
    loop {
        tokio::select! {
            result = pending.next() => {
                let Some(result) = result else {
                    break;
                };
                match result {
                    Ok(reply)
                        if matches!(
                            reply.metadata.response_code,
                            ResponseCode::ServFail | ResponseCode::Refused
                        ) =>
                    {
                        // A validated error reply is still a DNS answer. Keep
                        // the first one while the other servers race; a
                        // successful or name-authoritative reply still wins
                        // immediately, but if none arrives the listener must
                        // relay this reply's rcode and sections rather than
                        // synthesize a local failure.
                        if error_reply.is_none() {
                            error_reply = Some(reply);
                        }
                    }
                    Ok(reply) => return Ok(reply),
                    // An errno-backed local failure (for example EMFILE
                    // opening one sibling socket) outranks later context-
                    // only transport errors. It is the signal the caller's
                    // local-resource classifier needs (#682); preserving
                    // only the last error would erase it.
                    Err(error) => last_error = prefer_errno(last_error, Some(error)),
                }
            }
            _ = &mut expiry => {
                // The caller's timeout would otherwise cancel the whole race
                // here and discard `error_reply` while a blackholed sibling is
                // still parked in `recv`.
                if let Some(reply) = error_reply {
                    return Ok(reply);
                }
                // Expiry must not demote a concrete local errno to the
                // blackholed sibling's timeout: callers use the errno to
                // distinguish local resource exhaustion from a failed
                // upstream/proxy member.
                if let Some(error) = last_error {
                    if error.is_errno_backed() {
                        return Err(error);
                    }
                }
                return Err(ClientError::Timeout(timeout));
            }
        }
    }
    if let Some(reply) = error_reply {
        return Ok(reply);
    }
    Err(last_error.unwrap_or_else(no_system_dns_servers))
}

async fn write_lp<W: AsyncWriteExt + Unpin>(w: &mut W, payload: &[u8]) -> io::Result<()> {
    let len =
        u16::try_from(payload.len()).map_err(|_| io::Error::other("dns message too large"))?;
    w.write_all(&len.to_be_bytes()).await?;
    w.write_all(payload).await?;
    w.flush().await
}

async fn read_lp<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<Vec<u8>, ClientError> {
    let mut len_buf = [0u8; 2];
    r.read_exact(&mut len_buf).await?;
    let len = u16::from_be_bytes(len_buf) as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await?;
    Ok(buf)
}

/// The HTTP/1.1 half of a DoH exchange — shared by the direct and
/// proxied paths, which differ only in how `stream` was dialed.
///
/// Sends a minimal `POST path` with `application/dns-message` (no
/// `Connection: close` — the session is poolable), restricted to
/// `Accept-Encoding: identity` so a coded body cannot poison the DNS
/// parse, then reads the response with full RFC 7230 §3.3 framing via
/// [`read_http_response`] and returns the DNS body plus the
/// pool-eligibility verdict.
/// Format `sni` as an HTTP `Host` / `:authority` value, bracketing bare IPv6
/// literals per RFC 9110 §7.2 (shared by DoH H1, H2, and H3).
#[cfg(any(feature = "encrypted", feature = "doh-h2", feature = "quic-dns"))]
pub(crate) fn authority_host(sni: &str) -> std::borrow::Cow<'_, str> {
    if sni.parse::<std::net::Ipv6Addr>().is_ok() {
        std::borrow::Cow::Owned(format!("[{sni}]"))
    } else {
        std::borrow::Cow::Borrowed(sni)
    }
}

#[cfg(feature = "encrypted")]
async fn doh_http_exchange<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send>(
    stream: &mut S,
    sni: &str,
    path: &str,
    wire: &[u8],
) -> Result<(Vec<u8>, bool), ClientError> {
    let host = authority_host(sni);
    let head = format!(
        "POST {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         User-Agent: meow-rs\r\n\
         Accept: application/dns-message\r\n\
         Accept-Encoding: identity\r\n\
         Content-Type: application/dns-message\r\n\
         Content-Length: {len}\r\n\
         \r\n",
        len = wire.len(),
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(wire).await?;
    stream.flush().await?;

    read_http_response(stream).await
}

/// An h2 failure as `Io`: GOAWAY, a reset stream or a dead connection is
/// what the reuse path's `{Io, deadline}` retry whitelist exists for.
#[cfg(feature = "doh-h2")]
fn doh_h2_error(err: &h2::Error) -> ClientError {
    ClientError::Io(io::Error::other(format!("doh h2: {err}")))
}

/// The `:scheme`/`:authority`/`:path` of a DoH request. `sni` is what
/// HTTP/1.1 sends as `Host`; an IPv6 literal needs brackets here.
#[cfg(feature = "doh-h2")]
fn doh_h2_uri(sni: &str, path: &str) -> String {
    let host = authority_host(sni);
    format!("https://{host}{path}")
}

/// Incremental reader for one HTTP/1.1 DoH response. Reads run just ahead
/// of the parser and stop at message boundaries, so a keep-alive peer is
/// never asked for bytes it will never send; every byte read counts
/// toward [`MAX_DOH_RESPONSE_BYTES`].
#[cfg(feature = "encrypted")]
struct HttpReader<'a, R> {
    stream: &'a mut R,
    buf: Vec<u8>,
    /// Parse cursor: `buf[..pos]` is consumed.
    pos: usize,
}

/// The fields of a final (non-`1xx`) DoH response head that decide body
/// framing and pool eligibility.
#[cfg(feature = "encrypted")]
struct DohHead {
    /// `HTTP/1.1` status line — keep-alive is the 1.1 default; anything
    /// older is treated as close-delimited regardless of headers.
    http11: bool,
    /// A `Connection:` header carrying the `close` token.
    connection_close: bool,
    /// `Some(final_coding_is_chunked)` when a `Transfer-Encoding` header
    /// is present — per RFC 7230 §3.3.1 a non-chunked final coding makes
    /// the body close-delimited.
    transfer_encoding: Option<bool>,
    content_length: Option<usize>,
}

/// The classification boundary for DoH exchange failures (review M3):
/// an EOF *anywhere* inside an in-flight response is `Io`
/// (`UnexpectedEof`), never `Protocol` — on a pooled conn a mid-read EOF
/// is indistinguishable from a dead socket, so the `{Io, deadline}`
/// retry whitelist must see it for the transparent redial to fire.
/// `Protocol` is reserved for malformed *content*: bytes that actually
/// arrived and violate RFC 7230.
#[cfg(feature = "encrypted")]
fn doh_eof(context: &'static str) -> ClientError {
    ClientError::Io(io::Error::new(io::ErrorKind::UnexpectedEof, context))
}

#[cfg(feature = "encrypted")]
impl<R> HttpReader<'_, R>
where
    R: tokio::io::AsyncRead + Unpin + Send,
{
    fn new(stream: &mut R) -> HttpReader<'_, R> {
        HttpReader {
            stream,
            buf: Vec::with_capacity(1024),
            pos: 0,
        }
    }

    fn unconsumed(&self) -> &[u8] {
        &self.buf[self.pos..]
    }

    fn consume(&mut self, n: usize) {
        self.pos += n;
    }

    /// Append one more read to the buffer. `Ok(false)` on EOF.
    async fn fill(&mut self) -> Result<bool, ClientError> {
        let mut chunk = [0u8; 4096];
        let n = self.stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(false);
        }
        self.buf.extend_from_slice(&chunk[..n]);
        if self.buf.len() > MAX_DOH_RESPONSE_BYTES {
            return Err(ClientError::Protocol("doh: response exceeds maximum size"));
        }
        Ok(true)
    }

    /// Buffer until `needle` appears in the unconsumed bytes and return
    /// its offset from the cursor. `Err(Io(UnexpectedEof))` on EOF first
    /// — [`doh_eof`] keeps truncation retryable on pooled conns.
    async fn fill_until(
        &mut self,
        needle: &[u8],
        eof_err: &'static str,
    ) -> Result<usize, ClientError> {
        // `unconsumed()` only grows inside this loop (`pos` is untouched
        // until the caller consumes), so a start offset already scanned
        // stays ruled out: resume just `needle.len() - 1` bytes back —
        // a match may straddle the previous fill's tail. Rescanning the
        // whole buffer after every fill would let a byte-dribbling peer
        // turn the parse into O(buf²) CPU burn inside the query
        // deadline (review I2).
        let mut scanned = 0usize;
        loop {
            let hay = self.unconsumed();
            if let Some(at) = find_subseq(hay.get(scanned..).unwrap_or_default(), needle) {
                return Ok(scanned + at);
            }
            scanned = hay.len().saturating_sub(needle.len().saturating_sub(1));
            if !self.fill().await? {
                return Err(doh_eof(eof_err));
            }
        }
    }

    /// Take exactly `len` body bytes, buffered remainder first. An EOF
    /// inside a `Content-Length` body is a truncated exchange — an `Io`
    /// failure so a pooled conn hit by it is retryable once.
    async fn read_len(&mut self, len: usize) -> Result<Vec<u8>, ClientError> {
        while self.unconsumed().len() < len {
            if !self.fill().await? {
                return Err(doh_eof("doh: EOF inside content-length body"));
            }
        }
        let body = self.unconsumed()[..len].to_vec();
        self.consume(len);
        Ok(body)
    }

    /// Read a close-delimited body: buffered remainder plus the rest of
    /// the stream via [`read_bounded_http_response`] (the historical EOF
    /// arm), the total bounded by [`MAX_DOH_RESPONSE_BYTES`].
    async fn read_to_eof(&mut self) -> Result<Vec<u8>, ClientError> {
        // Include already-read headers and body in the same budget before
        // awaiting any more input. An oversized response need not send EOF.
        let all = read_bounded_http_response(self.stream, std::mem::take(&mut self.buf)).await?;
        Ok(all[self.pos..].to_vec())
    }

    /// Read a `Transfer-Encoding: chunked` body (RFC 7230 §4.1): hex-size
    /// lines (extensions ignored), data + trailing CRLF, a zero chunk,
    /// then trailer fields to the terminating empty line.
    async fn read_chunked(&mut self) -> Result<Vec<u8>, ClientError> {
        let mut body = Vec::new();
        loop {
            let line_len = self
                .fill_until(b"\r\n", "doh: EOF inside chunked body")
                .await?;
            let line = std::str::from_utf8(&self.unconsumed()[..line_len])
                .map_err(|_| ClientError::Protocol("doh: bad chunk size"))?;
            // Chunk extensions (`;name=val`) are ignored per §4.1.1.
            let size_token = line.split(';').next().unwrap_or_default().trim();
            let size = usize::from_str_radix(size_token, 16)
                .map_err(|_| ClientError::Protocol("doh: bad chunk size"))?;
            // Bound the declaration before any arithmetic: a
            // `usize::MAX`-scale chunk size must be a plain `Protocol`
            // rejection — otherwise `body.len() + size` and `size + 2`
            // below wrap into a slice-index panic (review M1).
            if size > MAX_DOH_RESPONSE_BYTES {
                return Err(ClientError::Protocol("doh: response exceeds maximum size"));
            }
            self.consume(line_len + 2);
            if size == 0 {
                // Trailer section: header fields to the empty line.
                loop {
                    let tlen = self
                        .fill_until(b"\r\n", "doh: EOF inside chunked trailer")
                        .await?;
                    self.consume(tlen + 2);
                    if tlen == 0 {
                        return Ok(body);
                    }
                }
            }
            if body.len() + size > MAX_DOH_RESPONSE_BYTES {
                return Err(ClientError::Protocol("doh: response exceeds maximum size"));
            }
            while self.unconsumed().len() < size + 2 {
                if !self.fill().await? {
                    return Err(doh_eof("doh: EOF inside chunked body"));
                }
            }
            if &self.unconsumed()[size..size + 2] != b"\r\n" {
                return Err(ClientError::Protocol("doh: bad chunk terminator"));
            }
            body.extend_from_slice(&self.unconsumed()[..size]);
            self.consume(size + 2);
        }
    }
}

/// Read one HTTP/1.1 response off a DoH stream with full RFC 7230 §3.3
/// framing: interim `1xx` blocks are skipped, status must be `200`, and
/// the body is framed by `Transfer-Encoding: chunked`, `Content-Length`,
/// or connection close — in that precedence.
///
/// Returns the body plus the pool-eligibility verdict: `false` for a
/// `Connection: close` header, a non-`HTTP/1.1` status line, a
/// non-chunked final transfer coding, or a close-delimited body — those
/// responses are still correct answers, their conns are just not
/// reusable. Non-200 statuses and framing errors (unparseable chunk
/// sizes, missing terminators, the size cap) are [`ClientError::Protocol`]
/// and never reach the pool — while an EOF at any parser stage is `Io`
/// per [`doh_eof`], because on a pooled conn it is indistinguishable
/// from a dead socket and must reach the `{Io, deadline}` retry
/// whitelist (review M3).
#[cfg(feature = "encrypted")]
async fn read_http_response<R>(stream: &mut R) -> Result<(Vec<u8>, bool), ClientError>
where
    R: tokio::io::AsyncRead + Unpin + Send,
{
    let mut reader = HttpReader::new(stream);
    let head = loop {
        let head_len = reader
            .fill_until(b"\r\n\r\n", "doh: EOF inside response headers")
            .await?;
        let head_str = std::str::from_utf8(&reader.unconsumed()[..head_len])
            .map_err(|_| ClientError::Protocol("doh: bad headers"))?;
        let mut lines = head_str.lines();
        let status_line = lines
            .next()
            .ok_or(ClientError::Protocol("doh: empty response"))?;
        // "HTTP/1.1 200 OK" — version token, status code, reason phrase.
        let mut parts = status_line.split_whitespace();
        let version = parts.next().unwrap_or_default();
        let status: u16 = parts
            .next()
            .and_then(|code| code.parse().ok())
            .unwrap_or_default();
        if (100..200).contains(&status) && status != 101 {
            // Interim response (e.g. `100 Continue`) — consume this block
            // and read the final head that follows.
            reader.consume(head_len + 4);
            continue;
        }
        if status != 200 {
            return Err(ClientError::Protocol("doh: non-200 status"));
        }
        let mut head = DohHead {
            http11: version.eq_ignore_ascii_case("HTTP/1.1"),
            connection_close: false,
            transfer_encoding: None,
            content_length: None,
        };
        for line in lines {
            // Colon-less lines — including obs-fold continuations — are
            // skipped, so a `close` token folded onto a second line of
            // `Connection:` can be missed and the conn pooled anyway.
            // Tolerated deliberately: the desync stays bounded by the
            // checkout liveness probe + the next exchange's validation
            // (review I3).
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            if name.trim().eq_ignore_ascii_case("connection") {
                head.connection_close = head.connection_close
                    || value
                        .split(',')
                        .any(|token| token.trim().eq_ignore_ascii_case("close"));
            } else if name.trim().eq_ignore_ascii_case("transfer-encoding") {
                // The final coding of the (possibly multi-header) list
                // decides framing — earlier codings were already undone.
                head.transfer_encoding = Some(
                    value
                        .rsplit(',')
                        .next()
                        .is_some_and(|coding| coding.trim().eq_ignore_ascii_case("chunked")),
                );
            } else if name.trim().eq_ignore_ascii_case("content-encoding") {
                if !value.eq_ignore_ascii_case("identity") {
                    return Err(ClientError::Protocol("doh: unsupported content-encoding"));
                }
            } else if name.trim().eq_ignore_ascii_case("content-length") {
                // Duplicate CLs take the last value. RFC 7230 §3.3.3 #4
                // wants mismatched duplicates rejected — tolerated
                // deliberately, on the same bounded-desync reasoning as
                // the obs-fold skip above (review I3).
                head.content_length = Some(
                    value
                        .parse()
                        .map_err(|_| ClientError::Protocol("doh: bad content-length"))?,
                );
            }
        }
        reader.consume(head_len + 4);
        break head;
    };

    let reusable = head.http11 && !head.connection_close;
    match (head.transfer_encoding, head.content_length) {
        // Chunked is self-delimiting — the conn stays reusable.
        (Some(true), _) => Ok((reader.read_chunked().await?, reusable)),
        // A non-chunked final coding or no length at all: the body ends
        // at connection close — correct answer, unpoolable conn.
        (Some(false), _) | (None, None) => Ok((reader.read_to_eof().await?, false)),
        (None, Some(len)) => {
            if len > MAX_DOH_RESPONSE_BYTES {
                return Err(ClientError::Protocol("doh: response exceeds maximum size"));
            }
            Ok((reader.read_len(len).await?, reusable))
        }
    }
}

/// Free liveness probe before a pooled TLS conn is reused — costs no
/// wire bytes and consumes nothing on the healthy path:
///
/// - `SSL_pending > 0`: decrypted bytes sit buffered, but a drained
///   exchange leaves none — these are desync remnants. Dead.
/// - `poll_read` `Ready` with bytes: stray data, same desync. Dead (the
///   byte is consumed, but the conn is being discarded anyway).
/// - `poll_read` `Ready` with no bytes: close_notify/FIN or an error.
///   Dead.
/// - `poll_read` `Pending`: nothing arrived — TLS 1.3 session tickets
///   are consumed inside `SSL_read` and never surface as app data, so a
///   pending probe means a clean conn. Alive.
#[cfg(feature = "encrypted")]
async fn tls_conn_alive(stream: &mut TlsConn) -> bool {
    use std::task::Poll;
    use tokio::io::{AsyncRead, ReadBuf};

    if stream.ssl().pending() > 0 {
        return false;
    }
    let mut byte = [0u8; 1];
    std::future::poll_fn(|cx| {
        let mut rb = ReadBuf::new(&mut byte);
        // Ready(Ok) with bytes = stray desync data; with none =
        // close_notify/FIN; Ready(Err) = RST — all dead. (A byte may be
        // consumed, but the conn is being discarded regardless.) Only a
        // `Pending` poll means a clean, reusable conn.
        Poll::Ready(stream.as_mut().poll_read(cx, &mut rb).is_pending())
    })
    .await
}

/// Maximum DoH response size (HTTP/1.1 headers + DNS body), in bytes.
///
/// DNS wire messages are inherently capped at 65535 bytes — the 2-octet
/// length prefix used by DNS-over-TCP and DNS-over-TLS (`read_lp`) enforces
/// it structurally. DoH, however, frames the DNS message inside an HTTP
/// response, and every framing arm of [`read_http_response`] —
/// `Content-Length`, chunked, and close-delimited — applies this cap so a
/// misbehaving or hostile upstream cannot stream an arbitrarily large body
/// and drive unbounded heap growth (low-risk review item). Cap the total
/// response at the DNS message maximum plus generous room for HTTP/1.1
/// headers; a well-formed DoH answer always fits while an oversized response
/// is rejected.
#[cfg(feature = "encrypted")]
pub(crate) const MAX_DOH_RESPONSE_BYTES: usize = 65535 + 16 * 1024;

/// Read a stream to EOF, rejecting responses whose total size exceeds
/// [`MAX_DOH_RESPONSE_BYTES`]. This is the close-delimited body arm of
/// [`read_http_response`] (via [`HttpReader::read_to_eof`]) — split out so
/// the bounded read stays unit testable without standing up a TLS DoH
/// server.
#[cfg(feature = "encrypted")]
async fn read_bounded_http_response<R>(
    stream: &mut R,
    mut all: Vec<u8>,
) -> Result<Vec<u8>, ClientError>
where
    R: tokio::io::AsyncRead + Unpin + Send,
{
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        all.extend_from_slice(&chunk[..n]);
        if all.len() > MAX_DOH_RESPONSE_BYTES {
            return Err(ClientError::Protocol("doh: response exceeds maximum size"));
        }
    }
    Ok(all)
}

#[cfg(feature = "encrypted")]
fn find_subseq(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

/// Build the TLS layer for one DoT/DoH exchange.
///
/// Goes through `meow_transport::tls::TlsLayer`, so DNS uses the same
/// BoringSSL backend as every proxy handshake in the binary.  The backend
/// memoises its per-process TLS context keyed on
/// `(fingerprint, curves, alpn, skip_cert_verify)`, so this is a hash
/// lookup plus a refcount bump per query — negligible next to the fresh
/// TCP + TLS handshake each exchange performs.
///
/// `extra_roots` is empty in production; the test-only
/// [`DnsClient::with_tls_additional_roots`] hook fills it so in-process
/// upstreams can present self-signed chains.
#[cfg(feature = "encrypted")]
fn tls_layer(sni: &str, alpn: &[&str], extra_roots: &[Vec<u8>]) -> Result<TlsLayer, ClientError> {
    let config = TlsConfig {
        alpn: alpn.iter().map(|p| (*p).to_owned()).collect(),
        additional_roots: extra_roots.to_vec(),
        ..TlsConfig::new(sni)
    };
    TlsLayer::new(&config).map_err(|e| ClientError::Tls(format!("invalid SNI '{sni}': {e}")))
}
