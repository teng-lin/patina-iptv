// M2 layout change (ADR-0011 T7):
//   CacheEntry.ips:      Vec<IpAddr>  (24 B: ptr+len+cap) → Box<[IpAddr]> (16 B: ptr+len, −8 B)
//   ReverseEntry.domain: String       (24 B: ptr+len+cap) → Arc<str>      (16 B: ptr+len, −8 B)
//
// Both fields are fat pointers (ptr+len) with no spare capacity — correct for
// entries written once and read many times.
//
// The forward LRU key shares an `Arc<str>` with the reverse entries that
// reference the same domain: one allocation per `put` covers the forward key
// plus N reverse entries, where N is the number of resolved IPs.
//
// Sharding (PR-D): both forward and reverse LRUs are split into `SHARDS`
// (= 16) independent shards keyed by an inline FNV-1a hash of the domain/IP.
// Under W4 load (100k UDP A queries, 50% cache-hit) the previous single
// `parking_lot::Mutex` was the dominant lock-contention site; sharding gives
// O(1/N) contention with the same lookup cost.
//
// Per-entry savings: CacheEntry 40 B → 32 B (−8 B); ReverseEntry 40 B → 32 B (−8 B).
// At default caps (1024 fwd, 4096 rev): total struct savings ≈ 40 KiB; on top,
// reverse-entry domain allocation drops from N+1 to 1 per cache write.
use hickory_proto::rr::RecordType;
use lru::LruCache;
use parking_lot::Mutex;
use smallvec::SmallVec;
use smol_str::SmolStr;
use std::borrow::Cow;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// IP list returned by cache hits. Domains overwhelmingly resolve to 1–2
/// addresses, which fit inline — making cache hits allocation-free in the
/// common case.
pub type IpList = SmallVec<[IpAddr; 2]>;

/// One forward DNS cache entry. Expiry is tracked **per family**
/// (`expire_v4` / `expire_v6`) rather than as a single merged `expire_at`.
/// A single `expire_at` forced `min()` across families, so a 10 s AAAA NODATA
/// (clamped MIN TTL) evicted a still-fresh 3600 s A answer in 10 s — a ~360×
/// re-query amplification for dual-stack domains (PR #387 review issue D).
/// Per-family expiry keeps each family on its own upstream schedule. Each
/// `expire_*` is meaningful only when `queried` contains that family.
///
/// ADR-0011 footprint (review issue G): per-family expiry replaces one
/// `expire_at` with two `Instant`s, growing `CacheEntry` by one `Instant`.
/// `-Zprint-type-sizes` (macOS, `Instant` = 16 B):
///   before (`expire_at`): 56 B = expire_at 16 + ips 16 + source 16 + queried 1 + pad 7
///   after (`expire_v4`/`expire_v6`): 72 B = expire_v4 16 + expire_v6 16 + ips 16
///                                     + source 16 + queried 1 + pad 7
///   i.e. 56 B -> 72 B (at the M2 72 B per-`CacheEntry` cap — the `.val`
///   of each `LruEntry`; the full slot incl. `Arc<str>` key + LRU links is
///   ~104 B on macOS). On 64-bit Linux (`Instant` = 16 B) the same change is
///   56 B -> 72 B (also at the cap). The `queried` bitset stays a single `u8`;
///   the size-regression test below guards the cap. Packing `queried` into
///   the `Option<Arc<str>>` niche is not viable here: `preload_cache` inserts
///   entries with `source = None` yet `queried = BOTH`, so the null niche is
///   already consumed and cannot also carry the family bits.
///
/// The `neg` field (RFC 2308 negative-answer kind, 2 bits/family) occupies the
/// trailing padding slot alongside `queried` and so does not grow the struct:
/// both sit in the 7-byte pad tail (offset 64..72) on macOS and 64-bit Linux.
/// The size-regression test asserts `size_of::<CacheEntry>() <= 72` plus the
/// documented per-platform size (72 B on both macOS and 64-bit Linux) so
/// growth fails on every platform, not only where the cap has no slack.
struct CacheEntry {
    ips: Box<[IpAddr]>,
    expire_v4: Instant,
    expire_v6: Instant,
    source: Option<Arc<str>>,
    queried: QueryFamilies,
    /// Per-family negative-answer kind (NODATA vs NXDOMAIN), packed 2 bits per
    /// family so a cached NXDOMAIN can be re-served with its real rcode instead
    /// of collapsing to NODATA — aligns with mihomo's `putMsgToCache`, which
    /// caches the whole message and thus preserves the rcode. See [`NegKind`].
    neg: NegKind,
}

