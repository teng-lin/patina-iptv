//! Two fixed TCP forwards for the isolated probe. Never accept user configuration.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use clash_lib::{ClashRuntimeConfig, Config, Options, TokioRuntime};
use serde_json::json;
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
type Result<T> = std::result::Result<T, &'static str>;

/// One engine per probe process. Clash also sets process-wide crypto and network
/// defaults. The outer runner must impose a process deadline on thread teardown.
pub struct Engine {
    worker: Option<JoinHandle<()>>,
    stop: CancellationToken,
    domain: SocketAddr,
    canary: SocketAddr,
}

fn reserve() -> Result<TcpListener> {
    TcpListener::bind((LOCAL, 0)).map_err(|_| "loopback bind failed")
}

fn address(listener: &TcpListener) -> Result<SocketAddr> {
    listener.local_addr().map_err(|_| "no loopback address")
}

fn configuration(
    peer_port: u16,
    private_key: &str,
    peer_public_key: &str,
    canary_port: u16,
    domain: SocketAddr,
    canary: SocketAddr,
) -> Result<ClashRuntimeConfig> {
    // The upstream key parser assumes valid input during lazy tunnel startup.
    for key in [private_key, peer_public_key] {
        if key.len() != 44
            || !STANDARD
                .decode(key)
                .is_ok_and(|b| b.len() == 32 && b != [0; 32])
        {
            return Err("invalid synthetic key");
        }
    }
    if peer_port == 0 || canary_port == 0 {
        return Err("invalid synthetic endpoint");
    }

    let data = json!({
        "mode": "rule",
        "log-level": "silent",
        "allow-lan": false,
        "ipv6": false,
        "profile": {
            "store-selected": false,
            "store-fake-ip": false,
            "store-smart-stats": false
        },
        "proxies": [{
            "name": "peer",
            "type": "wireguard",
            "server": LOCAL,
            "port": peer_port,
            "ip": "10.73.5.2/32",
            "private-key": private_key,
            "public-key": peer_public_key,
            "allowed-ips": ["10.73.5.1/32", "127.0.0.1/32"],
            "remote-dns-resolve": true,
            "dns": ["10.73.5.1"]
        }],
        "tunnels": [
            format!("tcp,{domain},stream.test:8080,peer"),
            format!("tcp,{canary},{LOCAL}:{canary_port},peer")
        ],
        "rules": ["MATCH,REJECT"]
    });
    let mut parsed = Config::Str(data.to_string())
        .try_parse_strict()
        .map_err(|_| "generated configuration rejected")?;
    // Each tunnel pins its outbound and fails if that handler is unavailable.
    // Also remove the implicit handler used by ordinary rule fallbacks.
    parsed.proxies.remove("DIRECT");
    parsed.proxy_names.retain(|name| name != "DIRECT");
    Ok(parsed)
}

impl Engine {
    /// Spawn the worker without dialing either tunnel. Listeners bind asynchronously.
    /// The caller must bound its warmup request and verify the peer's decrypted
    /// DNS query and HTTP response before collecting measurements.
    pub fn start(
        peer_port: u16,
        private_key: &str,
        peer_public_key: &str,
        canary_port: u16,
    ) -> Result<Self> {
        let domain = reserve()?;
        let canary = reserve()?;
        let config = configuration(
            peer_port,
            private_key,
            peer_public_key,
            canary_port,
            address(&domain)?,
            address(&canary)?,
        )?;
        Self::launch(config, domain, canary)
    }

    fn launch(
        config: ClashRuntimeConfig,
        domain: TcpListener,
        canary: TcpListener,
    ) -> Result<Self> {
        let addresses = [address(&domain)?, address(&canary)?];
        clash_lib::setup_default_crypto_provider();
        let opts = Options {
            config: Config::Internal(config),
            // Clash attempts a cache.db read even with persistence disabled.
            // Use a non-directory so no working-tree file is ever consulted.
            cwd: Some("/dev/null".into()),
            rt: Some(TokioRuntime::SingleThread),
            log_file: None,
            config_path: None,
        };
        // Clash accepts port numbers only. Hold both reservations until the
        // handoff and require an end-to-end peer check outside this function.
        drop((domain, canary));
        let (worker, stop) =
            clash_lib::start_scaffold_instance(opts).map_err(|_| "engine startup failed")?;
        Ok(Self {
            worker: Some(worker),
            stop,
            domain: addresses[0],
            canary: addresses[1],
        })
    }

