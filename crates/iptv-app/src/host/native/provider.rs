//! Desktop development host for a reviewed TypeScript provider. Only Patina
//! can choose an upstream origin. Every connection goes through its gateway.
//! One reviewed plugin per process. Terminate the process to revoke its grant.
use super::credential_key::vpn::control;
use futures_util::{StreamExt, stream};
use iptv_core::vpn::VpnState;

use http_body_util::{BodyExt, Empty, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Frame, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use iptv_import::BodyStream;
use iptv_net::{NetClient, NetConfig, tunnel::gateway};
use iptv_providers::HttpRequest;
use nsh_core::access::{Capabilities, HostPattern, HttpGrant};
use nsh_engine::{Bundle, Policy};
use std::{
    convert::Infallible,
    net::{Ipv4Addr, TcpListener},
    sync::Arc,
    time::Duration,
};
use url::Url;

use tokio::sync::watch;

fn allowed(state: VpnState) -> bool {
    matches!(
        state,
        VpnState::Connected | VpnState::Off | VpnState::MissingProfile
    )
}

// Treat even a rapid change back to the same state as a new route.
// A pending read loses to a policy change even if both are ready together.
async fn on_route<T>(
    status: &mut watch::Receiver<VpnState>,
    read: impl Future<Output = T>,
) -> Result<T, std::io::Error> {
    let retired = || std::io::Error::other("provider route retired");
    tokio::select! {
        biased;
        _ = status.changed() => Err(retired()),
        item = read => {
            if status.has_changed().unwrap_or(true) { Err(retired()) } else { Ok(item) }
        }
    }
}

type Body = UnsyncBoxBody<Bytes, std::io::Error>;

/// A private directory owned and removed by the foreground launcher. GTK
/// receives only a bundled file name, never a network location to resolve.
pub fn audio_directory() -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    if std::env::var("PATINA_TRUST_LOCAL_VIEW").as_deref() != Ok("1") {
        return None;
    }
    let js = std::path::PathBuf::from(std::env::var_os("PATINA_LOCAL_VIEW")?);
    let root = js.parent()?;
    let dir = root.join("audio");
    if root.parent()? != std::path::Path::new("/dev/shm")
        || !root.file_name()?.to_str()?.starts_with("patina-view-")
    {
        return None;
    }
    for path in [root, &dir] {
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
            return None;
        }
    }
    Some(dir)
}

// Only one complete preview is retained. The temp file disappears on
// replacement or launcher teardown. Incomplete responses are never published.
#[derive(Default)]
struct Preview(tokio::sync::Mutex<Option<tempfile::NamedTempFile>>);
impl Preview {
    async fn stage(
        &self,
        mut body: iptv_net::NetBody,
        status: &mut watch::Receiver<VpnState>,
        route: &Option<iptv_net::tunnel::Route>,
    ) -> Result<Response<Body>, StatusCode> {
        use std::io::Write;
        let offline = StatusCode::SERVICE_UNAVAILABLE;
        let mut slot = self.0.try_lock().map_err(|_| StatusCode::CONFLICT)?;
        let suffix = match body.content_type().unwrap_or_default().split(';').next() {
            Some("audio/wav" | "audio/x-wav") => ".wav",
            Some("audio/mpeg") => ".mp3",
            Some("audio/flac") => ".flac",
            Some("audio/ogg") => ".ogg",
            _ => return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE),
        };
        let mut file = tempfile::Builder::new()
            .suffix(suffix)
            .tempfile_in(audio_directory().ok_or(offline)?)
            .map_err(|_| offline)?;
        let mut remaining = 16 * 1024 * 1024_usize;
        while let Some(chunk) = on_route(status, body.next_chunk())
            .await
            .map_err(|_| offline)?
            .map_err(|_| offline)?
        {
            gateway::ensure_current(route).map_err(|_| offline)?;
            remaining = remaining
                .checked_sub(chunk.len())
                .ok_or(StatusCode::PAYLOAD_TOO_LARGE)?;
            file.write_all(&chunk).map_err(|_| offline)?;
        }
        gateway::ensure_current(route).map_err(|_| offline)?;
        if status.has_changed().unwrap_or(true) {
            return Err(offline);
        }
        let name = file
            .path()
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or(offline)?;
        let asset = format!("asset:/{name}");
        *slot = Some(file);
        Response::builder()
            .header(header::CACHE_CONTROL, "no-store")
            .body(
                Full::new(Bytes::from(asset))
                    .map_err(|x| match x {})
                    .boxed_unsync(),
            )
            .map_err(|_| offline)
    }
}

