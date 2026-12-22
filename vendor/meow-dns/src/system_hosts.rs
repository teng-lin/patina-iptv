//! Runtime-refreshed view of the operating system hosts file.
//!
//! Reads `/etc/hosts` (Unix) or `%SystemRoot%\System32\drivers\etc\hosts`
//! (Windows) lazily on the first eligible lookup and refreshes at most once per
//! [`DEFAULT_REFRESH_INTERVAL`] when the file's `(mtime, len)` fingerprint
//! changes. One [`SystemHosts`] instance is shared across all resolvers in a
//! config generation so they observe updates consistently without background
//! tasks or watchers.

use meow_trie::DomainTrie;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::io::{self, Read};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tracing::{debug, warn};

/// Minimum interval between filesystem checks for system hosts changes.
pub const DEFAULT_REFRESH_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileFingerprint {
    modified: SystemTime,
    len: u64,
}

#[derive(Clone, Copy, Debug)]
struct FileMeta {
    modified: Option<SystemTime>,
    len: u64,
}

struct RefreshState {
    last_checked: Option<Instant>,
    fingerprint: Option<FileFingerprint>,
    /// Tracks whether the previous refresh already warned about an I/O error
    /// so persistent failures downgrade to `debug!` instead of repeating a
    /// warning every 5 seconds.
    last_check_failed: bool,
    #[cfg(test)]
    read_count: usize,
}

/// Shared, lazily refreshed snapshot of the OS hosts file.
///
/// Concurrent lookups never block on disk I/O: only the single caller that wins
/// `try_lock` on the refresh gate stats/reads the file, while concurrent
/// callers continue serving from the previously published immutable snapshot.
pub struct SystemHosts {
    path: PathBuf,
    refresh_interval: Duration,
    refresh: Mutex<RefreshState>,
    snapshot: RwLock<Arc<DomainTrie<Arc<[IpAddr]>>>>,
    #[cfg(test)]
    before_read: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    #[cfg(test)]
    lookup_count: std::sync::atomic::AtomicUsize,
}

impl Default for SystemHosts {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemHosts {
    /// Create a store targeting the platform's default hosts file with the
    /// default 5-second refresh throttle.
    pub fn new() -> Self {
        Self::from_path(default_hosts_path())
    }

    /// Create a store targeting an explicit hosts file path with the default
    /// 5-second refresh throttle.
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            refresh_interval: DEFAULT_REFRESH_INTERVAL,
            refresh: Mutex::new(RefreshState {
                last_checked: None,
                fingerprint: None,
                last_check_failed: false,
                #[cfg(test)]
                read_count: 0,
            }),
            snapshot: RwLock::new(Arc::new(DomainTrie::new())),
            #[cfg(test)]
            before_read: Mutex::new(None),
            #[cfg(test)]
            lookup_count: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Override the refresh throttle interval. Workspace-internal test helper
    /// (not a public config knob).
    #[doc(hidden)]
    pub fn with_refresh_interval(mut self, interval: Duration) -> Self {
        self.refresh_interval = interval;
        self
    }

    /// Look up `host` in the current system hosts snapshot, refreshing first
    /// if due.
    pub(crate) fn lookup(&self, host: &str) -> Option<Arc<[IpAddr]>> {
        self.lookup_at(host, Instant::now())
    }

    #[cfg(test)]
    pub(crate) fn last_checked(&self) -> Option<Instant> {
        self.refresh.lock().last_checked
    }

