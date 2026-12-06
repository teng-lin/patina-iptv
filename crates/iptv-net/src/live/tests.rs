use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::oneshot;

struct Fixture {
    url: String,
    requests: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Fixture {
    async fn start(hls: bool) -> Self {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let url = format!(
            "http://{}/live.{}",
            listener.local_addr().unwrap(),
            if hls { "m3u8" } else { "ts" }
        );
        let requests = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let seen = requests.clone();
        let count = active.clone();
        let high = peak.clone();
        let task = tokio::spawn(async move {
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    Some(_) = clients.join_next(), if !clients.is_empty() => {},
                    connection = listener.accept() => {
                        let (mut socket, _) = connection.unwrap();
                        let seen = seen.clone(); let count = count.clone(); let high = high.clone();
                        clients.spawn(async move {
                            let mut head = Vec::new();
                            while !head.ends_with(b"\r\n\r\n") { head.push(socket.read_u8().await?); }
                            let request = String::from_utf8(head).unwrap();
                            assert!(request.to_ascii_lowercase().contains("x-generated-auth: generated-secret\r\n"));
                            let step = seen.fetch_add(1, Ordering::SeqCst);
                            let current = count.fetch_add(1, Ordering::SeqCst) + 1;
                            high.fetch_max(current, Ordering::SeqCst);
                            struct Active(Arc<AtomicUsize>);
                            impl Drop for Active { fn drop(&mut self) { self.0.fetch_sub(1, Ordering::SeqCst); } }
                            let _active = Active(count);
                            if hls {
                                let body = if request.starts_with("GET /live.m3u8 ") {
                                    format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{}\n#EXTINF:1,\nsegment-{step}.ts\n", step / 2).into_bytes()
                                } else { packet(step as u8).repeat(8) };
                                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await?;
                                socket.write_all(&body).await?;
                            } else {
                                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").await?;
                                for n in 0..1000 {
                                    let bytes = packet(n as u8).repeat(8);
                                    socket.write_all(format!("{:x}\r\n", bytes.len()).as_bytes()).await?;
                                    socket.write_all(&bytes).await?;
                                    socket.write_all(b"\r\n").await?;
                                    tokio::time::sleep(Duration::from_millis(20)).await;
                                }
                            }
                            Ok::<(), io::Error>(())
                        });
                    }
                }
            }
        });
        Self {
            url,
            requests,
            active,
            peak,
            task,
        }
    }
}
fn packet(value: u8) -> Vec<u8> {
    let mut bytes = vec![value; 188];
    bytes[0] = 0x47;
    bytes
}
fn policy() -> PlaybackPolicy {
    PlaybackPolicy {
        public_only: false,
        #[cfg(debug_assertions)]
        allow_private_fixture: true,
        ..Default::default()
    }
}
async fn start(fixture: &Fixture) -> LiveInput {
    LiveInput::start(
        &fixture.url,
        &[("X-Generated-Auth".into(), "generated-secret".into())],
        policy(),
    )
    .await
    .unwrap()
}
async fn until(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn ts_playback_capture_and_zap_retain_one_upstream_then_release() {
    let fixture = Fixture::start(false).await;
    let playback = start(&fixture).await;
    let capture = playback.clone();
    let client = recording::client().unwrap();
    let mut response = client.get(playback.url()).send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert!(
        response
            .chunk()
            .await
            .unwrap()
            .unwrap()
            .starts_with(&[0x47])
    );
    let mut reader = capture.subscribe();
    assert_eq!(reader.next().await.unwrap()[0], 0x47);
    assert_eq!(fixture.requests.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.active.load(Ordering::SeqCst), 1);
    drop(response);
    drop(playback);
    for _ in 0..3 {
        assert_eq!(reader.next().await.unwrap()[0], 0x47);
    }
    assert_eq!(fixture.requests.load(Ordering::SeqCst), 1);
    drop(reader);
    drop(capture);
    until(|| fixture.active.load(Ordering::SeqCst) == 0).await;
    assert_eq!(fixture.peak.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn hls_segments_have_one_ingestor_for_both_consumers_and_auth_stays_upstream() {
    let fixture = Fixture::start(true).await;
    let playback = start(&fixture).await;
    let capture = playback.clone();
    let mut one = playback.subscribe();
    let mut two = capture.subscribe();
    for _ in 0..3 {
        assert_eq!(one.next().await.unwrap(), two.next().await.unwrap());
    }
    assert_eq!(
        fixture.requests.load(Ordering::SeqCst),
        8,
        "one manifest and one segment per sequence"
    );
    assert_eq!(fixture.peak.load(Ordering::SeqCst), 1);
    drop(playback);
    drop(capture);
    drop(one);
    drop(two);
    until(|| fixture.active.load(Ordering::SeqCst) == 0).await;
}
#[tokio::test]
async fn stopping_capture_does_not_change_playback_or_reopen_upstream() {
    let fixture = Fixture::start(false).await;
    let playback = start(&fixture).await;
    let mut reader = playback.subscribe();
    let path = std::env::temp_dir().join(format!(
        "patina-generated-shared-{}.ts",
        playback.url().split('/').nth(3).unwrap()
    ));
    let input = playback.clone();
    let output = path.clone();
    let capture =
        tokio::spawn(async move { recording::capture_shared(&input, &output, 1024 * 1024).await });
    until(|| std::fs::metadata(&path).is_ok_and(|m| m.len() >= 188)).await;
    capture.abort();
    let _ = capture.await;
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len() % 188, 0);
    assert!(
        bytes
            .as_chunks::<188>()
            .0
            .iter()
            .all(|packet| packet[0] == 0x47)
    );
    for _ in 0..3 {
        reader.next().await.unwrap();
    }
    assert_eq!(fixture.requests.load(Ordering::SeqCst), 1);
    assert!(playback.is_running());
    std::fs::remove_file(path).unwrap();
}
#[tokio::test]
async fn bounded_lag_is_explicit_and_does_not_block_other_readers() {
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let mut governor = LiveReader::new(shared.clone());
    let mut lagged = LiveReader::new(shared.clone());
    let mut sink = Fanout {
        shared: shared.clone(),
        ready: None,
        validated: None,
        pending: vec![],
        first: Arc::new(AtomicBool::new(false)),
        partial: false,
    };
    for _ in 0..(BUFFER / CHUNK + 2) {
        sink.write(&packet(1).repeat(CHUNK / 188)).await.unwrap();
        governor.next().await.unwrap();
    }
    assert_eq!(lagged.next().await, Err(Failure::Gap));
    let mut recent = LiveReader::new(shared.clone());
    recent.cursor = shared.lock().chunks.front().unwrap().0;
    assert_eq!(recent.next().await.unwrap().len(), CHUNK);
    assert!(shared.lock().bytes <= BUFFER);
}

#[tokio::test(start_paused = true)]
async fn a_stalled_first_capture_does_not_block_playback_and_reports_a_gap() {
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let mut stalled_capture = LiveReader::new(shared.clone());
    let mut playback = LiveReader::new(shared.clone());
    let mut sink = Fanout {
        shared: shared.clone(),
        ready: None,
        validated: None,
        pending: vec![],
        first: Arc::new(AtomicBool::new(false)),
        partial: false,
    };
    for sequence in 0..(BUFFER / CHUNK + 2) {
        let chunk = packet(sequence as u8).repeat(CHUNK / 188);
        tokio::time::timeout(Duration::from_secs(1), sink.write(&chunk))
            .await
            .expect("advancing playback must keep ingestion moving")
            .unwrap();
        assert_eq!(playback.next().await.unwrap().as_ref(), chunk.as_slice());
        assert!(shared.lock().bytes <= BUFFER);
    }
    assert_eq!(stalled_capture.next().await, Err(Failure::Gap));
}

#[tokio::test]
async fn all_stalled_consumers_bound_read_ahead_until_one_advances() {
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let _stalled_capture = LiveReader::new(shared.clone());
    let mut playback = LiveReader::new(shared.clone());
    let mut sink = Fanout {
        shared: shared.clone(),
        ready: None,
        validated: None,
        pending: vec![],
        first: Arc::new(AtomicBool::new(false)),
        partial: false,
    };
    let chunk = packet(1).repeat(CHUNK / 188);
    for _ in 0..(BUFFER / 2).div_ceil(CHUNK) {
        sink.write(&chunk).await.unwrap();
    }
    let boundary = shared.lock().next;
    let mut next = Box::pin(sink.write(&chunk));
    for _ in 0..2 {
        let state = std::future::poll_fn(|cx| std::task::Poll::Ready(next.as_mut().poll(cx))).await;
        assert!(
            state.is_pending(),
            "all stalled readers must bound ingestion"
        );
        let buffer = shared.lock();
        assert_eq!(buffer.next, boundary);
        assert!(buffer.bytes <= BUFFER / 2 + CHUNK);
    }
    assert_eq!(playback.next().await.unwrap().as_ref(), chunk.as_slice());
    let state = std::future::poll_fn(|cx| std::task::Poll::Ready(next.as_mut().poll(cx))).await;
    assert!(matches!(state, std::task::Poll::Ready(Ok(()))));
    assert_eq!(shared.lock().next, boundary + 1);
}

#[tokio::test]
async fn producer_waits_for_a_consumer_and_capture_continues_while_playback_is_paused() {
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let mut sink = Fanout {
        shared: shared.clone(),
        ready: None,
        validated: None,
        pending: vec![],
        first: Arc::new(AtomicBool::new(false)),
        partial: false,
    };
    let producer =
        tokio::spawn(async move { sink.write(&packet(1).repeat(BUFFER / 188 * 3)).await });
    until(|| shared.lock().next > 0).await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        shared.lock().next,
        1,
        "preparation only retains the first chunk before a consumer arrives"
    );
    let playback = LiveReader::new(shared.clone());
    let mut capture = LiveReader::new(shared.clone());
    // An advancing capture controls progress while the decoder is paused.
    // Playback can exceed the rewind window without stopping the recording.
    while !producer.is_finished() {
        let _ = tokio::time::timeout(Duration::from_millis(40), capture.next()).await;
    }
    assert!(shared.lock().bytes <= BUFFER);
    let mut playback = playback;
    assert_eq!(playback.next().await, Err(Failure::Gap));
    producer.await.unwrap().unwrap();
}

#[tokio::test]
async fn late_capture_gets_the_bounded_current_pat_interval_in_order() {
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let mut pat = packet(0xff);
    pat[..4].copy_from_slice(&[0x47, 0x40, 0, 0x10]);
    pat[4] = 0;
    pat[5..17].copy_from_slice(&[0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0]);
    let mut pmt = packet(0xff);
    pmt[..4].copy_from_slice(&[0x47, 0x41, 0, 0x10]);
    let media = packet(7);
    {
        let mut buffer = shared.lock();
        retain_preroll(
            &mut buffer,
            &[pat.clone(), pmt.clone(), media.clone()].concat(),
        );
        buffer.chunks.push_back((0, Arc::from(media.clone())));
        buffer.next = 1;
    }
    let mut capture = LiveReader::new(shared.clone());
    assert_eq!(&*capture.next().await.unwrap(), [pat, pmt, media].concat());
    assert_eq!(capture.cursor, 1);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), capture.next())
            .await
            .is_err()
    );
    shared.lock().ended = Some(Failure::Network);
    shared.changed.notify_waiters();
    assert_eq!(capture.next().await, Err(Failure::Network));
}