// The launcher verifies the id, build, origin and file owner before staging.
// Consume the private copy before executing any view code.
struct Credential {
    header: zeroize::Zeroizing<String>,
    routes: Vec<String>,
}

fn valid_route(route: &str) -> bool {
    if !route.starts_with('/') || route.len() > 2048 {
        return false;
    }
    let (path, query) = match route.split_once('?') {
        Some((_, "")) => return false,
        Some(parts) => parts,
        None => (route, ""),
    };
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"._~/-".contains(&b);
    if path.contains("//")
        || path.split('/').any(|part| matches!(part, "." | ".."))
        || !path.bytes().all(plain)
    {
        return false;
    }
    let mut bytes = query.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            if !(0..2).all(|_| bytes.next().is_some_and(|c| c.is_ascii_hexdigit())) {
                return false;
            }
        } else if !plain(b) && !b"=&,+:".contains(&b) {
            return false;
        }
    }
    true
}

impl Credential {
    // Staged by the launcher as header LF value LF JSON array. No legacy fallback.
    fn parse(mut raw: zeroize::Zeroizing<String>) -> Option<Self> {
        if raw.len() > 8192 || !raw.is_ascii() {
            return None;
        }
        let (name, rest) = raw.split_once('\n')?;
        let (value, policy) = rest.split_once('\n')?;
        if policy.contains(['\r', '\n']) {
            return None;
        }
        let routes: Vec<String> = serde_json::from_str(policy).ok()?;
        if !(1..=64).contains(&routes.len())
            || routes
                .iter()
                .enumerate()
                .any(|(i, route)| !valid_route(route) || routes[..i].contains(route))
        {
            return None;
        }
        if name != "Authorization" {
            let key = name.strip_prefix("X-")?.strip_suffix("-Token")?;
            if !(1..=32).contains(&key.len()) || !key.bytes().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
        }
        if !(1..=4096).contains(&value.len())
            || value.trim() != value
            || !value.bytes().all(|c| (32..=126).contains(&c))
        {
            return None;
        }
        let header_len = name.len() + 1 + value.len();
        raw.truncate(header_len);
        Some(Self {
            header: raw,
            routes,
        })
    }
    fn consume() -> Option<Self> {
        use std::io::Read;
        let path = audio_directory()?.parent()?.join("credential");
        let file = std::fs::File::open(&path).ok()?;
        std::fs::remove_file(path).ok()?;
        let mut raw = zeroize::Zeroizing::new(String::new());
        file.take(8193).read_to_string(&mut raw).ok()?;
        Self::parse(raw)
    }
}

// Only a separately approved, literal RFC 1918 server. No hostname can
// resolve into the LAN under this exception. TLS still verifies the origin.
fn private_origin(origin: &Url, approved: Option<&str>) -> bool {
    origin.scheme() == "https"
        && approved == Some(origin.origin().ascii_serialization().as_str())
        && matches!(origin.host(),Some(url::Host::Ipv4(ip)) if ip.is_private())
}

