use crate::resolver::{AddressLookupResult, HostsLookup, Resolver};
use crate::response_policy::ResponseAction;
use futures::FutureExt;
use hickory_proto::op::{Edns, Message, MessageType, ResponseCode};
use hickory_proto::rr::{Name, RData, Record, RecordType};
use std::net::{IpAddr, SocketAddr};
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Weak};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
#[cfg(test)]
use tokio::net::TcpStream;
use tokio::net::{TcpListener, UdpSocket};
use tracing::{debug, error, info, warn};

#[cfg(target_os = "linux")]
#[path = "udp_reply.rs"]
mod udp_reply;
#[cfg(not(target_os = "linux"))]
mod udp_reply {
    use std::{io, net::SocketAddr};
    use tokio::net::UdpSocket;
    pub(super) struct Reply(SocketAddr);

    pub(super) async fn recv(socket: &UdpSocket, buf: &mut [u8]) -> io::Result<(usize, Reply)> {
        socket
            .recv_from(buf)
            .await
            .map(|(n, peer)| (n, Reply(peer)))
    }

    impl Reply {
        pub(super) fn try_send(&self, socket: &UdpSocket, bytes: &[u8]) -> io::Result<usize> {
            socket.try_send_to(bytes, self.0)
        }

        pub(super) async fn send(&self, socket: &UdpSocket, bytes: &[u8]) -> io::Result<usize> {
            socket.send_to(bytes, self.0).await
        }
    }
}

/// TTL stamped on regular (non-fake-IP) A/AAAA answers built by this server.
const DEFAULT_ANSWER_TTL_SECS: u32 = 60;

/// Hard bound on concurrent upstream-bound query tasks (issue #515).
/// Queries decidable from local state (hosts, fake-IP, fresh cache) are
/// answered inline and never consume a permit; beyond this cap additional
/// upstream-bound queries are dropped and counted — UDP semantics, the
/// client retries. Tests use a small cap so saturation is exercised
/// deterministically.
#[cfg(not(test))]
pub const MAX_IN_FLIGHT: usize = 512;
#[cfg(test)]
pub const MAX_IN_FLIGHT: usize = 8;

/// Bound idle/partial-frame connections separately from active DNS work.
#[cfg(not(test))]
const MAX_TCP_CONNECTIONS: usize = 128;
#[cfg(test)]
const MAX_TCP_CONNECTIONS: usize = 4;
const TCP_EXCHANGE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Minimal EDNS0 OPT pseudo-record (11 bytes) appended to responses when the
/// query carried one in the additional section.  Windows DNS Client (used by
/// `Resolve-DnsName` and `curl`) sends EDNS0 queries and may reject or time
/// out on responses that strip the OPT record.
///
/// Layout: root name (1) + OPT type 41 (2) + UDP size 512 (2) + TTL 0 (4) +
/// RDLENGTH 0 (2).
const OPT_RECORD: &[u8] = &[
    0x00, // NAME: root
    0x00, 0x29, // TYPE: OPT (41)
    0x02, 0x00, // CLASS: UDP payload size 512
    0x00, 0x00, 0x00, 0x00, // TTL: ext-rcode=0, version=0, DO=0
    0x00, 0x00, // RDLENGTH: 0
];

/// One published resolver generation: the resolver itself plus whether
/// the `dns:` section that produced it is enabled (issue #974). A
/// `type: dns` outbound reads `enabled` to answer SERVFAIL on a disabled
/// generation — `parse_dns` still builds a stub resolver there, and
/// serving it would leak a real upstream dial. Availability rides in the
/// same write as the resolver so a commit swaps both atomically.
pub struct ResolverGen {
    pub resolver: Arc<Resolver>,
    pub enabled: bool,
}

/// Shared resolver slot behind `RwLock<ResolverGen>` so a config reload
/// can swap the generation every live server reads per query — no socket
/// rebind, no in-flight query disruption (issue #514).
pub type ResolverSlot = Arc<parking_lot::RwLock<ResolverGen>>;

/// Build a fresh slot holding `resolver` as an enabled generation. Every
/// component that should observe resolver hot-swaps (DNS servers, the
/// built-in DIRECT adapter, the TUN loopback DNS) must share the *same*
/// slot — pass clones of the returned `Arc`, not freshly wrapped copies
/// of the resolver.
pub fn new_resolver_slot(resolver: Arc<Resolver>) -> ResolverSlot {
    new_resolver_slot_state(resolver, true)
}

/// [`new_resolver_slot`] with an explicit `enabled` verdict — `parse_dns`
/// uses it to mark the stub generation it still builds when `dns:` is
/// absent or disabled, so a `type: dns` leaf answers SERVFAIL instead of
/// dialling the stub's fallback upstream (issue #974).
pub fn new_resolver_slot_state(resolver: Arc<Resolver>, enabled: bool) -> ResolverSlot {
    Arc::new(parking_lot::RwLock::new(ResolverGen { resolver, enabled }))
}

/// The indirection a `type: dns` leaf resolves its live [`ResolverSlot`]
/// through (issue #974): provider-sourced nodes are parsed before the
/// DNS build installs a slot, and the objects persist across config
/// rebuilds, so the adapter binds the cell the build populates rather
/// than a slot alive at parse time. `None` inside — no resolver
/// installed yet — means the leaf serves SERVFAIL, never a real upstream.
pub type DnsOutboundCell = Arc<parking_lot::RwLock<Option<ResolverSlot>>>;

/// A fresh, empty [`DnsOutboundCell`] — the config layer populates it
/// with the tunnel's slot once a DNS build exists.
pub fn new_dns_outbound_cell() -> DnsOutboundCell {
    Arc::new(parking_lot::RwLock::new(None))
}

/// Outcome of [`DnsServer::try_answer_local`] — the synchronous probe the
/// receive loop runs before dispatching a query (issue #515).
#[derive(Debug)]
pub enum LocalAnswer {
    /// Fully answered from local state — send it per [`LocalResponse`].
    Answer(LocalResponse),
    /// Malformed or otherwise unanswerable — drop silently, exactly what
    /// [`DnsServer::handle_query`]'s error path does, but without spending
    /// an in-flight permit or a task spawn on guaranteed-failure packets.
    Drop,
    /// Needs the upstream pipeline (or a full `handle_query` pass) —
    /// dispatch a bounded task.
    Upstream,
}

/// A locally-decided answer: wire-ready bytes plus the deferred
/// answer-hook work (`dns.nftset`) that must complete before they are
/// sent. The hook can block on a netlink ack, so the caller runs `hook`
/// off the receive loop — `response` goes out only after it completes;
/// unrelated answers do not queue behind it.
#[derive(Debug)]
pub struct LocalResponse {
    /// The response to put on the wire.
    pub response: Vec<u8>,
    /// Deferred hook work; `None` whenever no hook is installed.
    pub hook: Option<crate::answer_hook::PendingHook>,
}

impl LocalResponse {
    /// An answer with no hook work — the overwhelmingly common shape.
    fn plain(response: Vec<u8>) -> Self {
        Self {
            response,
            hook: None,
        }
    }
}

/// A synthesized response-rule answer: the wire response plus, when it
/// carries an address record, the `(ip, ttl)` it emitted —
/// `try_answer_local` hands that to the `dns.nftset` answer hook. Error
/// replies report no emitted address.
struct RuleAnswer {
    response: Vec<u8>,
    emitted: Option<(IpAddr, u32)>,
}

/// Simple DNS server that handles queries by forwarding to our resolver.
pub struct DnsServer {
    resolver: ResolverSlot,
    listen_addr: SocketAddr,
}

impl DnsServer {
    pub fn new(resolver: Arc<Resolver>, listen_addr: SocketAddr) -> Self {
        Self {
            resolver: new_resolver_slot(resolver),
            listen_addr,
        }
    }

    /// The slot the bound server reads per query. Store the returned `Arc`
    /// and write the rebuilt resolver into it on config reload (issue #514).
    pub fn resolver_slot(&self) -> ResolverSlot {
        Arc::clone(&self.resolver)
    }

    /// Bind the listen socket eagerly and return a [`BoundDnsServer`] ready to
    /// [`BoundDnsServer::run`]. Splitting bind from serve lets embedders treat
    /// a bind failure (EADDRINUSE, missing address, sandbox denial) as a hard
    /// startup error instead of discovering it as a silently dead resolver:
    /// with the old `run()`-binds-internally shape, a caller that spawned
    /// `run()` fire-and-forget had no way to distinguish "listening" from
    /// "bind failed, every query will be dropped".
    pub async fn bind(&self) -> std::io::Result<BoundDnsServer> {
        // Windows reserves excluded port ranges per protocol (Hyper-V/WINNAT):
        // a port one protocol's allocator hands out can sit inside the
        // other's exclusion, and when the two ranges partition the ephemeral
        // space every same-direction retry fails identically — so :0
        // attempts alternate which protocol picks the port. A configured
        // port keeps its single fail-fast attempt; a bind failure on the
        // picking protocol always surfaces (the OS never hands out a port
        // it excludes for that protocol).
        const BIND_ATTEMPTS: u32 = 8;
        let mut last_err = None;
        for attempt in 0..BIND_ATTEMPTS {
            let pair = if attempt % 2 == 0 {
                let socket = Arc::new(UdpSocket::bind(self.listen_addr).await?);
                TcpListener::bind(socket.local_addr()?)
                    .await
                    .map(|tcp| (socket, tcp))
            } else {
                let tcp = TcpListener::bind(self.listen_addr).await?;
                UdpSocket::bind(tcp.local_addr()?)
                    .await
                    .map(|udp| (Arc::new(udp), tcp))
            };
            match pair {
                Ok((socket, tcp)) => {
                    let bound = socket.local_addr()?;
                    info!("DNS server listening on {bound}");
                    return Ok(BoundDnsServer {
                        resolver: Arc::clone(&self.resolver),
                        socket,
                        tcp: Some(tcp),
                        dropped: Arc::new(std::sync::atomic::AtomicU64::new(0)),
                    });
                }
                Err(error) => {
                    if self.listen_addr.port() != 0 {
                        return Err(error);
                    }
                    last_err = Some(error);
                }
            }
        }
        Err(last_err.expect("bind loop ran at least once"))
    }

    /// Bind and serve in one call. Kept for callers that await `run()`
    /// directly and can observe its error; embedders that spawn the serve
    /// loop should use [`DnsServer::bind`] + [`BoundDnsServer::run`] so bind
    /// failures surface at startup.
    pub async fn run(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.bind().await?.run().await
    }

