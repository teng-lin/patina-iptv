use crate::cache::{DnsCache, DnsCacheSnapshotEntry, FamilyCacheHit, FamilyNeg, QueryFamilies};
use crate::client::{
    active_query_deadline, prefer_errno, ClientError, DnsClient, FamilyAnswer, FamilySet,
    DEFAULT_QUERY_TIMEOUT,
};
use crate::fakeip::{Pool, Skipper};
use crate::response_policy::{ResponseAction, ResponseRule};
use crate::system_hosts::SystemHosts;
use crate::upstream::{H3Policy, HostOrIp, NameServerEntry, NameServerUrl};
use dashmap::DashMap;
use futures::stream::{FuturesUnordered, StreamExt};
use hickory_proto::op::Message;
use hickory_proto::rr::{Name, RecordType};
use ipnet::IpNet;
use meow_common::conn_note;
use meow_common::DnsMode;
use meow_trie::DomainTrie;
use smol_str::SmolStr;
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;
use tracing::debug;

type BoxError = Box<dyn std::error::Error + Send + Sync + 'static>;

/// A mihomo-compatible `hosts:` value.
///
/// A mapping may pin a host to one or more addresses, or redirect it to a
/// different domain. Domain redirects are followed before consulting the DNS
/// cache/upstreams, so they also apply to outbound proxy server resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEntry {
    Addresses(Vec<IpAddr>),
    Alias(SmolStr),
}

impl From<Vec<IpAddr>> for HostEntry {
    fn from(value: Vec<IpAddr>) -> Self {
        Self::Addresses(value)
    }
}

/// Read-only view of a matched hosts entry's IP addresses.
///
/// Borrows directly from the static YAML `hosts:` trie or holds a shared slice
/// from [`SystemHosts`] without copying the address list on lookup.
#[derive(Clone, Debug)]
pub enum HostsIps<'a> {
    /// Borrowed from the static YAML `hosts:` trie.
    Borrowed(&'a [IpAddr]),
    /// Shared from the current runtime [`SystemHosts`] snapshot.
    Shared(Arc<[IpAddr]>),
}

impl Deref for HostsIps<'_> {
    type Target = [IpAddr];

    fn deref(&self) -> &[IpAddr] {
        match self {
            Self::Borrowed(ips) => ips,
            Self::Shared(ips) => ips,
        }
    }
}

impl AsRef<[IpAddr]> for HostsIps<'_> {
    fn as_ref(&self) -> &[IpAddr] {
        self
    }
}

impl PartialEq for HostsIps<'_> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for HostsIps<'_> {}

impl PartialEq<[IpAddr]> for HostsIps<'_> {
    fn eq(&self, other: &[IpAddr]) -> bool {
        **self == *other
    }
}

impl PartialEq<&[IpAddr]> for HostsIps<'_> {
    fn eq(&self, other: &&[IpAddr]) -> bool {
        **self == **other
    }
}

impl PartialEq<Vec<IpAddr>> for HostsIps<'_> {
    fn eq(&self, other: &Vec<IpAddr>) -> bool {
        **self == *other.as_slice()
    }
}

/// Which reverse-mapping table answered [`Resolver::reverse_lookup_with_source`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverseLookupSource {
    /// A live allocation in the IPv4 or IPv6 fake-IP pool.
    FakeIpPool,
    /// The ordinary DNS reverse-mapping cache (snooping / prior resolution).
    OrdinaryCache,
}

/// Hostname and provenance returned by [`Resolver::reverse_lookup_with_source`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReverseLookupHit {
    pub host: SmolStr,
    pub source: ReverseLookupSource,
}

/// Outcome of a single-decision hosts override lookup for UDP routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostsOverride {
    /// `host` has no hosts entry (or `use-hosts: false`).
    None,
    /// `host` matched a hosts override and resolved to an enabled IP address.
    Resolved(IpAddr),
    /// `host` matched a hosts override, but it produced no enabled address.
    NoEnabledAddress,
}

impl HostsOverride {
    /// Convert into `Option<Option<IpAddr>>` for callers accessing
    /// [`Resolver`] transitively without naming `meow_dns::HostsOverride`:
    /// `None` means no hosts entry matched, `Some(Some(ip))` means an enabled
    /// override address was resolved, and `Some(None)` means an override
    /// matched but yielded no enabled address.
    pub fn into_option(self) -> Option<Option<IpAddr>> {
        match self {
            Self::None => None,
            Self::Resolved(ip) => Some(Some(ip)),
            Self::NoEnabledAddress => Some(None),
        }
    }
}

/// Error returned by `Resolver::new_with_bootstrap`.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BootstrapError {
    #[error(
        "default-nameserver entry '{entry}' must use an IP literal — a bootstrap root cannot carry a hostname that itself needs resolving"
    )]
    DefaultNameserverNotPlain { entry: String },
    #[error("cannot resolve '{host}' via bootstrap nameserver: {source}")]
    CannotResolve { host: String, source: BoxError },
    #[error("failed to parse nameserver '{input}': {source}")]
    ParseError {
        input: String,
        source: crate::upstream::NameServerParseError,
    },
    #[error("nameserver '{nameserver}' references proxy '{proxy}', which is not defined")]
    UnknownProxy { nameserver: String, proxy: String },
}

/// Broadcast channel used to share a singleflight lookup result.
/// Capacity 1 is enough — subscribers call `recv()` at most once.
///
/// The `Err` arm is `Arc<ClientError>` so every subscriber sees the
/// same errno-bearing cause when the whole flight failed (#682);
/// `Ok(None)` means the flight produced no answer.
type InflightTx = tokio::sync::broadcast::Sender<Result<Option<FamilySet>, Arc<ClientError>>>;

/// Singleflight registry: one map per queried family set (keyed by
/// `Arc<str>` so lookups go through a borrowed `&str` via
/// `Arc<str>: Borrow<str>`).
///
/// Splitting by family set (review issue B: a concurrent A query
/// coalesces with other A queries, an AAAA query with other AAAA
/// queries, a genuinely different set starts its own flight) also
/// removes the old `(Arc<str>, QueryFamilies)` tuple key, which had no
/// `Borrow<(&str, QueryFamilies)>` implementation and forced an
/// `Arc::from(host)` allocation on *every* lookup — including the
/// subscriber fast path (review issue M1). With the split maps the
/// `Arc<str>` is only cloned once, when a new flight is inserted.
type InflightMap = DashMap<Arc<str>, InflightTx>;

/// Index of a family set inside [`Resolver::inflight`]. Callers must
/// ensure the set is non-empty; `run_pipeline` early-returns on
/// `QueryFamilies::NONE` (review N2), so the `unreachable!` below is a
/// defensive backstop, not a reachable branch.
fn inflight_slot(want: QueryFamilies) -> usize {
    if want == QueryFamilies::IPV4 {
        0
    } else if want == QueryFamilies::IPV6 {
        1
    } else if want == QueryFamilies::BOTH {
        2
    } else {
        unreachable!("singleflight requires a non-empty family set, got {want:?}")
    }
}

/// A single entry in `NameserverPolicy`: one or more pre-built upstream DNS
/// clients, one per configured nameserver URL.
#[derive(Clone)]
pub struct PolicyEntry {
    pub nameservers: Vec<Arc<DnsClient>>,
}

pub type NameserverPolicyMatcher = Arc<dyn Fn(&str) -> bool + Send + Sync + 'static>;

struct MatcherPolicyEntry {
    matcher: NameserverPolicyMatcher,
    entry: PolicyEntry,
}

/// One arm of a [`NameserverPolicy`]: either a run of consecutive domain
/// keys merged into a single trie, or one `geosite:`/`rule-set:` matcher
/// closure — the direct translation of mihomo `makePolicy`'s
/// `domainTriePolicy` / `domainMatcherPolicy` pair.
enum PolicyArm {
    Domains(DomainTrie<PolicyEntry>),
    Matcher(MatcherPolicyEntry),
}

/// Per-domain nameserver routing as a DOCUMENT-ORDERED arm list (mihomo
/// `makePolicy` parity): consecutive domain keys (`bare`, `+.`, `*.`,
/// `.`) share one `PolicyArm::Domains` trie; each `geosite:`/`rule-set:`
/// key appends a `PolicyArm::Matcher` and closes the open domain block.
/// [`NameserverPolicy::lookup`] scans the arms in order and the first
/// match wins — a matcher written before a domain key shadows it.
///
/// Within one domain arm, trie specificity decides between keys on
/// different slots (exact > `*.` > `.` at the deepest matching node); two
/// keys colliding on the SAME slot resolve to the document-last writer
/// (`insert_overwrite` — mihomo `node.setData` parity). Queries are
/// case-folded by the trie's CI path, so a bare key matches an
/// uppercase query — the old exact-`HashMap` lookup missed those.
pub struct NameserverPolicy {
    arms: Vec<PolicyArm>,
    /// Every client inserted under any arm — the domain tries cannot
    /// be iterated, and [`Resolver::reset_connections`] must reach each
    /// policy upstream's connection pool (issue #695).
    clients: Vec<Arc<DnsClient>>,
    /// Whether the next domain key may join a trailing `Domains` arm;
    /// [`Self::close_domain_arm`] clears it so the next one opens a new arm.
    domain_arm_open: bool,
    /// `nameserver-policy-exclusive`: a matched entry owns its query
    /// end-to-end — see [`Self::with_exclusive`].
    exclusive: bool,
}

impl Default for NameserverPolicy {
    fn default() -> Self {
        Self::new()
    }
}

impl NameserverPolicy {
    /// Start with tiered resolution for compatibility with programmatic callers.
    /// The YAML parser defaults `nameserver-policy-exclusive` to `true` and
    /// applies it via [`Self::with_exclusive`].
    pub fn new() -> Self {
        Self {
            arms: Vec::new(),
            clients: Vec::new(),
            domain_arm_open: false,
            exclusive: false,
        }
    }

    /// Make a matched policy the sole source for a query
    /// (`nameserver-policy-exclusive`): the matched entry's nameservers
    /// answer or the query fails — the fallback-filter domain gate, its
    /// `ipcidr`/geoip rejection, and the main/fallback tiers are all
    /// skipped. This is mihomo `ipExchange` parity: upstream returns
    /// right after `matchPolicy`, so a matched domain's answer is never
    /// filtered either. The flag is policy-wide (per-key exclusivity is
    /// not offered); confining a zone to a private upstream means
    /// trusting that upstream's answers as-is.
    pub fn with_exclusive(mut self, exclusive: bool) -> Self {
        self.exclusive = exclusive;
        self
    }

    /// End the open domain arm without adding a matcher: the next domain
    /// key starts a new arm. The config builder calls this for a
    /// matcher-shaped key it skips (no geosite DB loaded, an unsupported
    /// prefix), so the domain keys on either side keep the precedence they
    /// have when that key's matcher arm sits between them.
    pub fn close_domain_arm(&mut self) {
        self.domain_arm_open = false;
    }

    /// Compatibility shim kept from the pre-arm-list API: despite the
    /// name there is no separate exact tier any more — the key is
    /// normalized into the CURRENT domain arm's [`DomainTrie`] via
    /// `insert_overwrite`, so `+.x`/`*.x`/`.x`/bare inputs are all
    /// accepted here exactly as through [`Self::insert_wildcard`]. The
    /// historic exact-map → wildcard-trie → matcher-list layering is
    /// gone; only the published signatures remain.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "the `String` parameter is part of the published signature, kept for API compatibility — the domain arm's trie only consumes `&str` labels"
    )]
    pub fn insert_exact(&mut self, domain: String, entry: PolicyEntry) {
        self.track_clients(&entry);
        self.open_domain_arm().insert_overwrite(&domain, entry);
    }

    fn track_clients(&mut self, entry: &PolicyEntry) {
        for client in &entry.nameservers {
            if !self.clients.iter().any(|known| Arc::ptr_eq(known, client)) {
                self.clients.push(Arc::clone(client));
            }
        }
    }

    /// Every distinct upstream client this policy can route to.
    pub fn clients(&self) -> &[Arc<DnsClient>] {
        &self.clients
    }

    /// Insert a wildcard-pattern policy key into the current domain arm's
    /// `DomainTrie`: `+.x` covers the apex plus any-depth subdomains,
    /// `*.x` exactly one label, `.x` any-depth subdomains excluding the
    /// apex — upstream `parseNameServerPolicy` routes all three (and bare
    /// keys) through one `domainTriePolicy`.
    ///
    /// Like [`Self::insert_exact`], the method name survives for API
    /// compatibility only: the historic exact/wildcard/matcher layering
    /// is gone and every pattern kind — bare, `+.`, `*.`, `.` — is
    /// normalized into the open domain arm's trie by the same
    /// `insert_overwrite` path, so either method accepts any key.
    pub fn insert_wildcard(&mut self, pattern: &str, entry: PolicyEntry) {
        self.track_clients(&entry);
        self.open_domain_arm().insert_overwrite(pattern, entry);
    }

    /// The open domain arm: the last arm when it is a `Domains` block not
    /// ended by [`Self::close_domain_arm`], else a freshly pushed one —
    /// mihomo `makePolicy` flushes the pending trie into an arm when a
    /// matcher policy arrives.
    fn open_domain_arm(&mut self) -> &mut DomainTrie<PolicyEntry> {
        if !self.domain_arm_open || !matches!(self.arms.last(), Some(PolicyArm::Domains(_))) {
            self.arms.push(PolicyArm::Domains(DomainTrie::new()));
            self.domain_arm_open = true;
        }
        let Some(PolicyArm::Domains(trie)) = self.arms.last_mut() else {
            unreachable!("a Domains arm was just pushed");
        };
        trie
    }

    pub fn insert_matcher(&mut self, matcher: NameserverPolicyMatcher, entry: PolicyEntry) {
        self.track_clients(&entry);
        self.arms
            .push(PolicyArm::Matcher(MatcherPolicyEntry { matcher, entry }));
    }

    /// Whether a matched entry confines its query to its own nameservers
    /// (`nameserver-policy-exclusive`) — see [`Self::with_exclusive`].
    pub fn is_exclusive(&self) -> bool {
        self.exclusive
    }

    /// First-match-wins scan over the document-ordered arms: a `Domains`
    /// arm answers with a trie `search` (which case-folds the query), a
    /// `Matcher` arm calls its closure.
    pub fn lookup(&self, domain: &str) -> Option<&PolicyEntry> {
        self.arms.iter().find_map(|arm| match arm {
            PolicyArm::Domains(trie) => trie.search(domain),
            PolicyArm::Matcher(entry) => (entry.matcher)(domain).then_some(&entry.entry),
        })
    }
}