#[tokio::test]
async fn unsupported_probe_joins_upstream_retirement_before_fallback() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/generated.m3u8", listener.local_addr().unwrap());
    let (closed, closure) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(socket.read_u8().await.unwrap());
        }
        let body = b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key\"\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\nsegment.ts\n";
        socket
            .write_all(
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes(),
            )
            .await
            .unwrap();
        socket.write_all(body).await.unwrap();
        let mut byte = [0];
        assert_eq!(socket.read(&mut byte).await.unwrap(), 0);
        let _ = closed.send(());
    });
    assert!(matches!(
        LiveInput::start(&url, &[], policy()).await,
        Err(Failure::Unsupported)
    ));
    tokio::time::timeout(Duration::from_secs(1), closure)
        .await
        .unwrap()
        .unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn natural_preroll_replaces_old_pat_versions_and_preserves_continuations() {
    let mut buffer = Buffer::default();
    let mut pat = packet(0);
    pat[..4].copy_from_slice(&[0x47, 0x40, 0, 0x10]);
    let mut continuation = packet(1);
    continuation[..4].copy_from_slice(&[0x47, 0, 0, 0x11]);
    for version in 0..40 {
        pat[10] = version;
        retain_preroll(&mut buffer, &[pat.clone(), continuation.clone()].concat());
        assert_eq!(
            buffer.pre_roll,
            [pat.clone(), continuation.clone()].concat()
        );
    }
    let mut shared = Shared {
        buffer: Mutex::new(buffer),
        changed: Notify::new(),
    };
    shared.buffer.get_mut().unwrap().pre_roll_at =
        Some(tokio::time::Instant::now() - Duration::from_secs(3));
    let reader = LiveReader::new(Arc::new(shared));
    assert!(
        reader.prelude.is_none(),
        "a stale PAT interval is never prepended to a late recording"
    );
}

#[tokio::test]
async fn capture_reader_itself_retains_incoming_owner_after_live_input_is_dropped() {
    let fixture = Fixture::start(false).await;
    let input = start(&fixture).await;
    let mut reader = input.subscribe();
    drop(input);
    for _ in 0..3 {
        reader.next().await.unwrap();
    }
    assert_eq!(fixture.active.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.requests.load(Ordering::SeqCst), 1);
    drop(reader);
    until(|| fixture.active.load(Ordering::SeqCst) == 0).await;
}

#[tokio::test]
async fn canceling_pending_preparation_waits_for_its_upstream_to_close() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/generated.ts", listener.local_addr().unwrap());
    let (entered, request_seen) = oneshot::channel();
    let (closed, socket_closed) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(socket.read_u8().await.unwrap());
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let _ = entered.send(());
        let mut byte = [0];
        assert_eq!(socket.read(&mut byte).await.unwrap(), 0);
        let _ = closed.send(());
    });
    let cancel = CancelToken::new();
    let signal = cancel.clone();
    let preparing =
        tokio::spawn(
            async move { LiveInput::start_with_cancel(&url, &[], policy(), signal).await },
        );
    request_seen.await.unwrap();
    cancel.cancel();
    assert!(matches!(preparing.await.unwrap(), Err(Failure::Network)));
    tokio::time::timeout(Duration::from_secs(1), socket_closed)
        .await
        .unwrap()
        .unwrap();
    server.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_transient_accept_error_backs_off_and_keeps_the_capability_serving() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let listener = &listener;
    let attempts = AtomicUsize::new(0);
    let accept = || {
        let first = attempts.fetch_add(1, Ordering::SeqCst) == 0;
        async move {
            if first {
                Err(io::Error::other("generated transient accept failure"))
            } else {
                listener.accept().await
            }
        }
    };
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let serving = serve_connections(
        accept,
        "/generated/live.ts".into(),
        Arc::downgrade(&shared),
        0,
    );
    tokio::pin!(serving);
    for _ in 0..2 {
        let state =
            std::future::poll_fn(|cx| std::task::Poll::Ready(serving.as_mut().poll(cx))).await;
        assert!(
            state.is_pending(),
            "an accept error must not retire the server"
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "retry must back off");
    }
    tokio::time::advance(Duration::from_millis(50)).await;
    tokio::time::resume();
    let request = async {
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        client
            .write_all(b"HEAD /generated/live.ts HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let mut response = Vec::new();
        client.read_to_end(&mut response).await.unwrap();
        assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
    };
    tokio::select! {
        _ = &mut serving => panic!("the same capability must remain available"),
        result = tokio::time::timeout(Duration::from_secs(5), request) => result.unwrap(),
    }
    assert!(attempts.load(Ordering::SeqCst) >= 2);
    assert!(shared.lock().ended.is_none(), "capture remains live");
}

/// A segment's first packets: a PAT and one more.
fn first_packets() -> Vec<u8> {
    let mut pat = packet(0);
    pat[..4].copy_from_slice(&[0x47, 0x40, 0, 0x10]);
    [pat, packet(1)].concat()
}

/// How a generated live HLS provider answers one segment request.
struct Segment {
    /// The declared `Content-Length`; a shorter body drops the connection.
    length: usize,
    /// Sent at once.
    first: Vec<u8>,
    /// Waited for before `rest`.
    hold: Option<Arc<Notify>>,
    rest: Vec<u8>,
    /// Set once the whole body was written.
    sent: Option<Arc<AtomicBool>>,
}

fn whole(first: Vec<u8>, rest: Vec<u8>) -> Segment {
    Segment {
        length: first.len() + rest.len(),
        first,
        hold: None,
        rest,
        sent: None,
    }
}