    // Only for the standalone linkage sample and tests. Even an empty TCP
    // connection can trigger real DNS and handshake work on the peer.
    fn connect(&self, addr: SocketAddr) -> Result<TcpStream> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if self.worker.as_ref().is_none_or(JoinHandle::is_finished) {
                return Err("engine stopped during startup");
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("tunnel listener startup timed out");
            }
            match TcpStream::connect_timeout(&addr, remaining.min(Duration::from_millis(200))) {
                Ok(stream) => return Ok(stream),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::ConnectionRefused | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) =>
                {
                    thread::sleep(
                        Duration::from_millis(10)
                            .min(deadline.saturating_duration_since(Instant::now())),
                    );
                }
                Err(_) => return Err("tunnel listener unavailable"),
            }
        }
    }

    pub fn domain_addr(&self) -> SocketAddr {
        self.domain
    }

    pub fn canary_addr(&self) -> SocketAddr {
        self.canary
    }

    pub fn shutdown(mut self) -> Result<()> {
        self.finish()
    }

    fn finish(&mut self) -> Result<()> {
        self.stop.cancel();
        if let Some(worker) = self.worker.take() {
            worker.join().map_err(|_| "engine thread failed")?;
        }
        Ok(())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

// The size sample links no test peer. Keep the destination sockets owned by
// this process and generate disposable key material for listener startup only.
pub(super) fn lifecycle() -> Result<()> {
    let peer = UdpSocket::bind((LOCAL, 0)).map_err(|_| "UDP bind failed")?;
    let canary = reserve()?;
    let engine = Engine::start(
        peer.local_addr().map_err(|_| "no UDP address")?.port(),
        &STANDARD.encode([1; 32]),
        &STANDARD.encode([2; 32]),
        address(&canary)?.port(),
    )?;
    let _domain = engine.connect(engine.domain_addr())?;
    let _numeric = engine.connect(engine.canary_addr())?;
    peer.set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|_| "UDP timeout unavailable")?;
    let mut message = [0; 2048];
    let size = peer
        .recv(&mut message)
        .map_err(|_| "no WireGuard initiation")?;
    if size != 148 || message[..4] != [1, 0, 0, 0] {
        return Err("unexpected WireGuard initiation");
    }
    engine.shutdown()?;
    canary
        .set_nonblocking(true)
        .map_err(|_| "canary setup failed")?;
    match canary.accept() {
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(()),
        _ => Err("unexpected direct connection or canary failure"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clash_lib::config::{
        listener::InboundOpts,
        proxy::{OutboundProxy, OutboundProxyProtocol, OutboundWireguard},
    };
    use std::io::Read;

    fn wireguard(config: &mut ClashRuntimeConfig) -> &mut OutboundWireguard {
        let OutboundProxy::ProxyServer(OutboundProxyProtocol::Wireguard(wg)) =
            config.proxies.get_mut("peer").unwrap()
        else {
            panic!("missing WireGuard handler");
        };
        wg
    }

    #[test]
    fn synthetic_keys_and_destinations_are_checked() {
        let valid = STANDARD.encode([1; 32]);
        for bad in [
            "",
            &"@".repeat(44),
            &STANDARD.encode([0; 32]),
            &STANDARD.encode([1; 31]),
        ] {
            assert!(Engine::start(1, bad, &valid, 2).is_err());
            assert!(Engine::start(1, &valid, bad, 2).is_err());
        }
        assert!(Engine::start(0, &valid, &valid, 2).is_err());
        assert!(Engine::start(1, &valid, &valid, 0).is_err());
    }

    #[test]
    fn only_pinned_tunnels_and_in_tunnel_dns() {
        let mut config = configuration(
            1,
            &STANDARD.encode([1; 32]),
            &STANDARD.encode([2; 32]),
            2,
            (LOCAL, 3).into(),
            (LOCAL, 4).into(),
        )
        .unwrap();
        assert_eq!(config.proxies.len(), 2);
        assert!(config.proxies.contains_key("REJECT"));
        assert!(config.proxy_names.iter().all(|name| name != "DIRECT"));
        assert!(!config.dns.enable && !config.tun.enable);
        assert_eq!(config.rules.len(), 1);
        assert_eq!(config.rules[0].to_string(), "MATCH");
        assert_eq!(config.rules[0].target(), "REJECT");
        assert!(!config.profile.store_selected && !config.dns.store_fake_ip);
        assert!(config.general.controller.external_controller.is_none());
        assert!(config.general.controller.external_controller_ipc.is_none());
        assert_eq!(config.listeners.len(), 2);
        for listener in &config.listeners {
            let InboundOpts::Tunnel {
                common_opts,
                network,
                proxy,
                target,
            } = listener
            else {
                panic!("unexpected listener");
            };
            match common_opts.port {
                3 => assert_eq!(target, "stream.test:8080"),
                4 => assert_eq!(target, "127.0.0.1:2"),
                _ => panic!("unexpected tunnel port"),
            }
            assert_eq!(common_opts.listen.0, LOCAL);
            assert!(!common_opts.allow_lan);
            assert_eq!(network, &["tcp"]);
            assert_eq!(proxy.as_deref(), Some("peer"));
        }
        let wg = wireguard(&mut config);
        assert_eq!(wg.common_opts.server, LOCAL.to_string());
        assert_eq!(wg.ip, "10.73.5.2/32");
        assert_eq!(
            wg.allowed_ips.as_deref().unwrap(),
            ["10.73.5.1/32", "127.0.0.1/32"]
        );
        assert_eq!(wg.remote_dns_resolve, Some(true));
        assert_eq!(wg.dns.as_deref().unwrap(), ["10.73.5.1"]);
    }

    #[test]
    fn handshake_and_rejection_of_missing_handler() {
        assert_eq!(crate::patina_clash_probe(), 0);

        let peer = UdpSocket::bind((LOCAL, 0)).unwrap();
        let direct = reserve().unwrap();
        direct.set_nonblocking(true).unwrap();
        let domain = reserve().unwrap();
        let canary = reserve().unwrap();
        let mut config = configuration(
            peer.local_addr().unwrap().port(),
            &STANDARD.encode([1; 32]),
            &STANDARD.encode([2; 32]),
            address(&direct).unwrap().port(),
            address(&domain).unwrap(),
            address(&canary).unwrap(),
        )
        .unwrap();
        // This passes initial parsing, but the upstream handler conversion
        // discards the outbound because it requires a valid IPv4 CIDR.
        wireguard(&mut config).ip = "invalid".into();
        let engine = Engine::launch(config, domain, canary).unwrap();
        let mut stream = engine.connect(engine.canary_addr()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        engine.shutdown().unwrap();
        // Keep the listener through engine teardown, then drain the backlog.
        assert_eq!(direct.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}