/// Which address families a lookup concerns — the single source of truth for
/// family dispatch across the client, cache, and resolver (review issue I):
/// every `RecordType → family` and `IpAddr → family` test routes through here
/// instead of being re-derived at each call site.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) struct QueryFamilies(u8);

impl QueryFamilies {
    pub(crate) const NONE: Self = Self(0);
    pub(crate) const IPV4: Self = Self(1);
    pub(crate) const IPV6: Self = Self(2);

    /// Both families — the dual-stack query set used by the "give me every
    /// enabled address" path (`resolve_ips`).
    pub(crate) const BOTH: Self = Self(Self::IPV4.0 | Self::IPV6.0);

    /// The single family a DNS record type maps to. One source of truth for the
    /// `RecordType → family` mapping used by the client and resolver, so a
    /// change to the mapping cannot desync the three call sites.
    pub(crate) fn from_record_type(record_type: RecordType) -> Self {
        match record_type {
            RecordType::A => Self::IPV4,
            RecordType::AAAA => Self::IPV6,
            _ => Self::NONE,
        }
    }

    pub(crate) fn from_ips(ips: &[IpAddr]) -> Self {
        ips.iter().fold(Self::NONE, |families, ip| {
            families.union(if ip.is_ipv4() { Self::IPV4 } else { Self::IPV6 })
        })
    }

    pub(crate) fn contains(self, family: Self) -> bool {
        self.0 & family.0 == family.0
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Remove `other` from this set (set difference).
    pub(crate) fn minus(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// True when no family is requested or queried.
    pub(crate) fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Single source of truth for per-IP family membership (review issue I).
    pub(crate) fn contains_ip(self, ip: IpAddr) -> bool {
        self.contains(if ip.is_ipv4() { Self::IPV4 } else { Self::IPV6 })
    }

    /// The family not represented by a single-family `self`.
    fn other(self) -> Self {
        if self == Self::IPV4 {
            Self::IPV6
        } else {
            Self::IPV4
        }
    }
}

/// Per-family negative-answer kind that a *caller* records for one family.
/// The cache packs two of these (v4, v6) into a single [`NegKind`] byte inside
/// [`CacheEntry`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FamilyNeg {
    /// Not a negative — a positive answer (non-empty IPs) or "family not
    /// queried". Clears any prior negative kind for the family.
    None,
    /// NOERROR with zero address records of this family.
    NoData,
    /// Authoritative "name does not exist" (NXDOMAIN). Cached per RFC 2308 so
    /// repeat queries are served from cache with the real rcode, damping
    /// DGA/retry-loop load (aligns with mihomo `putMsgToCache`).
    NxDomain,
}

/// Packed per-family negative-answer kind, 2 bits per family: v4 in bits
/// [0..2], v6 in bits [2..4]. Values: 0 = none, 1 = NODATA, 2 = NXDOMAIN. The
/// remaining 4 bits are unused (reserved for a future SERVFAIL kind). One byte,
/// sitting in `CacheEntry`'s trailing padding, so it does not grow the struct.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct NegKind(u8);

impl NegKind {
    const NONE: u8 = 0;
    const NODATA: u8 = 1;
    const NXDOMAIN: u8 = 2;

    const fn empty() -> Self {
        Self(0)
    }

    /// Encode `kind` for `family`, preserving the other family's bits.
    fn with(self, family: QueryFamilies, kind: u8) -> Self {
        let shift = family_shift(family);
        Self((self.0 & !(0b11 << shift)) | ((kind & 0b11) << shift))
    }

    /// Decode the kind for `family`.
    fn get(self, family: QueryFamilies) -> u8 {
        (self.0 >> family_shift(family)) & 0b11
    }