    /// Answer one UDP query, fitted to the client hop's advertised payload.
    /// TCP callers use `Self::handle_query_charged` through the stream
    /// serving path instead, where the 512-byte/EDNS datagram ceiling does
    /// not apply.
    pub async fn handle_query(
        data: &[u8],
        resolver: &Resolver,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        Self::handle_query_charged_udp(data, resolver, None).await
    }

    pub(crate) async fn handle_query_charged(
        data: &[u8],
        resolver: &Resolver,
        charge: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        Self::handle_query_inner(data, resolver, charge).await
    }

    /// [`Self::handle_query_charged`] plus UDP payload fitting. Kept
    /// separate from the TCP-facing charged entry point: the truncation
    /// decision is a datagram-transport property, not a property of the
    /// upstream answer itself.
    pub(crate) async fn handle_query_charged_udp(
        data: &[u8],
        resolver: &Resolver,
        charge: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        let response = Self::handle_query_inner(data, resolver, charge).await?;
        Ok(fit_udp_response_wire(data, response))
    }

    async fn handle_query_inner(
        data: &[u8],
        resolver: &Resolver,
        charge: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        // Minimal DNS parsing: extract the query name and type
        if data.len() < 12 {
            return Err("DNS packet too short".into());
        }

        let id = u16::from_be_bytes([data[0], data[1]]);
        let flags = u16::from_be_bytes([data[2], data[3]]);
        let qdcount = u16::from_be_bytes([data[4], data[5]]);
        let arcount = u16::from_be_bytes([data[10], data[11]]);

        // A packet with QR=1 is a response, not a query — drop it
        // silently like every resolver does on its query socket.
        // Replying at all would ping-pong forever between two forwarding
        // resolvers: each error reply is itself QR=1, and a spoofed
        // source could even point the loop back at this socket.
        if flags & 0x8000 != 0 {
            return Err("response packet received on the query socket".into());
        }
        // A forwarding resolver serves opcode QUERY only. Status, Update,
        // Notify and friends get NOTIMP rather than a lookup result echoed
        // under an opcode it doesn't answer.
        if flags & 0x7800 != 0 {
            return Ok(Self::build_notimp(id, flags, arcount > 0));
        }

        if qdcount == 0 {
            return Err("No questions in DNS query".into());
        }
        // The hand-rolled response builders answer exactly one question, and
        // multi-question queries are wire-legal but unsupported by essentially
        // every real resolver. Answer FORMERR instead of emitting a response
        // whose header counts don't match its body.
        if qdcount != 1 {
            return Ok(Self::build_formerr(id, flags, arcount > 0));
        }

        // Parse the question name
        let (domain, qtype, question_len) = Self::parse_question(&data[12..]).map_err(|e| {
            debug!(
                "DNS query parse_question failed: {e} | bytes: {}",
                hex_prefix(&data[12..], 64)
            );
            e
        })?;
        debug!(
            "DNS query: id={id:#06x} flags={flags:#06x} arcount={arcount} domain={domain} qtype={qtype}"
        );

        // Only class IN resolves through this pipeline — the forward query
        // hardcodes IN, so a CH/HS question would be answered from the IN
        // class while echoing the original one back: a mixed-class lie.
        // qclass is the last two bytes of the question section.
        let qclass = u16::from_be_bytes([data[12 + question_len - 2], data[12 + question_len - 1]]);
        if qclass != 1 {
            return Ok(Self::build_notimp(id, flags, arcount > 0));
        }

        // Non-address queries (TXT, MX, SRV, HTTPS, SOA, PTR, …) go through
        // the same nameserver pipeline as A/AAAA — an `exclusive` policy
        // match first, then domain-gate → policy → main → fallback — and
        // the upstream `Message` is relayed back on the wire with only
        // per-hop identity rewritten. We deliberately stop short of
        // fake-IP synthesis here: only address records ever get a
        // synthetic answer.
        if qtype != 1 && qtype != 28 {
            return Self::handle_generic_forward(
                id,
                data,
                flags,
                question_len,
                &domain,
                qtype,
                resolver,
            )
            .await;
        }

        // Take one hosts decision for the entire A/AAAA evaluation so a
        // concurrent system-hosts refresh cannot split response-rule
        // suppression from address selection.
        let hosts_entry = resolver.lookup_hosts_entry(&domain);
        if hosts_entry.is_none() {
            if let Some(answer) =
                Self::try_response_rule(data, question_len, &domain, qtype, resolver)
            {
                // A static-address answer feeds the nftset hook exactly like
                // the hosts arm below — run it inline. Normally unreachable
                // (`try_answer_local` answers matching rules first), but a
                // resolver-generation swap mid-dispatch or a future caller
                // skipping the probe must not skip the element add.
                if let Some((addr, ttl)) = answer.emitted {
                    if let Some(work) = crate::answer_hook::pending(
                        resolver,
                        &domain,
                        addr,
                        std::time::Duration::from_secs(u64::from(ttl)),
                    ) {
                        crate::answer_hook::run_blocking(work, charge.clone()).await;
                    }
                }
                return Ok(answer.response);
            }
        }

        // Check hosts entry first. If the domain is present in the hosts table
        // but has no IPs of the queried family, return NOERROR with zero answers
        // rather than NXDOMAIN — clients may retry on NXDOMAIN but not on an
        // empty-answer NOERROR response.
        if let Some(HostsLookup::Addresses(all_ips)) = hosts_entry {
            // When IPv6 is disabled, an AAAA query for a hosts entry that
            // *does* have a v6 address still returns that address — the
            // hosts file is an explicit user override that takes priority
            // over the global ipv6 toggle. Only fall through to the
            // empty-answer short-circuit below when the hosts table has no
            // matching entry at all.
            let ip = if qtype == 1 {
                all_ips.iter().find(|ip| ip.is_ipv4()).copied()
            } else {
                all_ips.iter().find(|ip| ip.is_ipv6()).copied()
            };
            drop(all_ips);
            return Ok(match ip {
                Some(addr) => {
                    // The answer hook runs on the blocking pool (it can
                    // wait on a netlink ack); awaiting it here keeps the
                    // ordering — the element is in before this answer is
                    // sent.
                    if let Some(work) = crate::answer_hook::pending(
                        resolver,
                        &domain,
                        addr,
                        std::time::Duration::from_secs(u64::from(DEFAULT_ANSWER_TTL_SECS)),
                    ) {
                        crate::answer_hook::run_blocking(work, charge.clone()).await;
                    }
                    Self::build_response(
                        id,
                        data,
                        flags,
                        question_len,
                        qtype,
                        addr,
                        DEFAULT_ANSWER_TTL_SECS,
                    )
                }
                None => Self::build_noerror_empty(id, data, flags, question_len),
            });
        }

        // AAAA short-circuit when IPv6 is disabled: return an empty NOERROR
        // so clients don't wait for an upstream response that would be
        // filtered anyway. This comes *after* the hosts check so a hosts
        // override for the disabled family is still honored.
        if qtype == 28 && !resolver.ipv6_enabled() {
            return Ok(Self::build_noerror_empty(id, data, flags, question_len));
        }

        // Resolve using our resolver (cache + upstream + fake-IP synthesis).
        // The resolver reports the TTL each answer should carry: the short
        // fake-IP TTL for synthesised addresses (clients must re-query after
        // pool eviction), and the upstream's real TTL — decayed by time spent
        // in cache — for everything else, so redir-host / normal-mode clients
        // expire their own caches on the upstream's schedule instead of a
        // synthetic constant.
        let lookup = if qtype == 1 {
            resolver
                .lookup_ipv4_result_with_hosts(&domain, hosts_entry)
                .await
        } else {
            resolver
                .lookup_ipv6_result_with_hosts(&domain, hosts_entry)
                .await
        };

        Ok(match lookup {
            AddressLookupResult::Answer(addr, ttl) => {
                if let Some(work) = crate::answer_hook::pending(resolver, &domain, addr, ttl) {
                    crate::answer_hook::run_blocking(work, charge.clone()).await;
                }
                // Sub-second remainders round up to 1 — a 0-TTL answer means
                // "never cache", which is stricter than the entry deserves.
                let ttl_secs = ttl.as_secs().clamp(1, u64::from(u32::MAX)) as u32;
                Self::build_response(id, data, flags, question_len, qtype, addr, ttl_secs)
            }
            AddressLookupResult::NoData => Self::build_noerror_empty(id, data, flags, question_len),
            AddressLookupResult::NxDomain => Self::build_nxdomain(id, data, flags, question_len),
            AddressLookupResult::UpstreamError(message) => {
                // The hot address path normally never hickory-decodes the
                // inbound packet. Relaying needs the question and EDNS for
                // per-hop rewriting; this cold error path can afford that
                // decode. If it fails, keep the pre-existing local SERVFAIL
                // rather than guessing at the client's question echo.
                match Self::parse_request(data, question_len) {
                    Ok(req) => {
                        Self::relay_upstream_response(message.as_ref().clone(), &req, resolver)
                            .to_vec()
                            .unwrap_or_else(|_| Self::build_servfail(id, data, flags, question_len))
                    }
                    // Validation responses (FORMERR/BADVERS) are already
                    // wire-ready and must not be replaced by the upstream
                    // error being relayed.
                    Err(response) => response,
                }
            }
            AddressLookupResult::Failed => Self::build_servfail(id, data, flags, question_len),
        })
    }