/// Fallback-filter gates: controls when the fallback nameservers replace the
/// primary result.
pub struct FallbackFilter {
    pub geoip_enabled: bool,
    pub geoip_code: String,
    pub ipcidr: Vec<IpNet>,
    /// Domain patterns — match means skip primary entirely, go straight to fallback.
    pub domain: DomainTrie<()>,
    pub geoip_reader: Option<Arc<maxminddb::Reader<Vec<u8>>>>,
}

impl FallbackFilter {
    /// True if the domain pattern gate matches (primary should be skipped).
    pub fn domain_gated(&self, domain: &str) -> bool {
        self.domain.search(domain).is_some()
    }

    /// True if the resolved IPs should be discarded and fallback used.
    /// Does not re-check the domain gate (caller handles that separately).
    pub fn ip_gated(&self, addrs: &[IpAddr]) -> bool {
        for addr in addrs {
            if self.ipcidr.iter().any(|net| net.contains(addr)) {
                return true;
            }
        }
        if self.geoip_enabled {
            if let Some(reader) = &self.geoip_reader {
                for addr in addrs {
                    if let Some(record) = reader
                        .lookup(*addr)
                        .ok()
                        .and_then(|r| r.decode::<maxminddb::geoip2::Country>().ok())
                        .flatten()
                    {
                        let code = record.country.iso_code;
                        match code {
                            Some(c) if c == self.geoip_code.as_str() => {}
                            _ => return true,
                        }
                    }
                }
            }
        }
        false
    }
}

pub struct Resolver {
    main: Vec<Arc<DnsClient>>,
    fallback: Option<Vec<Arc<DnsClient>>>,
    cache: DnsCache,
    mode: DnsMode,
    hosts: Arc<DomainTrie<HostEntry>>,
    system_hosts: Option<Arc<SystemHosts>>,
    use_hosts: bool,
    /// Singleflight registries, one per queried family set — see
    /// [`InflightMap`].
    inflight: [InflightMap; 3],
    policy: Option<NameserverPolicy>,
    response_rules: Vec<ResponseRule>,
    fallback_filter: Option<FallbackFilter>,
    /// IPv4 fake-IP pool (None when fake-ip mode is disabled or only v6 is configured).
    fakeip_v4: Option<Arc<Pool>>,
    /// IPv6 fake-IP pool.
    fakeip_v6: Option<Arc<Pool>>,
    /// Optional bypass filter (BlackList by default). Hosts that match are
    /// resolved normally instead of being assigned a fake IP.
    fakeip_skipper: Option<Skipper>,
    /// TTL stamped on synthesised A/AAAA responses. Short by design so
    /// clients re-query rather than caching a fake IP after pool eviction.
    fakeip_ttl: Duration,
    /// Whether IPv6 resolution is enabled. Driven by the top-level `ipv6`
    /// config flag and fixed at construction time.
    ipv6: bool,
    /// Dedicated resolver built from `dns.direct-nameserver` (mihomo
    /// `DirectHostResolver`). Carried by this generation so a config swap
    /// replaces main and direct lookups together.
    direct: Option<Arc<Resolver>>,
}

impl Resolver {
    /// Install wire-response rules after configuring the fake-IP pools.
    pub fn set_response_rules(&mut self, rules: Vec<ResponseRule>) -> Result<(), &'static str> {
        if rules
            .iter()
            .any(|rule| rule.action == ResponseAction::FakeIp)
            && (self.mode != DnsMode::FakeIp
                || (self.fakeip_v4.is_none() && self.fakeip_v6.is_none()))
        {
            return Err("dns.response-rules: fake-ip requires enhanced-mode: fake-ip and a pool");
        }
        self.response_rules = rules;
        Ok(())
    }

    pub(crate) fn has_response_rules(&self) -> bool {
        !self.response_rules.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn response_action(&self, host: &str, qtype: u16) -> Option<ResponseAction> {
        // Address aliases and system hosts entries are explicit hosts overrides
        // too. Generic types still use response rules, because the hosts table
        // cannot answer them.
        if matches!(qtype, 1 | 28) && self.has_hosts_entry(host) {
            return None;
        }
        self.match_response_rule(host, qtype)
    }

    /// Evaluate `dns.response-rules` without re-checking hosts presence.
    /// Callers have already suppressed A/AAAA when a hosts entry matched (or
    /// are evaluating a non-address query type where hosts never applies), so
    /// a concurrent system-hosts refresh cannot split rule suppression from
    /// address selection.
    pub(crate) fn match_response_rule(&self, host: &str, qtype: u16) -> Option<ResponseAction> {
        self.response_rules
            .iter()
            .find(|rule| rule.matches(host, qtype))
            .map(|rule| rule.action)
    }

    pub(crate) fn response_fake_ip(&self, host: &str, qtype: u16) -> Option<IpAddr> {
        match qtype {
            1 => self.fakeip_v4.as_ref().map(|pool| pool.lookup(host)),
            28 if self.ipv6 => self.fakeip_v6.as_ref().map(|pool| pool.lookup(host)),
            _ => None,
        }
    }

    /// The global (main) upstream clients — exposed so config-layer tests
    /// can assert which adapters `#PROXY`-tagged nameserver entries
    /// captured.
    /// Test-only swap of the main pool — sibling-module tests inject mock
    /// upstream clients (the field itself stays private to this module).
    #[cfg(test)]
    pub(crate) fn replace_main_for_test(&mut self, clients: Vec<Arc<DnsClient>>) {
        self.main = clients;
    }

    pub fn main_nameservers(&self) -> &[Arc<DnsClient>] {
        &self.main
    }
}

pub(crate) enum HostsLookup<'a> {
    Addresses(HostsIps<'a>),
    Alias(&'a str),
}

struct InflightGuard<'a> {
    map: &'a InflightMap,
    key: Arc<str>,
    _armed: (),
}

impl Drop for InflightGuard<'_> {
    fn drop(&mut self) {
        self.map.remove(self.key.as_ref());
    }
}

/// Default TTL stamped on synthesised fake-IP responses. Upstream Go mihomo
/// uses 1 s — same default here. Short TTL keeps clients honest after pool
/// wrap evictions.
pub const DEFAULT_FAKE_IP_TTL: Duration = Duration::from_secs(1);

/// TTL stamped on answers that have no upstream TTL to honor: hosts-trie
/// mappings. Matches the DNS server's pre-TTL-propagation default so hosts
/// answers behave exactly as before.
pub const HOSTS_ANSWER_TTL: Duration = Duration::from_secs(60);

fn clamp_ttl(raw: Duration) -> Duration {
    const MIN_TTL: Duration = Duration::from_secs(10);
    const MAX_TTL: Duration = Duration::from_secs(3600);
    raw.clamp(MIN_TTL, MAX_TTL)
}

/// Read the platform's configured recursive resolvers, used as bootstrap
/// nameservers when `default-nameserver` is absent but an encrypted upstream
/// (DoH/DoT) carries a hostname that must be resolved first.
///
/// Unix uses the shared backup-aware `/etc/resolv.conf` scan (port 53, UDP):
/// while the Linux TUN dns-guard owns that file, its pre-hijack backup is the
/// host configuration. Other platforms — or a scan yielding no addresses —
/// fall back to well-known public resolvers so bootstrap still succeeds in an
/// unconfigured environment. This mirrors mihomo's behaviour.
async fn system_nameservers() -> Vec<SocketAddr> {
    let mut out = crate::system::resolv_conf_nameservers().await;
    if out.is_empty() {
        // Fallback: well-known public resolvers.
        out.push(SocketAddr::from(([1, 1, 1, 1], 53)));
        out.push(SocketAddr::from(([8, 8, 8, 8], 53)));
    }
    out
}

#[derive(Clone, Debug)]
pub(crate) enum AddressLookupResult {
    Answer(IpAddr, Duration),
    NoData,
    NxDomain,
    /// A validated upstream response carrying an error rcode. The DNS
    /// server relays its rcode and sections; the positive/negative lookup
    /// arms above still build their specialized address answers locally.
    UpstreamError(Arc<Message>),
    Failed,
}

/// Outcome of the synchronous, upstream-free portion of a family lookup
/// (`lookup_ipv4_local` / `lookup_ipv6_local`).
pub(crate) enum LocalLookup<'a> {
    /// Fully answered without an upstream round-trip (hosts, fake-IP, or a
    /// fresh cache entry).
    Decided(AddressLookupResult),
    /// Requires the upstream pipeline, queried under this name — the
    /// queried host itself, or a hosts-alias target.
    Upstream(&'a str),
}

impl FamilySet {
    /// True when at least one queried family has a non-empty answer — the
    /// signal that a pool/tier result is a positive resolution.
    fn has_positive(&self) -> bool {
        self.v4
            .as_ref()
            .is_some_and(|a| matches!(a, FamilyAnswer::Answer { ips, .. } if !ips.is_empty()))
            || self
                .v6
                .as_ref()
                .is_some_and(|a| matches!(a, FamilyAnswer::Answer { ips, .. } if !ips.is_empty()))
    }

    /// Every IP carried by a positive (`Answer`) family — used by the
    /// fallback-filter's `ip_gated` check and by the bootstrap path.
    fn positive_ips(&self) -> Vec<IpAddr> {
        let mut out = Vec::new();
        for ans in [&self.v4, &self.v6].into_iter().flatten() {
            if let FamilyAnswer::Answer { ips, .. } = ans {
                out.extend_from_slice(ips);
            }
        }
        out
    }

    /// A definitive negative **for the requested family set `want`**: no
    /// positive answer, and every requested family has a real `NoData`/`NxDomain`
    /// answer (not `None` — "never queried" — and not `Failed`). A `None`
    /// family means the client never got that far (e.g. the prefer-IPv4 path
    /// skipped AAAA after A failed, or AAAA itself errored), so the set is
    /// *not* a definitive answer for a `BOTH` query and must not short-circuit
    /// the race — another client may still supply the missing family. This is
    /// what `query_pool_set` uses to return on the first definitive negative
    /// instead of draining a dead upstream's full timeout (review issue C).
    fn is_definitive_negative(&self, want: QueryFamilies) -> bool {
        if want.is_empty() {
            return false;
        }
        let family_ok = |ans: &Option<FamilyAnswer>| {
            matches!(
                ans,
                Some(FamilyAnswer::NoData(_)) | Some(FamilyAnswer::NxDomain(_))
            )
        };
        let v4_ok = !want.contains(QueryFamilies::IPV4) || family_ok(&self.v4);
        let v6_ok = !want.contains(QueryFamilies::IPV6) || family_ok(&self.v6);
        // No positive (an `Answer` is always non-empty by construction) and
        // every requested family answered definitively.
        !self.has_positive() && v4_ok && v6_ok
    }

    /// Clamp every carried TTL into the cache's `[MIN, MAX]` window. The client
    /// returns raw upstream TTLs; the resolver owns the clamp policy so it is
    /// applied exactly once, both for the answer and the cache write.
    fn clamped(mut self) -> Self {
        for ans in [&mut self.v4, &mut self.v6].into_iter().flatten() {
            match ans {
                FamilyAnswer::Answer { ttl, .. }
                | FamilyAnswer::NoData(ttl)
                | FamilyAnswer::NxDomain(ttl) => {
                    *ttl = clamp_ttl(*ttl);
                }
                _ => {}
            }
        }
        self
    }
}

/// Grace period after receiving the first definitive negative from one
/// upstream in a tier before committing to it. A slower upstream may still
/// deliver a positive answer (split-horizon DNS, mixed upstream quality), so
/// we race the remaining futures briefly rather than cancelling them
/// immediately. The period is short enough that a truly dead upstream (5 s
/// client timeout) does not stall the lookup — the definitive-negative test
/// still completes well under 1 s.
///
/// The grace period is counted **per tier**: a lookup that runs the full
/// policy → main → fallback chain and receives a fast negative in every tier
/// accrues up to ~3× this period (≈900 ms) of extra latency before the
/// negative is returned.
const NEGATIVE_GRACE_PERIOD: Duration = Duration::from_millis(300);

/// Bootstrap is only the first of three operations that must fit in the
/// caller's query or dial timeout: the bootstrap tiers, the system-resolver
/// fallback, and the exchange waiting for this dial. Give the tiers at most
/// one third of the earliest remaining deadline so an unresponsive bootstrap
/// server cannot eat the enclosing budget. With no enclosing deadline, use
/// the default query timeout as the budget.
fn bootstrap_tier_budget() -> Duration {
    let now = tokio::time::Instant::now();
    let deadline = [active_query_deadline(), meow_common::dial::dial_deadline()]
        .into_iter()
        .flatten()
        .min();
    match deadline {
        // An installed but expired enclosing deadline must not be mistaken
        // for no deadline at all: expiry means there is no bootstrap budget.
        Some(deadline) => deadline
            .checked_duration_since(now)
            .map_or(Duration::ZERO, |remaining| remaining / 3),
        None => DEFAULT_QUERY_TIMEOUT / 3,
    }
}

/// Equal per-tier shares keep every applicable bootstrap tier reachable inside
/// the aggregate cap: a silent earlier tier may spend only its own share
/// before the pipeline advances.
fn bootstrap_per_tier_budget(budget: Duration, tiers: u32) -> Duration {
    budget / tiers.max(1)
}

