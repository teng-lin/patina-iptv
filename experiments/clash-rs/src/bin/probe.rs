//! End-to-end loopback probe. Never accepts a configuration or a remote address.
use iptv_import::BodyStream;
use iptv_net::{
    FetchErrorKind, NetClient, NetConfig,
    playback::{CastRelayFormat, PlaybackPolicy, PlaybackRelay},
    recording,
};
use iptv_providers::HttpRequest;
use patina_clash::{Engine, peer::Peer};
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener as AsyncListener, TcpStream},
    time::timeout,
};

type Check<T = ()> = Result<T, &'static str>;
const LIMIT: Duration = Duration::from_secs(30);
const SAMPLE: usize = 4 * 1024 * 1024;

fn policy() -> PlaybackPolicy {
    PlaybackPolicy {
        // The source is our own numeric loopback tunnel, never a content-supplied URL.
        public_only: false,
        ..Default::default()
    }
}

async fn get(client: &NetClient, url: &str) -> Check<Vec<u8>> {
    let response = client
        .fetch(HttpRequest::get(url))
        .await
        .map_err(|_| "fetch failed")?;
    if response.status != 200 {
        return Err("non-200 response");
    }
    Ok(response.body)
}

fn verify_ts(bytes: &[u8]) -> Check {
    if bytes.len() != 8 * 188
        || bytes.chunks(188).any(|packet| {
            packet.len() != 188
                || packet[..4] != [0x47, 0x1f, 0xff, 0x10]
                || packet[4..].iter().any(|&byte| byte != 0x5a)
        })
    {
        return Err("incorrect recording or relay payload");
    }
    Ok(())
}

async fn playback(client: &NetClient, source: &str, cast: bool) -> Check {
    let (relay, manifest) = if cast {
        let (relay, mut admission) = PlaybackRelay::start_cast(
            source,
            &[],
            policy(),
            (Ipv4Addr::LOCALHOST, 0).into(),
            Ipv4Addr::LOCALHOST.into(),
            CastRelayFormat::Hls,
        )
        .map_err(|_| "Cast relay startup")?;
        let authorize = async move { admission.connected().await && admission.allow() };
        let (manifest, allowed) = tokio::join!(get(client, relay.url()), authorize);
        if !allowed {
            return Err("Cast admission failed");
        }
        (relay, manifest?)
    } else {
        let relay = PlaybackRelay::start_with_policy(source, &[], policy())
            .map_err(|_| "playback relay startup")?;
        let manifest = get(client, relay.url()).await?;
        (relay, manifest)
    };
    let manifest = std::str::from_utf8(&manifest).map_err(|_| "invalid manifest")?;
    let segment = manifest
        .lines()
        .find(|s| !s.is_empty() && !s.starts_with('#'))
        .filter(|s| relay.owns_url(s))
        .ok_or("segment escaped relay")?;
    let data = get(client, segment).await?;
    relay.shutdown().await;
    verify_ts(&data)
}

async fn headers(socket: &mut TcpStream) -> Check<Vec<u8>> {
    let mut buf = [0; 8192];
    let mut n = 0;
    while n < buf.len() {
        let read = socket
            .read(&mut buf[n..])
            .await
            .map_err(|_| "read request")?;
        if read == 0 {
            break;
        }
        n += read;
        if buf[..n].ends_with(b"\r\n\r\n") {
            return Ok(buf[..n].to_vec());
        }
    }
    Err("missing or oversized headers")
}

// The relay has its own redirect policy. Keep its origin bound for the
// entire media run and release only exact generated HTTP messages. Even
// a replacement tunnel listener cannot supply a Location or playlist URL.
async fn serve_media(listener: &AsyncListener, tunnel: SocketAddr) -> Check {
    loop {
        let (mut downstream, _) = listener.accept().await.map_err(|_| "accept media")?;
        let request = headers(&mut downstream).await?;
        let expected = patina_clash::peer::media_response(&request).ok_or("unknown media path")?;
        let mut upstream = TcpStream::connect(tunnel)
            .await
            .map_err(|_| "connect media")?;
        upstream
            .write_all(&request)
            .await
            .map_err(|_| "send media request")?;
        let mut response = vec![0; expected.len()];
        upstream
            .read_exact(&mut response)
            .await
            .map_err(|_| "short media response")?;
        if response != expected {
            return Err("unexpected media response");
        }
        downstream
            .write_all(&response)
            .await
            .map_err(|_| "return media response")?;
    }
}