    /// Answer a query entirely from local resolver state — hosts entries,
    /// fake-IP synthesis, IPv6-disabled AAAA suppression, and fresh cache
    /// hits — without spending an in-flight permit or a task spawn. The
    /// serve loop calls this before dispatching so a warm-cache query never
    /// queues behind a slow upstream (issue #515).
    ///
    /// Mirrors the decidable prefix of [`Self::handle_query`] step for step:
    /// non-query packets (QR=1) classify as [`LocalAnswer::Drop`] — a
    /// response packet gets wire silence on both paths — non-QUERY opcodes,
    /// non-IN classes and multi-question queries get the same header-only
    /// error answers inline, `qdcount == 0` and malformed packets classify
    /// as [`LocalAnswer::Drop`] so garbage under flood never spends a
    /// permit, and the hosts trie is checked BEFORE the IPv6-disable
    /// short-circuit (a hosts entry is an explicit user override that
    /// outranks the global toggle — including for AAAA).
    ///
    /// `pub` for the TUN dns-hijack path (`meow-listener`), which answers
    /// locally-decidable queries inline instead of spending a task spawn.
    pub fn try_answer_local(data: &[u8], resolver: &Resolver) -> LocalAnswer {
        if data.len() < 12 {
            return LocalAnswer::Drop; // handle_query errs — silently dropped
        }
        let id = u16::from_be_bytes([data[0], data[1]]);
        let flags = u16::from_be_bytes([data[2], data[3]]);
        let qdcount = u16::from_be_bytes([data[4], data[5]]);
        let arcount = u16::from_be_bytes([data[10], data[11]]);
        // Same rules as handle_query: a response packet is dropped
        // silently (answering it would ping-pong between resolvers),
        // and only opcode QUERY is served.
        if flags & 0x8000 != 0 {
            return LocalAnswer::Drop;
        }
        if flags & 0x7800 != 0 {
            return LocalAnswer::Answer(LocalResponse::plain(Self::build_notimp(
                id,
                flags,
                arcount > 0,
            )));
        }
        if qdcount == 0 {
            return LocalAnswer::Drop; // handle_query errs — silently dropped
        }
        // Same rule as handle_query: multi-question queries get FORMERR.
        if qdcount != 1 {
            return LocalAnswer::Answer(LocalResponse::plain(Self::build_formerr(
                id,
                flags,
                arcount > 0,
            )));
        }
        let Ok((domain, qtype, question_len)) = Self::parse_question(&data[12..]) else {
            // Parity with handle_query's per-error debug log — the inline
            // path would otherwise swallow malformed questions silently.
            debug!("DNS query: malformed question section — dropped");
            return LocalAnswer::Drop;
        };
        // Same rule as handle_query: only class IN is served.
        let qclass = u16::from_be_bytes([data[12 + question_len - 2], data[12 + question_len - 1]]);
        if qclass != 1 {
            return LocalAnswer::Answer(LocalResponse::plain(Self::build_notimp(
                id,
                flags,
                arcount > 0,
            )));
        }
        if qtype != 1 && qtype != 28 {
            // Response rules are checked BEFORE escalating generic queries: a
            // REFUSED/NODATA/static-address verdict on a generic qtype (TXT,
            // MX, …) is fully locally answerable, so it must never draw an
            // upstream permit or queue behind a saturated in-flight pool — the
            // same ordering `handle_generic_forward` keeps before forwarding
            // (issue #974 review).
            if let Some(answer) =
                Self::try_response_rule(data, question_len, &domain, qtype, resolver)
            {
                return LocalAnswer::Answer(LocalResponse {
                    response: answer.response,
                    hook: answer.emitted.and_then(|(addr, ttl)| {
                        crate::answer_hook::pending(
                            resolver,
                            &domain,
                            addr,
                            std::time::Duration::from_secs(u64::from(ttl)),
                        )
                    }),
                });
            }
            // Generic queries escalate to the task path — the remaining
            // gates there (record-count FORMERR, hickory-parse FORMERR,
            // BADVERS) may not even reach upstream, and they are not
            // evaluated on this probe path.
            return LocalAnswer::Upstream;
        }

        // Take one hosts decision for the entire A/AAAA local evaluation so a
        // concurrent system-hosts refresh cannot split response-rule
        // suppression from address selection.
        let hosts_entry = resolver.lookup_hosts_entry(&domain);
        if hosts_entry.is_none() {
            if let Some(answer) =
                Self::try_response_rule(data, question_len, &domain, qtype, resolver)
            {
                return LocalAnswer::Answer(LocalResponse {
                    response: answer.response,
                    // A static-address answer emits an IP the client will
                    // connect to — `dns.nftset` must see it exactly like a
                    // hosts answer. NODATA/REFUSED and error answers emit no
                    // address; `pending` drops fake-IP answers by design.
                    hook: answer.emitted.and_then(|(addr, ttl)| {
                        crate::answer_hook::pending(
                            resolver,
                            &domain,
                            addr,
                            std::time::Duration::from_secs(u64::from(ttl)),
                        )
                    }),
                });
            }
        }

        let outcome = {
            // Mirror handle_query's ordering exactly: check the hosts entry
            // BEFORE the IPv6-disable short-circuit — an AAAA query for a
            // hosts entry with a v6 address must still be answered under
            // `ipv6: false`. (The resolver-internal `lookup_ipv6_local`
            // suppresses v6 first, which is correct for name resolution but
            // not on the wire.)
            if let Some(HostsLookup::Addresses(all_ips)) = hosts_entry {
                let ip = if qtype == 1 {
                    all_ips.iter().find(|ip| ip.is_ipv4()).copied()
                } else {
                    all_ips.iter().find(|ip| ip.is_ipv6()).copied()
                };
                LocalAnswer::Answer(match ip {
                    // The hook's `(domain, addr, ttl)` is captured for the
                    // caller to run off the loop — the response bytes are
                    // built here as usual.
                    Some(addr) => LocalResponse {
                        response: Self::build_response(
                            id,
                            data,
                            flags,
                            question_len,
                            qtype,
                            addr,
                            DEFAULT_ANSWER_TTL_SECS,
                        ),
                        hook: crate::answer_hook::pending(
                            resolver,
                            &domain,
                            addr,
                            std::time::Duration::from_secs(u64::from(DEFAULT_ANSWER_TTL_SECS)),
                        ),
                    },
                    None => LocalResponse::plain(Self::build_noerror_empty(
                        id,
                        data,
                        flags,
                        question_len,
                    )),
                })
            } else if qtype == 28 && !resolver.ipv6_enabled() {
                LocalAnswer::Answer(LocalResponse::plain(Self::build_noerror_empty(
                    id,
                    data,
                    flags,
                    question_len,
                )))
            } else {
                // lookup_*_local_with_hosts covers the remaining local
                // decisions: hosts alias → upstream, fake-IP synthesis, and
                // fresh per-family cache hits.
                let local = if qtype == 1 {
                    resolver.lookup_ipv4_local_with_hosts(&domain, hosts_entry)
                } else {
                    resolver.lookup_ipv6_local_with_hosts(&domain, hosts_entry)
                };
                match local {
                    crate::resolver::LocalLookup::Decided(lookup) => {
                        LocalAnswer::Answer(match lookup {
                            AddressLookupResult::Answer(addr, ttl) => {
                                let ttl_secs = ttl.as_secs().clamp(1, u64::from(u32::MAX)) as u32;
                                LocalResponse {
                                    response: Self::build_response(
                                        id,
                                        data,
                                        flags,
                                        question_len,
                                        qtype,
                                        addr,
                                        ttl_secs,
                                    ),
                                    hook: crate::answer_hook::pending(resolver, &domain, addr, ttl),
                                }
                            }
                            AddressLookupResult::NoData => LocalResponse::plain(
                                Self::build_noerror_empty(id, data, flags, question_len),
                            ),
                            AddressLookupResult::NxDomain => LocalResponse::plain(
                                Self::build_nxdomain(id, data, flags, question_len),
                            ),
                            // Local probes never yield either failure shape
                            // today (they produce `Upstream` instead); kept
                            // so a future `Decided` variant can't silently
                            // change wire semantics.
                            AddressLookupResult::UpstreamError(_) | AddressLookupResult::Failed => {
                                LocalResponse::plain(Self::build_servfail(
                                    id,
                                    data,
                                    flags,
                                    question_len,
                                ))
                            }
                        })
                    }
                    crate::resolver::LocalLookup::Upstream(_) => LocalAnswer::Upstream,
                }
            }
        };
        // Observability parity with handle_query's per-query debug log —
        // the inline path would otherwise drop the most common query class.
        if let LocalAnswer::Answer(_) = &outcome {
            debug!("DNS query: id={id:#06x} domain={domain} qtype={qtype} answered locally");
        }
        outcome
    }

    /// Forward a non-A/AAAA query through the resolver pipeline and relay the
    /// upstream response verbatim — answer, authority and additional sections
    /// all travel intact so negative-cache SOAs, MX/SRV glue and upstream
    /// flag semantics (AA, and AD for clients that asked) survive the hop
    /// (issue #632). The rewrites are per-hop identity (transaction id,
    /// opcode, question echo, RD/CD echo, EDNS), plus `recursion_available`
    /// forced on, the RFC 6840 AD gate, hop-level TSIG/SIG stripping and
    /// fake-IP SVC hint stripping. Impossible declared record counts are
    /// FORMERR-ed before the hickory decode can reserve memory for them,
    /// requests hickory rejects get FORMERR, EDNS versions newer than 0
    /// get BADVERS, and an upstream extended rcode the client cannot
    /// express (no EDNS) becomes SERVFAIL. Without
    /// an upstream response, return SERVFAIL — clients may negative-cache
    /// NXDOMAIN against the bare name, which would poison subsequent
    /// A/AAAA lookups.
    async fn handle_generic_forward(
        id: u16,
        query: &[u8],
        flags: u16,
        question_len: usize,
        domain: &str,
        qtype: u16,
        resolver: &Resolver,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        let record_type = RecordType::from(qtype);
        debug!("DNS forward (generic): {} type={:?}", domain, record_type);
        // Sole caller guarantees this — `question_len` comes from a
        // successful `parse_question` over `query[12..]`.
        debug_assert!(12 + question_len <= query.len());

        let req = match Self::parse_request(query, question_len) {
            Ok(req) => req,
            Err(response) => return Ok(response),
        };
        if let Some(action) = resolver.match_response_rule(domain, qtype) {
            if let Some(answer) =
                Self::build_rule_response(&req, flags, domain, qtype, action, resolver)
            {
                return Ok(answer.response);
            }
        }

        // The name sent upstream is the wire-faithful `Name` hickory decoded
        // from the client's question — a label containing a literal '.'
        // byte or non-UTF-8 bytes would be re-split or mangled if the
        // lossy text form in `domain` were re-parsed instead. `domain`
        // still feeds the text-keyed gates (`domain_gated`/`policy.lookup`)
        // inside `forward_generic`, matching the A/AAAA arm.
        let Some(query_name) = req.queries.first().map(|q| q.name.clone()) else {
            return Ok(Self::build_formerr(id, flags, req.edns.is_some()));
        };
        let lookup = resolver
            .forward_generic(domain, &query_name, record_type)
            .await;

        let resp = match lookup {
            Some(l) => Self::relay_upstream_response(l, &req, resolver),
            None => {
                let mut resp = Message::new(id, MessageType::Response, req.metadata.op_code);
                resp.metadata.recursion_desired = req.metadata.recursion_desired;
                resp.metadata.checking_disabled = req.metadata.checking_disabled;
                resp.metadata.recursion_available = true;
                resp.metadata.response_code = ResponseCode::ServFail;
                resp.add_queries(req.queries.iter().cloned());
                resp.edns = req.edns.as_ref().map(Self::response_edns);
                resp
            }
        };

        Ok(resp
            .to_vec()
            .unwrap_or_else(|_| Self::build_servfail(id, query, flags, question_len)))
    }