/// Exact node `ip-version` modes make a wrong-family-only bootstrap answer a
/// miss. Prefer modes intentionally admit either family because the fallback
/// family remains a valid dial candidate.
fn filter_bootstrap_ip_version(
    ips: Vec<IpAddr>,
    ip_version: meow_common::IpVersion,
) -> Option<Vec<IpAddr>> {
    let filtered = match ip_version {
        meow_common::IpVersion::Ipv4 => ips
            .into_iter()
            .filter(|ip| ip.to_canonical().is_ipv4())
            .collect(),
        meow_common::IpVersion::Ipv6 => ips
            .into_iter()
            .filter(|ip| ip.to_canonical().is_ipv6())
            .collect(),
        meow_common::IpVersion::Dual
        | meow_common::IpVersion::Ipv4Prefer
        | meow_common::IpVersion::Ipv6Prefer => ips,
    };
    (!filtered.is_empty()).then_some(filtered)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UpstreamRouting {
    All,
    UnproxiedOnly,
}

/// Query a pool of clients in parallel for the requested family set `want`,
/// returning `(set, error)`: the first positive resolution or, after a short
/// grace period, the first definitive negative (review issue C: a fast
/// NODATA/NXDOMAIN from a healthy upstream no longer waits out a dead
/// upstream's full 5 s timeout), plus the most informative client failure
/// seen (errno-bearing preferred, #682). An upstream `Err` is not definitive
/// — keep racing the remaining clients. The grace period prevents a fast
/// negative from suppressing a slow positive in split-horizon /
/// multi-upstream configurations. Both slots may be `None` (empty pool); a
/// failure observed alongside a partial answer is reported alongside so the
/// caller can cache the partial *and* still surface the cause when no
/// complete answer arrives.
async fn query_pool_set(
    clients: &[Arc<DnsClient>],
    host: &str,
    want: QueryFamilies,
    ipv6_enabled: bool,
    routing: UpstreamRouting,
) -> (Option<FamilySet>, Option<ClientError>) {
    if clients.is_empty() {
        return (None, None);
    }
    let started = tokio::time::Instant::now();
    let mut pending = FuturesUnordered::new();
    for client in clients {
        if routing == UpstreamRouting::UnproxiedOnly && client.proxy().is_some() {
            continue;
        }
        pending.push(async move {
            let result = client.lookup_set(host, want, ipv6_enabled).await;
            (client, result)
        });
    }
    let mut negative: Option<FamilySet> = None;
    let mut upstream_err: Option<ClientError> = None;
    let mut negative_deadline: Option<tokio::time::Instant> = None;
    loop {
        // Once we have a definitive negative, wait for the remaining futures
        // with a bounded grace period instead of blocking indefinitely on a
        // dead upstream.
        let next = if let Some(deadline) = negative_deadline {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break;
            }
            match tokio::time::timeout_at(deadline, pending.next()).await {
                Ok(result) => result,
                Err(_) => break, // grace period elapsed
            }
        } else {
            pending.next().await
        };
        let Some((client, result)) = next else {
            break;
        };
        let set = match result {
            Ok(set) => set.clamped(),
            Err(error) => {
                // Upstream failures are otherwise invisible: the pool
                // returns `None` and the caller reports "no address" with
                // no hint of which server failed or why.
                debug!(
                    host,
                    upstream = %client.upstream_label(),
                    %error,
                    "DNS upstream query failed"
                );
                conn_note!(
                    Dns,
                    "{} failed for {host} after {} ms: {error}",
                    client.upstream_label(),
                    started.elapsed().as_millis()
                );
                upstream_err = prefer_errno(upstream_err, Some(error));
                continue;
            }
        };
        if set.has_positive() {
            conn_note!(
                Dns,
                "{} answered {host} → {} in {} ms",
                client.upstream_label(),
                IpList(&set.positive_ips()),
                started.elapsed().as_millis()
            );
            // A positive answer always wins, regardless of grace state.
            return (Some(set), upstream_err);
        }
        conn_note!(
            Dns,
            "{} has no address for {host} ({} ms)",
            client.upstream_label(),
            started.elapsed().as_millis()
        );
        let definitive = set.is_definitive_negative(want);
        if negative.is_none() {
            // First negative — definitive or partial. Don't return yet: a
            // slower upstream in this tier may still deliver a positive
            // answer. Start the grace timer for *either* kind so we don't
            // stall on a dead upstream (review issue C + M2: a partial
            // failure used to leave the timer unset, and a later
            // definitive negative could then never enter this branch —
            // the tier would wait out every upstream's full timeout).
            negative = Some(set);
            negative_deadline = Some(tokio::time::Instant::now() + NEGATIVE_GRACE_PERIOD);
        } else if definitive
            && !negative
                .as_ref()
                .is_some_and(|kept| kept.is_definitive_negative(want))
        {
            // A definitive negative strictly improves on a partial failure
            // kept as the last-resort answer. First-wins still applies
            // between two answers of equal quality.
            negative = Some(set);
        }
    }
    (negative, upstream_err)
}

/// [`query_pool_set`] with an optional tier share. A timeout is just another
/// upstream failure for tier traversal: bootstrap must advance to the next
/// unproxied tier instead of letting a silent tier consume the aggregate cap.
async fn query_pool_maybe_bounded(
    clients: &[Arc<DnsClient>],
    host: &str,
    want: QueryFamilies,
    ipv6_enabled: bool,
    routing: UpstreamRouting,
    tier_budget: Option<Duration>,
) -> (Option<FamilySet>, Option<ClientError>) {
    let query = query_pool_set(clients, host, want, ipv6_enabled, routing);
    let Some(budget) = tier_budget else {
        return query.await;
    };
    let own_deadline = tokio::time::Instant::now().checked_add(budget);
    let deadline = match (active_query_deadline(), own_deadline) {
        (Some(outer), Some(own)) => Some(outer.min(own)),
        (Some(outer), None) => Some(outer),
        (None, own) => own,
    };
    let Some(deadline) = deadline else {
        return query.await;
    };

    // Use one exact deadline for the collector scope and the backstop, and
    // poll the query first when both are ready. A dual-family client can then
    // return the positive family it completed at that deadline; the timer
    // remains only the cancellation backstop for a client that cannot finish.
    let scoped = crate::client::query_deadline_at_scope(deadline, query);
    tokio::pin!(scoped);
    let timer = tokio::time::sleep_until(deadline);
    tokio::pin!(timer);
    tokio::select! {
        biased;
        outcome = &mut scoped => outcome,
        _ = &mut timer => (None, Some(ClientError::Timeout(budget))),
    }
}

/// At most four addresses, then a count of the rest, for connection notes.
struct IpList<'a>(&'a [IpAddr]);

impl std::fmt::Display for IpList<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const SHOWN: usize = 4;
        for (i, ip) in self.0.iter().take(SHOWN).enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{ip}")?;
        }
        if self.0.len() > SHOWN {
            write!(f, " (+{} more)", self.0.len() - SHOWN)?;
        }
        Ok(())
    }
}

/// Fold a tier chain's raw `(set, error)` outcome into the caller-facing
/// `Result`. A positive or definitive-negative set is a real verdict and
/// wins outright; otherwise an observed upstream failure is the honest
/// answer — returning `None` ("unresolvable") would reclassify e.g. an
/// `EMFILE` opening the upstream socket as a member-health failure (#682).
/// A partial set reported alongside an error is still merged into the
/// cache by `run_pipeline` before this collapses.
fn collapse_outcome(
    set: Option<FamilySet>,
    err: Option<ClientError>,
    want: QueryFamilies,
) -> Result<Option<FamilySet>, ClientError> {
    let verdict = set
        .as_ref()
        .is_some_and(|s| s.has_positive() || s.is_definitive_negative(want));
    if verdict {
        return Ok(set);
    }
    match err {
        Some(e) => Err(e),
        None => Ok(set),
    }
}

fn encrypted_upstream_label(url: &NameServerUrl) -> Option<String> {
    match url {
        NameServerUrl::Tls { addr, port, sni } => {
            let mut label = format!("tls://{}", authority_label(addr, *port, 853));
            if sni != &addr.to_string() {
                label.push('#');
                label.push_str(sni);
            }
            Some(label)
        }
        NameServerUrl::Https {
            addr,
            port,
            path,
            sni,
            h3,
        } => {
            let mut label = format!("https://{}{}", authority_label(addr, *port, 443), path);
            match h3 {
                H3Policy::Off => {}
                H3Policy::Prefer => {
                    label.push_str(crate::upstream::h3_parameter_separator(path));
                    label.push_str("h3=prefer");
                }
                H3Policy::Force => {
                    label.push_str(crate::upstream::h3_parameter_separator(path));
                    label.push_str("h3=true");
                }
            }
            if sni != &addr.to_string() {
                label.push('#');
                label.push_str(sni);
            }
            Some(label)
        }
        NameServerUrl::Quic { addr, port, sni } => {
            let mut label = format!("quic://{}", authority_label(addr, *port, 853));
            if sni != &addr.to_string() {
                label.push('#');
                label.push_str(sni);
            }
            Some(label)
        }
        _ => None,
    }
}

fn authority_label(addr: &HostOrIp, port: u16, default_port: u16) -> String {
    let host = match addr {
        HostOrIp::Ip(IpAddr::V6(ip)) => format!("[{ip}]"),
        _ => addr.to_string(),
    };
    if port == default_port {
        host
    } else {
        format!("{host}:{port}")
    }
}

/// Typed-record counterpart of `query_pool_set`: queries a client pool for an
/// arbitrary `RecordType` (TXT, MX, SRV, HTTPS, …) and returns the first
/// successful `Message`. Callers relay or consume the whole message — the
/// server forwards all three sections verbatim, the API serializes them.
///
/// `name` is the wire-faithful query name; unlike `query_pool_set` this
/// races first-Ok-wins — any validated `Message` (including a negative
/// rcode) answers, so pool semantics differ from the address pipeline's
/// positive-preference and grace period.
async fn query_pool_generic(
    clients: &[Arc<DnsClient>],
    name: &Name,
    record_type: RecordType,
) -> Option<Message> {
    match clients.len() {
        0 => None,
        1 => clients[0].query_name(name, record_type).await.ok(),
        2 => {
            let f1 = clients[0].query_name(name, record_type);
            let f2 = clients[1].query_name(name, record_type);
            tokio::pin!(f1);
            tokio::pin!(f2);
            tokio::select! {
                r = &mut f1 => match r {
                    Ok(m) => Some(m),
                    Err(_) => (&mut f2).await.ok(),
                },
                r = &mut f2 => match r {
                    Ok(m) => Some(m),
                    Err(_) => (&mut f1).await.ok(),
                },
            }
        }
        _ => {
            let futs: Vec<_> = clients
                .iter()
                .map(|c| {
                    Box::pin(async move { c.query_name(name, record_type).await.map_err(|_| ()) })
                })
                .collect();
            futures::future::select_ok(futs).await.ok().map(|(m, _)| m)
        }
    }
}

impl Resolver {
    /// Attach a shared runtime [`SystemHosts`] store before publishing this
    /// resolver.
    pub fn with_system_hosts(mut self, system_hosts: Option<Arc<SystemHosts>>) -> Self {
        self.set_system_hosts(system_hosts);
        self
    }

    /// Install a shared runtime [`SystemHosts`] store in place before
    /// publishing this resolver.
    pub fn set_system_hosts(&mut self, system_hosts: Option<Arc<SystemHosts>>) {
        self.system_hosts = system_hosts;
    }