async fn guarded_media(client: &NetClient, tunnel: SocketAddr) -> Check {
    let listener = AsyncListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| "bind media")?;
    let root = format!(
        "http://{}",
        listener.local_addr().map_err(|_| "media address")?
    );
    tokio::select! {
        result = serve_media(&listener, tunnel) => result,
        result = media(client, &root) => result,
    }
}

async fn media(client: &NetClient, root: &str) -> Check {
    let source = format!("{root}/stream.m3u8");
    playback(client, &source, false).await?;
    playback(client, &source, true).await?;
    let dir = tempfile::tempdir_in(".").map_err(|_| "need a writable working directory")?;
    let file = dir.path().join("recording.ts");
    // Live capture treats ENDLIST as early EOF. Only accept this outcome
    // together with the complete, byte-for-byte recording below.
    let result = recording::capture(&source, &[], policy(), &file, 1024 * 1024).await;
    if result != Err(recording::Failure::Network) {
        return Err("expected live capture to stop at ENDLIST");
    }
    verify_ts(&std::fs::read(file).map_err(|_| "missing recording")?)
}

async fn peer_loss(client: &NetClient, engine: &Engine, peer: &mut Peer) -> Check {
    // Stop after the first chunk of a response too large to buffer in the tunnel.
    let url = format!("http://{}/bytes/134217728", engine.domain_addr());
    let mut stream = client
        .fetch_stream(HttpRequest::get(url))
        .await
        .map_err(|_| "interruption setup")?;
    let first = stream
        .body
        .next_chunk()
        .await
        .map_err(|_| "stream read")?
        .ok_or("empty stream")?;
    if stream.status != 200 || first.is_empty() || first.iter().any(|&b| b != 0x5a) {
        return Err("invalid stream");
    }
    peer.stop()?;
    // EOF without a body error would incorrectly treat an interrupted download as complete.
    while let Ok(chunk) = stream.body.next_chunk().await {
        if chunk.is_none() {
            return Err("stream succeeded after peer loss");
        }
    }
    for addr in [engine.domain_addr(), engine.canary_addr()] {
        let mut request = HttpRequest::get(format!("http://{addr}/bytes/64"));
        request.timeout = Some(Duration::from_secs(3));
        if client.fetch(request).await.is_ok() {
            return Err("fresh request succeeded after peer loss");
        }
    }
    Ok(())
}

// A port reservation must be released before clash-rs binds. A different
// listener could accept a TCP connection and then fail our negative test.
// Require evidence of the named canary destination *inside* WireGuard first.
async fn canary_path(engine: &Engine, peer: &Peer, port: u16) -> Check {
    let _connection = tokio::net::TcpStream::connect(engine.canary_addr())
        .await
        .map_err(|_| "canary listener unavailable")?;
    while !peer.saw_canary_syn(port) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Ok(())
}

fn probe_client() -> Check<NetClient> {
    NetClient::new(NetConfig {
        max_redirects: 0,
        read_timeout: Duration::from_secs(6),
        request_timeout: LIMIT,
        allow_files: false,
        ..Default::default()
    })
    .map_err(|_| "client setup")
}