    /// Rewrite a validated upstream response for relay to this server's
    /// client. The answer/authority/additional sections are upstream-owned
    /// and pass through, while transaction identity, request bits, hop
    /// signatures and EDNS are local to this hop.
    fn relay_upstream_response(
        mut response: Message,
        req: &Message,
        resolver: &Resolver,
    ) -> Message {
        response.metadata.id = req.metadata.id;
        // `validate_response` already guarantees this — pinned anyway since
        // the field drives what we emit.
        response.metadata.message_type = MessageType::Response;
        // RFC 1035: the opcode is copied from the request into the response
        // — `validate_response` guarantees the upstream's is Query, so echo
        // the client's to keep exotic opcodes consistent with the A/AAAA
        // builders.
        response.metadata.op_code = req.metadata.op_code;
        // RD and CD are request bits — the response must echo the client's
        // values, not whatever our own forward query sent.
        response.metadata.recursion_desired = req.metadata.recursion_desired;
        response.metadata.checking_disabled = req.metadata.checking_disabled;
        // This server does recursion for the client regardless of what the
        // upstream asserted about itself.
        response.metadata.recursion_available = true;
        // AD asserts "the data authenticated"; RFC 6840 §5.8 only lets it
        // reach a client that asked for DNSSEC processing (AD or DO bit).
        // Our upstream query never carries DO, so the upstream's bit is an
        // unverifiable assertion besides.
        response.metadata.authentic_data &=
            req.metadata.authentic_data || req.edns.as_ref().is_some_and(|e| e.flags().dnssec_ok);
        response.queries = req.queries.clone();
        // Hop signatures cannot verify client-side. TSIG/SIG(0) records
        // arrive inside `additionals` — hickory's `signature` slot only
        // fills under its `__dnssec` feature — so strip them there too; a
        // relayed TSIG would also illegally precede our synthesized OPT.
        response.signature = None;
        response
            .additionals
            .retain(|r| !matches!(r.record_type(), RecordType::TSIG | RecordType::SIG));
        // Drop ipv4hint/ipv6hint from HTTPS/SVCB records whose owner is a
        // faked name, so an HTTP/3 client cannot read a real origin IP out
        // of the hint and bypass the fake-IP routing the tunnel depends on.
        // The gate follows the RECORD's owner, not the qname: a faked CNAME
        // target leaks the same way, and unrelated glue keeps its hints.
        // The ipv6 hint additionally drops whenever the client cannot use
        // IPv6 anyway.
        let strip_ipv6_hint = !resolver.ipv6_enabled();
        for rec in response
            .answers
            .iter_mut()
            .chain(&mut response.authorities)
            .chain(&mut response.additionals)
        {
            // `strip_svc_ip_hints` rebuilds unconditionally — gate on rdata
            // so ordinary records pass through untouched (this runs for
            // every relayed response whenever ipv6 is off, which is the
            // default).
            if !matches!(&rec.data, RData::HTTPS(_) | RData::SVCB(_)) {
                continue;
            }
            let strip_v4_hint = resolver.fake_ip_active_for(&record_owner_text(&rec.name));
            let strip_v6_hint = strip_v4_hint || strip_ipv6_hint;
            if strip_v6_hint {
                *rec = strip_svc_ip_hints(rec, strip_v4_hint, strip_v6_hint);
            }
        }

        // EDNS is strictly per-hop: the upstream's OPT describes our hop to
        // it, not ours to the client. Replace it with a minimal response
        // OPT, and only when the inbound query carried one (RFC 6891
        // §6.1.1). Upstream options (EDE, COOKIE, …) are hop-bound and
        // dropped; extended-rcode high bits still reach the client —
        // `to_vec` writes `response_code.high()` into this OPT.
        response.edns = req.edns.as_ref().map(Self::response_edns);

        // Without a response OPT the extended rcode's high bits cannot be
        // expressed and the surviving low nibble lies — BADVERS(16)
        // masquerades as NOERROR, BADCOOKIE(23) as YXRRSet. Answer SERVFAIL
        // instead of an rcode the client cannot interpret.
        if response.edns.is_none() && response.metadata.response_code.high() != 0 {
            response.metadata.response_code = ResponseCode::ServFail;
        }
        response
    }

    /// Decode once before a rule can synthesize a reply. Both address serve
    /// arms share the generic path's bounds, FORMERR and BADVERS checks.
    fn parse_request(query: &[u8], question_len: usize) -> Result<Message, Vec<u8>> {
        let id = u16::from_be_bytes([query[0], query[1]]);
        let flags = u16::from_be_bytes([query[2], query[3]]);
        let arcount = u16::from_be_bytes([query[10], query[11]]);
        if !declared_records_fit(query, Some(question_len)) {
            return Err(Self::build_formerr(id, flags, arcount > 0));
        }

        // Parse the inbound query before spending an upstream round-trip:
        // the question echo, RD/CD request bits and EDNS presence all come
        // from it. A query hickory rejects where `parse_question` succeeded
        // (duplicate OPT, OPT outside the additional section, malformed
        // trailing records — RFC 6891 §6.1.1) is malformed input and gets
        // FORMERR, never a forwarded lookup.
        let Ok(req) = Message::from_vec(query) else {
            // The request's EDNS presence is undecodable here — fall back
            // to the raw ARCOUNT heuristic the preamble uses.
            return Err(Self::build_formerr(id, flags, arcount > 0));
        };

        // Defense in depth: the preamble already drops QR=1, so this arm
        // is unreachable — kept so the private function cannot silently
        // forward a response packet if it ever gains another caller.
        // Replying to a response at all would risk the resolver
        // ping-pong the preamble's silent drop exists to prevent; the
        // assert makes a future caller who skipped that gate loud.
        if req.metadata.message_type != MessageType::Query {
            debug_assert!(false, "response packet reached parse_request");
            return Err(Self::build_formerr(id, flags, arcount > 0));
        }

        // RFC 6891 §6.1.3: an EDNS version newer than implemented (0) gets
        // BADVERS — the extended rcode rides in a version-0 response OPT.
        if req.edns.as_ref().is_some_and(|e| e.version() > 0) {
            let resp = Self::response_message(&req, ResponseCode::BADVERS);
            return Err(resp
                .to_vec()
                .unwrap_or_else(|_| Self::build_servfail(id, query, flags, question_len)));
        }

        Ok(req)
    }

    fn response_message(req: &Message, code: ResponseCode) -> Message {
        let mut response =
            Message::new(req.metadata.id, MessageType::Response, req.metadata.op_code);
        response.metadata.recursion_desired = req.metadata.recursion_desired;
        response.metadata.checking_disabled = req.metadata.checking_disabled;
        response.metadata.recursion_available = true;
        response.metadata.response_code = code;
        response.add_queries(req.queries.iter().cloned());
        response.edns = req.edns.as_ref().map(Self::response_edns);
        response
    }

    /// Probe `dns.response-rules` once the caller has already handled hosts
    /// suppression for A/AAAA (or for non-address qtypes where hosts never
    /// applies). A `forward` verdict and no-match leave without decoding the
    /// wire bytes; [`Self::parse_request`] only runs when a rule will
    /// synthesize the reply.
    fn try_response_rule(
        data: &[u8],
        question_len: usize,
        domain: &str,
        qtype: u16,
        resolver: &Resolver,
    ) -> Option<RuleAnswer> {
        if !resolver.has_response_rules() {
            return None;
        }
        let action = resolver.match_response_rule(domain, qtype)?;
        if action == ResponseAction::Forward {
            return None;
        }
        let req = match Self::parse_request(data, question_len) {
            // A matching rule over a malformed packet is still an error
            // answer, never an upstream forward.
            Ok(req) => req,
            Err(response) => {
                return Some(RuleAnswer {
                    response,
                    emitted: None,
                })
            }
        };
        let flags = u16::from_be_bytes([data[2], data[3]]);
        Self::build_rule_response(&req, flags, domain, qtype, action, resolver)
    }

    /// Synthesize the rule's reply — the wire bytes plus, when the answer
    /// section actually carries an address record, the `(ip, ttl)` it
    /// emitted (for the `dns.nftset` answer hook; `answer_hook::pending`
    /// drops fake-IP addresses by design). A family-mismatched `address`
    /// action answers NODATA and reports nothing. `action` comes from the
    /// caller's `match_response_rule` scan so a matching query pays one rule
    /// walk, not two.
    fn build_rule_response(
        req: &Message,
        flags: u16,
        domain: &str,
        qtype: u16,
        action: ResponseAction,
        resolver: &Resolver,
    ) -> Option<RuleAnswer> {
        let mut response = Self::response_message(req, ResponseCode::NoError);
        let address = match action {
            ResponseAction::Forward => return None,
            ResponseAction::FakeIp if !matches!(qtype, 1 | 28) => return None,
            ResponseAction::FakeIp => resolver.response_fake_ip(domain, qtype).map(|ip| {
                (
                    ip,
                    resolver
                        .fake_ip_ttl()
                        .as_secs()
                        .clamp(1, u64::from(u32::MAX)) as u32,
                )
            }),
            ResponseAction::Address { address, ttl } => Some((address, ttl)),
            ResponseAction::NoData => None,
            ResponseAction::Refused => {
                response.metadata.response_code = ResponseCode::Refused;
                None
            }
        };
        let mut emitted = None;
        if let Some((address, ttl)) = address {
            let rdata = match (address, qtype) {
                (IpAddr::V4(ip), 1) => Some(RData::A(ip.into())),
                (IpAddr::V6(ip), 28) => Some(RData::AAAA(ip.into())),
                _ => None,
            };
            if let Some(rdata) = rdata {
                // `qdcount == 1` + a successful decode guarantees a
                // question — `.first()` mirrors `handle_generic_forward`
                // so a hypothetical empty parse degrades to NODATA, not
                // a panic through the probe path's bare call.
                if let Some(query) = req.queries.first() {
                    response.add_answer(Record::from_rdata(query.name.clone(), ttl, rdata));
                    emitted = Some((address, ttl));
                }
            }
        }
        Some(RuleAnswer {
            response: response.to_vec().unwrap_or_else(|_| {
                Self::build_header_error(req.metadata.id, flags, 2, req.edns.is_some())
            }),
            emitted,
        })
    }

    /// Minimal per-hop response OPT synthesized from the client's request
    /// EDNS: version 0, the 2020 DNS-flag-day payload, echoing only DO.
    fn response_edns(req_edns: &Edns) -> Edns {
        let mut edns = Edns::new();
        edns.set_dnssec_ok(req_edns.flags().dnssec_ok);
        edns.set_max_payload(1232);
        edns
    }

