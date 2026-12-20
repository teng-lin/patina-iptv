//! VPN import, server switching, DNS, and removal operations for `SettingsStore`.
use std::net::IpAddr;

use crate::host::vpn::{
    self, CachedNode, DEFAULT_DNS, ImportResult, Operation, PendingImport, SecretUrl, Status,
    VpnSummary,
};
use crate::kit::{
    i18n::{tr, trf},
    toast::notify,
};
use iptv_core::vpn::VpnState;
use iptv_runtime::Runtime;
use zeroize::Zeroizing;

pub(crate) async fn inspect_summary(runtime: &Runtime) -> VpnSummary {
    vpn::inspect_summary(runtime).await
}

pub(crate) async fn import_raw(
    runtime: &Runtime,
    raw: Zeroizing<Vec<u8>>,
    url: Option<SecretUrl>,
) -> ImportResult {
    // Phone handoff sends pasted subscription links as raw UTF-8 POST bodies.
    if url.is_none()
        && let Ok(text) = std::str::from_utf8(&raw)
    {
        let trimmed = text.trim();
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            return import_text(runtime, trimmed.to_owned()).await;
        }
    }
    parse_raw_bytes(runtime, raw, url).await
}

async fn parse_raw_bytes(
    runtime: &Runtime,
    raw: Zeroizing<Vec<u8>>,
    url: Option<SecretUrl>,
) -> ImportResult {
    if let Some(protocol) = vpn::protocol(&raw) {
        return ImportResult::Ready(PendingImport::Direct { raw, protocol });
    }
    match vpn::servers_with_stats(runtime, raw).await {
        Some(feed) if !feed.nodes.is_empty() => {
            let skipped = feed.skipped;
            let nodes: Vec<CachedNode> = feed
                .nodes
                .into_iter()
                .filter_map(|s| s.into_cached())
                .collect();
            if nodes.is_empty() {
                return ImportResult::Failed(
                    tr("None of the servers in this link work with Patina yet. Ask your provider for a WireGuard .conf or standard server link, or try another link.").to_owned(),
                );
            }
            ImportResult::Ready(PendingImport::Feed {
                url,
                nodes,
                skipped,
                dns: DEFAULT_DNS,
            })
        }
        Some(feed) if feed.skipped > 0 => {
            let count = feed.skipped.to_string();
            ImportResult::Failed(trf(
                "None of the {count} servers in this link work with Patina yet. Ask your provider for a WireGuard .conf or standard server link, or try another link.",
                &[("count", count.as_str().into())],
            ))
        }
        _ => ImportResult::Failed(
            tr("Could not read a valid VPN link or config. Paste a subscription link, server link, or WireGuard .conf.").to_owned(),
        ),
    }
}

pub(crate) async fn import_text(runtime: &Runtime, text: String) -> ImportResult {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ImportResult::Failed(tr("Paste a VPN link or config first.").to_owned());
    }
    if trimmed.starts_with("https://") {
        let url = SecretUrl(Zeroizing::new(trimmed.to_owned()));
        notify(tr("Downloading server list…"));
        let Some(raw) = vpn::download(runtime, &url).await else {
            return ImportResult::Failed(
                tr("Could not download that VPN link. Check the URL and your connection.")
                    .to_owned(),
            );
        };
        return parse_raw_bytes(runtime, raw, Some(url)).await;
    }
    if trimmed.starts_with("http://") {
        return ImportResult::Failed(tr("VPN subscription links must use HTTPS.").to_owned());
    }
    parse_raw_bytes(runtime, Zeroizing::new(trimmed.as_bytes().to_vec()), None).await
}

pub(crate) async fn paste_clipboard(runtime: &Runtime) -> ImportResult {
    let text = nsh_core::element::clipboard_text().await;
    if text.trim().is_empty() {
        return ImportResult::Failed(tr("Clipboard is empty.").to_owned());
    }
    import_text(runtime, text).await
}