    /// Decode into the public single-family enum.
    fn family_kind(self, family: QueryFamilies) -> FamilyNeg {
        match self.get(family) {
            Self::NODATA => FamilyNeg::NoData,
            Self::NXDOMAIN => FamilyNeg::NxDomain,
            _ => FamilyNeg::None,
        }
    }
}

fn family_shift(family: QueryFamilies) -> u32 {
    if family == QueryFamilies::IPV4 {
        0
    } else {
        2
    }
}

/// Per-family cache-read outcome. The resolver uses this to decide, for one
/// family, between serving a fresh answer, serving a fresh negative, or
/// re-querying upstream.
#[derive(Clone, Debug)]
pub(crate) enum FamilyCacheHit {
    /// Fresh answer with at least one IP of this family and its remaining TTL.
    Answer(IpList, Duration),
    /// The family was queried and is still fresh, but the upstream returned no
    /// IPs of this family (NOERROR with zero answers). Serve NODATA without
    /// re-querying until this family's own expiry fires.
    NoData,
    /// The family was queried and is still fresh, and the upstream
    /// authoritatively said the name does not exist (NXDOMAIN). Serve the
    /// NXDOMAIN rcode from cache — preserving the rcode on a cache hit (RFC
    /// 2308) instead of collapsing it to NODATA.
    NxDomain,
    /// The family was never queried, or its answer has expired — the caller
    /// must query it upstream.
    Miss,
}

impl FamilyCacheHit {
    /// True for `Answer`, `NoData`, or `NxDomain` — a family the cache can
    /// answer for without an upstream round-trip. `Miss` returns false.
    pub(crate) fn is_fresh(&self) -> bool {
        !matches!(self, FamilyCacheHit::Miss)
    }
}

pub(crate) struct CacheLookup {
    /// All IPs belonging to families that are still fresh.
    pub(crate) ips: IpList,
    /// Minimum remaining TTL across the fresh IPs in `ips` (the value a cached
    /// answer should carry). Zero when there are no fresh IPs.
    pub(crate) ttl: Duration,
    /// Per-family freshness for the resolver's family-specific read path.
    pub(crate) v4: FamilyCacheHit,
    pub(crate) v6: FamilyCacheHit,
}

struct ReverseEntry {
    domain: Arc<str>,
    expire_at: Instant,
}

// Reverse cache holds one entry per resolved IP. Domains commonly resolve to
// 2–4 addresses (A + AAAA + CNAME chain), so size it to a small multiple of
// the forward cap so reverse pressure tracks forward pressure.
const REVERSE_CAP_MULTIPLIER: usize = 4;

/// Minimum lifetime for reverse (IP → host) entries, decoupled from the DNS
/// TTL. The forward cache must honor the real (possibly short, clamped to 10s)
/// TTL so clients re-resolve on schedule, but the reverse mapping has to
/// outlive the DNS answer long enough for the inbound TCP/UDP connection that
/// uses the resolved IP to still recover its hostname for rule matching
/// (normal / Mapping mode). A short-TTL name (e.g. a 10s CDN record) would
/// otherwise lose its IP → host mapping before the connection is even
/// established, silently degrading to IP-only rule matching. 600s is a
/// conservative floor that comfortably covers connection setup without pinning
/// stale CDN-shared IPs indefinitely (LRU + this floor still bound growth).
const REVERSE_TTL_FLOOR: Duration = Duration::from_secs(600);

/// Number of LRU shards. Power-of-two so the modulo lowers to a mask. Each
/// shard owns 1/SHARDS of the total capacity. 16 is enough to flatten the
/// lock-contention curve under W4 load on a typical 8–16 core host.
const SHARDS: usize = 16;
const SHARD_MASK: usize = SHARDS - 1;

pub struct DnsCache {
    cache: [Mutex<LruCache<Arc<str>, CacheEntry>>; SHARDS],
    /// Reverse mapping: IP → domain (for DNS snooping / tproxy hostname recovery).
    /// Bounded per-shard LRU — entries past capacity are evicted in
    /// least-recently-used order.
    reverse: [Mutex<LruCache<IpAddr, ReverseEntry>>; SHARDS],
    /// Per-shard capacity caps. The shards are constructed with
    /// `LruCache::unbounded()` and the cap is enforced manually on insert:
    /// `LruCache::new(cap)` preallocates the full `cap`-slot hash table per
    /// shard at construction (16 × 48 KiB ≈ 770 KiB idle RSS at the default
    /// 4096-entry forward cap), charging every process for tables that only
    /// fill under sustained DNS load. Lazy tables grow to the same bucket
    /// count only once the entries actually exist.
    fwd_shard_cap: usize,
    rev_shard_cap: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DnsCacheSnapshotEntry {
    pub name: String,
    pub ips: Vec<IpAddr>,
    pub ttl: Duration,
    pub source: Option<String>,
}

/// One live reverse (IP → host) mapping, as captured by
/// [`DnsCache::reverse_snapshot`] and re-inserted by
/// [`DnsCache::restore_reverse`]. `remaining` is the entry's lifetime left at
/// snapshot time; the pair exists so an embedding process can persist the
/// reverse table across an engine restart (redir-host mode loses IP → host
/// recovery for every connection dialed from a pre-restart DNS answer
/// otherwise). Wall-clock anchoring of `remaining` across the restart gap is
/// the caller's job — `Instant` doesn't survive a process.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReverseSnapshotEntry {
    pub ip: IpAddr,
    pub domain: String,
    pub remaining: Duration,
}

/// FNV-1a 32-bit hash over the bytes of `s`. Inline so it can be used on
/// `&str` or `&[u8]` without allocation. The cache only needs the result for
/// shard selection — quality matters less than speed.
fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in bytes {
        h ^= u32::from(*b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn shard_str(s: &str) -> usize {
    (fnv1a32(s.as_bytes()) as usize) & SHARD_MASK
}

fn shard_ip(ip: IpAddr) -> usize {
    match ip {
        IpAddr::V4(v4) => (fnv1a32(&v4.octets()) as usize) & SHARD_MASK,
        IpAddr::V6(v6) => (fnv1a32(&v6.octets()) as usize) & SHARD_MASK,
    }
}

fn per_shard_cap(total: usize, min: usize) -> usize {
    (total / SHARDS).max(min)
}

/// Build the per-family read outcome for one family of a [`CacheEntry`].
/// `fresh` is the caller's already-computed "this family is queried and its
/// expiry is in the future" bit.
fn family_hit(
    entry: &CacheEntry,
    family: QueryFamilies,
    fresh: bool,
    now: Instant,
) -> FamilyCacheHit {
    if !fresh {
        return FamilyCacheHit::Miss;
    }
    let remaining = if family == QueryFamilies::IPV4 {
        entry.expire_v4.saturating_duration_since(now)
    } else {
        entry.expire_v6.saturating_duration_since(now)
    };
    let ips: IpList = entry
        .ips
        .iter()
        .copied()
        .filter(|ip| family.contains_ip(*ip))
        .collect();
    if ips.is_empty() {
        // Fresh negative for this family. Distinguish a cached NXDOMAIN
        // (serve the real rcode) from a plain NODATA so the DNS server can
        // emit rcode 3 vs rcode 0 on a cache hit (RFC 2308).
        match entry.neg.family_kind(family) {
            FamilyNeg::NxDomain => FamilyCacheHit::NxDomain,
            _ => FamilyCacheHit::NoData,
        }
    } else {
        FamilyCacheHit::Answer(ips, remaining)
    }
}

impl DnsCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            cache: std::array::from_fn(|_| Mutex::new(LruCache::unbounded())),
            reverse: std::array::from_fn(|_| Mutex::new(LruCache::unbounded())),
            fwd_shard_cap: per_shard_cap(capacity.max(SHARDS), 8),
            rev_shard_cap: per_shard_cap(
                capacity.saturating_mul(REVERSE_CAP_MULTIPLIER).max(SHARDS),
                16,
            ),
        }
    }