    fn parse_question(
        data: &[u8],
    ) -> Result<(String, u16, usize), Box<dyn std::error::Error + Send + Sync>> {
        // First pass: validate label framing and find the QNAME wire length,
        // so the domain buffer below is allocated exactly once.
        let mut pos = 0;
        loop {
            if pos >= data.len() {
                return Err("DNS question truncated".into());
            }
            let len = data[pos] as usize;
            if len == 0 {
                pos += 1;
                break;
            }
            // A leading QNAME can never legally carry a compression pointer
            // or an extended label — both take the top two bits of the
            // length byte — and treating them as literal label lengths lets
            // this parser see a different name than hickory does on the
            // same packet.
            if len & 0xC0 != 0 {
                return Err("DNS question label uses pointer/extended encoding".into());
            }
            if pos + 1 + len > data.len() {
                return Err("DNS label truncated".into());
            }
            pos += 1 + len;
        }

        // Second pass: append labels separated by '.' into one pre-sized
        // String. `from_utf8_lossy` only allocates on invalid UTF-8, so the
        // lossy semantics are preserved without per-label Strings.
        let mut domain = String::with_capacity(pos.saturating_sub(2));
        let mut lpos = 0;
        loop {
            let len = data[lpos] as usize;
            if len == 0 {
                break;
            }
            if !domain.is_empty() {
                domain.push('.');
            }
            domain.push_str(&String::from_utf8_lossy(&data[lpos + 1..lpos + 1 + len]));
            lpos += 1 + len;
        }

        if pos + 4 > data.len() {
            return Err("DNS question type/class truncated".into());
        }
        let qtype = u16::from_be_bytes([data[pos], data[pos + 1]]);
        pos += 4; // skip type and class

        Ok((domain, qtype, pos))
    }

    /// Copy the single question (validated by `parse_question`, which
    /// returned its wire length) from `query` into `buf`. `handle_query`
    /// rejects `qdcount != 1` with FORMERR before any builder runs, so the
    /// hardcoded `QDCOUNT=1` in the response headers always matches the body.
    fn copy_question(buf: &mut Vec<u8>, query: &[u8], question_len: usize) {
        let end = (12 + question_len).min(query.len());
        buf.extend_from_slice(&query[12..end]);
    }

    /// Echo the query flags into response header bytes, preserving the
    /// OPCODE, RD, and CD bits while setting QR=1 and RA=1.
    fn response_flags(query_flags: u16) -> [u8; 2] {
        let hi = (query_flags >> 8) as u8;
        let lo = query_flags as u8;
        // Byte 0: QR=1 | OPCODE(echo) | AA=0 | TC=0 | RD(echo)
        let byte0: u8 = 0x80 | (hi & 0x79); // 0x79 = bits 6,5,4,3 (OPCODE) + bit 0 (RD)
                                            // Byte 1: RA=1 | Z=0 | AD=0 | CD(echo) | RCODE=0
        let byte1: u8 = 0x80 | (lo & 0x10); // 0x10 = bit 4 (CD)
        [byte0, byte1]
    }

    /// Append the EDNS0 OPT record when the query had one (ARCOUNT > 0),
    /// bumping the `arcount` field in the previously-written header.
    fn append_opt_record(buf: &mut Vec<u8>, header_pos: usize) {
        // Patch ARCOUNT at header_pos+10..12 from 0 to 1.
        let len = buf.len();
        buf[header_pos + 10] = 0x00;
        buf[header_pos + 11] = 0x01;
        buf.extend_from_slice(OPT_RECORD);
        debug_assert_eq!(buf.len(), len + OPT_RECORD.len());
    }

    fn build_response(
        id: u16,
        query: &[u8],
        flags: u16,
        question_len: usize,
        qtype: u16,
        addr: std::net::IpAddr,
        ttl_secs: u32,
    ) -> Vec<u8> {
        let arcount = u16::from_be_bytes([query[10], query[11]]);
        let mut response = Vec::with_capacity(512);

        let header_pos = response.len();

        // Header
        response.extend_from_slice(&id.to_be_bytes()); // ID
        response.extend_from_slice(&Self::response_flags(flags));
        response.extend_from_slice(&[0x00, 0x01]); // QDCOUNT = 1
        response.extend_from_slice(&[0x00, 0x01]); // ANCOUNT = 1
        response.extend_from_slice(&[0x00, 0x00]); // NSCOUNT = 0
        response.extend_from_slice(&[0x00, 0x00]); // ARCOUNT = 0 (patched below)

        // Copy the question
        Self::copy_question(&mut response, query, question_len);

        // Answer: pointer to name in question
        response.extend_from_slice(&[0xc0, 0x0c]); // Name pointer to offset 12
        response.extend_from_slice(&qtype.to_be_bytes()); // TYPE
        response.extend_from_slice(&[0x00, 0x01]); // CLASS IN
        response.extend_from_slice(&ttl_secs.to_be_bytes()); // TTL

        match addr {
            std::net::IpAddr::V4(v4) => {
                response.extend_from_slice(&4u16.to_be_bytes()); // RDLENGTH
                response.extend_from_slice(&v4.octets());
            }
            std::net::IpAddr::V6(v6) => {
                response.extend_from_slice(&16u16.to_be_bytes()); // RDLENGTH
                response.extend_from_slice(&v6.octets());
            }
        }

        if arcount > 0 {
            Self::append_opt_record(&mut response, header_pos);
        }

        response
    }

    fn build_nxdomain(id: u16, query: &[u8], flags: u16, question_len: usize) -> Vec<u8> {
        let arcount = u16::from_be_bytes([query[10], query[11]]);
        let mut response = Vec::with_capacity(512);

        let header_pos = response.len();

        // Header: NXDOMAIN (rcode=3), QR=1, RD=echo, RA=1
        let [byte0, byte1] = Self::response_flags(flags);
        let byte1_rcode = (byte1 & 0xF0) | 0x03; // NXDOMAIN

        response.extend_from_slice(&id.to_be_bytes());
        response.extend_from_slice(&[byte0, byte1_rcode]);
        response.extend_from_slice(&[0x00, 0x01]); // QDCOUNT = 1
        response.extend_from_slice(&[0x00, 0x00]); // ANCOUNT = 0
        response.extend_from_slice(&[0x00, 0x00]); // NSCOUNT = 0
        response.extend_from_slice(&[0x00, 0x00]); // ARCOUNT = 0 (patched below)

        // Copy the question
        Self::copy_question(&mut response, query, question_len);

        if arcount > 0 {
            Self::append_opt_record(&mut response, header_pos);
        }

        response
    }

    /// Header-only error response (no question echo — clients match on ID).
    /// `request_edns` carries a minimal response OPT when the request had
    /// one (RFC 6891 §6.1.1 — error responses are not exempt, and Windows
    /// stubs reject OPT-less answers).
    fn build_header_error(id: u16, flags: u16, rcode: u8, request_edns: bool) -> Vec<u8> {
        let [byte0, byte1] = Self::response_flags(flags);
        let byte1_rcode = (byte1 & 0xF0) | (rcode & 0x0F);

        let mut response = Vec::with_capacity(12 + OPT_RECORD.len());
        response.extend_from_slice(&id.to_be_bytes());
        response.extend_from_slice(&[byte0, byte1_rcode]);
        response.extend_from_slice(&[0x00; 8]); // QD/AN/NS/AR = 0
        if request_edns {
            Self::append_opt_record(&mut response, 0);
        }
        response
    }

    /// Header-only FORMERR (rcode=1) for queries this server cannot answer
    /// coherently — `qdcount > 1`, impossible record counts, a packet the
    /// full hickory parse rejects, or a parsed query with zero questions.
    fn build_formerr(id: u16, flags: u16, request_edns: bool) -> Vec<u8> {
        Self::build_header_error(id, flags, 1, request_edns)
    }

    /// Header-only NOTIMP (rcode=4): the question asks for something a
    /// forwarding resolver does not serve — a non-IN class or a non-QUERY
    /// opcode.
    fn build_notimp(id: u16, flags: u16, request_edns: bool) -> Vec<u8> {
        Self::build_header_error(id, flags, 4, request_edns)
    }

    #[cfg(test)]
    fn question_len_for_test(query: &[u8]) -> usize {
        Self::parse_question(&query[12..])
            .expect("valid test query")
            .2
    }

    #[cfg(test)]
    pub(crate) fn build_response_for_test(
        id: u16,
        query: &[u8],
        qtype: u16,
        addr: std::net::IpAddr,
        ttl_secs: u32,
    ) -> Vec<u8> {
        Self::build_response(
            id,
            query,
            0x0100,
            Self::question_len_for_test(query),
            qtype,
            addr,
            ttl_secs,
        )
    }

    #[cfg(test)]
    pub(crate) fn build_nxdomain_for_test(id: u16, query: &[u8]) -> Vec<u8> {
        Self::build_nxdomain(id, query, 0x0100, Self::question_len_for_test(query))
    }

    #[cfg(test)]
    pub(crate) fn build_noerror_empty_for_test(id: u16, query: &[u8]) -> Vec<u8> {
        Self::build_noerror_empty(id, query, 0x0100, Self::question_len_for_test(query))
    }

    #[cfg(test)]
    pub(crate) fn parse_question_for_test(
        data: &[u8],
    ) -> Result<(String, u16, usize), Box<dyn std::error::Error + Send + Sync>> {
        Self::parse_question(data)
    }

    /// NOERROR with zero answers: hosts entry matched but no IPs of the queried
    /// address family. Clients must not retry on an empty-answer NOERROR.
    fn build_noerror_empty(id: u16, query: &[u8], flags: u16, question_len: usize) -> Vec<u8> {
        let arcount = u16::from_be_bytes([query[10], query[11]]);
        let mut response = Vec::with_capacity(512);

        let header_pos = response.len();

        // Header: NOERROR (rcode=0), QR=1, RD=echo, RA=1
        let flag_bytes = Self::response_flags(flags);

        response.extend_from_slice(&id.to_be_bytes());
        response.extend_from_slice(&flag_bytes);
        response.extend_from_slice(&[0x00, 0x01]); // QDCOUNT = 1
        response.extend_from_slice(&[0x00, 0x00]); // ANCOUNT = 0
        response.extend_from_slice(&[0x00, 0x00]); // NSCOUNT = 0
        response.extend_from_slice(&[0x00, 0x00]); // ARCOUNT = 0 (patched below)

        // Copy the question
        Self::copy_question(&mut response, query, question_len);

        if arcount > 0 {
            Self::append_opt_record(&mut response, header_pos);
        }

        response
    }

    fn build_servfail(id: u16, query: &[u8], flags: u16, question_len: usize) -> Vec<u8> {
        let mut response = Self::build_noerror_empty(id, query, flags, question_len);
        response[3] = (response[3] & 0xF0) | 0x02;
        response
    }
}