pub(crate) async fn scan_qr(runtime: &Runtime) -> ImportResult {
    use crate::host::qr_scan::PhotoScan;
    match crate::host::qr_scan::take_text_photo().await {
        PhotoScan::Code(text) => import_text(runtime, text).await,
        PhotoScan::Canceled => ImportResult::Canceled,
        PhotoScan::NoCode => ImportResult::Failed(
            tr("No QR code found in the photo. Try again with the QR code centered.").to_owned(),
        ),
        PhotoScan::Denied => ImportResult::Failed(
            tr("Allow camera access for Patina in system settings.").to_owned(),
        ),
        PhotoScan::Failed => {
            ImportResult::Failed(tr("The camera did not work. Try again.").to_owned())
        }
    }
}

pub(crate) async fn import_file(runtime: &Runtime) -> ImportResult {
    let Some(raw) = vpn::pick().await else {
        return ImportResult::Canceled;
    };
    import_raw(runtime, raw, None).await
}

pub(crate) async fn save_pending(
    runtime: &Runtime,
    pending: PendingImport,
    selected: usize,
    turn_on: bool,
    replace: bool,
) -> bool {
    let op = match pending {
        PendingImport::Direct { raw, .. } => {
            if replace {
                Operation::ImportReplace(raw)
            } else {
                Operation::Import(raw)
            }
        }
        PendingImport::Feed {
            url, nodes, dns, ..
        } => {
            let index = selected.min(nodes.len().saturating_sub(1));
            Operation::SaveCached {
                url,
                nodes,
                selected: index,
                dns,
                replace,
            }
        }
    };
    if vpn::operation(runtime, op).await != Some(Status::Saved) {
        notify(tr(
            "VPN profile storage unavailable. Unlock your device key storage and try again.",
        ));
        return false;
    }
    if turn_on {
        let state = set_enabled_with_cast_prompt(runtime, true).await;
        if state == VpnState::Connected || state == VpnState::Connecting {
            notify(tr("Profile saved. Connecting VPN…"));
        }
    } else {
        notify(tr("Profile saved. VPN is off."));
    }
    true
}

pub(crate) async fn select_server(runtime: &Runtime, index: usize) -> bool {
    if vpn::operation(runtime, Operation::SelectServer(index)).await == Some(Status::Saved) {
        if runtime.network().vpn().is_some_and(|v| v.state().enabled()) {
            notify(tr("Switching server…"));
        } else {
            notify(tr("Server updated."));
        }
        true
    } else {
        notify(tr("Could not switch VPN server."));
        false
    }
}

pub(crate) async fn set_dns(runtime: &Runtime, dns: IpAddr) -> bool {
    if vpn::operation(runtime, Operation::SetDns(dns)).await == Some(Status::Saved) {
        notify(tr("DNS server updated."));
        true
    } else {
        notify(tr("Could not update DNS server."));
        false
    }
}

pub(crate) async fn set_cert_pin(runtime: &Runtime, pin: Option<[u8; 32]>) -> bool {
    if vpn::operation(runtime, Operation::SetCertPin(pin)).await == Some(Status::Saved) {
        notify(if pin.is_some() {
            tr("Certificate pin updated.")
        } else {
            tr("Certificate pin cleared.")
        });
        true
    } else {
        notify(tr("Could not update certificate pin."));
        false
    }
}