    pub fn get(&self, domain: &str) -> Option<IpList> {
        self.get_with_ttl(domain).map(|(ips, _)| ips)
    }

    /// Like [`Self::get`], but also returns the entry's remaining lifetime, so
    /// answers served from cache can carry the upstream's real TTL (decayed by
    /// time already spent in cache) instead of a synthetic constant.
    pub fn get_with_ttl(&self, domain: &str) -> Option<(IpList, Duration)> {
        self.get_lookup(domain).map(|entry| (entry.ips, entry.ttl))
    }

    pub(crate) fn get_lookup(&self, domain: &str) -> Option<CacheLookup> {
        let domain = normalize_domain(domain);
        let shard = &self.cache[shard_str(&domain)];
        let mut cache = shard.lock();
        let mut expired = false;
        let lookup = cache.get(domain.as_ref()).map(|entry| {
            let now = Instant::now();
            let v4_fresh = entry.queried.contains(QueryFamilies::IPV4) && entry.expire_v4 > now;
            let v6_fresh = entry.queried.contains(QueryFamilies::IPV6) && entry.expire_v6 > now;
            (entry, v4_fresh, v6_fresh, now)
        });
        if let Some((entry, v4_fresh, v6_fresh, now)) = lookup {
            if v4_fresh || v6_fresh {
                let v4 = family_hit(entry, QueryFamilies::IPV4, v4_fresh, now);
                let v6 = family_hit(entry, QueryFamilies::IPV6, v6_fresh, now);
                let mut ips: IpList = SmallVec::new();
                let mut min_remaining = Duration::MAX;
                for hit in [&v4, &v6] {
                    if let FamilyCacheHit::Answer(hit_ips, ttl) = hit {
                        ips.extend_from_slice(hit_ips);
                        if *ttl < min_remaining {
                            min_remaining = *ttl;
                        }
                    }
                }
                if min_remaining == Duration::MAX {
                    min_remaining = Duration::ZERO;
                }
                return Some(CacheLookup {
                    ips,
                    ttl: min_remaining,
                    v4,
                    v6,
                });
            }
            // No family is still fresh — evict on the way out.
            expired = true;
        }
        if expired {
            cache.pop(domain.as_ref());
        }
        None
    }