    #[cfg(test)]
    pub(crate) fn lookup_count(&self) -> usize {
        self.lookup_count.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn lookup_at(&self, host: &str, now: Instant) -> Option<Arc<[IpAddr]>> {
        #[cfg(test)]
        self.lookup_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.maybe_refresh(now);
        self.snapshot.read().search(host).cloned()
    }

    fn maybe_refresh(&self, now: Instant) {
        let Some(mut state) = self.refresh.try_lock() else {
            // Another caller is already checking or reading the hosts file;
            // serve from the last published snapshot without blocking on I/O.
            return;
        };
        if let Some(last) = state.last_checked {
            if now.saturating_duration_since(last) < self.refresh_interval {
                return;
            }
        }
        // Open before fstat so revoked read permission (e.g. `chmod 000`) is
        // detected even when `(mtime, len)` has not changed, and reading reuses
        // the exact same file descriptor without a stat-to-open TOCTOU.
        let opened = std::fs::File::open(&self.path).and_then(|file| {
            let meta = file.metadata()?;
            Ok((
                file,
                FileMeta {
                    modified: meta.modified().ok(),
                    len: meta.len(),
                },
            ))
        });
        self.refresh_with_file(&mut state, now, opened);
    }

    fn refresh_with_file(
        &self,
        state: &mut RefreshState,
        now: Instant,
        opened: io::Result<(std::fs::File, FileMeta)>,
    ) {
        state.last_checked = Some(now);

        let (mut file, meta) = match opened {
            Ok(pair) => pair,
            Err(err) => {
                self.handle_read_error(state, &err);
                return;
            }
        };

        let new_fp = meta.modified.map(|modified| FileFingerprint {
            modified,
            len: meta.len,
        });
        if new_fp.is_some() && state.fingerprint == new_fp {
            state.last_check_failed = false;
            return;
        }

        #[cfg(test)]
        {
            if let Some(hook) = self.before_read.lock().clone() {
                hook();
            }
            state.read_count += 1;
        }

        let bytes = match read_all_fallible(&mut file) {
            Ok(bytes) => bytes,
            Err(err) => {
                self.handle_read_error(state, &err);
                return;
            }
        };
        let read_len = bytes.len() as u64;

        // Tolerate non-UTF-8 bytes in comments rather than dropping the whole
        // hosts file.
        let content = String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        let next = Arc::new(parse_hosts_content(&content));

        // Snapshot lock is acquired only for the single Arc swap, and the
        // previous trie is dropped outside the write lock.
        let old = {
            let mut guard = self.snapshot.write();
            std::mem::replace(&mut *guard, next)
        };
        drop(old);
        // Only save the fingerprint when the bytes read match fstat's length;
        // an in-place rewrite mid-read leaves fingerprint unset so the next
        // eligible check re-verifies.
        state.fingerprint = if read_len == meta.len { new_fp } else { None };
        state.last_check_failed = false;
    }

    fn handle_read_error(&self, state: &mut RefreshState, err: &io::Error) {
        if state.last_check_failed {
            debug!(
                "use-system-hosts: cannot read {}: {}",
                self.path.display(),
                err
            );
        } else {
            warn!(
                "use-system-hosts: cannot read {}: {}",
                self.path.display(),
                err
            );
            state.last_check_failed = true;
        }
        // Clear the saved fingerprint so recovery is retried on the next
        // eligible check, and replace the snapshot with an empty trie so
        // removed/unreadable files do not leave stale entries behind.
        state.fingerprint = None;
        if !self.snapshot.read().is_empty() {
            let next = Arc::new(DomainTrie::new());
            let old = {
                let mut guard = self.snapshot.write();
                std::mem::replace(&mut *guard, next)
            };
            drop(old);
        }
    }
}

fn read_all_fallible(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => return Ok(bytes),
            Ok(n) => {
                bytes
                    .try_reserve(n)
                    .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
                bytes.extend_from_slice(&chunk[..n]);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

fn default_hosts_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("SystemRoot")
            .filter(|v| !v.is_empty())
            .map_or_else(
                || PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts"),
                |sr| {
                    PathBuf::from(sr)
                        .join("System32")
                        .join("drivers")
                        .join("etc")
                        .join("hosts")
                },
            )
    }
    #[cfg(not(target_os = "windows"))]
    {
        PathBuf::from("/etc/hosts")
    }
}

/// Leniently parse hosts-file text into a sealed exact-match trie.
///
/// Strips inline `#` comments before whitespace splitting, ignores malformed
/// lines and wildcard/pattern/empty-label tokens, preserves per-host address
/// order across lines, and treats multiple names on a line as independent exact
/// entries.
fn parse_hosts_content(content: &str) -> DomainTrie<Arc<[IpAddr]>> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut by_host: HashMap<String, Vec<IpAddr>> = HashMap::new();

    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(ip_str) = parts.next() else {
            continue;
        };
        let Ok(ip) = ip_str.parse::<IpAddr>() else {
            continue;
        };
        for token in parts {
            let Some(domain) = normalize_hosts_token(token) else {
                continue;
            };
            let entry = by_host.entry(domain).or_default();
            if !entry.contains(&ip) {
                entry.push(ip);
            }
        }
    }

    let mut trie = DomainTrie::new();
    for (domain, ips) in by_host {
        let ips: Arc<[IpAddr]> = Arc::from(ips);
        trie.insert(&domain, ips);
    }
    if !trie.is_empty() {
        trie.seal();
    }
    trie
}

/// Normalize a single hostname token from a hosts file.
///
/// Rejects wildcard/pattern syntax (`*`, `+`, leading `.`) and empty labels so
/// system hosts entries can never activate `DomainTrie` wildcards or strand
/// unreachable nodes.
fn normalize_hosts_token(token: &str) -> Option<String> {
    let trimmed = token.strip_suffix('.').unwrap_or(token);
    if trimmed.is_empty() || trimmed.contains(['*', '+']) {
        return None;
    }
    if trimmed.split('.').any(str::is_empty) {
        return None;
    }
    Some(trimmed.to_lowercase())
}