pub(crate) async fn update_servers(runtime: &Runtime) -> bool {
    let state = runtime
        .network()
        .vpn()
        .map_or_else(VpnState::default, |v| v.state());
    if state == VpnState::Blocked {
        notify(tr(
            "VPN is paused. Switch servers or turn off VPN before updating the server list.",
        ));
        return false;
    }
    let summary = inspect_summary(runtime).await;
    let Some(Status::Subscribed(url)) = vpn::operation(runtime, Operation::Inspect).await else {
        notify(tr("No saved subscription link to update."));
        return false;
    };
    notify(tr("Updating server list…"));
    let Some(raw) = vpn::download(runtime, &url).await else {
        notify(tr("Could not download the latest server list."));
        return false;
    };
    match import_raw(runtime, raw, Some(url)).await {
        ImportResult::Ready(PendingImport::Feed {
            url, nodes, dns, ..
        }) => {
            let current_label = summary.server_label.as_deref();
            let selected = current_label
                .and_then(|label| nodes.iter().position(|n| n.label == label))
                .unwrap_or(0);
            let dns = summary.dns.unwrap_or(dns);
            let op = Operation::SaveCached {
                url,
                nodes,
                selected,
                dns,
                replace: true,
            };
            if vpn::operation(runtime, op).await == Some(Status::Saved) {
                notify(tr("Server list updated."));
                true
            } else {
                notify(tr("VPN profile storage unavailable."));
                false
            }
        }
        ImportResult::Failed(msg) => {
            notify(&msg);
            false
        }
        _ => false,
    }
}

pub(crate) async fn remove_profile(runtime: &Runtime) -> bool {
    if runtime.network().vpn().is_some_and(|v| v.state().enabled()) {
        let _ = vpn::set_enabled(runtime, false).await;
    }
    if vpn::operation(runtime, Operation::Delete).await == Some(Status::Empty) {
        notify(tr("VPN profile removed."));
        true
    } else {
        notify(tr("Could not remove VPN profile."));
        false
    }
}

pub(crate) async fn retry(runtime: &Runtime) {
    let _ = vpn::operation(runtime, Operation::Reconnect).await;
}