    /// Insert a resolved-domain record. Takes the IP list by reference to
    /// avoid forcing the caller to clone — the cache owns its own copy.
    pub fn put(&self, domain: &str, ips: &[IpAddr], ttl: Duration) {
        self.put_with_source(domain, ips, ttl, None);
    }

    /// Insert a resolved-domain record and remember the upstream that supplied
    /// it for DNS results panels. This *replaces* the whole entry, so the
    /// `queried` set is derived from the supplied IPs. An empty IP list is
    /// recorded as a NXDOMAIN negative for both families (the only way to
    /// represent "this name has no records at all" without per-family input),
    /// keeping the NXDOMAIN-cache test contract.
    ///
    /// **Caller beware (review M4):** an empty list is *always* NXDOMAIN here —
    /// this aggregate path cannot distinguish NODATA from NXDOMAIN, and it
    /// marks both families queried, suppressing re-resolution of both. Only
    /// whole-entry replacement (manual `preload_cache` seeding and the like)
    /// may pass an empty list; resolution-path negatives must go through
    /// `merge_family` (crate-private), which carries the real per-family
    /// negative kind.
    pub fn put_with_source(
        &self,
        domain: &str,
        ips: &[IpAddr],
        ttl: Duration,
        source: Option<&str>,
    ) {
        let (queried, neg) = if ips.is_empty() {
            (
                QueryFamilies::BOTH,
                NegKind::empty()
                    .with(QueryFamilies::IPV4, NegKind::NXDOMAIN)
                    .with(QueryFamilies::IPV6, NegKind::NXDOMAIN),
            )
        } else {
            (QueryFamilies::from_ips(ips), NegKind::empty())
        };
        self.put_replacing(domain, ips, ttl, source, queried, neg);
    }

    fn put_replacing(
        &self,
        domain: &str,
        ips: &[IpAddr],
        ttl: Duration,
        source: Option<&str>,
        queried: QueryFamilies,
        neg: NegKind,
    ) {
        let now = Instant::now();
        let expire = now + ttl;
        // Reverse entries get a longer floor so the IP → host mapping survives
        // until the inbound connection that uses the IP can recover its host
        // for rule matching, even when the DNS TTL is short (10s clamp).
        let reverse_expire_at = now + ttl.max(REVERSE_TTL_FLOOR);
        let domain = normalize_domain(domain);
        let key: Arc<str> = Arc::from(domain.as_ref());

        // One reverse-shard lock per unique shard; common case is N=2-4 IPs
        // so we just take each shard's lock per insert. For larger N we
        // could group by shard first, but allocating to dedupe would defeat
        // the point.
        for &ip in ips {
            let mut reverse = self.reverse[shard_ip(ip)].lock();
            reverse.put(
                ip,
                ReverseEntry {
                    domain: Arc::clone(&key),
                    expire_at: reverse_expire_at,
                },
            );
            // Manual cap enforcement (shards are unbounded — see struct docs).
            // One put per lock hold, so a single eviction restores the cap.
            if reverse.len() > self.rev_shard_cap {
                reverse.pop_lru();
            }
        }

        let entry = CacheEntry {
            ips: ips.into(),
            expire_v4: expire,
            expire_v6: expire,
            source: source.map(Arc::from),
            queried,
            neg,
        };
        let mut cache = self.cache[shard_str(&domain)].lock();
        cache.put(key, entry);
        if cache.len() > self.fwd_shard_cap {
            cache.pop_lru();
        }
    }