/// A [`DnsServer`] whose listen socket is already bound. Produced by
/// [`DnsServer::bind`]; consumed by [`Self::run`].
pub struct BoundDnsServer {
    resolver: ResolverSlot,
    socket: Arc<UdpSocket>,
    tcp: Option<TcpListener>,
    /// Queries dropped because `MAX_IN_FLIGHT` upstream-bound tasks were
    /// already running. Exposed for stats/observability (issue #515).
    dropped: Arc<std::sync::atomic::AtomicU64>,
}

impl BoundDnsServer {
    /// Wrap an externally bound socket so embedders reuse this hardened serve
    /// loop (locally-decidable answers inline, upstream-bound queries under a
    /// bounded in-flight semaphore, counted drops) instead of hand-rolling
    /// their own — e.g. the TUN loopback DNS servers
    /// on Windows, which must bind `127.0.0.1:53`/`[::1]:53` *before* the OS
    /// resolver is repointed at them.
    /// The resolver is captured as a fixed `Arc` — it does NOT track a later
    /// `Tunnel::set_resolver` generation swap. Callers that must follow
    /// runtime DNS reloads should use [`BoundDnsServer::from_slot`] instead
    /// (issue #514).
    pub fn from_socket(socket: UdpSocket, resolver: Arc<Resolver>) -> Self {
        Self {
            resolver: new_resolver_slot(resolver),
            socket: Arc::new(socket),
            tcp: None,
            dropped: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }

    /// Variant taking a shared slot directly, for callers that hot-swap the
    /// resolver across generations (issue #514).
    pub fn from_slot(socket: UdpSocket, resolver: ResolverSlot) -> Self {
        Self {
            resolver,
            socket: Arc::new(socket),
            tcp: None,
            dropped: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }

    /// Queries dropped at admission since this server started — for want of
    /// an in-flight slot, a truncated datagram, or a full local-answer send buffer (issue #515 — a
    /// drop was previously invisible). A query lost mid-task (e.g. a panic)
    /// is not counted here.
    pub fn dropped_queries(&self) -> u64 {
        self.dropped.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Shared handle to the drop counter. [`Self::run`] consumes the
    /// server, so embedders that want live observability must clone this
    /// `Arc` beforehand.
    pub fn dropped_counter(&self) -> Arc<std::sync::atomic::AtomicU64> {
        Arc::clone(&self.dropped)
    }

    /// The slot the serve loop reads per query.
    pub fn resolver_slot(&self) -> ResolverSlot {
        Arc::clone(&self.resolver)
    }

    /// Local address of the bound listen socket (useful with a port-0 bind).
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Weak handle to the UDP listen socket for teardown observation: the
    /// serve loop is its sole strong owner, so `upgrade` failing proves
    /// the port was released. An in-flight reply can hold an upgraded ref
    /// briefly past the serve task's death — a same-address rebind must
    /// wait this probe out, not just the task's join.
    pub fn socket_weak(&self) -> Weak<UdpSocket> {
        Arc::downgrade(&self.socket)
    }

    /// Serve queries until the future is dropped.
    ///
    /// Dispatch model (issue #515): queries the resolver can fully decide
    /// without an upstream round-trip — hosts, fake-IP, fresh cache,
    /// IPv6-disabled AAAA — are answered inline on the receive loop, so a
    /// cache hit never queues behind a slow upstream. Everything else gets
    /// one task per query, bounded by `MAX_IN_FLIGHT` permits; on
    /// exhaustion the query is dropped and counted (UDP semantics: the
    /// client retries). This replaces the 4-worker serial pool whose fixed
    /// concurrency let four slow upstreams stall the whole server.
    ///
    /// Ownership contract: the serve loop holds the ONLY strong `Arc` to the
    /// listen socket — query tasks hold `Weak` refs and upgrade per reply.
    /// When an embedder aborts the task running this future, the socket
    /// drops with the future's frame and the port is released immediately,
    /// even while a task is still parked inside `handle_query` awaiting an
    /// upstream (previously worker-held strong clones kept the port bound
    /// for up to the ~5 s query timeout after an abort, so an immediate
    /// stop→start rebind of a fixed port hit EADDRINUSE).
    pub async fn run(mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let in_flight = Arc::new(tokio::sync::Semaphore::new(MAX_IN_FLIGHT));
        if let Some(tcp) = self.tcp.take() {
            let resolver = Arc::clone(&self.resolver);
            tokio::select! {
                result = self.run_udp(Arc::clone(&in_flight)) => result,
                result = run_tcp_listener(tcp, resolver, in_flight) => result,
            }
        } else {
            self.run_udp(in_flight).await
        }
    }

    async fn run_udp(
        self,
        in_flight: Arc<tokio::sync::Semaphore>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let BoundDnsServer {
            resolver,
            socket,
            dropped,
            tcp: _,
        } = self;

        let mut buf = vec![0u8; 4096];
        // A persistent recv failure must not spin the loop or flood the log;
        // a transient one must not be delayed meaningfully.
        #[cfg(target_os = "linux")]
        udp_reply::enable(&socket)?;
        let mut recv_backoff = meow_common::ErrorBackoff::new();
        loop {
            let (len, reply) = match udp_reply::recv(&socket, &mut buf).await {
                Ok(v) => {
                    recv_backoff.succeeded();
                    v
                }
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                    // recvmsg consumed one unusable datagram. A later
                    // query can still succeed immediately.
                    recv_backoff.succeeded();
                    dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    continue;
                }
                Err(e) => {
                    // Loud only when the backoff engaged — per-packet
                    // async-ICMP errors stay at debug!.
                    if recv_backoff.failed(&e).await {
                        error!("DNS recv error: {}", e);
                    } else {
                        debug!("DNS recv error: {}", e);
                    }
                    continue;
                }
            };

            // Fast path: answer entirely from local state (hosts, fake-IP,
            // fresh cache) without spending an in-flight permit. The read
            // guard is scoped to the probe so no lock is held across .await.
            let local = {
                let resolver_guard = resolver.read();
                DnsServer::try_answer_local(&buf[..len], &resolver_guard.resolver)
            };
            match local {
                LocalAnswer::Answer(LocalResponse { response, hook }) => {
                    match hook {
                        // `dns.nftset` ordering: the element must be in
                        // before this answer reaches the client. The add
                        // blocks on netlink, so it runs on the blocking
                        // pool with the send chained after it — unrelated
                        // answers don't queue behind it.
                        Some(work) => {
                            // Weak, like the query tasks: the loop stays
                            // the sole strong owner so an abort still
                            // releases the port. A dead socket means no
                            // listener is left to answer anyway.
                            let sock = Arc::downgrade(&socket);
                            let dropped = Arc::clone(&dropped);
                            tokio::task::spawn_blocking(move || {
                                work.run();
                                if let Some(sock) = sock.upgrade() {
                                    send_local_answer(&sock, &response, &reply, &dropped);
                                }
                            });
                        }
                        None => send_local_answer(&socket, &response, &reply, &dropped),
                    }
                    continue;
                }
                // Malformed/unanswerable — exactly what the task's
                // handle_query error path does, minus the task.
                LocalAnswer::Drop => continue,
                LocalAnswer::Upstream => {}
            }

            // Acquire the permit BEFORE copying the payload: under
            // saturation a dropped query must not pay the alloc either.
            let Ok(permit) = Arc::clone(&in_flight).try_acquire_owned() else {
                let n = dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                // Power-of-two warn cadence: first drop is loud, sustained
                // saturation stays bounded in the log.
                if n.is_power_of_two() {
                    warn!(
                        "DNS server saturated: {n} queries dropped ({MAX_IN_FLIGHT} in-flight cap)"
                    );
                }
                continue;
            };

            let data = buf[..len].to_vec();
            let resolver_slot = Arc::clone(&resolver);
            let sock: Weak<UdpSocket> = Arc::downgrade(&socket);
            tokio::spawn(async move {
                let charge = Arc::new(permit);
                // Snapshot the current resolver generation per query —
                // a `PUT /configs` DNS reload swaps the slot (issue #514).
                // The read guard must drop before `.await`: it is !Send.
                let resolver = Arc::clone(&resolver_slot.read().resolver);
                // Panic guard: a panicked task would drop the query, so keep
                // the panic scoped to this one request and log it loudly.
                let outcome = AssertUnwindSafe(DnsServer::handle_query_charged_udp(
                    &data,
                    &resolver,
                    Some(charge),
                ))
                .catch_unwind()
                .await;
                match outcome {
                    Ok(Ok(response)) => {
                        // Upgrade per reply; hold the strong ref only across
                        // the send so the serve loop stays the socket owner.
                        let Some(sock) = sock.upgrade() else {
                            // Server dropped — exit so the port stays free.
                            return;
                        };
                        if let Err(e) = reply.send(&sock, &response).await {
                            warn!("DNS send error: {}", e);
                        }
                    }
                    Ok(Err(e)) => {
                        debug!("DNS query handling error: {}", e);
                    }
                    Err(_) => {
                        error!("DNS query task survived a panic");
                    }
                }
            });
        }
    }
}

// This task set owns every accepted stream: dropping the listener future
// cancels idle clients, partial frames and in-flight queries together.
async fn run_tcp_listener(
    listener: TcpListener,
    resolver: ResolverSlot,
    budget: Arc<tokio::sync::Semaphore>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut clients = tokio::task::JoinSet::new();
    let mut backoff = meow_common::ErrorBackoff::new();
    loop {
        tokio::select! {
            completed = clients.join_next(), if !clients.is_empty() => {
                if let Some(Err(error)) = completed {
                    warn!("DNS TCP client task failed: {error}");
                }
            }
            accepted = listener.accept(), if clients.len() < MAX_TCP_CONNECTIONS => {
                match accepted {
                    Ok((stream, _)) => {
                        backoff.succeeded();
                        let resolver = Arc::clone(&resolver);
                        let budget = Arc::clone(&budget);
                        clients.spawn(async move {
                            if let Err(error) = serve_tcp_stream(stream, resolver, budget).await {
                                debug!("DNS TCP exchange failed: {error}");
                            }
                        });
                    }
                    Err(error) => {
                        if backoff.failed(&error).await {
                            error!("DNS TCP accept failed: {error}");
                        } else {
                            debug!("DNS TCP accept failed: {error}");
                        }
                    }
                }
            }
        }
    }
}

/// Serve length-prefixed DNS queries on a caller-owned byte stream (for
/// example a userspace TUN TCP connection). The caller bounds concurrent
/// connections and cancels this future when its connection/session ends.
///
/// Each exchange has a 30-second deadline and at most one 65535-byte query.
/// Share `budget` across streams to bound upstream queries; locally answerable
/// queries bypass it. Resolver reloads take effect between complete queries.
/// Dropping this future drops the stream and pending asynchronous query work;
/// an already-running blocking response hook retains its own permit until done.
pub async fn serve_tcp_stream<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    resolver: ResolverSlot,
    budget: Arc<tokio::sync::Semaphore>,
) -> std::io::Result<()> {
    loop {
        let exchange = async {
            // Distinguish orderly EOF between queries from truncated frames.
            let Some(query) = read_dns_frame(&mut stream, usize::from(u16::MAX)).await? else {
                // Queue FIN after the response; dropping lwIP without shutdown
                // aborts unsent and unacknowledged data. This shares the deadline.
                stream.shutdown().await?;
                return Ok(false);
            };
            let current = Arc::clone(&resolver.read().resolver);
            let Some(response) = answer_wire(&query, &current, &budget).await? else {
                return Ok(false);
            };
            write_dns_frame(&mut stream, &response).await?;
            Ok(true)
        };
        match tokio::time::timeout(TCP_EXCHANGE_TIMEOUT, exchange).await {
            Ok(Ok(true)) => {}
            Ok(Ok(false)) => return Ok(()),
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "DNS TCP exchange",
                ))
            }
        }
    }
}