async fn exercise(engine: &Engine, peer: &mut Peer, port: u16) -> Check {
    let client = probe_client()?;
    let root = format!("http://{}", engine.domain_addr());
    let url = format!("{root}/bytes/{SAMPLE}");
    let mut restricted = HttpRequest::get(&url);
    restricted.public_only = true;
    if !matches!(client.fetch(restricted).await, Err(error) if error.kind == FetchErrorKind::InvalidRequest)
        || peer.requests() != 0
    {
        return Err("public-only requests must refuse loopback");
    }
    for sample in 0..=3 {
        let prior = peer.requests();
        let queries = peer.dns_queries();
        let start = Instant::now();
        // Only the warm-up waits for the asynchronous listener bind.
        // Never retry a measured transfer or a failure after reaching the peer.
        let response = loop {
            let mut request = HttpRequest::get(&url);
            request.preserve_gzip = sample == 0;
            match client.fetch(request).await {
                Ok(response) => break response,
                Err(error)
                    if sample == 0
                        && error.kind == FetchErrorKind::Connect
                        && start.elapsed() < Duration::from_secs(10)
                        && peer.dns_queries() == queries =>
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(_) => return Err("tunneled download failed"),
            }
        };
        let body = response.body;
        let elapsed = start.elapsed();
        if response.status != 200
            || body.len() != SAMPLE
            || body.iter().any(|&b| b != 0x5a)
            || peer.requests() <= prior
            || peer.dns_queries() <= queries
        {
            return Err("missing decrypted HTTP or DNS evidence");
        }
        if sample > 0 {
            let mbps = SAMPLE as f64 * 8.0 / elapsed.as_secs_f64() / 1e6;
            println!(
                "sample={sample} bytes={SAMPLE} elapsed_us={} Mbps={mbps:.2}",
                elapsed.as_micros()
            );
        }
    }
    let before_media = peer.requests();
    timeout(LIMIT, guarded_media(&client, engine.domain_addr()))
        .await
        .map_err(|_| "media deadline")??;
    if peer.requests() < before_media + 6 {
        return Err("missing upstream manifest or segment requests");
    }
    println!(
        "playback, Cast and capture verified, DNS={} HTTP={}",
        peer.dns_queries(),
        peer.requests()
    );
    timeout(Duration::from_secs(5), canary_path(engine, peer, port))
        .await
        .map_err(|_| "canary SYN did not reach WireGuard peer")??;
    peer_loss(&client, engine, peer).await
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Check {
    let canary = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| "bind canary")?;
    canary
        .set_nonblocking(true)
        .map_err(|_| "configure canary")?;
    let port = canary.local_addr().map_err(|_| "canary address")?.port();
    let mut peer = Peer::start()?;
    let engine = Engine::start(peer.port(), peer.private_key(), peer.public_key(), port)?;
    let result = exercise(&engine, &mut peer, port).await;
    let stopped = engine.shutdown();
    match canary.accept() {
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        _ => return Err("unexpected direct connection or canary failure"),
    }
    stopped?;
    result?;
    println!("peer loss interrupted active stream, fresh requests failed, direct connections=0");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reject_redirects_before_following_and_before_relay_delivery() {
        let mock = AsyncListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = mock.local_addr().unwrap();
        let client = probe_client().unwrap();
        let redirect = || async {
            let (mut stream, _) = mock.accept().await.unwrap();
            headers(&mut stream).await.unwrap();
            // Long enough to test exact response comparison, not just early EOF.
            let mut reply = b"HTTP/1.1 302 Found\r\nLocation: /forbidden\r\n\
                Content-Length: 256\r\nConnection: close\r\n\r\n"
                .to_vec();
            reply.extend([b'x'; 256]);
            stream.write_all(&reply).await.unwrap();
        };
        let check = async {
            let request = HttpRequest::get(format!("http://{addr}/stream.m3u8"));
            let (_, result) = tokio::join!(redirect(), client.fetch(request));
            assert!(matches!(result, Err(error) if error.kind == FetchErrorKind::Redirect));

            let listener = AsyncListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let mut socket = TcpStream::connect(listener.local_addr().unwrap())
                .await
                .unwrap();
            socket
                .write_all(b"GET /stream.m3u8 HTTP/1.1\r\nHost: stream.test\r\n\r\n")
                .await
                .unwrap();
            let (_, result) = tokio::join!(redirect(), serve_media(&listener, addr));
            assert_eq!(result, Err("unexpected media response"));
            let mut byte = [0];
            assert_eq!(socket.read(&mut byte).await.unwrap(), 0);
        };
        timeout(Duration::from_secs(5), check).await.unwrap();
    }
}