    /// Merge a single family's answer into an existing entry without disturbing
    /// the other family's expiry, IPs, or negative kind (review issue D).
    /// `family` is exactly one of [`QueryFamilies::IPV4`] / [`QueryFamilies::IPV6`];
    /// `ips` is that family's address list (possibly empty for a
    /// NOERROR-with-zero-answers NODATA, or an NXDOMAIN, both of which are
    /// cached so the resolver can serve them from cache until this family's
    /// own TTL fires). `neg` records whether the empty-ips case is NODATA or
    /// NXDOMAIN so the rcode is preserved on a cache hit (RFC 2308). `ttl` is
    /// the clamped upstream TTL.
    pub(crate) fn merge_family(
        &self,
        domain: &str,
        family: QueryFamilies,
        ips: &[IpAddr],
        ttl: Duration,
        source: Option<&str>,
        neg: FamilyNeg,
    ) {
        debug_assert!(
            ips.iter().all(|ip| family.contains_ip(*ip)),
            "merge_family received cross-family IPs; they would become \
             orphan cache entries no family filter can find"
        );
        // Not only a debug_assert: `family.other()` maps anything that is
        // not exactly IPV4 to IPV4, so a BOTH/NONE family would silently
        // corrupt the merged state in release builds. Refuse instead of
        // letting `other()` fabricate the sibling (review low item) — and
        // warn, so a release-build refusal ("the cache never stores this
        // host") leaves something to go on instead of being a silent
        // no-op (review N3).
        if family != QueryFamilies::IPV4 && family != QueryFamilies::IPV6 {
            debug_assert!(
                false,
                "merge_family requires a single family, got {family:?}"
            );
            tracing::warn!(
                "merge_family requires a single family (IPV4/IPV6), got {family:?}; refusing to merge"
            );
            return;
        }
        let now = Instant::now();
        let expire = now + ttl;
        let reverse_expire_at = now + ttl.max(REVERSE_TTL_FLOOR);
        let domain = normalize_domain(domain);
        let key: Arc<str> = Arc::from(domain.as_ref());

        for &ip in ips {
            let mut reverse = self.reverse[shard_ip(ip)].lock();
            reverse.put(
                ip,
                ReverseEntry {
                    domain: Arc::clone(&key),
                    expire_at: reverse_expire_at,
                },
            );
            if reverse.len() > self.rev_shard_cap {
                reverse.pop_lru();
            }
        }

        let other = family.other();
        let mut cache = self.cache[shard_str(&domain)].lock();
        let mut merged: Vec<IpAddr> = Vec::new();
        let mut merged_queried = family;
        let mut expire_v4 = expire;
        let mut expire_v6 = expire;
        let mut merged_source = source.map(Arc::from);
        // Start with this family's kind; preserve the other family's kind if
        // its answer is still fresh (so a later A query doesn't wipe a cached
        // AAAA NXDOMAIN, and vice versa).
        let this_kind = match neg {
            FamilyNeg::None => NegKind::NONE,
            FamilyNeg::NoData => NegKind::NODATA,
            FamilyNeg::NxDomain => NegKind::NXDOMAIN,
        };
        let mut merged_neg = NegKind::empty().with(family, this_kind);
        if let Some(existing) = cache.get(domain.as_ref()) {
            // A per-family NXDOMAIN is more specific than the aggregate path's
            // old-style empty answer. Do not let a concurrent NODATA merge
            // downgrade it or shorten its RFC 2308 lifetime. Positive answers
            // still replace a negative, allowing DNS changes to recover.
            let existing_same_fresh = existing.queried.contains(family)
                && if family == QueryFamilies::IPV4 {
                    existing.expire_v4 > now
                } else {
                    existing.expire_v6 > now
                };
            let existing_family_ips: Vec<IpAddr> = existing
                .ips
                .iter()
                .copied()
                .filter(|ip| family.contains_ip(*ip))
                .collect();
            let preserve_existing = existing_same_fresh
                && neg == FamilyNeg::NoData
                && ips.is_empty()
                && (existing.neg.get(family) == NegKind::NXDOMAIN
                    || !existing_family_ips.is_empty());
            if preserve_existing {
                merged.extend_from_slice(&existing_family_ips);
                merged_neg = merged_neg.with(
                    family,
                    if existing_family_ips.is_empty() {
                        NegKind::NXDOMAIN
                    } else {
                        NegKind::NONE
                    },
                );
                if family == QueryFamilies::IPV4 {
                    expire_v4 = existing.expire_v4;
                } else {
                    expire_v6 = existing.expire_v6;
                }
            }
            // Preserve the OTHER family's fresh IPs and, crucially, its own
            // expiry — the bug was `min()` over both families, letting a
            // short-TTL family evict a still-fresh long-TTL one.
            //
            // Only mark the sibling as queried when its answer is still fresh.
            // An expired sibling left in `queried` with the incoming family's
            // fresh expiry and no IPs would be misread by `family_hit()` as a
            // fresh NoData, suppressing re-resolution of that family.
            if existing.queried.contains(other) {
                let other_fresh = if other == QueryFamilies::IPV4 {
                    existing.expire_v4 > now
                } else {
                    existing.expire_v6 > now
                };
                if other_fresh {
                    merged_queried = merged_queried.union(other);
                    merged.extend(
                        existing
                            .ips
                            .iter()
                            .copied()
                            .filter(|ip| other.contains_ip(*ip)),
                    );
                    if other == QueryFamilies::IPV4 {
                        expire_v4 = existing.expire_v4;
                    } else {
                        expire_v6 = existing.expire_v6;
                    }
                    merged_neg = merged_neg.with(other, existing.neg.get(other));
                }
            }
            if merged_source.is_none() {
                merged_source = existing.source.clone();
            }
        }
        merged.extend_from_slice(ips);
        // Deduplicate *without sorting*: upstreams return addresses in
        // preference order (CDN geo/load-balancing), and consumers such as
        // `lookup_real_with_ttl` hand back the first address — sorting
        // would pin every lookup to the numerically smallest IP forever
        // (review M6). Lists here are tiny (single-family answers), so
        // the O(n²) order-preserving scan is cheaper than a sort.
        let mut i = 0;
        while i < merged.len() {
            if merged[..i].contains(&merged[i]) {
                merged.remove(i);
            } else {
                i += 1;
            }
        }
        cache.put(
            key,
            CacheEntry {
                ips: merged.into(),
                expire_v4,
                expire_v6,
                source: merged_source,
                queried: merged_queried,
                neg: merged_neg,
            },
        );
        if cache.len() > self.fwd_shard_cap {
            cache.pop_lru();
        }
    }