pub(crate) async fn set_enabled_with_cast_prompt(runtime: &Runtime, enabled: bool) -> VpnState {
    if enabled && runtime.active_cast_ticket().is_some() {
        notify(tr("Stop casting before turning on the VPN."));
        return runtime
            .network()
            .vpn()
            .map_or_else(VpnState::default, |vpn| vpn.state());
    }
    vpn::set_enabled(runtime, enabled).await
}
#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::kit::toast::shown_for_test;
    use crate::stores::fakes::playback_controllers_tests::seeded::{
        NetworkWrap, SeedOptions, run_seeded_async_on,
    };
    use base64::{
        Engine, engine::general_purpose::STANDARD,
        engine::general_purpose::URL_SAFE_NO_PAD as STANDARD_NO_PAD_URL,
    };
    use nsh_core::element::create_root;
    use std::rc::Rc;

    /// Runs `body` in the seeded app environment (a reactive runtime, an
    /// executor and a real runtime on a temporary directory) with a notice
    /// line to read back what the port told the viewer.
    fn run(body: impl FnOnce(Rc<Runtime>) -> crate::stores::ports::BoxFuture<()> + Send + 'static) {
        run_on(None, body);
    }

    /// [`run`] with `network` wrapped round the runtime's own, to see its requests.
    fn run_on(
        network: Option<NetworkWrap>,
        body: impl FnOnce(Rc<Runtime>) -> crate::stores::ports::BoxFuture<()> + Send + 'static,
    ) {
        // The VPN is off where the host keeps no profile (Windows, the web).
        if !(crate::host::LINUX || crate::host::MACOS) {
            return;
        }
        crate::host::credential_key::install_test_key([7; 32]);
        run_seeded_async_on(SeedOptions::default(), network, move |env| {
            Box::pin(async move {
                let (_owner, ()) = create_root(crate::kit::toast::provide_for_test);
                body(env.runtime).await;
            })
        });
    }

    fn conf() -> Zeroizing<Vec<u8>> {
        Zeroizing::new(
            format!(
                "[Interface]\nPrivateKey={}\nDNS=10.0.0.1\nAddress=10.0.0.2/32\n[Peer]\nPublicKey={}\nAllowedIPs=0.0.0.0/0\nEndpoint=192.0.2.1:51820",
                STANDARD.encode([3; 32]),
                STANDARD.encode([4; 32])
            )
            .into_bytes(),
        )
    }

    const SERVER: &str = "192.0.2.10";
    const UUID: &str = "01234567-89ab-4cde-abcd-0123456789ab";

    /// Two servers this app can use and one it cannot (a Reality link).
    fn feed() -> String {
        let ss = STANDARD_NO_PAD_URL.encode("aes-128-gcm:generated");
        format!(
            "ss://{ss}@{SERVER}:443#North\nhy2://generated@{SERVER}:443?sni=edge.test#South\nvless://{UUID}@{SERVER}:443?security=reality&sni=edge.test#Skipped"
        )
    }

    fn failed(result: ImportResult) -> String {
        match result {
            ImportResult::Failed(message) => message,
            ImportResult::Ready(_) => panic!("expected a failure, got a ready import"),
            ImportResult::Canceled => panic!("expected a failure, got a cancel"),
        }
    }

    fn ready(result: ImportResult) -> PendingImport {
        match result {
            ImportResult::Ready(pending) => pending,
            ImportResult::Failed(message) => panic!("expected a ready import, got: {message}"),
            ImportResult::Canceled => panic!("expected a ready import, got a cancel"),
        }
    }

    async fn label(runtime: &Runtime) -> Option<String> {
        inspect_summary(runtime).await.server_label
    }

    /// The runtime's own network until [`Self::arm`], then one that counts the
    /// clients asked of it and gives none: no request leaves the test.
    struct CountingNetwork {
        inner: std::sync::Arc<dyn iptv_runtime::network::Network>,
        armed: std::sync::atomic::AtomicBool,
        requests: std::sync::atomic::AtomicUsize,
    }

    impl CountingNetwork {
        fn arm(&self) {
            self.armed.store(true, std::sync::atomic::Ordering::SeqCst);
        }

        fn requests(&self) -> usize {
            self.requests.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl iptv_runtime::network::Network for CountingNetwork {
        fn vpn(&self) -> Option<&dyn iptv_core::vpn::VpnControl> {
            self.inner.vpn()
        }

        fn client(
            &self,
            config: &iptv_runtime::network::NetworkConfig,
        ) -> Result<iptv_runtime::network::Client, iptv_import::FetchError> {
            if !self.armed.load(std::sync::atomic::Ordering::SeqCst) {
                return self.inner.client(config);
            }
            self.requests
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(iptv_import::FetchError::new(
                iptv_import::FetchErrorKind::Connect,
                "synthetic network",
            ))
        }
    }

    #[test]
    fn pasted_text_is_judged_before_anything_is_fetched() {
        let counted: std::sync::Arc<std::sync::OnceLock<std::sync::Arc<CountingNetwork>>> =
            Default::default();
        let wrapped = std::sync::Arc::clone(&counted);
        let wrap: NetworkWrap = Box::new(move |inner| {
            let network = std::sync::Arc::new(CountingNetwork {
                inner,
                armed: false.into(),
                requests: 0.into(),
            });
            let _ = wrapped.set(std::sync::Arc::clone(&network));
            network
        });
        run_on(Some(wrap), move |runtime| {
            Box::pin(async move {
                let counted = counted.get().expect("the runtime was built on it").clone();
                counted.arm();
                assert_eq!(
                    failed(import_text(&runtime, " \n\t".into()).await),
                    "Paste a VPN link or config first."
                );
                assert_eq!(
                    failed(import_text(&runtime, "http://feed.example.test/list".into()).await),
                    "VPN subscription links must use HTTPS."
                );
                assert!(
                    failed(import_text(&runtime, "not a vpn link".into()).await)
                        .starts_with("Could not read a valid VPN link or config.")
                );
                // A link with credentials is refused without a request.
                assert!(
                    failed(
                        import_text(&runtime, "https://user:pw@feed.example.test/list".into())
                            .await
                    )
                    .starts_with("Could not download that VPN link.")
                );
                assert_eq!(counted.requests(), 0, "nothing was fetched");
                // The count sees a fetch: a link without credentials is tried.
                assert!(
                    failed(import_text(&runtime, "https://feed.example.test/list".into()).await)
                        .starts_with("Could not download that VPN link.")
                );
                assert_eq!(counted.requests(), 1, "an ordinary link is fetched");
            })
        });
    }

    #[test]
    fn a_pasted_config_is_ready_as_a_direct_profile_and_a_feed_as_its_servers() {
        run(|runtime| {
            Box::pin(async move {
                let text = String::from_utf8(conf().to_vec()).unwrap();
                match ready(import_text(&runtime, format!("  {text}\n")).await) {
                    PendingImport::Direct { protocol, .. } => assert_eq!(protocol, "WireGuard"),
                    PendingImport::Feed { .. } => panic!("a config is a direct profile"),
                }
                match ready(import_text(&runtime, feed()).await) {
                    PendingImport::Feed {
                        url,
                        nodes,
                        skipped,
                        dns,
                    } => {
                        assert!(url.is_none(), "pasted servers have no link to update from");
                        assert_eq!(
                            nodes.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(),
                            ["North", "South"]
                        );
                        assert_eq!(skipped, 1);
                        assert_eq!(dns, DEFAULT_DNS);
                    }
                    PendingImport::Direct { .. } => panic!("a feed lists servers"),
                }
            })
        });
    }

    #[test]
    fn a_feed_with_no_usable_server_says_how_many_it_skipped() {
        run(|runtime| {
            Box::pin(async move {
                let only_unusable = format!(
                    "vless://{UUID}@{SERVER}:443?security=reality&sni=edge.test\nvless://{UUID}@{SERVER}:444?security=reality&sni=edge.test"
                );
                let message = failed(import_text(&runtime, only_unusable).await);
                assert!(
                    message.starts_with("None of the 2 servers in this link work with Patina yet."),
                    "{message}"
                );
            })
        });
    }

    #[test]
    fn a_raw_link_body_is_read_as_a_link_but_a_downloaded_feed_is_not() {
        run(|runtime| {
            Box::pin(async move {
                // The phone hand-off posts a pasted link as raw bytes: it is fetched, not parsed.
                let posted =
                    Zeroizing::new(b"  https://user:pw@feed.example.test/list \n".to_vec());
                assert!(
                    failed(import_raw(&runtime, posted, None).await)
                        .starts_with("Could not download that VPN link.")
                );
                // The same bytes that came from a link are content, never a link to follow.
                let downloaded = Zeroizing::new(b"https://user:pw@feed.example.test/list".to_vec());
                let url = SecretUrl(Zeroizing::new("https://feed.example.test/list".to_owned()));
                let message = failed(import_raw(&runtime, downloaded, Some(url)).await);
                assert!(!message.starts_with("Could not download"), "{message}");
                // A file that is not UTF-8 text goes straight to the parser.
                let binary = Zeroizing::new(vec![0xff, 0xfe, 0x00]);
                assert!(
                    failed(import_raw(&runtime, binary, None).await)
                        .starts_with("Could not read a valid VPN link or config.")
                );
            })
        });
    }

    #[test]
    fn a_downloaded_feed_keeps_the_link_it_came_from() {
        run(|runtime| {
            Box::pin(async move {
                let url = SecretUrl(Zeroizing::new("https://feed.example.test/list".to_owned()));
                let raw = Zeroizing::new(feed().into_bytes());
                match ready(import_raw(&runtime, raw, Some(url)).await) {
                    PendingImport::Feed { url, nodes, .. } => {
                        assert_eq!(nodes.len(), 2);
                        assert_eq!(url.unwrap().0.as_str(), "https://feed.example.test/list");
                    }
                    PendingImport::Direct { .. } => panic!("a feed lists servers"),
                }
            })
        });
    }

    #[test]
    fn saving_a_config_stores_one_profile_that_can_be_removed() {
        run(|runtime| {
            Box::pin(async move {
                assert!(!inspect_summary(&runtime).await.has_profile);
                let pending = PendingImport::Direct {
                    raw: conf(),
                    protocol: "WireGuard",
                };
                assert!(save_pending(&runtime, pending, 0, false, false).await);
                assert_eq!(
                    shown_for_test().as_deref(),
                    Some("Profile saved. VPN is off.")
                );
                let summary = inspect_summary(&runtime).await;
                assert!(summary.has_profile);
                assert_eq!(summary.protocol, Some("WireGuard"));
                assert!(!summary.has_subscription);
                // Replacing is allowed over a stored profile.
                let again = PendingImport::Direct {
                    raw: conf(),
                    protocol: "WireGuard",
                };
                assert!(save_pending(&runtime, again, 0, false, true).await);
                assert!(remove_profile(&runtime).await);
                assert_eq!(shown_for_test().as_deref(), Some("VPN profile removed."));
                assert!(!inspect_summary(&runtime).await.has_profile);
            })
        });
    }

    #[test]
    fn saving_a_feed_selects_a_server_that_exists_and_a_later_choice_sticks() {
        run(|runtime| {
            Box::pin(async move {
                let pending = ready(import_text(&runtime, feed()).await);
                // Asking for a server past the end picks the last one.
                assert!(save_pending(&runtime, pending, 99, false, false).await);
                assert_eq!(label(&runtime).await.as_deref(), Some("South"));
                assert!(select_server(&runtime, 0).await);
                assert_eq!(shown_for_test().as_deref(), Some("Server updated."));
                assert_eq!(label(&runtime).await.as_deref(), Some("North"));
                assert!(!select_server(&runtime, 9).await);
                assert_eq!(
                    shown_for_test().as_deref(),
                    Some("Could not switch VPN server.")
                );
                assert_eq!(label(&runtime).await.as_deref(), Some("North"));
            })
        });
    }

    #[test]
    fn a_dns_choice_is_kept_and_refused_without_a_profile() {
        run(|runtime| {
            Box::pin(async move {
                let dns: IpAddr = "192.0.2.53".parse().unwrap();
                assert!(!set_dns(&runtime, dns).await);
                assert_eq!(
                    shown_for_test().as_deref(),
                    Some("Could not update DNS server.")
                );
                let pending = ready(import_text(&runtime, feed()).await);
                assert!(save_pending(&runtime, pending, 0, false, false).await);
                assert!(set_dns(&runtime, dns).await);
                assert_eq!(shown_for_test().as_deref(), Some("DNS server updated."));
                assert_eq!(inspect_summary(&runtime).await.dns, Some(dns));
            })
        });
    }

    #[test]
    fn updating_the_server_list_needs_a_saved_subscription_link() {
        run(|runtime| {
            Box::pin(async move {
                assert!(!update_servers(&runtime).await, "nothing is saved");
                assert_eq!(
                    shown_for_test().as_deref(),
                    Some("No saved subscription link to update.")
                );
                let pending = ready(import_text(&runtime, feed()).await);
                assert!(save_pending(&runtime, pending, 0, false, false).await);
                // Servers saved from pasted text have no link to fetch again.
                assert!(!update_servers(&runtime).await);
                assert_eq!(
                    shown_for_test().as_deref(),
                    Some("No saved subscription link to update.")
                );
            })
        });
    }

    #[test]
    fn turning_the_vpn_off_and_retrying_with_no_profile_change_nothing() {
        run(|runtime| {
            Box::pin(async move {
                // With nothing stored there is nothing to remove, and it says so.
                assert!(!remove_profile(&runtime).await);
                assert_eq!(
                    shown_for_test().as_deref(),
                    Some("Could not remove VPN profile.")
                );
                retry(&runtime).await;
                assert_eq!(
                    set_enabled_with_cast_prompt(&runtime, false).await,
                    VpnState::default()
                );
                assert!(!inspect_summary(&runtime).await.has_profile);
            })
        });
    }
}