/// The request-size ceiling a `type: dns` outbound enforces per frame
/// (issue #974): 16 KiB — well above the 512-byte classic UDP message and
/// every EDNS payload, while a larger frame cannot be a legitimate stub
/// query. The standalone listener keeps the wire-imposed 65535 bound.
const OUTBOUND_TCP_FRAME_MAX: usize = 16 * 1024;

/// What a `type: dns` leaf's per-query resolver snapshot resolves to
/// (issue #974).
enum OutboundView {
    /// Serve through the current generation's resolver.
    Resolver(Arc<Resolver>),
    /// No slot installed yet, or the published generation's `dns:` section
    /// is disabled — answer SERVFAIL, never an OS/public fallback.
    Disabled,
}

/// Snapshot the [`DnsOutboundCell`]'s view for one query. Both locks are
/// released before the returned `Arc` is awaited on: the cell guard drops
/// once the slot is cloned, and the slot guard ends with the read.
fn outbound_resolver_view(cell: &DnsOutboundCell) -> OutboundView {
    let slot = cell.read().clone();
    slot.and_then(|slot| {
        let gen = slot.read();
        gen.enabled
            .then(|| OutboundView::Resolver(Arc::clone(&gen.resolver)))
    })
    .unwrap_or(OutboundView::Disabled)
}

/// Serve DNS-over-TCP on a `type: dns` outbound's caller-owned in-process
/// stream (issue #974). Same wire contract as [`serve_tcp_stream`] —
/// 2-byte big-endian length prefix, exactly one message per frame,
/// requests and replies both framed — with the outbound's own limits:
///
/// - frames cap at 16 KiB (`OUTBOUND_TCP_FRAME_MAX`); a short prefix,
///   short body, undecodable message or oversize frame closes the stream
///   without a fabricated answer;
/// - no per-exchange deadline — the caller (the tunnel) owns connection
///   lifetime;
/// - the resolver comes from the shared [`DnsOutboundCell`], so a config
///   reload reaches live conns; a disabled or unbound generation answers
///   SERVFAIL rather than any upstream fallback.
///
/// `budget` is shared across every conn the adapter hands out, bounding
/// in-flight upstream queries without per-query task spawning.
pub async fn serve_dns_outbound_stream<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    cell: DnsOutboundCell,
    budget: Arc<tokio::sync::Semaphore>,
) -> std::io::Result<()> {
    loop {
        let Some(query) = read_dns_frame(&mut stream, OUTBOUND_TCP_FRAME_MAX).await? else {
            // Orderly EOF between frames: shut down the in-process half so
            // the client side sees FIN instead of a dropped writer.
            stream.shutdown().await?;
            return Ok(());
        };
        // Full-wire validation BEFORE any answer path: the local fast path
        // only parses the question section, so a frame whose header claims
        // records that are absent (e.g. ARCOUNT=1 with no additional) would
        // otherwise earn a NOERROR/SERVFAIL reply to a malformed message.
        // Check `declared_records_fit` first so spoofed header counts cannot
        // trigger huge `Vec::with_capacity` pre-allocations in hickory.
        if !declared_records_fit(&query, None) || Message::from_vec(&query).is_err() {
            stream.shutdown().await?;
            return Ok(());
        }
        let response = match outbound_resolver_view(&cell) {
            OutboundView::Resolver(current) => {
                match answer_wire(&query, &current, &budget).await? {
                    Some(response) => response,
                    None => return Ok(()),
                }
            }
            OutboundView::Disabled => match disabled_answer(&query) {
                Some(response) => response,
                None => return Ok(()),
            },
        };
        write_dns_frame(&mut stream, &response).await?;
    }
}

/// Read one length-prefixed DNS frame from `stream`. `Ok(None)` is an
/// orderly EOF before the first prefix byte — the caller closes cleanly;
/// anything shorter than a header or longer than `max_len` is a protocol
/// error that ends the stream without an answer.
async fn read_dns_frame<S: AsyncRead + Unpin>(
    stream: &mut S,
    max_len: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut prefix = [0; 2];
    if stream.read(&mut prefix[..1]).await? == 0 {
        return Ok(None);
    }
    stream.read_exact(&mut prefix[1..]).await?;
    let length = usize::from(u16::from_be_bytes(prefix));
    if length < 12 || length > max_len {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "DNS TCP query length",
        ));
    }
    let mut query = vec![0; length];
    stream.read_exact(&mut query).await?;
    Ok(Some(query))
}

/// Write `response` as one length-prefixed DNS frame.
async fn write_dns_frame<S: AsyncWrite + Unpin>(
    stream: &mut S,
    response: &[u8],
) -> std::io::Result<()> {
    let length = u16::try_from(response.len()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "DNS TCP response length")
    })?;
    // One contiguous write avoids a tiny prefix segment waiting on
    // delayed ACKs before Nagle allows the response body through.
    let mut framed = Vec::with_capacity(response.len() + 2);
    framed.extend_from_slice(&length.to_be_bytes());
    framed.extend_from_slice(response);
    stream.write_all(&framed).await?;
    stream.flush().await
}

/// Resolve one already-framed DNS query against `resolver`: the local
/// fast path first (hosts, fake-IP, fresh cache — uncharged, hook work
/// included), then the bounded upstream pipeline. `Ok(None)` means no
/// answer is owed — non-query traffic is a protocol event the caller
/// ends the exchange on, exactly like the listener.
async fn answer_wire(
    query: &[u8],
    resolver: &Resolver,
    budget: &Arc<tokio::sync::Semaphore>,
) -> std::io::Result<Option<Vec<u8>>> {
    match DnsServer::try_answer_local(query, resolver) {
        LocalAnswer::Answer(LocalResponse { response, hook }) => {
            if let Some(work) = hook {
                // Mirror the UDP path: locally answerable queries bypass
                // the upstream budget entirely — a saturated in-flight
                // pool must not delay an answer that needs no upstream,
                // so the hook runs uncharged.
                tokio::task::spawn_blocking(move || work.run())
                    .await
                    .map_err(std::io::Error::other)?;
            }
            Ok(Some(response))
        }
        LocalAnswer::Drop => Ok(None),
        LocalAnswer::Upstream => {
            let charge = Arc::new(
                Arc::clone(budget)
                    .acquire_owned()
                    .await
                    .map_err(std::io::Error::other)?,
            );
            DnsServer::handle_query_charged(query, resolver, Some(charge))
                .await
                .map(Some)
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "DNS TCP query"))
        }
    }
}

/// A SERVFAIL answer for a `type: dns` leaf whose resolver view is
/// disabled or unbound (issue #974): the kernel answers failure in-band
/// and never falls back to an OS/public resolver. Mirrors the error
/// taxonomy `handle_query` produces for header-level defects — a
/// response packet (QR=1) or truncated frame earns silence, a
/// non-QUERY opcode NOTIMP, multi-question FORMERR — so `None` means
/// "no answer owed", the same verdict the serve loop gives a drop.
fn disabled_answer(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 12 {
        return None;
    }
    let id = u16::from_be_bytes([data[0], data[1]]);
    let flags = u16::from_be_bytes([data[2], data[3]]);
    let qdcount = u16::from_be_bytes([data[4], data[5]]);
    let arcount = u16::from_be_bytes([data[10], data[11]]);
    if flags & 0x8000 != 0 {
        return None;
    }
    if flags & 0x7800 != 0 {
        return Some(DnsServer::build_notimp(id, flags, arcount > 0));
    }
    if qdcount == 0 {
        return None;
    }
    if qdcount != 1 {
        return Some(DnsServer::build_formerr(id, flags, arcount > 0));
    }
    let (_, _, question_len) = DnsServer::parse_question(&data[12..]).ok()?;
    Some(DnsServer::build_servfail(id, data, flags, question_len))
}

/// Reject packets whose header declares more questions/resource records than
/// can physically fit in `wire`, preventing `hickory-proto`'s `Vec::with_capacity`
/// from pre-allocating megabytes on a 12-byte spoofed frame.
fn declared_records_fit(wire: &[u8], question_len: Option<usize>) -> bool {
    if wire.len() < 12 {
        return false;
    }
    let qdcount = u16::from_be_bytes([wire[4], wire[5]]) as usize;
    let declared_records = u16::from_be_bytes([wire[6], wire[7]]) as usize
        + u16::from_be_bytes([wire[8], wire[9]]) as usize
        + u16::from_be_bytes([wire[10], wire[11]]) as usize;
    let min_question_bytes = question_len.unwrap_or(qdcount * 5);
    let Some(remaining) = wire.len().checked_sub(12 + min_question_bytes) else {
        return false;
    };
    declared_records.saturating_mul(11) <= remaining
}

/// Reply ceiling a `type: dns` leaf honours per datagram (issue #974):
/// RFC 6891's advertised-payload cap. A query without OPT gets the
/// classic 512-byte bound, exactly like a real UDP resolver.
const MAX_OUTBOUND_UDP_REPLY: usize = 2048;

