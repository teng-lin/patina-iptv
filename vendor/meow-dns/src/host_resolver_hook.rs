//! Bridge between [`crate::Resolver`] and the global
//! [`meow_common::HostResolver`] hook consulted by
//! [`meow_common::connect_tcp_host`] / [`meow_common::resolve_host`].
//!
//! Compiled on every platform (the `meow_common::HostResolver` trait is now
//! cross-platform): Android installs it alongside the `SocketProtector`, iOS
//! installs it on its own from the NE FFI engine start.
//!
//! See `meow-common/src/socket_protect.rs` for *why* this hook exists:
//! `getaddrinfo` queries from libc bypass the per-fd protection and loop DNS
//! back through meow-rs's own tunnel; even where they don't loop, they run on
//! the blocking pool one thread per lookup. Routing the lookup through
//! `Resolver::resolve_ips` instead resolves async, coalesces + caches, and
//! keeps the query off the tunnel.

use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use async_trait::async_trait;
use meow_common::HostResolver;

use crate::Resolver;

/// Adapter that implements `meow_common::HostResolver` by delegating to
/// `Resolver::resolve_ips` — i.e. the same path `DirectAdapter` uses, so
/// hosts file entries and fake-IP rules behave consistently between the
/// direct outbound and the socket-protect dial path.
///
/// When `dns.proxy-server-nameserver` is configured, `proxy_resolver` is
/// `Some` and takes over exclusively (mihomo `ProxyServerHostResolver`):
/// proxy server hostnames resolve only through those nameservers — there is
/// no fallback to the main resolver on failure, matching mihomo's
/// `LookupIPWithResolver`, which never retries a failed preferred resolver
/// against the default one.
pub struct ResolverHostHook {
    resolver: Arc<Resolver>,
    proxy_resolver: Option<Arc<Resolver>>,
}

impl ResolverHostHook {
    pub fn new(resolver: Arc<Resolver>) -> Self {
        Self {
            resolver,
            proxy_resolver: None,
        }
    }

    pub fn new_with_proxy_resolver(
        resolver: Arc<Resolver>,
        proxy_resolver: Option<Arc<Resolver>>,
    ) -> Self {
        Self {
            resolver,
            proxy_resolver,
        }
    }

    /// The resolver proxy server hostnames go through: the dedicated
    /// `proxy-server-nameserver` resolver when configured, else the main one.
    fn active(&self) -> &Arc<Resolver> {
        self.proxy_resolver.as_ref().unwrap_or(&self.resolver)
    }

    /// `true` when the active resolver is the dedicated
    /// `proxy-server-nameserver` one — only then may the lookup use the
    /// fence-exempt proxy-server path.
    ///
    /// The exemption re-runs the resolver's real upstream pipeline inside a
    /// DNS-via-proxy dial. That is safe for the dedicated resolver because
    /// its upstreams are untagged bootstrap entries that never dial back
    /// through the proxy being resolved. The MAIN resolver is the opposite:
    /// it may be serving the very lookup whose exchange is dialing this
    /// proxy (a `#NODE` upstream answering for `NODE`'s own server name) —
    /// the exempt pipeline would re-enter the same single-flight entry and
    /// wait on itself until the upstream timeout. The fenced path checks
    /// hosts and cache, then queries unproxied nameservers independently.
    fn dedicated(&self) -> bool {
        self.proxy_resolver.is_some()
    }
}

#[async_trait]
impl HostResolver for ResolverHostHook {
    async fn resolve(&self, host: &str) -> io::Result<IpAddr> {
        // `Err` propagates verbatim — it carries the upstream failure's
        // `raw_os_error` (e.g. EMFILE opening the resolver socket), which
        // `is_local_resource_error` needs to see to keep local resource
        // exhaustion off the proxy-member health ledger (#682).
        let result = if self.dedicated() {
            self.active().resolve_ip_for_proxy_server(host).await
        } else {
            // The main resolver may already be serving the query that
            // issued this dial, so keep its bootstrap lookup fenced.
            self.active().resolve_ip(host).await
        };
        match result {
            Ok(Some(ip)) => Ok(ip),
            Ok(None) => Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("meow-dns resolver: no address for {host}"),
            )),
            Err(e) => Err(e),
        }
    }

    async fn resolve_all(&self, host: &str) -> io::Result<Vec<IpAddr>> {
        let result = if self.dedicated() {
            self.active().resolve_ips_for_proxy_server(host).await
        } else {
            self.active().resolve_ips(host).await
        };
        match result {
            Ok(Some(ips)) => Ok(ips),
            Ok(None) => Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("meow-dns resolver: no address for {host}"),
            )),
            Err(e) => Err(e),
        }
    }

    async fn resolve_all_bootstrap(&self, host: &str) -> Option<Vec<IpAddr>> {
        self.active()
            .resolve_ips_bootstrap_only(host, meow_common::IpVersion::Dual)
            .await
    }

    async fn resolve_all_bootstrap_for(
        &self,
        host: &str,
        ip_version: meow_common::IpVersion,
    ) -> Option<Vec<IpAddr>> {
        self.active()
            .resolve_ips_bootstrap_only(host, ip_version)
            .await
    }

    fn resolve_all_local(&self, host: &str) -> Option<Vec<IpAddr>> {
        self.active().resolve_ips_local(host)
    }
}