    /// Follow a mihomo-style hosts alias chain across the YAML `hosts:` trie
    /// and optional runtime [`SystemHosts`] store.
    ///
    /// YAML wins as a whole entry at every hop (including wildcards and
    /// redirects); system hosts is consulted only when YAML misses at the
    /// current name. Config parsing rejects cycles; the depth guard is a
    /// defensive backstop for programmatically-built tries passed to the public
    /// constructors.
    pub(crate) fn lookup_hosts_entry<'a>(&'a self, host: &str) -> Option<HostsLookup<'a>> {
        if !self.use_hosts {
            return None;
        }
        let mut current = host;
        let mut terminal_alias = None;
        for _ in 0..64 {
            match self.hosts.search(current) {
                Some(HostEntry::Addresses(ips)) => {
                    return Some(HostsLookup::Addresses(HostsIps::Borrowed(ips.as_slice())));
                }
                Some(HostEntry::Alias(alias)) => {
                    terminal_alias = Some(alias.as_str());
                    current = alias.as_str();
                }
                None => {
                    if let Some(ips) = self.system_hosts.as_ref().and_then(|sh| sh.lookup(current))
                    {
                        return Some(HostsLookup::Addresses(HostsIps::Shared(ips)));
                    }
                    return terminal_alias.map(HostsLookup::Alias);
                }
            }
        }
        tracing::error!(host, "hosts alias chain exceeded 64 entries");
        None
    }

    #[allow(clippy::needless_pass_by_value)] // Vec<SocketAddr> is conventional for public constructors
    pub fn new(
        main_servers: Vec<SocketAddr>,
        fallback_servers: Vec<SocketAddr>,
        mode: DnsMode,
        hosts: impl Into<Arc<DomainTrie<HostEntry>>>,
        use_hosts: bool,
        ipv6: bool,
    ) -> Self {
        let main = Self::build_clients(&main_servers);
        let fallback = if fallback_servers.is_empty() {
            None
        } else {
            Some(Self::build_clients(&fallback_servers))
        };
        Self {
            main,
            fallback,
            cache: DnsCache::new(4096),
            mode,
            hosts: hosts.into(),
            system_hosts: None,
            use_hosts,
            inflight: [DashMap::new(), DashMap::new(), DashMap::new()],
            policy: None,
            response_rules: Vec::new(),
            fallback_filter: None,
            fakeip_v4: None,
            fakeip_v6: None,
            fakeip_skipper: None,
            fakeip_ttl: DEFAULT_FAKE_IP_TTL,
            ipv6,
            direct: None,
        }
    }

    /// Build one UDP `DnsClient` per address. Used by the simple `new()`
    /// constructor and tests.
    fn build_clients(servers: &[SocketAddr]) -> Vec<Arc<DnsClient>> {
        servers
            .iter()
            .map(|addr| Arc::new(DnsClient::udp(*addr)))
            .collect()
    }

    /// Build a `Resolver` from `NameServerUrl` lists with no `#PROXY`
    /// support. Equivalent to
    /// [`Resolver::new_with_bootstrap_with_proxies`] with an empty
    /// registry; convenient for tests and call sites that don't need
    /// proxy-routed DNS.
    #[allow(clippy::too_many_arguments)]
    pub async fn new_with_bootstrap(
        main_urls: Vec<NameServerUrl>,
        fallback_urls: Vec<NameServerUrl>,
        default_ns: Vec<NameServerUrl>,
        mode: DnsMode,
        hosts: impl Into<Arc<DomainTrie<HostEntry>>>,
        use_hosts: bool,
        ipv6: bool,
        policy: Option<NameserverPolicy>,
        fallback_filter: Option<FallbackFilter>,
    ) -> Result<Self, BootstrapError> {
        Self::new_with_bootstrap_with_proxies(
            main_urls.into_iter().map(Into::into).collect(),
            fallback_urls.into_iter().map(Into::into).collect(),
            default_ns.into_iter().map(Into::into).collect(),
            mode,
            hosts,
            use_hosts,
            ipv6,
            policy,
            fallback_filter,
            &HashMap::new(),
            false,
        )
        .await
    }

    /// Build a `Resolver` from structured nameserver entries, running a
    /// bootstrap DNS lookup for any encrypted upstream that uses a
    /// hostname.
    ///
    /// `proxy_registry` resolves any `#PROXY` references on plain
    /// (`udp://`/`tcp://`) entries (issue #67 phase 2). Pass an empty map
    /// when proxies aren't yet built — entries that reference proxies
    /// will then be rejected with `BootstrapError::UnknownProxy`.
    ///
    /// `skip_bootstrap` is for offline validation (`-t`): all structural
    /// checks still run, but the bootstrap lookups are skipped and each
    /// hostname upstream is built against a placeholder address instead —
    /// validation must not perform network I/O (issue #716), and the
    /// resulting resolver is never queried because the process exits.
    #[allow(clippy::too_many_arguments)]
    pub async fn new_with_bootstrap_with_proxies(
        main_urls: Vec<NameServerEntry>,
        fallback_urls: Vec<NameServerEntry>,
        default_ns: Vec<NameServerEntry>,
        mode: DnsMode,
        hosts: impl Into<Arc<DomainTrie<HostEntry>>>,
        use_hosts: bool,
        ipv6: bool,
        policy: Option<NameserverPolicy>,
        fallback_filter: Option<FallbackFilter>,
        proxy_registry: &HashMap<SmolStr, Arc<dyn meow_common::Proxy>>,
        skip_bootstrap: bool,
    ) -> Result<Self, BootstrapError> {
        // ── Validate proxy references up front so misconfig fails loud.
        // `default_ns` entries are forbidden from carrying a proxy tag —
        // they are the bootstrap path that resolves the proxy server's own
        // hostname, so routing them through a proxy would create the
        // chicken-and-egg loop ADR-0012 warns about.
        for entry in &default_ns {
            if let Some(p) = entry.proxy.as_ref() {
                return Err(BootstrapError::UnknownProxy {
                    nameserver: entry.url.to_string(),
                    proxy: format!("{p} (default-nameserver may not use #PROXY or ?proxy=)"),
                });
            }
        }
        for entry in main_urls.iter().chain(fallback_urls.iter()) {
            if let Some(p) = entry.proxy.as_ref() {
                if !proxy_registry.contains_key(p.as_str()) {
                    return Err(BootstrapError::UnknownProxy {
                        nameserver: entry.url.to_string(),
                        proxy: p.clone(),
                    });
                }
                continue;
            }
            // Migration aid: `#name` on a tls:///https:// entry is SNI
            // here, not a proxy name — a config migrated from mihomo that
            // meant `#X` as a proxy tag silently loses its routing intent
            // when `X` happens to be a real proxy name. Warn loudly so the
            // user can switch to `?proxy=X`.
            let sni = match &entry.url {
                NameServerUrl::Tls { sni, .. }
                | NameServerUrl::Https { sni, .. }
                | NameServerUrl::Quic { sni, .. } => sni.as_str(),
                _ => continue,
            };
            if proxy_registry.contains_key(sni) {
                tracing::warn!(
                    "nameserver '{entry}' looks like it tags proxy '{sni}' with '#': \
                     `#X` on encrypted entries is SNI — did you mean `?proxy=X`?",
                    entry = entry.url
                );
            }
        }

        // Split out the bare URLs (for the existing match-arm helpers
        // below) and a parallel proxy-handle vector (Some when the entry
        // carried a validated #PROXY tag).
        let resolve_proxy =
            |entries: &[NameServerEntry]| -> Vec<Option<Arc<dyn meow_common::Proxy>>> {
                entries
                    .iter()
                    .map(|e| {
                        e.proxy
                            .as_ref()
                            .and_then(|p| proxy_registry.get(p.as_str()).cloned())
                    })
                    .collect()
            };
        let main_proxies = resolve_proxy(&main_urls);
        let fallback_proxies = resolve_proxy(&fallback_urls);
        let main_urls: Vec<NameServerUrl> = main_urls.into_iter().map(|e| e.url).collect();
        let fallback_urls: Vec<NameServerUrl> = fallback_urls.into_iter().map(|e| e.url).collect();
        let default_ns: Vec<NameServerUrl> = default_ns.into_iter().map(|e| e.url).collect();
        // Step 1: default nameservers are themselves the bootstrap roots, so
        // every entry must use an IP literal regardless of transport.
        for ns in &default_ns {
            if ns.needs_bootstrap().is_some() {
                return Err(BootstrapError::DefaultNameserverNotPlain {
                    entry: ns.to_string(),
                });
            }
        }

        // Step 2: Collect all URLs that need bootstrap (main + fallback only).
        // Policy resolvers are pre-built by the caller with IP literals.
        let mut hostnames_needing_bootstrap: BTreeSet<String> = BTreeSet::new();
        let mut first_encrypted_with_hostname: Option<String> = None;
        for (url, proxy) in main_urls
            .iter()
            .zip(main_proxies.iter())
            .chain(fallback_urls.iter().zip(fallback_proxies.iter()))
        {
            if let Some(host) = url.needs_bootstrap() {
                // A proxied hostname upstream is resolved *remotely* by
                // the proxy (mihomo `newDNSDialer` semantics) — the local
                // bootstrap path never needs its IP, and trying to get one
                // would defeat the point (the name may be unresolvable
                // locally by design).
                if proxy.is_some() {
                    continue;
                }
                if first_encrypted_with_hostname.is_none()
                    && matches!(
                        url,
                        NameServerUrl::Tls { .. }
                            | NameServerUrl::Https { .. }
                            | NameServerUrl::Quic { .. }
                    )
                {
                    first_encrypted_with_hostname = Some(url.to_string());
                }
                hostnames_needing_bootstrap.insert(host.to_string());
            }
        }

        // Step 3: Short-circuit if no bootstrap needed — or defer it
        // entirely under offline validation (`-t`), where no network I/O
        // is allowed. Hostname upstreams get an unreachable placeholder
        // so client construction still succeeds; `-t` exits without ever
        // querying the resolver, so the placeholder is never dialed.
        let resolved_map: HashMap<String, IpAddr> = if hostnames_needing_bootstrap.is_empty() {
            HashMap::new()
        } else if skip_bootstrap {
            for host in &hostnames_needing_bootstrap {
                tracing::debug!("offline validation: deferred DNS bootstrap for '{host}'");
            }
            // RFC 5737 TEST-NET-1 — strictly unroutable, unlike
            // UNSPECIFIED which aliases to localhost on POSIX stacks.
            let placeholder = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
            hostnames_needing_bootstrap
                .iter()
                .map(|host| (host.clone(), placeholder))
                .collect()
        } else {
            // Step 4: Build throwaway bootstrap clients. When `default-nameserver`
            // is configured, use it. When absent, fall back to the system
            // resolvers (mihomo reads /etc/resolv.conf here rather than erroring).
            let bootstrap_clients: Vec<Arc<DnsClient>> = if default_ns.is_empty() {
                let system = system_nameservers().await;
                tracing::warn!(
                    "default-nameserver not configured; bootstrapping '{}' via system DNS ({} server(s) from /etc/resolv.conf or hardcoded fallback)",
                    first_encrypted_with_hostname.as_deref().unwrap_or("?"),
                    system.len(),
                );
                system
                    .into_iter()
                    .map(|addr| Arc::new(DnsClient::udp(addr).with_timeout(Duration::from_secs(3))))
                    .collect()
            } else {
                default_ns
                    .iter()
                    .map(|ns| {
                        Arc::new(
                            Self::build_resolver_client(ns, &HashMap::new(), None)
                                .with_timeout(Duration::from_secs(3)),
                        )
                    })
                    .collect()
            };

            // Resolve sequentially — fail-fast on first failure. Bootstrap
            // is deliberately dual-stack and **ignores the `ipv6`
            // preference** (the `true` below is not a placeholder): a
            // hostname-based encrypted upstream must be reachable at boot
            // even when its name only has an AAAA record, so filtering
            // v6 answers here by the user's `ipv6: false` would make such
            // upstreams unbootstrappable. The `ipv6` flag governs
            // resolution for proxied/direct traffic, not DNS
            // infrastructure connectivity.
            let mut map = HashMap::new();
            for host in &hostnames_needing_bootstrap {
                let (set, err) = query_pool_set(
                    &bootstrap_clients,
                    host,
                    QueryFamilies::BOTH,
                    true,
                    UpstreamRouting::All,
                )
                .await;
                let first = set.and_then(|set| set.positive_ips().into_iter().next());
                match first {
                    Some(ip) => {
                        map.insert(host.clone(), ip);
                    }
                    // The upstream failure is the honest `source` — e.g.
                    // "io: Too many open files" beats a context-less
                    // "no addresses returned" when bootstrap is the thing
                    // that ran out of fds (#682).
                    None => {
                        return Err(BootstrapError::CannotResolve {
                            host: host.clone(),
                            source: err.map_or_else(
                                || "no addresses returned".into(),
                                |e| -> BoxError { Box::new(e) },
                            ),
                        });
                    }
                }
            }
            map
        };

        // Steps 5 & 6: Build main + fallback — one resolver per URL for parallel dispatch.
        let main: Vec<Arc<DnsClient>> = main_urls
            .iter()
            .zip(main_proxies)
            .map(|(url, proxy)| Self::build_single_resolver_with_proxy(url, &resolved_map, proxy))
            .collect();
        let fallback = if fallback_urls.is_empty() {
            None
        } else {
            Some(
                fallback_urls
                    .iter()
                    .zip(fallback_proxies)
                    .map(|(url, proxy)| {
                        Self::build_single_resolver_with_proxy(url, &resolved_map, proxy)
                    })
                    .collect(),
            )
        };

        Ok(Self {
            main,
            fallback,
            cache: DnsCache::new(4096),
            mode,
            hosts: hosts.into(),
            system_hosts: None,
            use_hosts,
            inflight: [DashMap::new(), DashMap::new(), DashMap::new()],
            policy,
            response_rules: Vec::new(),
            fallback_filter,
            fakeip_v4: None,
            fakeip_v6: None,
            fakeip_skipper: None,
            fakeip_ttl: DEFAULT_FAKE_IP_TTL,
            ipv6,
            direct: None,
        })
    }

    pub fn ipv6_enabled(&self) -> bool {
        self.ipv6
    }

    /// The nameserver-policy matcher built from `dns.nameserver-policy`,
    /// `None` when the section was absent. Read-only — policy entries are
    /// immutable for the resolver's lifetime.
    pub fn nameserver_policy(&self) -> Option<&NameserverPolicy> {
        self.policy.as_ref()
    }

    /// Build a single `DnsClient` for one `NameServerUrl`, using `resolved`
    /// to substitute hostnames that needed bootstrap. Pass an empty map for
    /// IP-literal URLs (no hostname substitution needed).
    pub fn build_single_resolver(
        url: &NameServerUrl,
        resolved: &HashMap<String, IpAddr>,
    ) -> Arc<DnsClient> {
        Self::build_single_resolver_with_proxy(url, resolved, None)
    }

    /// Like [`Resolver::build_single_resolver`] but also attaches an optional
    /// proxy adapter so queries route via `proxy.dial_tcp` (issue #67
    /// phase 2). Pass `None` to get the unrouted client.
    ///
    /// A proxied upstream whose configured address is a **hostname** keeps
    /// the hostname in `DnsClient::proxy_target` (remote resolution by the
    /// proxy) and gets an unroutable placeholder `SocketAddr` — nothing
    /// ever dials it because every proxied exchange goes through
    /// `proxy.dial_tcp` with `Metadata.host` = the domain.
    pub fn build_single_resolver_with_proxy(
        url: &NameServerUrl,
        resolved: &HashMap<String, IpAddr>,
        proxy: Option<Arc<dyn meow_common::Proxy>>,
    ) -> Arc<DnsClient> {
        Arc::new(Self::build_resolver_client(url, resolved, proxy))
    }

    fn build_resolver_client(
        url: &NameServerUrl,
        resolved: &HashMap<String, IpAddr>,
        proxy: Option<Arc<dyn meow_common::Proxy>>,
    ) -> DnsClient {
        let (socket_addr, proxy_target) = match url {
            NameServerUrl::Udp { addr, port }
            | NameServerUrl::Tcp { addr, port }
            | NameServerUrl::Tls { addr, port, .. }
            | NameServerUrl::Https { addr, port, .. }
            | NameServerUrl::Quic { addr, port, .. } => {
                let proxy_target = match (addr, proxy.is_some()) {
                    (HostOrIp::Host(host), true) => Some((Arc::from(host.as_str()), *port)),
                    _ => None,
                };
                let ip = match addr {
                    HostOrIp::Ip(ip) => *ip,
                    // A proxied hostname's dial target lives in
                    // `proxy_target` — `proxy_dial` consults it first and
                    // this socket addr is never dialed, so it always gets
                    // the TEST-NET-1 placeholder even when `resolved`
                    // happens to carry a real IP for the same name (a
                    // non-proxied entry may share the hostname).
                    HostOrIp::Host(_) if proxy_target.is_some() => {
                        IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))
                    }
                    HostOrIp::Host(host) => resolved.get(host).copied().unwrap_or_else(|| {
                        // Reaching this arm is a bug — non-proxied
                        // hostnames were either resolved in the bootstrap
                        // map or rejected upstream, and proxied ones took
                        // the placeholder arm above. RFC 5737 TEST-NET-1:
                        // strictly unroutable, so a bug that reaches a
                        // *direct* dial fails fast rather than silently
                        // contacting 0.0.0.0/localhost.
                        debug_assert!(
                            proxy.is_some(),
                            "non-proxied nameserver hostname '{host}' escaped bootstrap"
                        );
                        IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))
                    }),
                };
                (SocketAddr::new(ip, *port), proxy_target)
            }
            NameServerUrl::System => {
                let client = DnsClient::system();
                // The structured parser rejects this combination. Keep a
                // programmatically supplied adapter attached so the exchange
                // fails explicitly instead of silently falling back to a
                // direct system-network query.
                return match proxy {
                    Some(p) => client.with_proxy(p),
                    None => client,
                };
            }
            NameServerUrl::RCode { code, .. } => {
                let client = DnsClient::rcode(*code);
                let client = match proxy {
                    Some(p) => client.with_proxy(p),
                    None => client,
                };
                return client;
            }
        };
        let label = encrypted_upstream_label(url);
        let client = match url {
            NameServerUrl::Udp { .. } => DnsClient::udp(socket_addr),
            NameServerUrl::Tcp { .. } => DnsClient::tcp(socket_addr),
            NameServerUrl::Tls { sni, .. } => {
                #[cfg(feature = "encrypted")]
                {
                    DnsClient::dot(socket_addr, sni)
                }
                #[cfg(not(feature = "encrypted"))]
                {
                    let _ = sni;
                    panic!(
                        "nameserver uses scheme 'tls' which requires the 'encrypted' \
                        Cargo feature; rebuild with --features encrypted"
                    )
                }
            }
            NameServerUrl::Https { sni, path, h3, .. } => {
                #[cfg(feature = "quic-dns")]
                {
                    match h3 {
                        H3Policy::Off => DnsClient::doh(socket_addr, sni, path),
                        H3Policy::Prefer => DnsClient::doh3(socket_addr, sni, path),
                        H3Policy::Force => DnsClient::doh3_force(socket_addr, sni, path),
                    }
                }
                #[cfg(all(feature = "encrypted", not(feature = "quic-dns")))]
                {
                    let _ = h3;
                    if h3.is_enabled() {
                        panic!(
                            "nameserver requests HTTP/3 (prefer-h3 / ?h3=) which requires \
                            the 'quic-dns' Cargo feature; rebuild with --features quic-dns"
                        );
                    }
                    DnsClient::doh(socket_addr, sni, path)
                }
                #[cfg(not(feature = "encrypted"))]
                {
                    let _ = (sni, path, h3);
                    panic!(
                        "nameserver uses scheme 'https' which requires the 'encrypted' \
                        Cargo feature; rebuild with --features encrypted"
                    )
                }
            }
            NameServerUrl::Quic { sni, .. } => {
                #[cfg(feature = "quic-dns")]
                {
                    DnsClient::doq(socket_addr, sni)
                }
                #[cfg(not(feature = "quic-dns"))]
                {
                    let _ = sni;
                    panic!(
                        "nameserver uses scheme 'quic' which requires the 'quic-dns' \
                        Cargo feature; rebuild with --features quic-dns"
                    )
                }
            }
            NameServerUrl::System | NameServerUrl::RCode { .. } => {
                unreachable!("address-free nameservers return before socket client construction")
            }
        };
        let client = match label {
            Some(label) => client.with_upstream_label(label),
            None => client,
        };
        match (proxy, proxy_target) {
            (Some(p), Some((host, port))) => client.with_proxy(p).with_proxy_target(host, port),
            (Some(p), None) => client.with_proxy(p),
            (None, _) => client,
        }
    }

    /// Resolve `host` through bootstrap-safe sources only: `hosts:` and the
    /// shared cache first, then the applicable policy/main/fallback tiers
    /// with every proxied client removed. The tier pass bypasses
    /// single-flight and never writes the shared cache — the caller may be
    /// the outer lookup for this same name — and it runs under the global
    /// DNS socket scope because upstream connections are shared resolver
    /// plumbing, not the dialing node's egress. `None` means the bootstrap
    /// sources produced no usable positive answer; whether to try the system
    /// resolver is the caller's decision.
    pub(crate) async fn resolve_ips_bootstrap_only(
        &self,
        host: &str,
        ip_version: meow_common::IpVersion,
    ) -> Option<Vec<IpAddr>> {
        // Perform ONE hosts lookup so a concurrent system-hosts refresh cannot
        // split the local address check from the redirect target name.
        let lookup_host = match self.lookup_hosts_entry(host) {
            Some(HostsLookup::Addresses(ips)) => {
                if let Some(matched) = self
                    .filter_enabled_ips(&ips)
                    .and_then(|enabled| filter_bootstrap_ip_version(enabled, ip_version))
                {
                    return Some(matched);
                }
                // Wrong-family-only hosts pin (e.g. IPv6-only entry under
                // `ip-version: ipv4`): fall through rather than short-circuiting
                // straight to the system resolver (issue #1077).
                host
            }
            Some(HostsLookup::Alias(alias)) => alias,
            None => host,
        };
        self.resolve_ips_bootstrap_only_after_hosts(lookup_host, ip_version)
            .await
    }

    async fn resolve_ips_bootstrap_only_after_hosts(
        &self,
        lookup_host: &str,
        ip_version: meow_common::IpVersion,
    ) -> Option<Vec<IpAddr>> {
        let want = self.bootstrap_want_families(ip_version);
        if want.is_empty() {
            return None;
        }
        let mut missing = want;
        if let Some(cached) = self.cache.get_lookup(lookup_host) {
            if let Some(matched) = self
                .filter_enabled_ips(&cached.ips)
                .and_then(|enabled| filter_bootstrap_ip_version(enabled, ip_version))
            {
                return Some(matched);
            }
            // Do not re-query a family the cache already proves definitively
            // negative (fresh NODATA/NXDOMAIN), but fall through to unproxied
            // bootstrap tiers for any requested family that is still uncached
            // (issue #1077).
            if cached.v4.is_fresh() {
                missing = missing.minus(QueryFamilies::IPV4);
            }
            if cached.v6.is_fresh() {
                missing = missing.minus(QueryFamilies::IPV6);
            }
            if missing.is_empty() {
                return None;
            }
        }
        self.resolve_ips_bootstrap_tiers(lookup_host, ip_version, missing)
            .await
    }

    fn bootstrap_want_families(&self, ip_version: meow_common::IpVersion) -> QueryFamilies {
        match ip_version {
            meow_common::IpVersion::Ipv6 if self.ipv6 => QueryFamilies::IPV6,
            meow_common::IpVersion::Ipv6 => QueryFamilies::NONE,
            meow_common::IpVersion::Dual
            | meow_common::IpVersion::Ipv4Prefer
            | meow_common::IpVersion::Ipv6Prefer
                if self.ipv6 =>
            {
                QueryFamilies::BOTH
            }
            _ => QueryFamilies::IPV4,
        }
    }

    async fn resolve_ips_bootstrap_tiers(
        &self,
        lookup_host: &str,
        ip_version: meow_common::IpVersion,
        want: QueryFamilies,
    ) -> Option<Vec<IpAddr>> {
        let budget = bootstrap_tier_budget();
        if budget.is_zero() {
            return None;
        }
        // The outer query may already hold this name's single-flight
        // entry. Run the tiers directly so this lookup neither waits on
        // that entry nor publishes its bootstrap answer to the shared cache.
        let bootstrap = meow_common::dialer_opts_scope(
            meow_common::DialerOpts::global_only(),
            meow_common::brutal_carrier_scope(
                None,
                self.pipeline_inner_tier_bounded(
                    lookup_host,
                    want,
                    UpstreamRouting::UnproxiedOnly,
                    Some(bootstrap_per_tier_budget(
                        budget,
                        self.bootstrap_tier_count(lookup_host),
                    )),
                ),
            ),
        );
        let Ok((set, _)) = tokio::time::timeout(budget, bootstrap).await else {
            return None;
        };
        set.and_then(|set| self.filter_enabled_ips(&set.positive_ips()))
            .and_then(|ips| filter_bootstrap_ip_version(ips, ip_version))
    }

    /// Resolve `host` to every enabled address.
    ///
    /// `Ok(Some(ips))` — at least one dialable address; `Ok(None)` — the
    /// lookup completed but the name is unresolvable (definitive negative
    /// or exhausted cache); `Err` — the lookup itself *failed*: no
    /// upstream produced a complete answer. The `Err` arm carries the
    /// upstream failure's `io::Error` — including `raw_os_error` — so a
    /// local `EMFILE` while opening the resolver socket reaches
    /// `is_local_resource_error` intact instead of decaying into a
    /// "host unresolvable" member-health failure (#682).
    pub async fn resolve_ips(&self, host: &str) -> io::Result<Option<Vec<IpAddr>>> {
        if meow_common::socket_protect::in_dns_via_proxy_dial() {
            if let Some(ips) = self
                .resolve_ips_bootstrap_only(
                    host,
                    meow_common::socket_protect::requested_ip_version(),
                )
                .await
            {
                return Ok(Some(ips));
            }
            let mut ips: Vec<IpAddr> = tokio::net::lookup_host((host, 0u16))
                .await?
                .map(|addr| addr.ip())
                .collect();
            ips.sort();
            ips.dedup();
            // The same family gate as every other `resolve_ips` exit:
            // under `ipv6: false` an AAAA answer from the system resolver
            // must not leak into the adapter's dial set, and a fully
            // filtered answer is `None`, not `Some(vec![])`.
            return Ok(self.filter_enabled_ips(&ips));
        }
        self.resolve_ips_unfenced(host).await
    }

    /// [`Self::resolve_ips`] with the DNS-via-proxy fence bypassed — the
    /// proxy-server path only. See [`Self::resolve_ips_for_proxy_server`].
    async fn resolve_ips_unfenced(&self, host: &str) -> io::Result<Option<Vec<IpAddr>>> {
        let lookup_host = match self.lookup_hosts_entry(host) {
            Some(HostsLookup::Addresses(ips)) => {
                // Review issue E: a hosts entry that has no *enabled* IPs
                // (e.g. v6-only under `ipv6: false`) must NOT short-circuit
                // to `None` — fall through to upstream so DirectAdapter can
                // still reach a host that the hosts file only pins for the
                // other family.
                if let Some(enabled) = self.filter_enabled_ips(&ips) {
                    conn_note!(Dns, "hosts: {host} → {}", IpList(&enabled));
                    return Ok(Some(enabled));
                }
                host
            }
            Some(HostsLookup::Alias(alias)) => alias,
            None => host,
        };
        self.resolve_ips_unfenced_after_hosts(lookup_host).await
    }

    async fn resolve_ips_unfenced_after_hosts(
        &self,
        lookup_host: &str,
    ) -> io::Result<Option<Vec<IpAddr>>> {
        let required = if self.ipv6 {
            QueryFamilies::BOTH
        } else {
            QueryFamilies::IPV4
        };
        // Only query the families the cache cannot already answer. Fresh
        // families (Answer or NoData) are dropped from the query set so a
        // short-TTL AAAA re-query doesn't redundantly re-fetch a still-fresh A.
        //
        // We must NOT short-circuit when *some* enabled IPs are cached but a
        // required family is still `Miss` — doing so would starve
        // `DirectAdapter` of the missing family's addresses and remove its
        // connection-fallback capability (e.g. A cached, AAAA not yet queried
        // → only IPv4 returned → IPv6 fallback lost).
        let mut want = required;
        if let Some(cached) = self.cache.get_lookup(lookup_host) {
            if cached.v4.is_fresh() && required.contains(QueryFamilies::IPV4) {
                want = want.minus(QueryFamilies::IPV4);
            }
            if cached.v6.is_fresh() && required.contains(QueryFamilies::IPV6) {
                want = want.minus(QueryFamilies::IPV6);
            }
        }
        // A pipeline failure is deferred, not returned immediately: a sibling
        // family already fresh in the cache may still produce a usable
        // answer below. The error is only reported when nothing else can.
        let mut lookup_err: Option<io::Error> = None;
        let pipeline_set = if want.is_empty() {
            None
        } else {
            match self.run_pipeline(lookup_host, want).await {
                Ok(set) => set,
                Err(e) => {
                    lookup_err = Some(e.to_io());
                    None
                }
            }
        };
        // Prefer the pipeline's own result over re-reading the shared
        // cache: the entry can be LRU-evicted (1024 forward entries under
        // load) between the merge and a re-read, which would turn a
        // just-successful lookup into "host unresolvable" (review H3).
        // A full-set, definitive result covers every required family, so
        // it is returned directly; anything less definitive (a subset
        // result — some family was already fresh in the cache — or a
        // partial failure) is combined with the cache below.
        if let Some(set) = &pipeline_set {
            if want == required {
                if let Some(enabled) = self.filter_enabled_ips(&set.positive_ips()) {
                    return Ok(Some(enabled));
                }
                if set.is_definitive_negative(want) {
                    // Every required family answered definitively (no
                    // usable addresses) — the name is genuinely
                    // unresolvable.
                    return Ok(None);
                }
            }
        }
        // Re-read the cache to merge the families that were already fresh
        // (not re-queried) with the freshly queried ones.
        if let Some(cached) = self.cache.get_lookup(lookup_host) {
            if let Some(enabled) = self.filter_enabled_ips(&cached.ips) {
                if want.is_empty() {
                    conn_note!(Dns, "Cached: {lookup_host} → {}", IpList(&enabled));
                }
                return Ok(Some(enabled));
            }
            // No usable IPs. If every required family is now fresh (cached or
            // just queried), the name is genuinely unresolvable — return `None`
            // rather than looping or masking the negative as a transient fail.
            let all_required_fresh = (!required.contains(QueryFamilies::IPV4)
                || cached.v4.is_fresh())
                && (!required.contains(QueryFamilies::IPV6) || cached.v6.is_fresh());
            if all_required_fresh {
                return Ok(None);
            }
        }
        // The cache re-read missed (e.g. the entry was evicted between the
        // merge and the read). If the pipeline still produced addresses for
        // the families it queried, hand those back rather than reporting the
        // host unresolvable.
        if let Some(set) = &pipeline_set {
            if let Some(enabled) = self.filter_enabled_ips(&set.positive_ips()) {
                return Ok(Some(enabled));
            }
        }
        match lookup_err {
            Some(e) => Err(e),
            None => Ok(None),
        }
    }

    /// [`Self::resolve_ips`] restricted to answers this resolver already
    /// holds — the `hosts:` trie and the DNS cache. Never queries an
    /// upstream, so it can never dial a proxy.
    ///
    /// This is the answer offered when the host-resolver hook is re-entered
    /// (a `#PROXY` nameserver dialing the very proxy whose server hostname
    /// is being looked up). Going upstream there would re-enter the resolver
    /// and stall on its own single-flight entry; returning what is already
    /// known keeps `hosts:` mappings and warm cache entries authoritative
    /// for proxy-server hostnames even on that path.
    pub fn resolve_ips_local(&self, host: &str) -> Option<Vec<IpAddr>> {
        self.resolve_ips_local_with_hosts(host, self.lookup_hosts_entry(host))
            .ok()
    }

    fn resolve_ips_local_with_hosts<'a>(
        &'a self,
        host: &'a str,
        hosts: Option<HostsLookup<'a>>,
    ) -> Result<Vec<IpAddr>, &'a str> {
        let lookup_host = match hosts {
            Some(HostsLookup::Addresses(ips)) => {
                if let Some(enabled) = self.filter_enabled_ips(&ips) {
                    return Ok(enabled);
                }
                host
            }
            Some(HostsLookup::Alias(alias)) => alias,
            None => host,
        };
        if let Some(cached) = self.cache.get_lookup(lookup_host) {
            if let Some(enabled) = self.filter_enabled_ips(&cached.ips) {
                return Ok(enabled);
            }
        }
        Err(lookup_host)
    }

    async fn resolve_ips_after_hosts(&self, lookup_host: &str) -> io::Result<Option<Vec<IpAddr>>> {
        if meow_common::socket_protect::in_dns_via_proxy_dial() {
            if let Some(ips) = self
                .resolve_ips_bootstrap_only_after_hosts(
                    lookup_host,
                    meow_common::socket_protect::requested_ip_version(),
                )
                .await
            {
                return Ok(Some(ips));
            }
            let mut ips: Vec<IpAddr> = tokio::net::lookup_host((lookup_host, 0u16))
                .await?
                .map(|addr| addr.ip())
                .collect();
            ips.sort();
            ips.dedup();
            return Ok(self.filter_enabled_ips(&ips));
        }
        self.resolve_ips_unfenced_after_hosts(lookup_host).await
    }

    /// Evaluate a hosts override for UDP routing from a single hosts lookup so
    /// a concurrent runtime system-hosts refresh cannot split override presence
    /// from address resolution.
    pub async fn resolve_hosts_override(&self, host: &str) -> HostsOverride {
        let lookup_host = match self.lookup_hosts_entry(host) {
            None => return HostsOverride::None,
            Some(HostsLookup::Addresses(ips)) => {
                if let Some(ip) = ips.iter().copied().find(|&ip| self.is_enabled_ip(ip)) {
                    conn_note!(Dns, "hosts: {host} → {}", IpList(&[ip]));
                    return HostsOverride::Resolved(ip);
                }
                // Matches `resolve_ips_unfenced` (Review issue E): a hosts
                // entry carrying only disabled-family IPs (e.g. IPv6-only under
                // `ipv6: false`) falls through to cache/upstream for `host`
                // without re-entering hosts.
                host
            }
            Some(HostsLookup::Alias(alias)) => alias,
        };
        match self.resolve_ips_after_hosts(lookup_host).await {
            Ok(Some(ips)) => match ips.into_iter().next() {
                Some(ip) => HostsOverride::Resolved(ip),
                None => HostsOverride::NoEnabledAddress,
            },
            Ok(None) => HostsOverride::NoEnabledAddress,
            Err(e) => {
                debug!("hosts override {host} -> {lookup_host} dropped upstream error: {e}");
                HostsOverride::NoEnabledAddress
            }
        }
    }

    /// [`Self::resolve_ips`] first address. Same `Ok`/`Err` contract —
    /// `Err` keeps the upstream failure's `io::Error` (errno intact, #682).
    pub async fn resolve_ip(&self, host: &str) -> io::Result<Option<IpAddr>> {
        Ok(self
            .resolve_ips(host)
            .await?
            .and_then(|ips| ips.into_iter().next()))
    }

    /// Resolve a **proxy server** hostname (`meow_common::HostResolver` hook
    /// path) with one level of fence exemption.
    ///
    /// The dedicated `dns.proxy-server-nameserver` resolver has its own
    /// single-flight entries and preserves its configured upstream routing,
    /// cache and error behavior inside a DNS-via-proxy dial.
    /// [`meow_common::socket_protect::in_proxy_server_resolution`] bounds
    /// the exemption to one level.
    pub async fn resolve_ips_for_proxy_server(
        &self,
        host: &str,
    ) -> io::Result<Option<Vec<IpAddr>>> {
        if meow_common::socket_protect::in_dns_via_proxy_dial()
            && !meow_common::socket_protect::in_proxy_server_resolution()
        {
            return meow_common::socket_protect::proxy_server_resolution_scope(
                self.resolve_ips_unfenced(host),
            )
            .await;
        }
        self.resolve_ips(host).await
    }

    /// [`Self::resolve_ips_for_proxy_server`] first address.
    pub async fn resolve_ip_for_proxy_server(&self, host: &str) -> io::Result<Option<IpAddr>> {
        Ok(self
            .resolve_ips_for_proxy_server(host)
            .await?
            .and_then(|ips| ips.into_iter().next()))
    }

    /// Best-effort resolution for the pre-resolve hint paths (`dst_ip`
    /// seeding). Callers have no error destination — the errno-bearing
    /// failure re-surfaces on the real dial's own `resolve_ips`, so the
    /// `Err` arm decays to `None` here (logged at debug so a persistent
    /// local-resource failure is still visible in traces).
    pub async fn resolve_ip_real(&self, host: &str) -> Option<IpAddr> {
        match self.resolve_ip(host).await {
            Ok(ip) => ip,
            Err(e) => {
                debug!("pre-resolve hint for {host} dropped upstream error: {e}");
                None
            }
        }
    }

    pub async fn lookup_ipv4(&self, host: &str) -> Option<IpAddr> {
        self.lookup_ipv4_with_ttl(host).await.map(|(ip, _)| ip)
    }

    /// Like [`Self::lookup_ipv4`], but also returns the TTL the answer should
    /// carry: the fake-IP TTL for synthesised addresses, the entry's remaining
    /// lifetime for cache hits, and the upstream's (clamped) TTL for fresh
    /// lookups. Hosts-trie hits get [`HOSTS_ANSWER_TTL`] — static mappings
    /// have no upstream TTL to honor.
    pub async fn lookup_ipv4_with_ttl(&self, host: &str) -> Option<(IpAddr, Duration)> {
        match self.lookup_ipv4_result(host).await {
            AddressLookupResult::Answer(ip, ttl) => Some((ip, ttl)),
            AddressLookupResult::NoData
            | AddressLookupResult::NxDomain
            | AddressLookupResult::UpstreamError(_)
            | AddressLookupResult::Failed => None,
        }
    }

    /// The synchronously-decidable prefix of [`Self::lookup_ipv4_result`]:
    /// hosts trie, fake-IP synthesis, and fresh cache entries. The DNS
    /// serve loop uses this to answer warm queries inline instead of
    /// queueing them behind slow upstream lookups (issue #515).
    #[cfg(test)]
    pub(crate) fn lookup_ipv4_local<'a>(&'a self, host: &'a str) -> LocalLookup<'a> {
        self.lookup_ipv4_local_with_hosts(host, self.lookup_hosts_entry(host))
    }

    pub(crate) fn lookup_ipv4_local_with_hosts<'a>(
        &'a self,
        host: &'a str,
        hosts: Option<HostsLookup<'a>>,
    ) -> LocalLookup<'a> {
        match hosts {
            Some(HostsLookup::Addresses(ips)) => {
                return LocalLookup::Decided(
                    ips.iter()
                        .find(|ip| ip.is_ipv4())
                        .copied()
                        .map_or(AddressLookupResult::NoData, |ip| {
                            AddressLookupResult::Answer(ip, HOSTS_ANSWER_TTL)
                        }),
                );
            }
            Some(HostsLookup::Alias(alias)) => {
                return LocalLookup::Upstream(alias);
            }
            None => {}
        }
        // Fake-IP mode: synthesise from the v4 pool unless the skipper says
        // bypass. The hosts trie above still wins — explicit user mappings
        // never get rewritten to a fake address.
        if self.mode == DnsMode::FakeIp {
            if let Some(pool) = &self.fakeip_v4 {
                if !self.skipper_bypasses(host) {
                    return LocalLookup::Decided(AddressLookupResult::Answer(
                        pool.lookup(host),
                        self.fakeip_ttl,
                    ));
                }
            }
        }
        if let Some(hit) = self.fresh_family_hit(host, QueryFamilies::IPV4) {
            return LocalLookup::Decided(hit);
        }
        LocalLookup::Upstream(host)
    }

    pub(crate) async fn lookup_ipv4_result(&self, host: &str) -> AddressLookupResult {
        self.lookup_ipv4_result_with_hosts(host, self.lookup_hosts_entry(host))
            .await
    }

    pub(crate) async fn lookup_ipv4_result_with_hosts(
        &self,
        host: &str,
        hosts: Option<HostsLookup<'_>>,
    ) -> AddressLookupResult {
        let target = match self.lookup_ipv4_local_with_hosts(host, hosts) {
            LocalLookup::Decided(r) => return r,
            LocalLookup::Upstream(name) => name,
        };
        self.lookup_real_with_ttl(target, RecordType::A).await
    }

    pub async fn lookup_ipv6(&self, host: &str) -> Option<IpAddr> {
        self.lookup_ipv6_with_ttl(host).await.map(|(ip, _)| ip)
    }

    /// AAAA counterpart of [`Self::lookup_ipv4_with_ttl`] — same TTL contract.
    pub async fn lookup_ipv6_with_ttl(&self, host: &str) -> Option<(IpAddr, Duration)> {
        match self.lookup_ipv6_result(host).await {
            AddressLookupResult::Answer(ip, ttl) => Some((ip, ttl)),
            AddressLookupResult::NoData
            | AddressLookupResult::NxDomain
            | AddressLookupResult::UpstreamError(_)
            | AddressLookupResult::Failed => None,
        }
    }

    /// The synchronously-decidable prefix of [`Self::lookup_ipv6_result`]:
    /// IPv6-disable short-circuit, hosts trie, fake-IP synthesis, and fresh
    /// cache entries (issue #515).
    #[cfg(test)]
    pub(crate) fn lookup_ipv6_local<'a>(&'a self, host: &'a str) -> LocalLookup<'a> {
        if !self.ipv6 {
            return LocalLookup::Decided(AddressLookupResult::NoData);
        }
        self.lookup_ipv6_local_with_hosts(host, self.lookup_hosts_entry(host))
    }

    pub(crate) fn lookup_ipv6_local_with_hosts<'a>(
        &'a self,
        host: &'a str,
        hosts: Option<HostsLookup<'a>>,
    ) -> LocalLookup<'a> {
        if !self.ipv6 {
            return LocalLookup::Decided(AddressLookupResult::NoData);
        }
        match hosts {
            Some(HostsLookup::Addresses(ips)) => {
                return LocalLookup::Decided(
                    ips.iter()
                        .find(|ip| ip.is_ipv6())
                        .copied()
                        .map_or(AddressLookupResult::NoData, |ip| {
                            AddressLookupResult::Answer(ip, HOSTS_ANSWER_TTL)
                        }),
                );
            }
            Some(HostsLookup::Alias(alias)) => {
                return LocalLookup::Upstream(alias);
            }
            None => {}
        }
        // Fake-IP mode for AAAA: synthesise from the v6 pool if configured.
        // If only a v4 pool is configured (the common case — upstream
        // default is `198.18.0.1/16` only), report NODATA so the server emits
        // a NOERROR with zero answers and clients fall back to IPv4.
        if self.mode == DnsMode::FakeIp {
            if let Some(pool) = &self.fakeip_v6 {
                if !self.skipper_bypasses(host) {
                    return LocalLookup::Decided(AddressLookupResult::Answer(
                        pool.lookup(host),
                        self.fakeip_ttl,
                    ));
                }
            } else if self.fakeip_v4.is_some() && !self.skipper_bypasses(host) {
                // v4-only fake-ip config: suppress AAAA so clients fall back.
                return LocalLookup::Decided(AddressLookupResult::NoData);
            }
        }
        if let Some(hit) = self.fresh_family_hit(host, QueryFamilies::IPV6) {
            return LocalLookup::Decided(hit);
        }
        LocalLookup::Upstream(host)
    }

    pub(crate) async fn lookup_ipv6_result(&self, host: &str) -> AddressLookupResult {
        if !self.ipv6 {
            return AddressLookupResult::NoData;
        }
        self.lookup_ipv6_result_with_hosts(host, self.lookup_hosts_entry(host))
            .await
    }

    pub(crate) async fn lookup_ipv6_result_with_hosts(
        &self,
        host: &str,
        hosts: Option<HostsLookup<'_>>,
    ) -> AddressLookupResult {
        let target = match self.lookup_ipv6_local_with_hosts(host, hosts) {
            LocalLookup::Decided(r) => return r,
            LocalLookup::Upstream(name) => name,
        };
        self.lookup_real_with_ttl(target, RecordType::AAAA).await
    }

    /// Fresh cache hit for one family — `None` when the cache cannot answer
    /// and the caller must run the upstream pipeline.
    fn fresh_family_hit(&self, host: &str, family: QueryFamilies) -> Option<AddressLookupResult> {
        let cached = self.cache.get_lookup(host)?;
        let hit = if family == QueryFamilies::IPV4 {
            &cached.v4
        } else {
            &cached.v6
        };
        match hit {
            FamilyCacheHit::Answer(ips, ttl) => Some(AddressLookupResult::Answer(ips[0], *ttl)),
            FamilyCacheHit::NoData => Some(AddressLookupResult::NoData),
            FamilyCacheHit::NxDomain => Some(AddressLookupResult::NxDomain),
            FamilyCacheHit::Miss => None,
        }
    }

    /// Cache-then-upstream address lookup carrying the answer TTL. A cache hit
    /// for the queried family reports that family's own remaining lifetime
    /// (per-family expiry — review issue D); a cache miss re-queries just that
    /// family through the unified single-flight pipeline and returns the
    /// upstream's clamped TTL. NXDOMAIN is cached per RFC 2308 (aligns with
    /// mihomo `putMsgToCache`), so a cached NXDOMAIN is re-served with its real
    /// rcode instead of collapsing to NODATA — damping DGA/retry-loop load.
    async fn lookup_real_with_ttl(
        &self,
        host: &str,
        record_type: RecordType,
    ) -> AddressLookupResult {
        let family = QueryFamilies::from_record_type(record_type);
        if family.is_empty() {
            return AddressLookupResult::Failed;
        }
        if let Some(hit) = self.fresh_family_hit(host, family) {
            return hit;
        }

        let set = match self.run_pipeline(host, family).await {
            Ok(Some(set)) => set,
            Ok(None) => {
                // A missed single-flight broadcast means the publisher sent
                // and closed before this subscriber subscribed. It has
                // already merged its result into the cache — re-read it here
                // so the missed broadcast doesn't surface as a transient
                // `Failed` (which would make the DNS server return SERVFAIL).
                return self
                    .fresh_family_hit(host, family)
                    .unwrap_or(AddressLookupResult::Failed);
            }
            Err(error) => {
                // The same cache re-read applies here: a concurrent lookup
                // may have populated the entry while this pipeline ran. Only
                // then inspect the failure itself: a validated upstream error
                // response is wire evidence the server relays, while a local
                // transport failure must still become the server's own empty
                // SERVFAIL rather than a fabricated upstream reply.
                if let Some(hit) = self.fresh_family_hit(host, family) {
                    return hit;
                }
                if let Some(message) = error.upstream_error_message() {
                    return AddressLookupResult::UpstreamError(Arc::clone(message));
                }
                return AddressLookupResult::Failed;
            }
        };
        let answer = if family == QueryFamilies::IPV4 {
            &set.v4
        } else {
            &set.v6
        };
        match answer {
            Some(FamilyAnswer::Answer { ips, ttl }) => ips
                .iter()
                .copied()
                .find(|ip| family.contains_ip(*ip))
                .map_or(AddressLookupResult::NoData, |ip| {
                    AddressLookupResult::Answer(ip, *ttl)
                }),
            Some(FamilyAnswer::NoData(_)) => AddressLookupResult::NoData,
            Some(FamilyAnswer::NxDomain(_)) => AddressLookupResult::NxDomain,
            Some(FamilyAnswer::Failed) | None => AddressLookupResult::Failed,
        }
    }

    fn skipper_bypasses(&self, host: &str) -> bool {
        self.fakeip_skipper
            .as_ref()
            .is_some_and(|s| s.should_skip(host))
    }

    /// Keep only addresses a dial can actually use: the enabled address
    /// family, and never an address inside our own fake-IP ranges. An
    /// upstream answer that lands inside a local pool range (a chained
    /// fake-IP resolver sharing the range, or a poisoned answer) is not a
    /// dialable target — handing it out re-enters fake-IP-routed inbounds
    /// and re-sustains the #618 self-dial loop.
    fn filter_enabled_ips(&self, ips: &[IpAddr]) -> Option<Vec<IpAddr>> {
        let ips: Vec<_> = ips
            .iter()
            .copied()
            .filter(|&ip| self.is_enabled_ip(ip))
            .collect();
        (!ips.is_empty()).then_some(ips)
    }

    fn is_enabled_ip(&self, ip: IpAddr) -> bool {
        (self.ipv6 || ip.is_ipv4()) && !self.in_fake_ip_range(ip)
    }

    /// Whether `host` has an explicit hosts entry (a YAML address list or alias
    /// first hop, or a runtime system-hosts entry). This is presence
    /// information only; resolving an alias may still require the ordinary
    /// lookup pipeline when the alias terminates at a name outside the hosts
    /// tables.
    pub fn has_hosts_entry(&self, host: &str) -> bool {
        if !self.use_hosts {
            return false;
        }
        if self.hosts.search(host).is_some() {
            return true;
        }
        self.system_hosts
            .as_ref()
            .is_some_and(|sh| sh.lookup(host).is_some())
    }

    /// Return the first dialable hosts address (YAML or runtime system hosts),
    /// including through YAML aliases. Does not consult the cache or upstreams.
    pub fn lookup_hosts_ip(&self, host: &str) -> Option<IpAddr> {
        self.lookup_hosts_all(host)?
            .iter()
            .copied()
            .find(|&ip| self.is_enabled_ip(ip))
    }

    /// Returns all IPs for `host` from the YAML hosts trie or runtime system
    /// hosts (respecting `use_hosts`), or `None` if neither matches an address
    /// entry.
    ///
    /// Use this in the DNS server to distinguish "no hosts match" (continue to
    /// upstream) from "hosts matched but no IPs of queried family" (return
    /// NOERROR with zero answers per DNS spec).
    pub fn lookup_hosts_all(&self, host: &str) -> Option<HostsIps<'_>> {
        match self.lookup_hosts_entry(host) {
            Some(HostsLookup::Addresses(ips)) => Some(ips),
            Some(HostsLookup::Alias(_)) | None => None,
        }
    }

    /// One unified resolution pipeline parameterized by the queried family set
    /// (review issue J): the old code carried two parallel pipelines —
    /// `do_lookup`/`query_pool`/`try_fallback` for the "every enabled address"
    /// path and `lookup_actual_family`/`query_pool_family`/`try_fallback_family`
    /// for the per-family DNS-server path — and they had already diverged
    /// (single-flight and negative bookkeeping existed in only one each). Both
    /// now share domain-gate → policy → main → fallback, single-flight, and
    /// symmetric negative bookkeeping.
    ///
    /// `want` selects which families to fetch: `BOTH` uses the concurrent
    /// A+AAAA client path (for `resolve_ips`); a single family uses the
    /// per-family client path (for the DNS server's A/AAAA answers, which must
    /// distinguish NXDOMAIN/NODATA). The publisher merges positives and NODATA
    /// into the cache (per-family expiry) before broadcasting; subscribers
    /// receive the same `FamilySet` with the cache already populated.
    ///
    /// The `Err` arm shares the upstream `ClientError` unchanged. Callers
    /// that only expose `io::Error` re-express it there — `raw_os_error`
    /// included — so a local `EMFILE` while opening an upstream socket
    /// reaches them as an errno-bearing failure rather than a context-less
    /// "no answer" (#682); the DNS-server path instead inspects the original
    /// error so a validated upstream error response can be relayed.
    async fn run_pipeline(
        &self,
        host: &str,
        want: QueryFamilies,
    ) -> Result<Option<FamilySet>, Arc<ClientError>> {
        use dashmap::mapref::entry::Entry;
        // Both current callers filter `want` before calling. The
        // debug_assert keeps the invariant loud in dev; the release path
        // returns instead of reaching `inflight_slot`'s `unreachable!()`,
        // which would abort the whole proxy over a future unguarded
        // call site (review N2). "Asks for nothing" maps to "no
        // dedicated result", the same answer a cache miss gives.
        debug_assert!(!want.is_empty(), "singleflight requires a non-empty set");
        if want.is_empty() {
            return Ok(None);
        }
        let inflight = &self.inflight[inflight_slot(want)];
        loop {
            // Borrowed-key fast path: `Arc<str>: Borrow<str>` lets both the
            // subscriber check and the guard removal below run without ever
            // allocating — the host is only cloned into an `Arc<str>` once a
            // new flight is actually inserted (review issue M1).
            if let Some(entry) = inflight.get(host) {
                let mut rx = entry.subscribe();
                drop(entry);
                conn_note!(Dns, "Waiting for a lookup of {host} already in flight");
                match rx.recv().await {
                    Ok(result) => return result,
                    // A capacity-1 channel can only close *empty* when the
                    // publisher died (cancel/panic) before `send` — nothing
                    // was merged, so `Ok(None)` here would fabricate
                    // "unresolvable" out of an errno-bearing failure (#682).
                    // Loop back: the guard has removed the dead entry, so
                    // the next iteration takes over as publisher.
                    Err(_) => continue,
                }
            }
            // `entry()` consumes an owned key; keep one Arc for the guard so
            // it can remove the inflight slot on drop — the map stores a
            // second reference to the same allocation, so this is one
            // allocation total, only on the insert path.
            let guard_key: Arc<str> = Arc::from(host);
            let tx = match inflight.entry(Arc::clone(&guard_key)) {
                Entry::Occupied(existing) => {
                    let mut rx = existing.get().subscribe();
                    drop(existing);
                    conn_note!(Dns, "Waiting for a lookup of {host} already in flight");
                    match rx.recv().await {
                        Ok(result) => return result,
                        // Same dead-publisher case as above (#682).
                        Err(_) => continue,
                    }
                }
                Entry::Vacant(v) => {
                    let (tx, _) = tokio::sync::broadcast::channel(1);
                    v.insert(tx.clone());
                    tx
                }
            };
            let _guard = InflightGuard {
                map: inflight,
                key: guard_key,
                _armed: (),
            };
            let (set, err) = self.pipeline_inner(host, want, UpstreamRouting::All).await;
            // Only the publisher writes to the cache — including a partial
            // set observed alongside a failure, which a subscriber's cache
            // re-read can still pick up.
            if let Some(set) = &set {
                self.merge_set_into_cache(host, set);
            }
            let result = collapse_outcome(set, err, want).map_err(Arc::new);
            let _ = tx.send(result.clone());
            return result;
        }
    }

    /// First-match-wins nameserver-policy lookup shared by the address
    /// and generic pipelines: the matched entry plus the policy-wide
    /// `exclusive` flag. Holding the returned `&PolicyEntry` across the
    /// query awaits below is sound: policy entries are immutable for the
    /// resolver's lifetime — a config reload swaps the whole `Resolver`
    /// generation rather than mutating one — and the entry is `Sync`,
    /// which `Arc<Resolver>` sharing across tasks already requires.
    fn policy_match(&self, host: &str) -> Option<(&PolicyEntry, bool)> {
        self.policy
            .as_ref()
            .and_then(|p| p.lookup(host).map(|entry| (entry, p.exclusive)))
    }

    /// Number of serial bootstrap tiers that may run for `host`. Only tiers
    /// with at least one unproxied upstream consume time under
    /// `UpstreamRouting::UnproxiedOnly`; a tier made wholly of `#PROXY`
    /// clients is skipped by the pool filter and must not dilute the shares
    /// of tiers that can actually answer.
    fn bootstrap_tier_count(&self, host: &str) -> u32 {
        fn eligible(clients: &[Arc<DnsClient>]) -> bool {
            clients.iter().any(|client| client.proxy().is_none())
        }

        let matched = self.policy_match(host);
        if matches!(matched, Some((_, true)))
            || self
                .fallback_filter
                .as_ref()
                .is_some_and(|ff| ff.domain_gated(host))
        {
            return 1;
        }
        let policy =
            u32::from(matches!(matched, Some((entry, false)) if eligible(&entry.nameservers)));
        let main = u32::from(eligible(&self.main));
        let fallback = u32::from(self.fallback.as_deref().is_some_and(eligible));
        (policy + main + fallback).max(1)
    }

    /// A `debug!`/`conn_note!` pair for an exclusive match on a pool-less
    /// entry: `query_pool_*` on an empty slice returns no answer and no
    /// error, so without this line the query vanishes silently. Only
    /// reachable through a programmatically-built policy — the config
    /// builder hard-errors an entry with no valid nameservers (ADR-0002
    /// Class A), and the non-exclusive arm needs no note: an empty pool
    /// there is just a negative that falls through to the global tier.
    fn note_empty_exclusive_pool(host: &str) {
        debug!(
            host,
            "exclusive nameserver-policy entry has no nameservers; dropping the query"
        );
        conn_note!(
            Dns,
            "exclusive nameserver-policy for {host} has no nameservers — query dropped"
        );
    }

    /// The tier chain's raw outcome: the best `FamilySet` seen paired
    /// with the most informative upstream failure observed anywhere
    /// along the chain — `run_pipeline` caches the set and collapses the
    /// pair. The fall-through return below is always non-positive since
    /// positives exit early; an `exclusive` policy match exits before
    /// the chain even starts and may return a positive set directly.
    async fn pipeline_inner(
        &self,
        host: &str,
        want: QueryFamilies,
        routing: UpstreamRouting,
    ) -> (Option<FamilySet>, Option<ClientError>) {
        self.pipeline_inner_tier_bounded(host, want, routing, None)
            .await
    }

    async fn pipeline_inner_tier_bounded(
        &self,
        host: &str,
        want: QueryFamilies,
        routing: UpstreamRouting,
        tier_budget: Option<Duration>,
    ) -> (Option<FamilySet>, Option<ClientError>) {
        debug!(host, ?want, "DNS lookup");

        // An exclusive policy match owns the query end-to-end (mihomo
        // `ipExchange` parity — upstream returns right after `matchPolicy`):
        // no domain gate, no IP gate on its answers, no other tier.
        let matched = self.policy_match(host);
        if let Some((entry, true)) = matched {
            conn_note!(Dns, "nameserver-policy exclusively handles {host}");
            if entry.nameservers.is_empty() {
                Self::note_empty_exclusive_pool(host);
            }
            return query_pool_maybe_bounded(
                &entry.nameservers,
                host,
                want,
                self.ipv6,
                routing,
                tier_budget,
            )
            .await;
        }

        // Domain-gate: skip primary entirely, go straight to fallback.
        if let Some(ff) = &self.fallback_filter {
            if ff.domain_gated(host) {
                conn_note!(Dns, "fallback-filter sends {host} to the fallback servers");
                return self
                    .query_fallback_set(host, want, routing, tier_budget)
                    .await;
            }
        }

        // Symmetric first-wins negative bookkeeping (review issue F): the first
        // tier's definitive negative is kept and later tiers' negatives never
        // overwrite it, so the rcode the client sees depends on tier order
        // (policy → main → fallback), not on an asymmetric clobber rule.
        let mut negative: Option<FamilySet> = None;
        let mut upstream_err: Option<ClientError> = None;

        // Nameserver-policy lookup.
        if let Some((entry, _)) = matched {
            conn_note!(Dns, "nameserver-policy matched {host}");
            let (set, err) = query_pool_maybe_bounded(
                &entry.nameservers,
                host,
                want,
                self.ipv6,
                routing,
                tier_budget,
            )
            .await;
            upstream_err = prefer_errno(upstream_err, err);
            if let Some(set) = set {
                if set.has_positive() {
                    if self
                        .fallback_filter
                        .as_ref()
                        .is_some_and(|ff| ff.ip_gated(&set.positive_ips()))
                    {
                        conn_note!(
                            Dns,
                            "fallback-filter rejects {}; asking the fallback servers",
                            IpList(&set.positive_ips())
                        );
                        let (set, err) = self
                            .query_fallback_set(host, want, routing, tier_budget)
                            .await;
                        return (set, prefer_errno(err, upstream_err));
                    }
                    return (Some(set), upstream_err);
                }
                if negative.is_none() {
                    negative = Some(set);
                }
            }
            // Policy negative: fall through to global nameservers.
        }

        // Global nameservers (parallel, first-positive / first-definitive-negative).
        {
            let (set, err) =
                query_pool_maybe_bounded(&self.main, host, want, self.ipv6, routing, tier_budget)
                    .await;
            upstream_err = prefer_errno(upstream_err, err);
            if let Some(set) = set {
                if set.has_positive() {
                    if self
                        .fallback_filter
                        .as_ref()
                        .is_some_and(|ff| ff.ip_gated(&set.positive_ips()))
                    {
                        conn_note!(
                            Dns,
                            "fallback-filter rejects {}; asking the fallback servers",
                            IpList(&set.positive_ips())
                        );
                        let (set, err) = self
                            .query_fallback_set(host, want, routing, tier_budget)
                            .await;
                        return (set, prefer_errno(err, upstream_err));
                    }
                    return (Some(set), upstream_err);
                }
                if negative.is_none() {
                    negative = Some(set);
                }
            }
        }

        {
            let (set, err) = self
                .query_fallback_set(host, want, routing, tier_budget)
                .await;
            upstream_err = prefer_errno(upstream_err, err);
            if let Some(set) = set {
                if set.has_positive() {
                    return (Some(set), upstream_err);
                }
                if negative.is_none() {
                    negative = Some(set);
                }
            }
        }
        (negative, upstream_err)
    }

    async fn query_fallback_set(
        &self,
        host: &str,
        want: QueryFamilies,
        routing: UpstreamRouting,
        tier_budget: Option<Duration>,
    ) -> (Option<FamilySet>, Option<ClientError>) {
        match self.fallback.as_deref() {
            Some(clients) => {
                query_pool_maybe_bounded(clients, host, want, self.ipv6, routing, tier_budget).await
            }
            None => (None, None),
        }
    }

    /// Write a pipeline result's per-family answers into the cache. Positives,
    /// NODATA, and NXDOMAIN are all cached (per-family expiry) so repeat queries
    /// are served from cache — damping DGA/retry-loop load and preserving the
    /// NXDOMAIN rcode on a cache hit (RFC 2308, aligns with mihomo
    /// `putMsgToCache`). Only `Failed` (a transient network/timeout error, not
    /// a definitive answer) is left out, so a flapping upstream doesn't pin a
    /// name as unreachable. SERVFAIL is intentionally not cached here either —
    /// a deliberate divergence from mihomo (which caches SERVFAIL for 5 s):
    /// SERVFAIL is a server error, not an authoritative negative, and caching
    /// it would need careful handling of the multi-upstream race (a cached
    /// SERVFAIL must not short-circuit a live upstream's later success).
    fn merge_set_into_cache(&self, host: &str, set: &FamilySet) {
        for (family, answer) in [
            (QueryFamilies::IPV4, &set.v4),
            (QueryFamilies::IPV6, &set.v6),
        ] {
            let Some(answer) = answer else { continue };
            match answer {
                FamilyAnswer::Answer { ips, ttl } => {
                    self.cache.merge_family(
                        host,
                        family,
                        ips,
                        *ttl,
                        Some(&set.source),
                        FamilyNeg::None,
                    );
                }
                FamilyAnswer::NoData(ttl) => {
                    self.cache.merge_family(
                        host,
                        family,
                        &[],
                        *ttl,
                        Some(&set.source),
                        FamilyNeg::NoData,
                    );
                }
                FamilyAnswer::NxDomain(ttl) => {
                    self.cache.merge_family(
                        host,
                        family,
                        &[],
                        *ttl,
                        Some(&set.source),
                        FamilyNeg::NxDomain,
                    );
                }
                FamilyAnswer::Failed => {}
            }
        }
    }

    /// Forward a non-A/AAAA query (TXT, MX, SRV, HTTPS, SOA, PTR, …) through
    /// the nameserver tiers — domain-gate → policy → main → fallback — and
    /// return the upstream `Message` so callers can relay all of its
    /// sections — answer, authority and additional — to their own client
    /// with per-hop identity rewritten.
    ///
    /// `domain` keys the text-based gates (`domain_gated`, `policy.lookup`)
    /// in the same form the A/AAAA arm feeds them; `query_name` is the
    /// wire-faithful `Name` sent upstream. Unlike the address pipeline the
    /// first pool answer wins outright — a negative rcode from a gated
    /// tier does not escalate to the next tier.
    ///
    /// An `exclusive` policy match short-circuits all of it — domain gate
    /// included — exactly like the address pipeline.
    ///
    /// Skips the `ip_gated` fallback hop — the fallback-filter's IP-CIDR /
    /// GeoIP gates only apply to address records.
    pub async fn forward_generic(
        &self,
        domain: &str,
        query_name: &Name,
        record_type: RecordType,
    ) -> Option<Message> {
        let matched = self.policy_match(domain);
        if let Some((entry, true)) = matched {
            if entry.nameservers.is_empty() {
                Self::note_empty_exclusive_pool(domain);
            }
            return query_pool_generic(&entry.nameservers, query_name, record_type).await;
        }
        if let Some(ff) = &self.fallback_filter {
            if ff.domain_gated(domain) {
                return self.try_fallback_generic(query_name, record_type).await;
            }
        }
        if let Some((entry, _)) = matched {
            if let Some(l) = query_pool_generic(&entry.nameservers, query_name, record_type).await {
                return Some(l);
            }
        }
        if let Some(l) = query_pool_generic(&self.main, query_name, record_type).await {
            return Some(l);
        }
        self.try_fallback_generic(query_name, record_type).await
    }

    async fn try_fallback_generic(
        &self,
        query_name: &Name,
        record_type: RecordType,
    ) -> Option<Message> {
        let fb = self.fallback.as_deref()?;
        query_pool_generic(fb, query_name, record_type).await
    }

    /// Capture the live reverse (IP → host) table with remaining lifetimes,
    /// for persistence across an engine restart. Fake-IP pool mappings are
    /// not included — the pools have their own [`crate::fakeip::Store`]
    /// persistence.
    pub fn reverse_cache_snapshot(&self) -> Vec<crate::cache::ReverseSnapshotEntry> {
        self.cache.reverse_snapshot()
    }

    /// Restore reverse (IP → host) entries captured by
    /// [`Self::reverse_cache_snapshot`] in a previous run. Call at startup,
    /// before traffic: in redir-host (Mapping) mode this is what lets
    /// connections dialed from pre-restart DNS answers still recover their
    /// hostname for rule matching.
    pub fn restore_reverse_cache(
        &self,
        entries: impl IntoIterator<Item = crate::cache::ReverseSnapshotEntry>,
    ) {
        self.cache.restore_reverse(entries);
    }

    /// Reverse lookup returning both the recovered hostname and which table
    /// supplied it — a live fake-IP pool allocation vs the ordinary DNS
    /// reverse cache — from the same lookup (issue #1074).
    pub fn reverse_lookup_with_source(&self, ip: IpAddr) -> Option<ReverseLookupHit> {
        if let Some(pool) = &self.fakeip_v4 {
            if let Some(host) = pool.look_back(ip) {
                return Some(ReverseLookupHit {
                    host,
                    source: ReverseLookupSource::FakeIpPool,
                });
            }
        }
        if let Some(pool) = &self.fakeip_v6 {
            if let Some(host) = pool.look_back(ip) {
                return Some(ReverseLookupHit {
                    host,
                    source: ReverseLookupSource::FakeIpPool,
                });
            }
        }
        self.cache.reverse_lookup(ip).map(|host| ReverseLookupHit {
            host,
            source: ReverseLookupSource::OrdinaryCache,
        })
    }

    pub fn reverse_lookup(&self, ip: IpAddr) -> Option<SmolStr> {
        self.reverse_lookup_with_source(ip).map(|hit| hit.host)
    }

    /// True when fake-IP synthesis applies to `host` — i.e. its A/AAAA
    /// answers will be synthetic. Mirrors the gating in [`Self::lookup_ipv4`] /
    /// [`Self::lookup_ipv6`]: fake-IP mode, at least one pool configured, the
    /// host is not an explicit hosts-trie mapping, and the skipper does not
    /// bypass it.
    ///
    /// The DNS server uses this to strip `ipv4hint` / `ipv6hint` SvcParams
    /// from HTTPS/SVCB records — in any response section — for the same
    /// host. Those hints carry the origin's *real* addresses; an HTTP/3
    /// client that reads them connects straight to the real IP, bypassing
    /// the fake-IP mapping the tunnel relies on for domain-based routing
    /// and sniffing.
    pub fn fake_ip_active_for(&self, host: &str) -> bool {
        if self.mode != DnsMode::FakeIp {
            return false;
        }
        // Explicit hosts mappings (YAML or runtime system hosts) are never
        // rewritten to fake IPs.
        if self.has_hosts_entry(host) {
            return false;
        }
        if self.response_rules.is_empty() {
            return (self.fakeip_v4.is_some() || self.fakeip_v6.is_some())
                && !self.skipper_bypasses(host);
        }
        [
            (1, self.fakeip_v4.is_some()),
            // The ordinary v4-only fake-IP path suppresses AAAA too
            // (lookup_ipv6_local), even without an explicit fake-ip rule.
            (
                28,
                self.ipv6 && (self.fakeip_v6.is_some() || self.fakeip_v4.is_some()),
            ),
        ]
        .into_iter()
        .any(
            |(qtype, enabled)| match self.match_response_rule(host, qtype) {
                // A forced family without a pool answers NODATA. Real hints
                // must not bypass that decision, even if the other family was
                // already suppressed by an earlier rule.
                Some(ResponseAction::FakeIp) => true,
                Some(ResponseAction::Forward) | None => enabled && !self.skipper_bypasses(host),
                _ => false,
            },
        )
    }

    /// True if `ip` is an active fake-IP allocation (either family).
    /// Stale or never-mapped addresses inside the range return `false` —
    /// for range membership regardless of allocation state (e.g. deciding
    /// whether a destination is dialable) see [`Self::in_fake_ip_range`].
    pub fn is_fake_ip(&self, ip: IpAddr) -> bool {
        if let Some(pool) = &self.fakeip_v4 {
            if pool.is_fake_ip(ip) {
                return true;
            }
        }
        if let Some(pool) = &self.fakeip_v6 {
            if pool.is_fake_ip(ip) {
                return true;
            }
        }
        false
    }

    /// True if `ip` lies inside any configured fake-IP pool range,
    /// regardless of allocation state. An in-range IP that is *not*
    /// [`Self::is_fake_ip`] is stale or never mapped — a restart wiping the
    /// pool, a wrap eviction, or a literal connect into the range — and must
    /// be dropped rather than dialed: a fake-IP-routed inbound (TUN
    /// `auto-route`) would loop the dial back into itself (issue #618).
    pub fn in_fake_ip_range(&self, ip: IpAddr) -> bool {
        if let Some(pool) = &self.fakeip_v4 {
            if pool.in_range(ip) {
                return true;
            }
        }
        if let Some(pool) = &self.fakeip_v6 {
            if pool.in_range(ip) {
                return true;
            }
        }
        false
    }

    /// Clear every fake-IP allocation; resets cursors. No-op when fake-ip
    /// is disabled. Returns `Ok` unless persistence fails (currently
    /// infallible — failures are logged, not returned).
    pub fn flush_fake_ip(&self) -> Result<(), std::io::Error> {
        if let Some(p) = &self.fakeip_v4 {
            p.flush();
        }
        if let Some(p) = &self.fakeip_v6 {
            p.flush();
        }
        Ok(())
    }

    /// Fake-IP A/AAAA response TTL (used by the UDP DNS server).
    pub fn fake_ip_ttl(&self) -> Duration {
        self.fakeip_ttl
    }

    /// The v4 fake-IP pool prefix, when fake-IP mode is active. The TUN
    /// inbound's auto-route uses this to route only the fake range into the
    /// device (loop-free capture — real IPs never re-enter the tun).
    pub fn fake_ip_v4_net(&self) -> Option<ipnet::IpNet> {
        self.fakeip_v4.as_ref().map(|p| p.ipnet())
    }

    /// The optional IPv6 fake-IP pool prefix. TUN main-table routes need
    /// this too: Linux's policy rules capture host-originated traffic only.
    pub fn fake_ip_v6_net(&self) -> Option<ipnet::IpNet> {
        self.fakeip_v6.as_ref().map(|p| p.ipnet())
    }

    /// The v4 fake-IP pool gateway (network + 1, e.g. `198.18.0.1`), which
    /// the pool never hands out. The TUN device takes it by default; with
    /// `dns-hijack` the OS resolver is pointed at it, or at the reserved
    /// address above it when the device holds it, so that DNS queries
    /// enter the TUN and are answered with fake IPs.
    pub fn fake_ip_v4_gateway(&self) -> Option<std::net::IpAddr> {
        self.fakeip_v4.as_ref().map(|p| p.gateway())
    }

    /// The installed fake-IP pool covering exactly `prefix`, if any.
    /// Config reload uses this to carry the live mapping table into a
    /// rebuilt resolver: the pool (store + allocation cursor) IS the
    /// fake-IP state — dropping it strands clients holding
    /// `host → 198.18.x.y` answers and lets the cursor reissue their
    /// addresses to other hosts (issue #514 review follow-up).
    pub fn fakeip_pool_over(&self, prefix: ipnet::IpNet) -> Option<Arc<Pool>> {
        [&self.fakeip_v4, &self.fakeip_v6]
            .into_iter()
            .flatten()
            .find(|p| {
                // Semantic range equality: `198.18.0.1/16` and
                // `198.18.0.0/16` describe the same pool (anchors derive
                // from network()/broadcast()), but `IpNet`'s PartialEq
                // compares the stored address literally — compare the
                // network base and prefix length instead.
                let n = p.ipnet();
                n.network() == prefix.network() && n.prefix_len() == prefix.prefix_len()
            })
            .cloned()
    }

    /// Install a v4 fake-IP pool. Caller wires this after `new_with_bootstrap`.
    pub fn set_fakeip_v4(&mut self, pool: Arc<Pool>) {
        self.fakeip_v4 = Some(pool);
    }
    /// Install a v6 fake-IP pool.
    pub fn set_fakeip_v6(&mut self, pool: Arc<Pool>) {
        self.fakeip_v6 = Some(pool);
    }
    /// Install a bypass skipper.
    pub fn set_fakeip_skipper(&mut self, skipper: Skipper) {
        self.fakeip_skipper = Some(skipper);
    }
    /// Override the synthesised-answer TTL (default `DEFAULT_FAKE_IP_TTL`).
    pub fn set_fakeip_ttl(&mut self, ttl: Duration) {
        self.fakeip_ttl = ttl;
    }

    /// Install the `dns.direct-nameserver` resolver used by `DIRECT`
    /// outbounds to resolve their destination hostnames.
    pub fn set_direct_resolver(&mut self, resolver: Arc<Resolver>) {
        self.direct = Some(resolver);
    }

    /// The `dns.direct-nameserver` resolver, or `None` when `DIRECT`
    /// resolves through this resolver.
    pub fn direct_resolver(&self) -> Option<&Arc<Resolver>> {
        self.direct.as_ref()
    }

    pub fn mode(&self) -> DnsMode {
        self.mode
    }

    pub fn clear_cache(&self) {
        self.cache.clear();
        if let Some(direct) = &self.direct {
            direct.clear_cache();
        }
    }

    /// Drop pooled upstream connections so the next query dials a fresh
    /// socket — mihomo's `resolver.ResetConnection()`, which `ApplyConfig`
    /// runs on every config apply. Used when the outbound-interface binding
    /// changes (issue #695): a pooled socket created before the binding
    /// stays unbound and, under `tun.auto-route: global`, loops into the TUN.
    ///
    /// Resets every upstream this resolver queries — main, fallback,
    /// nameserver-policy and `direct-nameserver` clients
    /// ([`DnsClient::reset_connections`]).
    /// Pools in other resolvers (the `proxy-server-nameserver` host hook)
    /// are reached by [`crate::client::reset_pooled_connections`].
    /// Non-blocking. In-flight queries finish on the connection they already
    /// hold, bounded by the per-query timeout, and close it afterwards
    /// instead of pooling it; the cache is untouched. Returns the number of
    /// idle connections closed now.
    pub fn reset_connections(&self) -> usize {
        let fallback = self.fallback.as_deref().unwrap_or_default();
        let policy = self
            .policy
            .as_ref()
            .map_or(&[][..], NameserverPolicy::clients);
        let own: usize = self
            .main
            .iter()
            .chain(fallback)
            .chain(policy)
            .map(|client| client.reset_connections())
            .sum();
        own + self
            .direct
            .as_ref()
            .map_or(0, |direct| direct.reset_connections())
    }

    pub fn dns_results(&self, search: Option<&str>, limit: usize) -> Vec<DnsCacheSnapshotEntry> {
        let search = search
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        self.cache
            .snapshot()
            .into_iter()
            .filter(|entry| {
                search.as_ref().is_none_or(|needle| {
                    entry.name.to_ascii_lowercase().contains(needle)
                        || entry.ips.iter().any(|ip| ip.to_string().contains(needle))
                        || entry
                            .source
                            .as_ref()
                            .is_some_and(|source| source.to_ascii_lowercase().contains(needle))
                })
            })
            .take(limit)
            .collect()
    }

    /// Seed the positive-resolution cache directly with a known mapping.
    ///
    /// Production lookups populate the cache from upstream queries; this is for
    /// preloading known answers (and for tests) without a round-trip. Mirrors
    /// the bound used by ordinary cached entries via `ttl`.
    pub fn preload_cache(&self, host: &str, ips: &[IpAddr], ttl: std::time::Duration) {
        self.cache.put(host, ips, ttl);
    }

    /// Seed the positive-resolution cache with a source label for API tests
    /// and callers that already know the upstream answer source.
    pub fn preload_cache_with_source(
        &self,
        host: &str,
        ips: &[IpAddr],
        ttl: std::time::Duration,
        source: Option<&str>,
    ) {
        self.cache.put_with_source(host, ips, ttl, source);
    }
}