/// A live HLS provider whose media playlist names one segment; `segment`
/// answers the n-th segment request (from 0). Abort the handle to stop it.
async fn hls_provider(
    segment: impl Fn(usize) -> Segment + Send + Sync + 'static,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
    let segment = Arc::new(segment);
    let requests = Arc::new(AtomicUsize::new(0));
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (segment, requests) = (segment.clone(), requests.clone());
            tokio::spawn(async move {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await?);
                }
                if request.starts_with(b"GET /live.m3u8 ") {
                    let body = b"#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n\
                                 #EXTINF:1,\nsegment.ts\n";
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                    socket.write_all(head.as_bytes()).await?;
                    socket.write_all(body).await?;
                    return Ok(());
                }
                let answer = segment(requests.fetch_add(1, Ordering::SeqCst));
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                    answer.length
                );
                socket.write_all(head.as_bytes()).await?;
                socket.write_all(&answer.first).await?;
                socket.flush().await?;
                if let Some(hold) = answer.hold {
                    hold.notified().await;
                }
                socket.write_all(&answer.rest).await?;
                socket.flush().await?;
                if let Some(sent) = answer.sent {
                    sent.store(true, Ordering::SeqCst);
                }
                Ok::<(), io::Error>(())
            });
        }
    });
    (url, server)
}

fn begin(url: &str) -> LiveInput {
    LiveInput::begin_with_cancel(url, &[], policy(), CancelToken::new()).unwrap()
}

#[tokio::test]
async fn an_hls_input_is_ready_with_its_first_packets_before_the_segment_ends() {
    let release = Arc::new(Notify::new());
    let held = release.clone();
    // A provider's live-edge segment slow to arrive: its first packets now,
    // the rest only once released.
    let (url, server) = hls_provider(move |_| Segment {
        length: 8 * 188,
        first: first_packets(),
        hold: Some(held.clone()),
        rest: packet(2).repeat(6),
        sent: None,
    })
    .await;
    let input = begin(&url);
    tokio::time::timeout(Duration::from_secs(2), input.ready())
        .await
        .expect("ready before the segment's last packets arrive")
        .unwrap();
    let validated = input.first_segment();
    // The player joins at the latest PAT, the segment's first packet.
    let mut reader = input.subscribe();
    assert_eq!(&reader.next().await.unwrap()[..], &first_packets()[..]);
    release.notify_waiters();
    assert_eq!(&reader.next().await.unwrap()[..], &packet(2).repeat(6)[..]);
    assert_eq!(validated.await, Ok(()), "the whole segment was valid");
    drop(reader);
    drop(input);
    server.abort();
}

/// First segments that start as TS and fail validation only later: the
/// input offers its first packets, then reports why it cannot be shared
/// (the runtime then plays the provider's own transport).
#[tokio::test]
async fn a_first_segment_failing_after_its_first_packets_is_reported_unshareable() {
    let mut broken = packet(3).repeat(4);
    broken[2 * 188] = 0x00;
    let cases = [
        (
            "misaligned",
            [packet(2), vec![0x47; 94]].concat(),
            Failure::Unsupported,
        ),
        ("sync loss partway", broken, Failure::Unsupported),
        (
            "over the limit",
            packet(4).repeat(32 * 1024 * 1024 / 188),
            Failure::Limit,
        ),
    ];
    for (case, rest, failure) in cases {
        let rest = Arc::new(rest);
        let release = Arc::new(Notify::new());
        let held = release.clone();
        let (url, server) = hls_provider(move |n| Segment {
            // The first input's rest arrives after its first packets.
            hold: (n == 0).then(|| held.clone()),
            ..whole(first_packets(), rest.to_vec())
        })
        .await;
        let input = begin(&url);
        assert_eq!(input.ready().await, Ok(()), "{case}: first packets");
        release.notify_one();
        let mut reader = input.subscribe();
        assert_eq!(input.first_segment().await, Err(failure), "{case}");
        while let Ok(bytes) = reader.next().await {
            assert!(bytes.len() % 188 == 0 && bytes[0] == 0x47, "{case}");
        }
        assert!(!input.is_running(), "{case}: the input ended");
        drop(reader);
        drop(input);
        assert_eq!(
            LiveInput::start(&url, &[], policy()).await.err(),
            Some(failure),
            "{case}: a start that waits for its first segment refuses it"
        );
        server.abort();
    }
}

/// The connection drops in the middle of a segment: the player sees whole
/// packets and then an end, never a torn packet; the retry's fresh input
/// starts cleanly at the next segment's PAT.
#[tokio::test]
async fn a_segment_dropped_partway_ends_the_input_and_a_retry_starts_clean() {
    let drop_now = Arc::new(Notify::new());
    let dropped = drop_now.clone();
    let (url, server) = hls_provider(move |n| {
        if n == 0 {
            // Half a packet after the first ones, then the connection
            // closes short of its declared length.
            Segment {
                length: 8 * 188,
                first: [first_packets(), packet(5)[..94].to_vec()].concat(),
                hold: Some(dropped.clone()),
                rest: Vec::new(),
                sent: None,
            }
        } else {
            whole(first_packets(), packet(6).repeat(6))
        }
    })
    .await;
    let input = begin(&url);
    input.ready().await.unwrap();
    let mut reader = input.subscribe();
    drop_now.notify_one();
    let mut received = Vec::new();
    let end = loop {
        match reader.next().await {
            Ok(bytes) => received.extend_from_slice(&bytes),
            Err(failure) => break failure,
        }
    };
    assert_eq!(end, Failure::Network);
    assert_eq!(
        received,
        first_packets(),
        "only whole packets reach the player"
    );
    assert_eq!(input.first_segment().await, Err(Failure::Network));
    drop(reader);
    drop(input);
    let retry = begin(&url);
    retry.ready().await.unwrap();
    let mut reader = retry.subscribe();
    let mut fresh = Vec::new();
    while fresh.len() < 8 * 188 {
        fresh.extend_from_slice(&reader.next().await.unwrap());
    }
    assert_eq!(fresh, [first_packets(), packet(6).repeat(6)].concat());
    drop(reader);
    drop(retry);
    server.abort();
}

/// A paused player stops reading past the fanout's window: the segment's
/// body is still read to its end (bounded by the segment limit), so the
/// provider's response is not left open until the client's 30 s read
/// timeout ends the input; playback then resumes where it paused.
#[tokio::test]
async fn a_paused_player_does_not_leave_the_segment_body_open() {
    // More than the loopback socket buffers hold for a body nobody reads.
    let packets = 24 * 1024 * 1024 / 188;
    let sent = Arc::new(AtomicBool::new(false));
    let done = sent.clone();
    let (url, server) = hls_provider(move |_| Segment {
        sent: Some(done.clone()),
        ..whole(first_packets(), packet(7).repeat(packets))
    })
    .await;
    let input = begin(&url);
    input.ready().await.unwrap();
    // The player reads its first packets, then pauses.
    let mut reader = input.subscribe();
    let first = reader.next().await.unwrap().len();
    until(|| sent.load(Ordering::SeqCst)).await;
    assert!(input.is_running(), "the pause ended the input");
    // Playback resumes: the rest of the segment follows in order.
    let validated = input.first_segment();
    let playing = tokio::spawn(async move {
        let mut received = first;
        while received < (packets + 2) * 188 {
            let bytes = reader.next().await.unwrap();
            assert!(bytes[0] == 0x47 && bytes.len() % 188 == 0);
            received += bytes.len();
        }
    });
    assert_eq!(validated.await, Ok(()));
    tokio::time::timeout(Duration::from_secs(5), playing)
        .await
        .unwrap()
        .unwrap();
    drop(input);
    server.abort();
}

/// An input whose task went away before its first segment was decided (its
/// runtime shut down) reports so, instead of pending for ever.
#[test]
fn a_validation_without_its_input_task_is_abandoned() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (validation, input) = runtime.block_on(async {
        let (url, _server) = hls_provider(|_| Segment {
            hold: Some(Arc::new(Notify::new())),
            length: 8 * 188,
            ..whole(first_packets(), Vec::new())
        })
        .await;
        let input = begin(&url);
        input.ready().await.unwrap();
        (input.validation(), input)
    });
    assert_eq!(validation.state(), Validated::Pending);
    drop(runtime);
    assert_eq!(validation.state(), Validated::Abandoned);
    drop(input);
}

#[tokio::test]
async fn a_validation_is_settled_with_when_it_was_decided() {
    let (url, server) = hls_provider(|_| whole(first_packets(), packet(2).repeat(6))).await;
    let before = std::time::Instant::now();
    let input = begin(&url);
    input.ready().await.unwrap();
    // A player takes the packets (the fanout waits for one).
    let mut reader = input.subscribe();
    let playing = tokio::spawn(async move { while reader.next().await.is_ok() {} });
    assert_eq!(input.first_segment().await, Ok(()));
    match input.validation().state() {
        Validated::Settled(Ok(()), at) => {
            assert!(at >= before && at <= std::time::Instant::now());
        }
        state => panic!("{state:?}"),
    }
    drop(input);
    playing.abort();
    server.abort();
}

