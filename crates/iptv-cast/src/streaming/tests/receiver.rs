//! A loopback Cast Streaming receiver for sender startup and loss tests.

use super::{Clock, Frame, FrameData, Streaming, StreamingState};
use crate::{
    googlecast::{CONNECTION, HEARTBEAT, RECEIVER},
    wire::{Envelope, MAX_FRAME, send},
};
use futures_util::{Stream, stream};
use prost::Message;
use serde_json::{Value, json};
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWrite},
    net::{TcpListener, UdpSocket},
    sync::oneshot,
    task::JoinHandle,
    time,
};
use tokio_rustls::{TlsAcceptor, rustls};

const APP: &str = "0F5096E8";
const SESSION: &str = "generated-mirroring";
const WEBRTC: &str = "urn:x-cast:com.google.cast.webrtc";
const RECEIVER_SSRC: [u32; 2] = [200_001, 200_002];

// Generated red video and stereo silence (64x64 at 25 fps, AAC-LC at 48 kHz).
const SAMPLE: &[u8] = include_bytes!("red-silent.ts");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Playing,
    Silent,
    Reject,
}

struct Receiver {
    addr: SocketAddr,
    packets: Arc<[AtomicUsize; 2]>,
    feedback: Arc<AtomicBool>,
    control: JoinHandle<io::Result<()>>,
    media: JoinHandle<io::Result<()>>,
}

impl Receiver {
    async fn start(mode: Mode) -> Self {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = tcp.local_addr().unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let udp_port = udp.local_addr().unwrap().port();
        let (negotiated, tracks) = oneshot::channel();
        let packets = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
        let feedback = Arc::new(AtomicBool::new(mode == Mode::Playing));
        let media = tokio::spawn(receive_media(
            udp,
            tracks,
            feedback.clone(),
            packets.clone(),
        ));
        let control = tokio::spawn(async move {
            let (socket, _) = tcp.accept().await?;
            let socket = receiver_tls().accept(socket).await?;
            serve(socket, udp_port, mode, negotiated).await
        });
        Self {
            addr,
            packets,
            feedback,
            control,
            media,
        }
    }

    fn received_both_tracks(&self) -> bool {
        self.packets
            .iter()
            .all(|track| track.load(Ordering::Relaxed) > 0)
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.control.abort();
        self.media.abort();
    }
}

fn receiver_tls() -> TlsAcceptor {
    let keys = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![keys.cert.der().clone()],
        keys.key_pair.serialize_der().try_into().unwrap(),
    )
    .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

async fn serve(
    mut socket: impl AsyncReadExt + AsyncWrite + Unpin,
    port: u16,
    mode: Mode,
    negotiated: oneshot::Sender<[u32; 2]>,
) -> io::Result<()> {
    let mut negotiated = Some(negotiated);
    let mut launched = false;
    while let Ok(length) = socket.read_u32().await {
        assert!(length as usize <= MAX_FRAME);
        let mut bytes = vec![0; length as usize];
        socket.read_exact(&mut bytes).await?;
        let envelope = Envelope::decode(bytes.as_slice()).unwrap();
        if envelope.namespace == CONNECTION {
            continue;
        }
        let request: Value = serde_json::from_str(envelope.message.as_deref().unwrap()).unwrap();
        let kind = request["type"].as_str().unwrap();
        let id = request["requestId"].clone();
        let message = match (envelope.namespace.as_str(), kind) {
            (RECEIVER, "LAUNCH") if mode == Mode::Reject => {
                json!({"type":"LAUNCH_ERROR","requestId":id,"reason":"NOT_FOUND"})
            }
            (RECEIVER, "LAUNCH" | "GET_STATUS" | "STOP") => {
                if kind != "GET_STATUS" {
                    launched = kind == "LAUNCH";
                }
                let apps = launched.then(|| {
                    json!({
                        "appId": APP, "sessionId": SESSION, "transportId": SESSION,
                        "namespaces": [{"name": WEBRTC}],
                    })
                });
                json!({"type":"RECEIVER_STATUS","requestId":id,
                       "status":{"applications":apps.into_iter().collect::<Vec<_>>()}})
            }
            (WEBRTC, "OFFER") => {
                let streams = request["offer"]["supportedStreams"].as_array().unwrap();
                let track = |codec| {
                    streams
                        .iter()
                        .find(|stream| stream["codecName"] == codec)
                        .unwrap()
                };
                let video = track("h264");
                let audio = streams
                    .iter()
                    .find(|stream| matches!(stream["codecName"].as_str(), Some("opus" | "aac")))
                    .unwrap();
                let ssrcs = [
                    video["ssrc"].as_u64().unwrap() as u32,
                    audio["ssrc"].as_u64().unwrap() as u32,
                ];
                negotiated.take().unwrap().send(ssrcs).unwrap();
                json!({"type":"ANSWER","seqNum":request["seqNum"],"result":"ok",
                       "answer":{"udpPort":port,"sendIndexes":[video["index"], audio["index"]],
                                 "ssrcs":RECEIVER_SSRC}})
            }
            (HEARTBEAT, "PING") => json!({"type":"PONG"}),
            _ => panic!("unexpected Cast request: {} / {kind}", envelope.namespace),
        };
        send(
            &mut socket,
            &envelope.destination,
            &envelope.namespace,
            &envelope.source,
            message,
        )
        .await?;
    }
    Ok(())
}