struct Bridge {
    lan: bool,
    auth: Option<Credential>,
    preview: Preview,
    authority: String,
    prefix: String,
    origin: Url,
}
impl Bridge {
    fn parse_origin(raw: &str) -> Option<Url> {
        let origin = Url::parse(raw).ok()?;
        let local = origin.host_str() == Some("127.0.0.1");
        (origin.origin().ascii_serialization() == raw
            && (origin.scheme() == "https" || (local && origin.scheme() == "http")))
            .then_some(origin)
    }
    fn bind() -> Option<(Self, TcpListener)> {
        // The launcher makes only the local NSH hop independent of proxy settings.
        // Upstream routing remains entirely in iptv-net.
        audio_directory()?;
        if std::env::var("GIO_USE_VFS").as_deref() != Ok("local")
            || std::env::var("GIO_USE_PROXY_RESOLVER").as_deref() != Ok("dummy")
            || [
                "ALL_PROXY",
                "all_proxy",
                "HTTPS_PROXY",
                "https_proxy",
                "HTTP_PROXY",
                "http_proxy",
            ]
            .iter()
            .any(|key| std::env::var_os(key).is_some())
        {
            return None;
        }
        let origin = Self::parse_origin(&std::env::var("PATINA_PROVIDER_ORIGIN").ok()?)?;
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
        socket.set_nonblocking(true).ok()?;
        let authority = socket.local_addr().ok()?.to_string();
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).ok()?;
        let nonce = u128::from_be_bytes(bytes);
        let prefix = format!("/{nonce:032x}/");
        Some((
            Self {
                lan: private_origin(
                    &origin,
                    std::env::var("PATINA_PROVIDER_LAN").ok().as_deref(),
                ),
                auth: if std::env::var_os("PATINA_PROVIDER_AUTH").is_some() {
                    Some(Credential::consume()?)
                } else {
                    None
                },
                preview: Preview::default(),
                authority,
                prefix,
                origin,
            },
            socket,
        ))
    }
    fn target(&self, path: &str) -> Option<Url> {
        let relative = path.strip_prefix(&self.prefix)?;
        if relative.starts_with('/') || relative.contains(['\\', '#']) || relative.len() > 8192 {
            return None;
        }
        // Match the raw path and query before URL parsing can normalize either.
        // The trailing slash in the private ticket is the leading slash of the route.
        let route = path.strip_prefix(self.prefix.strip_suffix('/')?)?;
        if let Some(auth) = &self.auth
            && !auth.routes.iter().any(|allowed| allowed == route)
        {
            return None;
        }
        let url = self.origin.join(relative).ok()?;
        if self.auth.is_some() && &url[url::Position::BeforePath..] != route {
            return None;
        }
        (url.origin() == self.origin.origin()
            && url.username().is_empty()
            && url.password().is_none())
        .then_some(url)
    }
    fn grant(&self) -> HttpGrant {
        let mut grant = HttpGrant::default();
        grant.host = HostPattern::new("127.0.0.1").expect("literal loopback");
        grant.port = Some(
            self.authority
                .parse::<std::net::SocketAddr>()
                .expect("bound address")
                .port(),
        );
        grant.schemes.push("http".into());
        grant.methods = vec!["GET".into()];
        grant.path_prefixes.push(self.prefix.clone());
        grant
    }
    fn prepare<B>(&self, req: &Request<B>) -> Result<HttpRequest, StatusCode> {
        let deny = StatusCode::FORBIDDEN;
        if req.method() != Method::GET
            || req.uri().authority().is_some()
            || req
                .headers()
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                != Some(self.authority.as_str())
            || req.headers().contains_key(header::ORIGIN)
            || req.headers().contains_key(header::UPGRADE)
        {
            return Err(deny);
        }
        let target = self
            .target(req.uri().path_and_query().ok_or(deny)?.as_str())
            .ok_or(deny)?;
        let mut upstream = HttpRequest::get(target.as_str());
        upstream.public_only = !self.lan && target.host_str() != Some("127.0.0.1");
        upstream.same_origin_only = true;
        if req.headers().contains_key("x-patina-json") {
            upstream
                .headers
                .push(("Accept".into(), "application/json".into()));
        }
        if let Some(auth) = &self.auth {
            let (name, value) = auth.header.split_once('\n').ok_or(deny)?;
            upstream.headers.push((name.into(), value.into()));
        }
        Ok(upstream)
    }
    async fn forward(&self, req: Request<Incoming>) -> Result<Response<Body>, StatusCode> {
        let upstream = self.prepare(&req)?;
        let preview = req.headers().contains_key("x-patina-preview");
        let status = control::changes().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        self.routed(upstream, preview, status).await
    }
    async fn routed(
        &self,
        upstream: HttpRequest,
        preview: bool,
        mut status: watch::Receiver<VpnState>,
    ) -> Result<Response<Body>, StatusCode> {
        let deny = StatusCode::FORBIDDEN;
        let offline = StatusCode::SERVICE_UNAVAILABLE;
        if !allowed(*status.borrow_and_update()) {
            return Err(offline);
        }
        let client = NetClient::new(NetConfig {
            allow_files: false,
            max_redirects: 0,
            request_timeout: Duration::from_secs(120),
            max_streamed_bytes: 128 << 20,
            ..NetConfig::default()
        })
        .map_err(|_| offline)?;
        // Empty during startup. Never let an unregistered gateway select direct.
        let route = client.config().tunnel.clone();
        if route.is_none() {
            return Err(offline);
        }
        let response = on_route(&mut status, client.fetch_stream(upstream))
            .await
            .map_err(|_| offline)?
            .map_err(|_| offline)?;
        gateway::ensure_current(&route).map_err(|_| offline)?;
        if (300..400).contains(&response.status) {
            return Err(deny);
        }
        if preview && response.is_success() {
            return self.preview.stage(response.body, &mut status, &route).await;
        }
        let mut builder = Response::builder()
            .status(response.status)
            .header(header::CACHE_CONTROL, "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .header("Content-Security-Policy", "default-src 'none'");
        if let Some(len) = response.content_length {
            builder = builder.header(header::CONTENT_LENGTH, len);
        }
        if let Some(content_type) = response.body.content_type()
            && (content_type.starts_with("audio/")
                || content_type.starts_with("image/")
                || content_type.starts_with("application/json"))
        {
            builder = builder.header(header::CONTENT_TYPE, content_type);
        }
        let body = {
            let chunks = stream::try_unfold(
                (response.body, route, status),
                |(mut body, route, mut status)| async move {
                    let chunk = on_route(&mut status, body.next_chunk())
                        .await?
                        .map_err(|_| std::io::Error::other("provider read failed"))?;
                    gateway::ensure_current(&route)
                        .map_err(|_| std::io::Error::other("route retired"))?;
                    Ok::<_, std::io::Error>(
                        chunk.map(|b| (Frame::data(Bytes::from(b)), (body, route, status))),
                    )
                },
            );
            StreamBody::new(chunks).boxed_unsync()
        };
        builder.body(body).map_err(|_| offline)
    }
    async fn serve(self, listener: TcpListener) {
        let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
            return;
        };
        let bridge = Arc::new(self);
        stream::unfold(listener, |listener| async move {
            let (socket, _) = listener.accept().await.ok()?;
            Some((socket, listener))
        })
        .for_each_concurrent(8, |socket| {
            let bridge = bridge.clone();
            async move {
                let service = service_fn(move |req| {
                    let bridge = bridge.clone();
                    async move {
                        let reply = bridge.forward(req).await.unwrap_or_else(|status| {
                            let mut error = Response::new(empty());
                            *error.status_mut() = status;
                            error
                        });
                        Ok::<_, Infallible>(reply)
                    }
                });
                let conn = http1::Builder::new()
                    .keep_alive(false)
                    .max_buf_size(16384)
                    .serve_connection(TokioIo::new(socket), service);
                let _ = tokio::time::timeout(Duration::from_secs(130), conn).await;
            }
        })
        .await;
    }
}