/// A start that waits for its first segment takes the packets itself: a
/// segment arriving in parts, larger than one fanout chunk, still validates
/// with no player attached yet.
#[tokio::test]
async fn a_start_validates_a_segment_arriving_in_parts_without_a_player() {
    let release = Arc::new(Notify::new());
    let held = release.clone();
    let (url, server) = hls_provider(move |_| Segment {
        hold: Some(held.clone()),
        ..whole(first_packets(), packet(2).repeat(2 * CHUNK / 188))
    })
    .await;
    let later = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        release.notify_one();
    });
    let input = tokio::time::timeout(
        Duration::from_secs(5),
        LiveInput::start(&url, &[], policy()),
    )
    .await
    .expect("validated without a player")
    .unwrap();
    assert!(input.is_running());
    later.await.unwrap();
    drop(input);
    server.abort();
}

/// A provider playlist that ends (`#EXT-X-ENDLIST`, as the 300-second
/// fixtures do) after one segment. Abort the handle to stop it.
async fn finite_hls_provider() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/vod.m3u8", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await?);
                }
                let body = if request.starts_with(b"GET /vod.m3u8 ") {
                    b"#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n\
                      #EXTINF:1,\nsegment.ts\n#EXT-X-ENDLIST\n"
                        .to_vec()
                } else {
                    [first_packets(), packet(2).repeat(6)].concat()
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(head.as_bytes()).await?;
                socket.write_all(&body).await?;
                Ok::<(), io::Error>(())
            });
        }
    });
    (url, server)
}

/// #137: once its playlist reached its end, an input has no media for a
/// new connection (mpv's live spare, a reconnect). It refuses it with a 503
/// a player retries, never an empty 200 the player reads as a stream in an
/// unsupported format.
#[tokio::test]
async fn an_ended_input_refuses_new_connections_rather_than_sending_nothing() {
    let (url, server) = finite_hls_provider().await;
    let input = begin(&url);
    input.ready().await.unwrap();
    until(|| !input.is_running()).await;
    let client = recording::client().unwrap();
    for method in [reqwest::Method::GET, reqwest::Method::HEAD] {
        let response = tokio::time::timeout(
            Duration::from_secs(3),
            client.request(method.clone(), input.url()).send(),
        )
        .await
        .expect("answered at once")
        .unwrap();
        assert_eq!(response.status(), 503, "{method}");
        assert!(response.bytes().await.unwrap().is_empty(), "{method}");
    }
    drop(input);
    server.abort();
}

/// Opens a player connection on `port`'s input, lets `end` stop it after its
/// first chunk, and returns the line the input logged for it.
async fn player_connection_end(port: u16, end: impl FnOnce(&mut Buffer)) -> String {
    crate::test_log::install();
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let weak = Arc::downgrade(&shared);
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let _ = serve(socket, "/generated/live.ts", weak, port).await;
    });
    let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
    client
        .write_all(b"GET /generated/live.ts HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    // The player's reader exists once its request is read: offer one chunk.
    while shared.lock().readers.is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    {
        let mut buffer = shared.lock();
        buffer
            .chunks
            .push_back((0, Arc::from(packet(1).as_slice())));
        buffer.next = 1;
    }
    shared.changed.notify_waiters();
    let head = b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    let mut first = vec![0; head.len() + 188];
    client.read_exact(&mut first).await.unwrap();
    while shared.lock().readers.values().all(|cursor| *cursor == 0) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    end(&mut shared.lock());
    shared.changed.notify_waiters();
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    let prefix = format!("iptv live input {port}: a player connection ended after ");
    crate::test_log::find(log::Level::Info, &prefix).expect("the ended connection is logged")
}

#[tokio::test]
async fn the_log_says_why_a_player_connection_ended() {
    let lagged = player_connection_end(4101, |buffer| {
        // The live window moved past the player's next chunk.
        buffer.chunks.clear();
        buffer
            .chunks
            .push_back((3, Arc::from(packet(1).as_slice())));
        buffer.next = 4;
    })
    .await;
    assert!(
        lagged.ends_with("and 0 KiB: the player fell behind the live buffer"),
        "{lagged}"
    );
    let ended = player_connection_end(4102, |buffer| buffer.ended = Some(Failure::Network)).await;
    assert!(ended.ends_with("and 0 KiB: the input ended"), "{ended}");
}

#[tokio::test]
async fn a_waiting_player_gets_null_packets_and_keeps_its_connection() {
    crate::test_log::install();
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let weak = Arc::downgrade(&shared);
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let _ = serve(socket, "/generated/live.ts", weak, 4103).await;
    });
    let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
    client
        .write_all(b"GET /generated/live.ts HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    while shared.lock().readers.is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let offer = |sequence: u64, value: u8| {
        let mut buffer = shared.lock();
        buffer
            .chunks
            .push_back((sequence, Arc::from(packet(value).as_slice())));
        buffer.next = sequence + 1;
        drop(buffer);
        shared.changed.notify_waiters();
    };
    offer(0, 1);
    let head = b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    let mut first = vec![0; head.len() + 188];
    client.read_exact(&mut first).await.unwrap();
    assert_eq!(&first[head.len()..], packet(1).as_slice());
    // No media for longer than the keepalive: stuffing, never a closed connection.
    let mut stuffing = [0; 188];
    tokio::time::timeout(Duration::from_secs(5), client.read_exact(&mut stuffing))
        .await
        .expect("a null packet while the input waits")
        .unwrap();
    assert_eq!(stuffing, NULL_PACKET);
    assert_eq!(&stuffing[1..3], &[0x1f, 0xff], "PID 0x1FFF");
    // A wait as long as the old read timeouts is logged; the stuffing it
    // needed stays in the socket for the reads below.
    tokio::time::sleep(LONG_WAIT).await;
    // Media resumes on the same connection, after any further stuffing.
    offer(1, 2);
    let mut next = [0; 188];
    loop {
        client.read_exact(&mut next).await.unwrap();
        if next != NULL_PACKET {
            break;
        }
    }
    assert_eq!(next.as_slice(), packet(2).as_slice());
    assert!(
        crate::test_log::find(
            log::Level::Info,
            "iptv live input 4103: new media arrived after "
        )
        .is_some()
    );
    shared.lock().ended = Some(Failure::Network);
    shared.changed.notify_waiters();
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn live_hls_viewing_starts_behind_the_newest_segment_and_reloads_by_the_rfc() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
    let requests: Arc<Mutex<Vec<(String, tokio::time::Instant)>>> = Arc::default();
    let seen = requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let request = String::from_utf8(head).unwrap();
                let path = request.split_whitespace().nth(1).unwrap().to_owned();
                seen.lock()
                    .unwrap()
                    .push((path.clone(), tokio::time::Instant::now()));
                // Five 2-second segments that never advance: the first load
                // brings new segments, every reload brings nothing new.
                let body = if path == "/live.m3u8" {
                    (0..5)
                        .fold(
                            String::from(
                                "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n",
                            ),
                            |list, n| list + &format!("#EXTINF:2,\ns{n}.ts\n"),
                        )
                        .into_bytes()
                } else {
                    packet(7).repeat(8)
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await?;
                socket.write_all(&body).await?;
                Ok::<(), io::Error>(())
            });
        }
    });
    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    let mut reader = input.subscribe();
    let drain = tokio::spawn(async move { while reader.next().await.is_ok() {} });
    // The third load comes about three seconds in: one target, then half.
    tokio::time::timeout(Duration::from_secs(8), async {
        while requests
            .lock()
            .unwrap()
            .iter()
            .filter(|(path, _)| path == "/live.m3u8")
            .count()
            < 3
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("three playlist loads");
    let requests = requests.lock().unwrap().clone();
    let segments: Vec<&str> = requests
        .iter()
        .filter(|(path, _)| path != "/live.m3u8")
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(
        segments,
        ["/s2.ts", "/s3.ts", "/s4.ts"],
        "two behind the newest"
    );
    let loads: Vec<tokio::time::Instant> = requests
        .iter()
        .filter(|(path, _)| path == "/live.m3u8")
        .map(|(_, at)| *at)
        .collect();
    // After a load with new segments, one target duration; after one with
    // nothing new, half of one; both from when the previous load began.
    // Lower bounds are exact; upper bounds leave room for a slow runner.
    let advanced = loads[1] - loads[0];
    let unchanged = loads[2] - loads[1];
    assert!(advanced >= Duration::from_millis(1950), "{advanced:?}");
    assert!(unchanged >= Duration::from_millis(950), "{unchanged:?}");
    assert!(
        unchanged < Duration::from_millis(1900),
        "half a target: {unchanged:?}"
    );
    assert!(advanced < Duration::from_secs(4), "{advanced:?}");
    drain.abort();
    server.abort();
    input.shutdown().await;
}

#[tokio::test]
async fn a_failed_hls_request_is_retried_at_the_segment_it_needed() {
    crate::test_log::install();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
    let requests: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let request = String::from_utf8(head).unwrap();
                let path = request.split_whitespace().nth(1).unwrap().to_owned();
                let first_s3 = {
                    let mut seen = seen.lock().unwrap();
                    seen.push(path.clone());
                    path == "/s3.ts" && seen.iter().filter(|p| *p == "/s3.ts").count() == 1
                };
                let (status, body) = if path == "/live.m3u8" {
                    let list = (0..5).fold(
                        String::from("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n"),
                        |list, n| list + &format!("#EXTINF:1,\ns{n}.ts\n"),
                    );
                    ("200 OK", list.into_bytes())
                } else if first_s3 {
                    // The provider fails one segment request once.
                    ("500 Internal Server Error", Vec::new())
                } else {
                    let n: u8 = path[2..3].parse().unwrap();
                    ("200 OK", packet(n).repeat(8))
                };
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await?;
                socket.write_all(&body).await?;
                Ok::<(), io::Error>(())
            });
        }
    });
    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    let mut reader = input.subscribe();
    let mut values = Vec::new();
    tokio::time::timeout(Duration::from_secs(8), async {
        while !values.contains(&4) {
            let bytes = reader.next().await.expect("the input keeps running");
            for packet in bytes.chunks(188) {
                if values.last() != Some(&packet[4]) {
                    values.push(packet[4]);
                }
            }
        }
    })
    .await
    .expect("the segments after the failure arrive");
    // Whatever the reader joined in time for, s3 arrives once, after the retry.
    assert_eq!(values.iter().filter(|v| **v == 3).count(), 1, "{values:?}");
    assert!(input.is_running());
    let requests = requests.lock().unwrap().clone();
    let segments: Vec<&str> = requests
        .iter()
        .map(String::as_str)
        .filter(|p| *p != "/live.m3u8")
        .collect();
    assert_eq!(segments, ["/s2.ts", "/s3.ts", "/s3.ts", "/s4.ts"]);
    assert!(
        crate::test_log::find(
            log::Level::Info,
            "iptv stream: a provider request got HTTP "
        )
        .is_some()
    );
    server.abort();
    input.shutdown().await;
}