/// Answer one raw DNS datagram for a `type: dns` leaf (issue #974) — the
/// UDP counterpart of [`serve_dns_outbound_stream`]'s exchange. The
/// reply is fit to the client's EDNS-advertised payload (512 without
/// OPT, capped at `MAX_OUTBOUND_UDP_REPLY`) by dropping whole records
/// back-to-front and setting TC — what a stub resolver expects a real
/// UDP server to do. `None` is a silent drop (undecodable wire,
/// saturated budget), matching `handle_query`'s error verdicts and the
/// listener's UDP semantics: the client retries.
///
/// `budget` is *try*-acquired — a saturated pool drops rather than
/// queues a datagram. Resolver state comes from the shared
/// [`DnsOutboundCell`] per datagram, so a config reload's new generation
/// reaches live conns and a disabled generation answers SERVFAIL.
pub async fn answer_outbound_datagram(
    wire: &[u8],
    cell: &DnsOutboundCell,
    budget: &Arc<tokio::sync::Semaphore>,
) -> Option<Vec<u8>> {
    // Full-wire validation BEFORE any answer path: check header record counts
    // first so a 12-byte spoofed datagram cannot induce multi-MB allocations
    // inside hickory's `Message::from_vec`.
    if !declared_records_fit(wire, None) {
        return None;
    }
    let Ok(query) = Message::from_vec(wire) else {
        return None;
    };
    let response = match outbound_resolver_view(cell) {
        OutboundView::Disabled => disabled_answer(wire)?,
        OutboundView::Resolver(resolver) => match DnsServer::try_answer_local(wire, &resolver) {
            LocalAnswer::Answer(LocalResponse { response, hook }) => {
                if let Some(work) = hook {
                    // Same ordering the listener keeps: a deferred hook
                    // (nftset adds, fake-IP bookkeeping) runs on the
                    // blocking pool and completes before the reply goes
                    // out — locally answerable queries never draw a
                    // permit.
                    tokio::task::spawn_blocking(move || work.run()).await.ok()?;
                }
                response
            }
            LocalAnswer::Drop => return None,
            LocalAnswer::Upstream => {
                let charge = Arc::new(Arc::clone(budget).try_acquire_owned().ok()?);
                DnsServer::handle_query_charged(wire, &resolver, Some(charge))
                    .await
                    .ok()?
            }
        },
    };
    Some(fit_udp_response(&query, response))
}

/// Bound `response` to the payload the query's OPT record advertised
/// (no OPT → the classic 512 floor), at most `MAX_OUTBOUND_UDP_REPLY`.
/// Responses at or under the 512-byte classic UDP floor bypass query
/// decoding and cloning altogether; undecodable requests pass through
/// unchanged because the serving path's ordinary parse gates own that verdict.
fn fit_udp_response_wire(query_wire: &[u8], response: Vec<u8>) -> Vec<u8> {
    if response.len() <= 512 {
        return response;
    }
    match Message::from_vec(query_wire) {
        Ok(query) => fit_udp_response(&query, response),
        Err(_) => response,
    }
}

/// Drop whole additional/authority/answer records and set TC — the
/// truncation a stub retries over TCP on. A response that cannot be
/// re-decoded passes through unfit rather than being silently mauled.
fn fit_udp_response(query: &Message, response: Vec<u8>) -> Vec<u8> {
    // `Message::max_payload` reads the OPT's advertised size, defaulting
    // to (and flooring at) the classic 512 without one.
    let bound = usize::from(query.max_payload()).min(MAX_OUTBOUND_UDP_REPLY);
    if response.len() <= bound {
        return response;
    }
    let Ok(mut msg) = Message::from_vec(&response) else {
        return response;
    };
    let answer_total = msg.answers.len();
    let authority_total = msg.authorities.len();
    let additional_total = msg.additionals.len();
    if answer_total + authority_total + additional_total == 0 {
        return msg.to_vec().unwrap_or(response);
    }
    msg.metadata.truncation = true;

    // Records are removed only from the tail of a section, and DNS name
    // compression never refers forwards. Truncating a suffix therefore
    // cannot make the retained prefix encode larger, so the number of
    // records that fit is monotone and can be binary-searched. The old
    // pop-and-reencode loop turned a large upstream error relay into
    // hundreds of increasingly large serializations; this does at most a
    // few logarithmic trials per section and re-encodes once at the end.
    let encoded_len = |answers: usize, authorities: usize, additionals: usize| {
        let mut trial = msg.clone();
        trial.answers.truncate(answers);
        trial.authorities.truncate(authorities);
        trial.additionals.truncate(additionals);
        trial.to_vec().ok().map(|bytes| bytes.len())
    };
    let max_fitting = |total: usize, fits: &mut dyn FnMut(usize) -> bool| -> Option<usize> {
        if !fits(0) {
            return None;
        }
        let mut lo = 0usize;
        let mut hi = total;
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        Some(lo)
    };

    // The legacy pop loop always removed the final record of a non-empty
    // section before its first size check in that section. Batch each
    // section the same way: entering it already costs one record, then the
    // fitting suffix is binary-searched. Only when even zero records there
    // overshoot the bound does fitting move to the next section.
    let mut answer_keep = answer_total;
    let mut authority_keep = authority_total;
    let mut additional_keep = additional_total;
    let mut fitted = false;

    if additional_total > 0 {
        match max_fitting(additional_total - 1, &mut |keep| {
            encoded_len(answer_keep, authority_keep, keep).is_some_and(|len| len <= bound)
        }) {
            Some(keep) => {
                additional_keep = keep;
                fitted = true;
            }
            None => additional_keep = 0,
        }
    }
    if !fitted && authority_total > 0 {
        match max_fitting(authority_total - 1, &mut |keep| {
            encoded_len(answer_keep, keep, 0).is_some_and(|len| len <= bound)
        }) {
            Some(keep) => {
                authority_keep = keep;
                fitted = true;
            }
            None => authority_keep = 0,
        }
    }
    if !fitted && answer_total > 0 {
        answer_keep = max_fitting(answer_total - 1, &mut |keep| {
            encoded_len(keep, 0, 0).is_some_and(|len| len <= bound)
        })
        .unwrap_or(0);
    }

    msg.answers.truncate(answer_keep);
    msg.authorities.truncate(authority_keep);
    msg.additionals.truncate(additional_keep);
    msg.to_vec().unwrap_or(response)
}

/// A nonblocking send avoids waiting on a transiently full buffer, which
/// would stall every later query behind one slow reply
/// (UDP semantics — the stub resolver retries). The drop is counted like
/// the saturation drops so `dropped_queries` stays a truthful
/// "no response was sent" signal. Called from the serve loop or from a
/// `spawn_blocking` worker carrying a deferred answer hook.
fn send_local_answer(
    socket: &UdpSocket,
    response: &[u8],
    reply: &udp_reply::Reply,
    dropped: &std::sync::atomic::AtomicU64,
) {
    match reply.try_send(socket, response) {
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
            dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Err(e) => warn!("DNS send error: {e}"),
        Ok(_) => {}
    }
}

/// Return a copy of `rec` with `ipv4hint` / `ipv6hint` SvcParams removed when
/// it is an HTTPS or SVCB record; any other record type is cloned unchanged.
///
/// In fake-IP mode both address hints are removed. When IPv6 is disabled,
/// only `ipv6hint` is removed so clients can still use `ipv4hint`. All other
/// SvcParams (alpn, port, ech, …) are preserved.
/// See ADR-0013 for the dual-stack correctness analysis.
fn strip_svc_ip_hints(rec: &Record, strip_ipv4: bool, strip_ipv6: bool) -> Record {
    use hickory_proto::rr::rdata::svcb::{Mandatory, SvcParamKey, SvcParamValue, SVCB};
    use hickory_proto::rr::rdata::HTTPS;
    use hickory_proto::rr::RData;

    fn is_hint(k: SvcParamKey, strip_ipv4: bool, strip_ipv6: bool) -> bool {
        (strip_ipv4 && k == SvcParamKey::Ipv4Hint) || (strip_ipv6 && k == SvcParamKey::Ipv6Hint)
    }

    fn strip(svcb: &SVCB, strip_ipv4: bool, strip_ipv6: bool) -> SVCB {
        let mut params = Vec::with_capacity(svcb.svc_params.len());
        for (key, value) in &svcb.svc_params {
            // Drop the address hints themselves.
            if is_hint(*key, strip_ipv4, strip_ipv6) {
                continue;
            }
            // RFC 9460 §8: a key listed in `mandatory` that is absent from the
            // RR makes the whole record malformed, so the client discards it —
            // which would take the `alpn` (HTTP/3) and `ech` params we want to
            // keep with it. Scrub the hint keys out of the mandatory list, and
            // drop `mandatory` entirely if nothing else remains (an empty
            // mandatory list is itself malformed).
            if let (SvcParamKey::Mandatory, SvcParamValue::Mandatory(Mandatory(keys))) =
                (key, value)
            {
                let kept: Vec<SvcParamKey> = keys
                    .iter()
                    .copied()
                    .filter(|k| !is_hint(*k, strip_ipv4, strip_ipv6))
                    .collect();
                if kept.is_empty() {
                    continue;
                }
                params.push((
                    SvcParamKey::Mandatory,
                    SvcParamValue::Mandatory(Mandatory(kept)),
                ));
                continue;
            }
            params.push((*key, value.clone()));
        }
        SVCB::new(svcb.svc_priority, svcb.target_name.clone(), params)
    }

    let new_rdata = match &rec.data {
        RData::HTTPS(https) => RData::HTTPS(HTTPS(strip(&https.0, strip_ipv4, strip_ipv6))),
        RData::SVCB(svcb) => RData::SVCB(strip(svcb, strip_ipv4, strip_ipv6)),
        // Not an HTTPS/SVCB record (e.g. a CNAME in the chain) — leave intact.
        _ => return rec.clone(),
    };
    let mut stripped = Record::from_rdata(rec.name.clone(), rec.ttl, new_rdata);
    // `from_rdata` defaults class to IN — preserve the original.
    stripped.dns_class = rec.dns_class;
    stripped
}

/// Text form of a record owner name in the same representation
/// `parse_question` produces: raw label bytes lossy-UTF-8 joined on '.'.
/// This is the form the fake-IP pool, hosts trie and skipper key on —
/// `Name::to_utf8` would IDNA-decode `xn--` labels, so a unicode-form
/// `hosts:` entry could mask the gate for a wire name the A/AAAA path
/// still fakes (ADR-0013).
fn record_owner_text(name: &Name) -> String {
    let mut out = String::new();
    for label in name {
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(&String::from_utf8_lossy(label));
    }
    out
}

/// Hex-dump the first `max` bytes of `data` for diagnostics. Allocates —
/// only call it from inside a `debug!`/`trace!` macro invocation so the cost
/// is paid exclusively when that level is enabled.
pub fn hex_prefix(data: &[u8], max: usize) -> String {
    let n = data.len().min(max);
    data[..n]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