fn empty() -> Body {
    Empty::<Bytes>::new().map_err(|e| match e {}).boxed_unsync()
}

/// Limit both JS and native resources before loading the reviewed chunk.
pub fn install(bundle: Bundle, mut js: String) -> (Bundle, String) {
    let mut active = None;
    if let Some((bridge, listener)) = Bridge::bind() {
        let grant = bridge.grant();
        let base = format!("http://{}{}", bridge.authority, bridge.prefix);
        if super::background("provider-http", move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                rt.block_on(bridge.serve(listener));
            }
        })
        .is_ok()
        {
            active = Some(grant);
            js.insert_str(0, &format!("globalThis.__patinaProviderBase={base:?};\n"));
        }
    }
    (bundle.with_policy(policy(active)), js)
}

fn policy(grant: Option<HttpGrant>) -> Policy {
    let mut grants = Capabilities::default();
    grants.application = true;
    grants.windows = Some(Default::default());
    if let Some(grant) = grant {
        grants.network.http.push(grant);
        grants.audio = true;
    }
    Policy {
        granted: Some(grants),
        ..Policy::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Bridge {
        Bridge {
            lan: false,
            auth: None,
            preview: Preview::default(),
            authority: "127.0.0.1:38970".into(),
            prefix: "/ticket/".into(),
            origin: Bridge::parse_origin("https://media.invalid").unwrap(),
        }
    }

    #[test]
    fn provider_scope_is_one_origin_and_one_local_path() {
        let b = fixture();
        assert_eq!(
            b.target("/ticket/search?q=one").unwrap().as_str(),
            "https://media.invalid/search?q=one"
        );
        for path in [
            "/wrong/search",
            "/ticket//other.invalid",
            "/ticket/https://other.invalid/x",
            "/ticket/file:///tmp/test",
            "/ticket/https://name@media.invalid/x",
            "/ticket/\\other.invalid",
        ] {
            assert!(b.target(path).is_none());
        }
        for origin in [
            "http://media.invalid",
            "file:///tmp/fixture",
            "https://media.invalid/music",
            "https://user@media.invalid",
            "https://media.invalid?q=test",
        ] {
            assert!(Bridge::parse_origin(origin).is_none());
        }
    }

    #[test]
    fn credential_requires_complete_exact_routes() {
        let parse =
            |policy: &str| Credential::parse(format!("Authorization\nexample\n{policy}").into());
        assert!(Credential::parse("Authorization\nexample".to_owned().into()).is_none());
        for policy in [
            "",
            "null",
            "[]",
            "{}",
            "/read\n",
            "[3]",
            r#"["/a","/a"]"#,
            "[\"/a\"]\n",
            r#"["/a",null]"#,
            r#"["/a"] trailing"#,
        ] {
            assert!(parse(policy).is_none());
        }
        for bad in [
            "", "relative", "//host", "/a//b", "/../a", "/a/.", "/%2e/a", "/a#x", "/a\\b", "/a*",
            "/a b", "/a\nb", "/ä", "/a?", "/a?q=*", "/a?q=%2", "/a?q=%zz", "/a?q=x?y", "/a?q=#",
        ] {
            // One malformed entry invalidates the whole policy.
            assert!(parse(&serde_json::to_string(&["/read", bad]).unwrap()).is_none());
        }
        let mut routes: Vec<_> = (0..64).map(|i| format!("/item/{i}")).collect();
        assert!(parse(&serde_json::to_string(&routes).unwrap()).is_some());
        routes.push("/extra".into());
        assert!(parse(&serde_json::to_string(&routes).unwrap()).is_none());
        let route = format!("/{}", "a".repeat(2047));
        assert!(parse(&serde_json::to_string(&[&route]).unwrap()).is_some());
        assert!(parse(&serde_json::to_string(&[format!("{route}b")]).unwrap()).is_none());
        let oversized: Vec<_> = (0..5)
            .map(|i| format!("/{i}{}", "a".repeat(1900)))
            .collect();
        assert!(parse(&serde_json::to_string(&oversized).unwrap()).is_none());
    }

    #[test]
    fn credential_only_reaches_an_exact_get_including_query() {
        let mut b = fixture();
        b.auth = Some(
            Credential::parse(
                "X-App-Token\nexample\n[\"/items?limit=1&sort=a%2Fb\",\"/audio/2\",\"/\"]"
                    .to_owned()
                    .into(),
            )
            .unwrap(),
        );
        let request = |method: Method, uri: &str| {
            let req = Request::builder()
                .method(method)
                .uri(uri)
                .header(header::HOST, b.authority.as_str())
                .header("x-patina-preview", "1")
                .header("x-patina-json", "1")
                .header("X-App-Token", "untrusted")
                .body(())
                .unwrap();
            b.prepare(&req)
        };
        let approved = "/ticket/items?limit=1&sort=a%2Fb";
        let upstream = request(Method::GET, approved).unwrap();
        assert_eq!(
            upstream.url,
            "https://media.invalid/items?limit=1&sort=a%2Fb"
        );
        assert_eq!(upstream.header("X-App-Token"), Some("example"));
        assert!(request(Method::GET, "/ticket/audio/2").is_ok());
        assert_eq!(
            request(Method::GET, "/ticket/").unwrap().url,
            "https://media.invalid/"
        );
        for method in [Method::HEAD, Method::POST, Method::PUT, Method::DELETE] {
            assert!(matches!(
                request(method, approved),
                Err(StatusCode::FORBIDDEN)
            ));
        }
        for path in [
            "/ticket/?action=extra",
            "/ticket/items",
            "/ticket/items?limit=2&sort=a%2Fb",
            "/ticket/items?sort=a%2Fb&limit=1",
            "/ticket/items?limit=1&sort=a%2fb",
            "/ticket/items?limit=1&sort=a%2Fb&limit=1",
            "/ticket/audio/2?extra=1",
            "/ticket/audio/20",
            "/ticket/other/../audio/2",
            "/ticket/%2e/audio/2",
            "/ticket/account",
            "/wrong/audio/2",
            "https://media.invalid/ticket/audio/2",
        ] {
            assert!(matches!(
                request(Method::GET, path),
                Err(StatusCode::FORBIDDEN)
            ));
        }
    }

    #[test]
    fn provider_grant_covers_the_relay_only() {
        let b = fixture();
        let access = policy(Some(b.grant())).access();
        let song = "http://127.0.0.1:38970/ticket/audio";
        assert!(access.allows_media(song));
        assert!(access.allows_http("GET", song));
        assert!(!access.allows_http("POST", song));
        assert!(!access.allows_http("HEAD", song));
        assert!(!access.allows_http("DELETE", song));
        for target in [
            "https://media.invalid/audio",
            "http://127.0.0.1:38971/ticket/audio",
            "http://127.0.0.1:38970/outside/audio",
        ] {
            assert!(!access.allows_http("GET", target));
            assert!(!access.allows_media(target));
            assert!(!access.allows_open_url(target));
        }
        assert!(!access.allows_socket("127.0.0.1", 38970));
        // NSH models WebSocket handshakes as GET. Only our own path is
        // in scope and the HTTP handler rejects all upgrades.
        assert!(!access.allows_websocket("ws://127.0.0.1:38971/ticket/socket"));
        assert!(!access.allows_websocket("wss://media.invalid/audio"));
        let denied = policy(None).access();
        assert!(!denied.allows_http("GET", song));
        assert!(!denied.allows_audio());
    }

    #[test]
    fn provider_read_retires_on_route_change_and_worker_loss() {
        for state in [
            VpnState::Connecting,
            VpnState::Blocked,
            VpnState::Unavailable,
        ] {
            assert!(!allowed(state));
        }
        for state in [VpnState::Connected, VpnState::Off, VpnState::MissingProfile] {
            assert!(allowed(state));
        }
        let (tx, mut rx) = watch::channel(VpnState::Connected);
        futures_util::FutureExt::now_or_never(async {
            assert_eq!(on_route(&mut rx, async { 1 }).await.unwrap(), 1);
            let mut waiting = std::pin::pin!(on_route(&mut rx, std::future::pending::<()>()));
            assert!(futures_util::poll!(&mut waiting).is_pending());
            tx.send_replace(VpnState::Blocked);
            assert!(waiting.await.is_err());
        })
        .expect("a policy change completes the pending read immediately");
        tx.send_replace(VpnState::Connected);
        assert!(
            futures_util::FutureExt::now_or_never(on_route(&mut rx, async { 2 }))
                .unwrap()
                .is_err()
        );
        drop(tx);
        assert!(
            futures_util::FutureExt::now_or_never(on_route(&mut rx, async { 3 }))
                .unwrap()
                .is_err()
        );
    }
}

// Exercise the same route and body checks with the namespace's private peer.
// Production origins still require public addresses except the loopback fixture.
#[cfg(all(test, feature = "test-support"))]
pub(crate) async fn routed_probe(
    status: watch::Receiver<VpnState>,
    length: usize,
    public: bool,
) -> Option<Body> {
    let bridge = Bridge {
        lan: false,
        auth: None,
        preview: Preview::default(),
        authority: "127.0.0.1:38970".into(),
        prefix: "/ticket/".into(),
        origin: Url::parse("http://stream.test:8080").unwrap(),
    };
    let mut req = HttpRequest::get(format!("http://stream.test:8080/bytes/{length}"));
    req.public_only = public;
    req.same_origin_only = true;
    let response = bridge.routed(req, false, status).await.ok()?;
    response.status().is_success().then(|| response.into_body())
}

#[test]
fn credential_is_one_bounded_header() {
    for good in ["Authorization\nBearer example", "X-App-Token\nexample"] {
        assert!(Credential::parse(format!("{good}\n[\"/read\"]").into()).is_some());
    }
    for bad in [
        "Host\nother",
        "Authorization\na\r\nHost: other",
        "Authorization\n",
        "X-Forwarded-For\nhost",
        "X--Token\nabc",
    ] {
        assert!(Credential::parse(format!("{bad}\n[\"/read\"]").into()).is_none());
    }
}

#[test]
fn lan_permission_names_exactly_one_tls_server() {
    let approved = "https://192.168.0.1:8443";
    let url = Url::parse(approved).unwrap();
    assert!(private_origin(&url, Some(approved)));
    assert!(!private_origin(&url, None));
    assert!(!private_origin(&url, Some("https://192.168.0.1")));
    for raw in [
        "https://library.invalid",
        "https://169.254.169.254",
        "http://10.0.0.1",
        "https://127.0.0.1",
        "https://[::1]",
    ] {
        assert!(!private_origin(&Url::parse(raw).unwrap(), Some(raw)));
    }
}