/// #569: when a progressive live MPEG-TS server ends its HTTP response (even
/// mid-packet), the shared live input reopens the provider response and keeps
/// the player's local connection alive on clean 188-byte packet boundaries.
#[tokio::test]
async fn a_progressive_ts_stream_reopens_when_the_provider_ends_a_response() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.ts", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let attempt = seen.fetch_add(1, Ordering::SeqCst);
                socket
                    .write_all(
                        b"HTTP/1.0 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n",
                    )
                    .await?;
                if attempt == 0 {
                    // Send valid TS packets plus a torn trailing half-packet, then close.
                    let body = [packet(1).repeat(8), packet(9)[..94].to_vec()].concat();
                    socket.write_all(&body).await?;
                } else {
                    let body = packet(2).repeat(8);
                    let mut interval = tokio::time::interval(Duration::from_millis(20));
                    loop {
                        interval.tick().await;
                        if socket.write_all(&body).await.is_err() {
                            break;
                        }
                    }
                }
                Ok::<(), io::Error>(())
            });
        }
    });

    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    // Connect a local HTTP player to the live input's URL and verify the single
    // connection receives media from both provider responses without closing.
    let client = recording::client().unwrap();
    let mut response = client.get(input.url()).send().await.unwrap();
    assert_eq!(response.status(), 200);
    let mut received = Vec::new();
    let mut markers = Vec::new();
    tokio::time::timeout(Duration::from_secs(6), async {
        while !markers.contains(&2) {
            let chunk = response
                .chunk()
                .await
                .unwrap()
                .expect("player connection must stay open across progressive rollover");
            received.extend_from_slice(&chunk);
            while received.len() >= 188 {
                let pkt: Vec<u8> = received.drain(..188).collect();
                assert_eq!(pkt[0], 0x47, "packet alignment must survive torn EOF");
                if pkt[1] == 0x1f && pkt[2] == 0xff {
                    continue; // ignore null keepalive packets
                }
                if markers.last() != Some(&pkt[4]) {
                    markers.push(pkt[4]);
                }
            }
        }
    })
    .await
    .expect("second progressive response must arrive on the same player connection");

    assert!(markers.contains(&2), "{markers:?}");
    assert!(
        !markers.contains(&9),
        "torn trailing packet must be discarded: {markers:?}"
    );
    assert!(input.is_running());
    assert!(requests.load(Ordering::SeqCst) >= 2);
    drop(response);
    server.abort();
    input.shutdown().await;
}

/// #569: after a sustained progressive TS response (>= RETRY_DELAY), the live
/// input reopens immediately without sleeping RETRY_DELAY.
#[tokio::test]
async fn a_progressive_ts_stream_reopens_without_delay_after_a_sustained_response() {
    crate::test_log::install();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.ts", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let closed_at: Arc<Mutex<Option<Instant>>> = Arc::default();
    let reopened_at: Arc<Mutex<Option<Instant>>> = Arc::default();
    let seen = requests.clone();
    let closed = closed_at.clone();
    let reopened = reopened_at.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            let closed = closed.clone();
            let reopened = reopened.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let attempt = seen.fetch_add(1, Ordering::SeqCst);
                if attempt == 1 {
                    *reopened.lock().unwrap() = Some(Instant::now());
                }
                socket
                    .write_all(
                        b"HTTP/1.0 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n",
                    )
                    .await?;
                if attempt == 0 {
                    socket.write_all(&packet(1).repeat(4)).await?;
                    tokio::time::sleep(RETRY_DELAY + Duration::from_millis(50)).await;
                    socket.write_all(&packet(1).repeat(4)).await?;
                    *closed.lock().unwrap() = Some(Instant::now());
                } else {
                    let body = packet(2).repeat(4);
                    let mut interval = tokio::time::interval(Duration::from_millis(20));
                    loop {
                        interval.tick().await;
                        if socket.write_all(&body).await.is_err() {
                            break;
                        }
                    }
                }
                Ok::<(), io::Error>(())
            });
        }
    });

    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    let mut reader = input.subscribe();
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let bytes = reader.next().await.expect("input stays alive");
            if bytes.chunks(188).any(|pkt| pkt[4] == 2) {
                break;
            }
        }
    })
    .await
    .expect("second progressive response must arrive");

    let closed_at = closed_at.lock().unwrap().expect("first response closed");
    let reopened_at = reopened_at.lock().unwrap().expect("second request arrived");
    let gap = reopened_at.saturating_duration_since(closed_at);
    assert!(
        gap < Duration::from_millis(750),
        "expected immediate reopen after sustained response, waited {gap:?}"
    );
    let port = reqwest::Url::parse(input.url()).unwrap().port().unwrap();
    let expected = format!("iptv live input {port}: the provider ended the response; reopening");
    assert!(
        crate::test_log::find(log::Level::Info, &expected).is_some(),
        "expected log line starting with {expected:?}"
    );
    drop(reader);
    server.abort();
    input.shutdown().await;
}