async fn receive_media(
    udp: UdpSocket,
    tracks: oneshot::Receiver<[u32; 2]>,
    feedback: Arc<AtomicBool>,
    packets: Arc<[AtomicUsize; 2]>,
) -> io::Result<()> {
    let Ok(ssrcs) = tracks.await else {
        return Ok(());
    };
    let mut bytes = [0u8; 2048];
    loop {
        let (length, addr) = udp.recv_from(&mut bytes).await?;
        if length < 18 || (200..=207).contains(&bytes[1]) || bytes[1] & 0x80 == 0 {
            continue;
        }
        let ssrc = u32::from_be_bytes(bytes[8..12].try_into().unwrap());
        let Some(index) = ssrcs.iter().position(|&track| track == ssrc) else {
            continue;
        };
        packets[index].fetch_add(1, Ordering::Relaxed);
        if feedback.load(Ordering::Relaxed) {
            // Cast RTCP feedback acknowledging the frame ending at this RTP packet.
            let mut report = [0u8; 20];
            report[..4].copy_from_slice(&[0x8f, 206, 0, 4]);
            report[4..8].copy_from_slice(&RECEIVER_SSRC[index].to_be_bytes());
            report[8..12].copy_from_slice(&bytes[8..12]);
            report[12..16].copy_from_slice(b"CAST");
            report[16] = bytes[13];
            report[18..20].copy_from_slice(&200u16.to_be_bytes());
            udp.send_to(&report, addr).await?;
        }
    }
}

fn pictures() -> impl Stream<Item = Arc<[u8]>> {
    stream::repeat(Arc::from(SAMPLE))
}

#[tokio::test]
async fn streaming_waits_for_udp_delivery_and_sends_both_tracks() {
    let receiver = Receiver::start(Mode::Playing).await;
    let mut cast = Streaming::start(receiver.addr, pictures());
    let mut state = cast.subscribe();
    assert_eq!(cast.state(), StreamingState::Starting);
    assert!(cast.ready().await, "Cast rejected the generated stream");
    assert_eq!(
        *state
            .wait_for(|state| *state == StreamingState::Playing)
            .await
            .unwrap(),
        StreamingState::Playing
    );
    assert!(receiver.received_both_tracks());
    assert!(cast.stop().await);
    assert_eq!(cast.state(), StreamingState::Ended);
}

#[tokio::test]
async fn a_receiver_that_accepts_control_but_never_answers_rtp_fails_startup() {
    let receiver = Receiver::start(Mode::Silent).await;
    let mut cast = Streaming::start(receiver.addr, pictures());
    assert!(!cast.ready().await);
    assert!(receiver.received_both_tracks());
    assert_eq!(cast.state(), StreamingState::Failed);
    assert!(cast.stop().await);
}

#[tokio::test]
async fn an_explicit_launch_rejection_fails_without_opening_the_media_path() {
    let receiver = Receiver::start(Mode::Reject).await;
    let cast = Streaming::start(receiver.addr, pictures());
    assert!(
        !time::timeout(Duration::from_secs(12), cast.ready())
            .await
            .unwrap()
    );
    assert!(!receiver.received_both_tracks());
    assert_eq!(cast.state(), StreamingState::Failed);
}

#[tokio::test]
async fn a_playing_stream_ends_when_receiver_feedback_stops() {
    let receiver = Receiver::start(Mode::Playing).await;
    let mut cast = Streaming::start(receiver.addr, pictures());
    assert!(cast.ready().await);
    let mut state = cast.subscribe();
    receiver.feedback.store(false, Ordering::Relaxed);
    time::timeout(
        Duration::from_secs(10),
        state.wait_for(|state| *state == StreamingState::Failed),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(cast.state(), StreamingState::Failed);
    assert!(cast.stop().await);
}

#[tokio::test]
async fn the_pacer_discards_old_audio_and_waits_for_a_keyframe_when_late() {
    let receiver = Receiver::start(Mode::Reject).await;
    let mut sender = tvpipe::Stream::start(
        tvpipe::Options::new()
            .to(format!("cast:{}", receiver.addr))
            .h264(64, 64, 25),
    )
    .unwrap();
    let time = time::Instant::now();
    let mut clock = Clock {
        first: Some(Duration::ZERO),
        anchor: Some((Duration::from_secs(1), time)),
        last_picture: None,
    };
    let audio = |pts| Frame {
        pts,
        data: FrameData::Audio(Vec::new()),
    };
    clock
        .send(&mut sender, audio(Duration::ZERO))
        .await
        .unwrap();
    assert!(clock.anchor.is_some());
    clock
        .send(&mut sender, audio(Duration::from_secs(10)))
        .await
        .unwrap();
    assert!(clock.anchor.is_none());
    assert!(clock.last_picture.is_none());
    time::timeout(Duration::from_secs(10), async {
        while sender.state() != tvpipe::SessionState::Ended {
            time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    clock
        .send(
            &mut sender,
            Frame {
                pts: Duration::from_secs(10),
                data: FrameData::Video {
                    data: Vec::new(),
                    keyframe: true,
                },
            },
        )
        .await
        .unwrap();
    assert!(clock.anchor.is_none());
    assert!(clock.last_picture.is_none());
    let _ = tokio::task::spawn_blocking(move || sender.stop())
        .await
        .unwrap();
}