    /// Reverse lookup: given an IP, return the domain that resolved to it.
    pub fn reverse_lookup(&self, ip: IpAddr) -> Option<SmolStr> {
        let shard = &self.reverse[shard_ip(ip)];
        let mut reverse = shard.lock();
        let now = Instant::now();
        let entry = reverse.get(&ip)?;
        if entry.expire_at > now {
            return Some(SmolStr::from(entry.domain.as_ref()));
        }
        reverse.pop(&ip);
        None
    }

    pub fn clear(&self) {
        for shard in &self.cache {
            shard.lock().clear();
        }
        for shard in &self.reverse {
            shard.lock().clear();
        }
    }

    pub fn forward_len(&self) -> usize {
        self.cache.iter().map(|s| s.lock().len()).sum()
    }

    pub fn reverse_len(&self) -> usize {
        self.reverse.iter().map(|s| s.lock().len()).sum()
    }

    pub fn snapshot(&self) -> Vec<DnsCacheSnapshotEntry> {
        let now = Instant::now();
        let mut entries = Vec::new();
        for shard in &self.cache {
            let mut cache = shard.lock();
            // An entry is live while at least one queried family is still
            // fresh; once both expire the whole entry is evicted.
            let expired: Vec<Arc<str>> = cache
                .iter()
                .filter(|(_, entry)| {
                    let v4 = entry.queried.contains(QueryFamilies::IPV4) && entry.expire_v4 > now;
                    let v6 = entry.queried.contains(QueryFamilies::IPV6) && entry.expire_v6 > now;
                    !v4 && !v6
                })
                .map(|(name, _)| Arc::clone(name))
                .collect();
            for name in expired {
                cache.pop(name.as_ref());
            }
            entries.extend(cache.iter().map(|(name, entry)| {
                // Display the entry's overall remaining lifetime: the latest
                // fresh family's expiry, so the panel reflects how long the
                // entry as a whole stays cache-resolvable.
                let v4_fresh = entry.queried.contains(QueryFamilies::IPV4) && entry.expire_v4 > now;
                let v6_fresh = entry.queried.contains(QueryFamilies::IPV6) && entry.expire_v6 > now;
                let mut latest = now;
                if v4_fresh && entry.expire_v4 > latest {
                    latest = entry.expire_v4;
                }
                if v6_fresh && entry.expire_v6 > latest {
                    latest = entry.expire_v6;
                }
                // Only show IPs belonging to families that are still fresh —
                // an expired family's stale IPs must not appear in the panel.
                let visible_ips: Vec<IpAddr> = entry
                    .ips
                    .iter()
                    .copied()
                    .filter(|ip| if ip.is_ipv4() { v4_fresh } else { v6_fresh })
                    .collect();
                DnsCacheSnapshotEntry {
                    name: name.to_string(),
                    ips: visible_ips,
                    ttl: latest.saturating_duration_since(now),
                    source: entry.source.as_ref().map(std::string::ToString::to_string),
                }
            }));
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }

    /// Capture every live reverse (IP → host) entry with its remaining
    /// lifetime. Expired entries are evicted on the way through, mirroring
    /// [`Self::snapshot`]. Output is sorted by IP so identical table states
    /// serialize identically — callers persisting to disk can cheaply skip
    /// rewrites when nothing changed.
    pub fn reverse_snapshot(&self) -> Vec<ReverseSnapshotEntry> {
        let now = Instant::now();
        let mut entries = Vec::new();
        for shard in &self.reverse {
            let mut reverse = shard.lock();
            let expired: Vec<IpAddr> = reverse
                .iter()
                .filter(|(_, entry)| entry.expire_at <= now)
                .map(|(ip, _)| *ip)
                .collect();
            for ip in expired {
                reverse.pop(&ip);
            }
            entries.extend(reverse.iter().map(|(ip, entry)| ReverseSnapshotEntry {
                ip: *ip,
                domain: entry.domain.to_string(),
                remaining: entry.expire_at.saturating_duration_since(now),
            }));
        }
        entries.sort_by_key(|e| e.ip);
        entries
    }

    /// Re-insert reverse entries captured by [`Self::reverse_snapshot`] in a
    /// previous run. Entries whose `remaining` has decayed to zero are
    /// skipped; per-shard capacity is enforced as on the normal insert path.
    /// Existing entries for the same IP are overwritten — call this before
    /// live traffic populates the table (fresh answers would be clobbered by
    /// stale persisted ones otherwise).
    pub fn restore_reverse(&self, entries: impl IntoIterator<Item = ReverseSnapshotEntry>) {
        let now = Instant::now();
        for e in entries {
            if e.remaining.is_zero() {
                continue;
            }
            let mut reverse = self.reverse[shard_ip(e.ip)].lock();
            reverse.put(
                e.ip,
                ReverseEntry {
                    domain: Arc::from(e.domain.as_str()),
                    expire_at: now + e.remaining,
                },
            );
            if reverse.len() > self.rev_shard_cap {
                reverse.pop_lru();
            }
        }
    }

    /// Insert a reverse entry with an explicit expiry. Test-only: lets unit
    /// tests exercise the expire-on-read eviction path without sleeping for
    /// `REVERSE_TTL_FLOOR`, which the production `put` now enforces.
    #[cfg(test)]
    fn put_reverse_with_expiry(&self, ip: IpAddr, domain: &str, expire_at: Instant) {
        let mut reverse = self.reverse[shard_ip(ip)].lock();
        reverse.put(
            ip,
            ReverseEntry {
                domain: Arc::from(domain),
                expire_at,
            },
        );
        if reverse.len() > self.rev_shard_cap {
            reverse.pop_lru();
        }
    }
}

fn normalize_domain(domain: &str) -> Cow<'_, str> {
    if domain.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(domain.to_ascii_lowercase())
    } else {
        Cow::Borrowed(domain)
    }
}