#[tokio::test]
async fn a_progressive_ts_stream_that_fails_on_first_open_ends_without_retrying() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.ts", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                seen.fetch_add(1, Ordering::SeqCst);
                socket
                    .write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await?;
                Ok::<(), io::Error>(())
            });
        }
    });

    assert_eq!(
        LiveInput::start(&url, &[], policy()).await.err(),
        Some(Failure::Network)
    );
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn ts_trickle_at_five_percent_triggers_in_place_reopen() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.ts", listener.local_addr().unwrap());
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(AtomicUsize::new(0));
    let trickle_at = Arc::new(Mutex::new(None::<tokio::time::Instant>));
    let active_s = active.clone();
    let peak_s = peak.clone();
    let requests_s = requests.clone();
    let trickle_s = trickle_at.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let attempt = requests_s.fetch_add(1, Ordering::SeqCst) + 1;
            let active_c = active_s.clone();
            let peak_c = peak_s.clone();
            let trickle_c = trickle_s.clone();
            tokio::spawn(async move {
                struct Active(Arc<AtomicUsize>);
                impl Drop for Active {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                let current = active_c.fetch_add(1, Ordering::SeqCst) + 1;
                peak_c.fetch_max(current, Ordering::SeqCst);
                let _guard = Active(active_c);
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n",
                    )
                    .await?;
                let full_chunk = packet(attempt as u8).repeat(16); // ~300 KiB/s at 10 ms
                let trickle_chunk = packet(attempt as u8); // ~7.5 KiB/s at 25 ms (< 5% of baseline)
                let (mut reader, mut writer) = socket.into_split();
                let start = tokio::time::Instant::now();
                if attempt == 1 {
                    let mut fast = tokio::time::interval(Duration::from_millis(10));
                    while start.elapsed() < Duration::from_secs(5) {
                        tokio::select! {
                            _ = reader.read_u8() => return Ok::<(), io::Error>(()),
                            _ = fast.tick() => {
                                if writer.write_all(&full_chunk).await.is_err() {
                                    return Ok(());
                                }
                            }
                        }
                    }
                    *trickle_c.lock().unwrap() = Some(tokio::time::Instant::now());
                    let mut slow = tokio::time::interval(Duration::from_millis(25));
                    loop {
                        tokio::select! {
                            _ = reader.read_u8() => return Ok(()),
                            _ = slow.tick() => {
                                if writer.write_all(&trickle_chunk).await.is_err() {
                                    return Ok(());
                                }
                            }
                        }
                    }
                } else {
                    let mut fast = tokio::time::interval(Duration::from_millis(10));
                    loop {
                        tokio::select! {
                            _ = reader.read_u8() => return Ok(()),
                            _ = fast.tick() => {
                                if writer.write_all(&full_chunk).await.is_err() {
                                    return Ok(());
                                }
                            }
                        }
                    }
                }
            });
        }
    });

    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    let mut reader = input.subscribe();
    let recovered = tokio::time::timeout(Duration::from_secs(22), async {
        loop {
            let bytes = reader.next().await.expect("input stays alive");
            if bytes.chunks(188).any(|pkt| pkt[4] == 2) {
                return tokio::time::Instant::now();
            }
        }
    })
    .await
    .expect("trickled TS must reopen and deliver fresh packets");

    let started = trickle_at.lock().unwrap().expect("trickle began");
    let elapsed = recovered.saturating_duration_since(started);
    assert!(
        elapsed <= Duration::from_secs(14),
        "expected TS trickle recovery within 14 s, took {elapsed:?}"
    );
    assert_eq!(
        peak.load(Ordering::SeqCst),
        1,
        "must close first connection before opening second"
    );
    assert!(requests.load(Ordering::SeqCst) >= 2);
    drop(reader);
    server.abort();
    input.shutdown().await;
}

#[tokio::test]
async fn hls_trickle_at_five_percent_triggers_in_place_reopen() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let url = format!("{base}/live.m3u8");
    let seg_requests = Arc::new(AtomicUsize::new(0));
    let active_seg = Arc::new(AtomicUsize::new(0));
    let peak_seg = Arc::new(AtomicUsize::new(0));
    let trickle_at = Arc::new(Mutex::new(None::<tokio::time::Instant>));
    let seg_req_s = seg_requests.clone();
    let active_s = active_seg.clone();
    let peak_s = peak_seg.clone();
    let trickle_s = trickle_at.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seg_req = seg_req_s.clone();
            let active_c = active_s.clone();
            let peak_c = peak_s.clone();
            let trickle_c = trickle_s.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let text = String::from_utf8_lossy(&head);
                let path = text
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if path == "/live.m3u8" {
                    let body = concat!(
                        "#EXTM3U\n",
                        "#EXT-X-TARGETDURATION:4\n",
                        "#EXT-X-MEDIA-SEQUENCE:10\n",
                        "#EXTINF:4.0,\nseg10.ts\n",
                        "#EXTINF:4.0,\nseg11.ts\n",
                        "#EXTINF:4.0,\nseg12.ts\n",
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(resp.as_bytes()).await?;
                } else if path == "/seg10.ts" || path == "/seg12.ts" {
                    let tag = if path == "/seg10.ts" { 1 } else { 3 };
                    let body = packet(tag).repeat(400); // ~75 KiB for 4 s segment
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(resp.as_bytes()).await?;
                    socket.write_all(&body).await?;
                } else if path == "/seg11.ts" {
                    struct Active(Arc<AtomicUsize>);
                    impl Drop for Active {
                        fn drop(&mut self) {
                            self.0.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    let current = active_c.fetch_add(1, Ordering::SeqCst) + 1;
                    peak_c.fetch_max(current, Ordering::SeqCst);
                    let _guard = Active(active_c);
                    seg_req.fetch_add(1, Ordering::SeqCst);
                    *trickle_c.lock().unwrap() = Some(tokio::time::Instant::now());
                    socket
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n",
                        )
                        .await?;
                    // Trickle at ~5% of seg10's rate (~940 B/s vs ~18.8 KiB/s).
                    let one = packet(2);
                    let (mut reader, mut writer) = socket.into_split();
                    let mut slow = tokio::time::interval(Duration::from_millis(200));
                    for _ in 0..400 {
                        tokio::select! {
                            _ = reader.read_u8() => return Ok::<(), io::Error>(()),
                            _ = slow.tick() => {
                                if writer.write_all(&one).await.is_err() {
                                    return Ok(());
                                }
                            }
                        }
                    }
                }
                Ok::<(), io::Error>(())
            });
        }
    });

    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    let mut reader = input.subscribe();
    let recovered = tokio::time::timeout(Duration::from_secs(18), async {
        loop {
            let bytes = reader.next().await.expect("input stays alive");
            if bytes.chunks(188).any(|pkt| pkt[4] == 3) {
                return tokio::time::Instant::now();
            }
        }
    })
    .await
    .expect("trickled HLS segment must be skipped on reopen and seg12 delivered");

    let started = trickle_at.lock().unwrap().expect("seg11 trickle began");
    let elapsed = recovered.saturating_duration_since(started);
    assert!(
        elapsed <= Duration::from_secs(14),
        "expected HLS trickle recovery within 14 s, took {elapsed:?}"
    );
    assert_eq!(peak_seg.load(Ordering::SeqCst), 1);
    assert_eq!(seg_requests.load(Ordering::SeqCst), 1);
    drop(reader);
    server.abort();
    input.shutdown().await;
}

#[tokio::test]
async fn silent_ts_socket_triggers_in_place_reopen() {
    // 1. Progressive TS silent socket (connection stays open, 0 bytes after warmup).
    let ts_listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let ts_url = format!("http://{}/live.ts", ts_listener.local_addr().unwrap());
    let ts_requests = Arc::new(AtomicUsize::new(0));
    let ts_silent_at = Arc::new(Mutex::new(None::<tokio::time::Instant>));
    let ts_req_s = ts_requests.clone();
    let ts_sil_s = ts_silent_at.clone();
    let ts_server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = ts_listener.accept().await.unwrap();
            let attempt = ts_req_s.fetch_add(1, Ordering::SeqCst) + 1;
            let sil = ts_sil_s.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n",
                    )
                    .await?;
                let chunk = packet(attempt as u8).repeat(8);
                let (mut reader, mut writer) = socket.into_split();
                let start = tokio::time::Instant::now();
                let mut fast = tokio::time::interval(Duration::from_millis(10));
                if attempt == 1 {
                    while start.elapsed() < Duration::from_secs(4) {
                        fast.tick().await;
                        if writer.write_all(&chunk).await.is_err() {
                            return Ok::<(), io::Error>(());
                        }
                    }
                    *sil.lock().unwrap() = Some(tokio::time::Instant::now());
                    // Keep socket open and silent until client closes.
                    let _ = reader.read_u8().await;
                } else {
                    loop {
                        tokio::select! {
                            _ = reader.read_u8() => break,
                            _ = fast.tick() => {
                                if writer.write_all(&chunk).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                }
                Ok::<(), io::Error>(())
            });
        }
    });

    let ts_input = LiveInput::start(&ts_url, &[], policy()).await.unwrap();
    let mut ts_reader = ts_input.subscribe();
    let ts_recovered = tokio::time::timeout(Duration::from_secs(22), async {
        loop {
            let bytes = ts_reader.next().await.expect("ts input stays alive");
            if bytes.chunks(188).any(|pkt| pkt[4] == 2) {
                return tokio::time::Instant::now();
            }
        }
    })
    .await
    .expect("silent TS socket must reopen");
    let ts_elapsed = ts_recovered.saturating_duration_since(ts_silent_at.lock().unwrap().unwrap());
    assert!(
        ts_elapsed <= Duration::from_secs(13),
        "silent TS took {ts_elapsed:?}"
    );
    drop(ts_reader);
    ts_server.abort();
    ts_input.shutdown().await;
}

#[tokio::test]
async fn silent_hls_socket_triggers_in_place_reopen() {
    // HLS silent segment socket (headers sent, 0 body bytes).
    let hls_listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let hls_url = format!("http://{}/live.m3u8", hls_listener.local_addr().unwrap());
    let hls_silent_at = Arc::new(Mutex::new(None::<tokio::time::Instant>));
    let hls_sil_s = hls_silent_at.clone();
    let hls_seg11_hits = Arc::new(AtomicUsize::new(0));
    let hls_hits_s = hls_seg11_hits.clone();
    let hls_active = Arc::new(AtomicUsize::new(0));
    let hls_peak = Arc::new(AtomicUsize::new(0));
    let hls_active_s = hls_active.clone();
    let hls_peak_s = hls_peak.clone();
    let hls_server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = hls_listener.accept().await.unwrap();
            let sil = hls_sil_s.clone();
            let hits = hls_hits_s.clone();
            let active_c = hls_active_s.clone();
            let peak_c = hls_peak_s.clone();
            tokio::spawn(async move {
                struct Active(Arc<AtomicUsize>);
                impl Drop for Active {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let text = String::from_utf8_lossy(&head);
                let path = text
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if path == "/live.m3u8" {
                    let body = concat!(
                        "#EXTM3U\n",
                        "#EXT-X-TARGETDURATION:4\n",
                        "#EXT-X-MEDIA-SEQUENCE:10\n",
                        "#EXTINF:4.0,\nseg10.ts\n",
                        "#EXTINF:4.0,\nseg11.ts\n",
                        "#EXTINF:4.0,\nseg12.ts\n",
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(resp.as_bytes()).await?;
                } else if path == "/seg10.ts" || path == "/seg12.ts" {
                    let cur = active_c.fetch_add(1, Ordering::SeqCst) + 1;
                    peak_c.fetch_max(cur, Ordering::SeqCst);
                    let _guard = Active(active_c);
                    let tag = if path == "/seg10.ts" { 1 } else { 3 };
                    let body = packet(tag).repeat(32);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(resp.as_bytes()).await?;
                    socket.write_all(&body).await?;
                } else if path == "/seg11.ts" {
                    let cur = active_c.fetch_add(1, Ordering::SeqCst) + 1;
                    peak_c.fetch_max(cur, Ordering::SeqCst);
                    let _guard = Active(active_c);
                    let hit = hits.fetch_add(1, Ordering::SeqCst) + 1;
                    if hit == 1 {
                        *sil.lock().unwrap() = Some(tokio::time::Instant::now());
                        socket
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n",
                            )
                            .await?;
                        let _ = socket.read_u8().await;
                    } else {
                        let body = packet(2).repeat(32);
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        socket.write_all(resp.as_bytes()).await?;
                        socket.write_all(&body).await?;
                    }
                }
                Ok::<(), io::Error>(())
            });
        }
    });

    let hls_input = LiveInput::start(&hls_url, &[], policy()).await.unwrap();
    let mut hls_reader = hls_input.subscribe();
    let hls_recovered = tokio::time::timeout(Duration::from_secs(18), async {
        loop {
            let bytes = hls_reader.next().await.expect("hls input stays alive");
            if bytes.chunks(188).any(|pkt| pkt[4] == 3) {
                return tokio::time::Instant::now();
            }
        }
    })
    .await
    .expect("silent HLS segment socket must reopen");
    let hls_elapsed =
        hls_recovered.saturating_duration_since(hls_silent_at.lock().unwrap().unwrap());
    assert!(
        hls_elapsed <= Duration::from_secs(14),
        "silent HLS took {hls_elapsed:?}"
    );
    assert_eq!(
        hls_peak.load(Ordering::SeqCst),
        1,
        "silent HLS must close stalled upstream before opening replacement"
    );
    drop(hls_reader);
    hls_server.abort();
    hls_input.shutdown().await;
}

#[tokio::test]
async fn hls_late_burst_after_twenty_seconds_causes_no_reconnect() {
    crate::test_log::install();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
    let burst_ready = Arc::new(AtomicBool::new(false));
    let burst_s = burst_ready.clone();
    let seg11_requests = Arc::new(AtomicUsize::new(0));
    let seg11_s = seg11_requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let burst = burst_s.clone();
            let seg11 = seg11_s.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let text = String::from_utf8_lossy(&head);
                let path = text
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if path == "/live.m3u8" {
                    let body = if burst.load(Ordering::Acquire) {
                        concat!(
                            "#EXTM3U\n",
                            "#EXT-X-TARGETDURATION:4\n",
                            "#EXT-X-MEDIA-SEQUENCE:10\n",
                            "#EXTINF:4.0,\nseg10.ts\n",
                            "#EXTINF:4.0,\nseg11.ts\n",
                            "#EXTINF:4.0,\nseg12.ts\n",
                        )
                    } else {
                        concat!(
                            "#EXTM3U\n",
                            "#EXT-X-TARGETDURATION:4\n",
                            "#EXT-X-MEDIA-SEQUENCE:10\n",
                            "#EXTINF:4.0,\nseg10.ts\n",
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(resp.as_bytes()).await?;
                } else if path == "/seg10.ts" {
                    let body = packet(1).repeat(32);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(resp.as_bytes()).await?;
                    socket.write_all(&body).await?;
                } else if path == "/seg11.ts" || path == "/seg12.ts" {
                    let tag = if path == "/seg11.ts" {
                        seg11.fetch_add(1, Ordering::SeqCst);
                        2
                    } else {
                        3
                    };
                    let body = packet(tag).repeat(32);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(resp.as_bytes()).await?;
                    socket.write_all(&body).await?;
                }
                Ok::<(), io::Error>(())
            });
        }
    });

    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    let port = reqwest::Url::parse(input.url()).unwrap().port().unwrap();
    let mut reader = input.subscribe();
    // Wait 20 s with no new segments (playlist stays unchanged), then publish a full-rate burst.
    tokio::time::sleep(Duration::from_secs(20)).await;
    burst_ready.store(true, Ordering::Release);
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let bytes = reader
                .next()
                .await
                .expect("input stays alive through 20 s wait");
            if bytes.chunks(188).any(|pkt| pkt[4] == 3) {
                break;
            }
        }
    })
    .await
    .expect("burst segments must arrive after 20 s wait");

    assert_eq!(seg11_requests.load(Ordering::SeqCst), 1);
    let retry_log = format!("iptv live input {port}: a provider request failed; retrying");
    let stall_log = format!("iptv live input {port}: provider throughput stalled; reopening");
    assert!(
        crate::test_log::find(log::Level::Info, &retry_log).is_none()
            && crate::test_log::find(log::Level::Info, &stall_log).is_none(),
        "20 s late-burst must not trigger a reconnect"
    );
    drop(reader);
    server.abort();
    input.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn quiet_since_measures_from_last_media_not_return_time() {
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let mut reader = LiveReader::new(shared.clone());
    let drain = tokio::spawn(async move { while reader.next().await.is_ok() {} });
    let mut sink = Fanout {
        shared: shared.clone(),
        ready: None,
        validated: None,
        pending: Vec::new(),
        first: Arc::new(AtomicBool::new(true)),
        partial: false,
    };
    let mut state = CaptureState::default();
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_c = attempts.clone();
    let failed_at = Arc::new(Mutex::new(None::<tokio::time::Instant>));
    let failed_c = failed_at.clone();
    struct Scripted {
        attempts: Arc<AtomicUsize>,
        failed_at: Arc<Mutex<Option<tokio::time::Instant>>>,
    }
    impl LiveReceive for Scripted {
        async fn receive(
            &mut self,
            sink: &mut Fanout,
            _state: &mut CaptureState,
        ) -> Result<(), Failure> {
            let attempt = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
            if attempt == 1 {
                // Play healthy media for 60 s, then stall for 15 s before returning Network.
                let chunk = packet(1).repeat(8);
                for i in 0..60 {
                    sink.write(&chunk).await?;
                    if i < 59 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
                *self.failed_at.lock().unwrap() = Some(tokio::time::Instant::now());
                tokio::time::sleep(Duration::from_secs(15)).await;
                Err(Failure::Network)
            } else {
                // Subsequent attempts fail after 1 s with no new media.
                tokio::time::sleep(Duration::from_secs(1)).await;
                Err(Failure::Network)
            }
        }
    }
    let mut scripted = Scripted {
        attempts: attempts_c,
        failed_at: failed_c,
    };
    let result = receive_with_retries_using(&mut sink, &mut state, 0, &mut scripted).await;
    assert_eq!(result, Err(Failure::Network));
    let elapsed = failed_at.lock().unwrap().unwrap().elapsed();
    // Must end ~30-31 s after the last media write (15 s stall + ~15 s retries),
    // NOT 45+ s (which the old return-time quiet_since reset caused).
    assert!(
        elapsed >= RETRY_WINDOW && elapsed <= Duration::from_secs(32),
        "expected input to end ~30 s after last media write, took {elapsed:?}"
    );
    assert!(attempts.load(Ordering::SeqCst) > 1);
    shared.lock().ended = Some(Failure::Network);
    shared.changed.notify_waiters();
    let _ = drain.await;
}

#[tokio::test]
async fn serve_returns_503_when_first_chunk_times_out() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.ts", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(socket.read_u8().await.unwrap());
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        // Send initial packets to become ready, then stay silent.
        socket.write_all(&first_packets()).await.unwrap();
        let _ = socket.read_u8().await;
    });

    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    // Let pre-roll (> 2 s) expire so a fresh GET must wait on `reader.next()`.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let parsed = reqwest::Url::parse(input.url()).unwrap();
    let addr = format!("{}:{}", parsed.host_str().unwrap(), parsed.port().unwrap());
    let mut client = tokio::net::TcpStream::connect(&addr).await.unwrap();
    client
        .write_all(
            format!(
                "GET {} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n",
                parsed.path()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(FIRST_CHUNK_TIMEOUT + Duration::from_secs(2), async {
        client.read_to_end(&mut response).await.unwrap();
    })
    .await
    .expect("serve must answer 503 after FIRST_CHUNK_TIMEOUT instead of hanging");
    let text = String::from_utf8_lossy(&response);
    assert!(
        text.starts_with("HTTP/1.1 503 Service Unavailable"),
        "expected 503, got {text:?}"
    );
    server.abort();
    input.shutdown().await;
}

#[tokio::test(start_paused = true)]
async fn flaky_persistent_slow_connection_and_torn_ts_packet_recover_cleanly() {
    let shared = Arc::new(Shared {
        buffer: Mutex::default(),
        changed: Notify::new(),
    });
    let mut reader = LiveReader::new(shared.clone());
    let seen = Arc::new(AtomicUsize::new(0));
    let seen_c = seen.clone();
    let drain = tokio::spawn(async move {
        while let Ok(chunk) = reader.next().await {
            if chunk.chunks(188).any(|pkt| pkt[4] == 5) {
                seen_c.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    let mut sink = Fanout {
        shared: shared.clone(),
        ready: None,
        validated: None,
        pending: Vec::new(),
        first: Arc::new(AtomicBool::new(true)),
        partial: false,
    };
    let mut state = CaptureState::default();
    let attempts = Arc::new(AtomicUsize::new(0));
    let floor_blocked = Arc::new(AtomicBool::new(false));
    let floor_reset = Arc::new(AtomicBool::new(false));
    struct Flaky {
        attempts: Arc<AtomicUsize>,
        floor_blocked: Arc<AtomicBool>,
        floor_reset: Arc<AtomicBool>,
    }
    impl LiveReceive for Flaky {
        async fn receive(
            &mut self,
            sink: &mut Fanout,
            state: &mut CaptureState,
        ) -> Result<(), Failure> {
            let attempt = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
            match attempt {
                1 => {
                    // Healthy packets + 50-byte torn trailing TS fragment, then proactive rate abort.
                    let mut torn = packet(1).repeat(4);
                    torn.extend_from_slice(&[0x47; 50]);
                    sink.write(&torn).await?;
                    assert_eq!(sink.pending.len(), 50);
                    state.record_proactive_reconnect_for_test(tokio::time::Instant::now());
                    Err(Failure::Network)
                }
                2 => {
                    // Pending torn bytes must have been discarded by receive_with_retries.
                    assert!(sink.pending.is_empty(), "torn TS bytes must be discarded");
                    // Still slow 10 s later: proactive floor (30 s) must block hammering.
                    tokio::time::advance(Duration::from_secs(10)).await;
                    if !state.may_proactively_reconnect(tokio::time::Instant::now()) {
                        self.floor_blocked.store(true, Ordering::SeqCst);
                    }
                    // Simulate flapping 502/503 during recovery.
                    Err(Failure::Network)
                }
                3 | 4 => Err(Failure::Network),
                5 => {
                    // Healthy media resumes cleanly on 188-byte alignment and resets the floor.
                    sink.write(&packet(5).repeat(4)).await?;
                    state.clear_proactive_reconnect_for_test();
                    if state.may_proactively_reconnect(tokio::time::Instant::now()) {
                        self.floor_reset.store(true, Ordering::SeqCst);
                    }
                    Ok(())
                }
                _ => Ok(()),
            }
        }
    }
    let mut flaky = Flaky {
        attempts: attempts.clone(),
        floor_blocked: floor_blocked.clone(),
        floor_reset: floor_reset.clone(),
    };
    let result = receive_with_retries_using(&mut sink, &mut state, 0, &mut flaky).await;
    assert_eq!(result, Ok(()));
    assert_eq!(attempts.load(Ordering::SeqCst), 5);
    assert!(floor_blocked.load(Ordering::SeqCst));
    assert!(floor_reset.load(Ordering::SeqCst));
    shared.lock().ended = Some(Failure::Network);
    shared.changed.notify_waiters();
    let _ = drain.await;
    assert!(seen.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn playback_relay_cancel_inflight_closes_silent_upstream_immediately() {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.ts", listener.local_addr().unwrap());
    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel::<()>();
    let closed_tx = Arc::new(Mutex::new(Some(closed_tx)));
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(socket.read_u8().await.unwrap());
        }
        // Send headers with 0 body bytes (silent in `sniff()`), then wait for upstream close.
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let _ = socket.read_u8().await;
        if let Some(tx) = closed_tx.lock().unwrap().take() {
            let _ = tx.send(());
        }
    });

    let relay = PlaybackRelay::start_with_policy(&url, &[], policy()).unwrap();
    let parsed = reqwest::Url::parse(relay.url()).unwrap();
    let addr = format!("{}:{}", parsed.host_str().unwrap(), parsed.port().unwrap());
    let mut client = tokio::net::TcpStream::connect(&addr).await.unwrap();
    client
        .write_all(
            format!(
                "GET {} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n",
                parsed.path()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    // Give the relay a moment to open the upstream connection and block in sniff().
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(client);
    relay.cancel_inflight().await;
    tokio::time::timeout(Duration::from_secs(2), closed_rx)
        .await
        .expect("cancel_inflight must close silent upstream before headers")
        .unwrap();
    relay.shutdown().await;
    server.abort();
}

#[tokio::test]
async fn hls_slow_first_byte_at_one_and_a_half_extinf_completes_without_abort() {
    crate::test_log::install();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
    let seg11_hits = Arc::new(AtomicUsize::new(0));
    let seg11_s = seg11_hits.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let hits = seg11_s.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await?);
                }
                let text = String::from_utf8_lossy(&head);
                let path = text
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if path == "/live.m3u8" {
                    let body = concat!(
                        "#EXTM3U\n",
                        "#EXT-X-TARGETDURATION:4\n",
                        "#EXT-X-MEDIA-SEQUENCE:10\n",
                        "#EXTINF:4.0,\nseg10.ts\n",
                        "#EXTINF:4.0,\nseg11.ts\n",
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    socket.write_all(resp.as_bytes()).await?;
                } else if path == "/seg10.ts" {
                    let body = packet(1).repeat(32);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(resp.as_bytes()).await?;
                    socket.write_all(&body).await?;
                } else if path == "/seg11.ts" {
                    hits.fetch_add(1, Ordering::SeqCst);
                    // Hold first byte for 1.5x EXTINF (6 s for 4 s segment), then send full rate.
                    tokio::time::sleep(Duration::from_secs(6)).await;
                    let body = packet(2).repeat(32);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(resp.as_bytes()).await?;
                    socket.write_all(&body).await?;
                }
                Ok::<(), io::Error>(())
            });
        }
    });

    let input = LiveInput::start(&url, &[], policy()).await.unwrap();
    let port = reqwest::Url::parse(input.url()).unwrap().port().unwrap();
    let mut reader = input.subscribe();
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let bytes = reader.next().await.expect("input stays alive");
            if bytes.chunks(188).any(|pkt| pkt[4] == 2) {
                break;
            }
        }
    })
    .await
    .expect("1.5x EXTINF first-byte delay must complete without abort");

    assert_eq!(seg11_hits.load(Ordering::SeqCst), 1);
    let stall_log = format!("iptv live input {port}: provider throughput stalled; reopening");
    assert!(
        crate::test_log::find(log::Level::Info, &stall_log).is_none(),
        "1.5x EXTINF slow first byte must not proactively abort"
    );
    drop(reader);
    server.abort();
    input.shutdown().await;
}
