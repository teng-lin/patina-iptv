//! Isolated Cast receiver and discovery for synthetic integration scenarios.
use crate::{
    Cast, Delivery, Error, ErrorKind, Stage,
    googlecast::{APP, CONNECTION, HEARTBEAT, MEDIA, RECEIVER, ROOT, adapter::GoogleCast},
    wire::{Envelope, MAX_FRAME, send},
};
use prost::Message;
use serde_json::{Value, json};
use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
};
use tokio_rustls::{TlsAcceptor, rustls};

const TRANSPORT: &str = "generated-receiver";
const MEDIA_ID: i64 = 13;

/// Resolve a generated endpoint through the production Google Cast adapter.
pub fn sender(address: SocketAddr) -> Result<Cast, Error> {
    if !address.ip().is_loopback() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            Stage::Configuration,
            Delivery::NotSent,
        ));
    }
    Cast::builder().build_with(vec![Arc::new(GoogleCast {
        loopback: Some(address),
    })])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Load {
    Immediate,
    ExpectUrl(&'static str),
    ProviderError(&'static str),
    ExpectRelay,
    FetchRelay,
    FetchDashRelay,
    Refuse,
    RefuseKeepApp,
    /// Acknowledge LOAD as loading, then leave every later media request
    /// unanswered, like a receiver that cannot fetch the stream.
    Hang,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Load,
    FetchedRelay,
    Playing,
    Paused,
    Stop,
    /// The sender closed the media receiver application.
    AppStopped,
    /// The receiver acknowledged the request and kept the application running.
    AppStopRequested,
}

pub struct Receiver {
    address: SocketAddr,
    events: Arc<Mutex<Vec<Event>>>,
    driver: Option<JoinHandle<io::Result<()>>>,
}

impl Receiver {
    pub async fn start(load: Load, certificate: Vec<u8>, private_key: Vec<u8>) -> Self {
        Self::start_inner(vec![load], certificate, private_key, None, false).await
    }

    pub async fn start_sequence(
        loads: Vec<Load>,
        certificate: Vec<u8>,
        private_key: Vec<u8>,
    ) -> Self {
        Self::start_inner(loads, certificate, private_key, None, false).await
    }

    /// The media receiver application is already running, as after another
    /// sender launched it.
    pub async fn start_running(load: Load, certificate: Vec<u8>, private_key: Vec<u8>) -> Self {
        Self::start_inner(vec![load], certificate, private_key, None, true).await
    }

    pub async fn start_with_rejected_stop(
        certificate: Vec<u8>,
        private_key: Vec<u8>,
        release: oneshot::Receiver<()>,
    ) -> Self {
        Self::start_inner(
            vec![Load::Immediate],
            certificate,
            private_key,
            Some(release),
            false,
        )
        .await
    }

    async fn start_inner(
        loads: Vec<Load>,
        certificate: Vec<u8>,
        private_key: Vec<u8>,
        reject_stop: Option<oneshot::Receiver<()>>,
        running: bool,
    ) -> Self {
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate.into()], private_key.try_into().unwrap())
        .unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let observations = events.clone();
        let driver = tokio::spawn(async move {
            let acceptor = TlsAcceptor::from(Arc::new(config));
            let mut reject_stop = reject_stop;
            for load in loads {
                let (socket, _) = listener.accept().await?;
                let socket = acceptor.accept(socket).await?;
                let mut receiver = ReceiverState::new(load, observations.clone());
                receiver.reject_stop = reject_stop.take();
                receiver.running = running;
                receiver.serve(socket).await?;
            }
            Ok(())
        });
        Self {
            address,
            events,
            driver: Some(driver),
        }
    }
    pub fn address(&self) -> SocketAddr {
        self.address
    }
    pub fn events(&self) -> Vec<Event> {
        self.events.lock().unwrap().clone()
    }
    pub async fn finish(mut self) -> io::Result<()> {
        self.driver
            .take()
            .unwrap()
            .await
            .map_err(io::Error::other)?
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        if let Some(driver) = self.driver.take() {
            driver.abort();
        }
    }
}

struct ReceiverState {
    load: Load,
    events: Arc<Mutex<Vec<Event>>>,
    running: bool,
    load_seen: bool,
    reject_stop: Option<oneshot::Receiver<()>>,
    state: Option<&'static str>,
    media: Value,
    volume: Value,
}

impl ReceiverState {
    fn new(load: Load, events: Arc<Mutex<Vec<Event>>>) -> Self {
        Self {
            load,
            events,
            running: false,
            load_seen: false,
            reject_stop: None,
            state: None,
            media: Value::Null,
            volume: json!({"level":0.5,"muted":false}),
        }
    }

    async fn serve(mut self, mut socket: impl AsyncRead + AsyncWrite + Unpin) -> io::Result<()> {
        while let Ok(length) = socket.read_u32().await {
            if length as usize > MAX_FRAME {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut bytes = vec![0; length as usize];
            socket.read_exact(&mut bytes).await?;
            let envelope = Envelope::decode(bytes.as_slice()).map_err(io::Error::other)?;
            if envelope.namespace == CONNECTION {
                continue;
            }
            let request: Value = serde_json::from_str(envelope.message.as_deref().unwrap_or(""))
                .map_err(io::Error::other)?;
            let kind = request["type"].as_str().unwrap_or_default();
            // Physical receivers answer GET_STATUS directly but broadcast the
            // replies to LAUNCH, LOAD and media commands to every sender.
            let broadcast = match envelope.namespace.as_str() {
                RECEIVER => matches!(kind, "LAUNCH" | "STOP"),
                MEDIA => kind != "GET_STATUS",
                _ => false,
            };
            if envelope.namespace == RECEIVER && kind == "LAUNCH" {
                let ack = json!({"type":"LAUNCH_STATUS","launchRequestId":request["requestId"],"status":"USER_ALLOWED"});
                send(&mut socket, ROOT, RECEIVER, &envelope.source, ack).await?;
            }
            let mut response = match envelope.namespace.as_str() {
                MEDIA if self.load == Load::Hang && self.load_seen => {
                    continue;
                }
                MEDIA => self.media(request.clone()).await?,
                RECEIVER => self.receiver(&request),
                HEARTBEAT => json!({"type":"PONG"}),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            };
            if let Some(id) = request.get("requestId") {
                response["requestId"] = id.clone();
            }
            let sent = send(
                &mut socket,
                &envelope.destination,
                &envelope.namespace,
                if broadcast { "*" } else { &envelope.source },
                response,
            )
            .await;
            // A PONG can race a close after the sender consumed its status.
            if envelope.namespace == HEARTBEAT
                && sent.as_ref().is_err_and(|error| {
                    matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                    )
                })
            {
                break;
            }
            sent?;
        }
        Ok(())
    }

    fn receiver(&mut self, request: &Value) -> Value {
        match request["type"].as_str() {
            Some("LAUNCH") => {
                assert_eq!(request["appId"], APP);
                self.running = true;
            }
            Some("SET_VOLUME") => {
                for (key, value) in request["volume"].as_object().unwrap() {
                    self.volume[key] = value.clone();
                }
            }
            Some("STOP") => {
                assert_eq!(request["sessionId"], TRANSPORT);
                assert!(self.state.is_none(), "closed the app under active media");
                if self.load == Load::RefuseKeepApp {
                    self.note(Event::AppStopRequested);
                } else {
                    self.note(Event::AppStopped);
                    self.running = false;
                }
            }
            Some("GET_STATUS") => {}
            _ => panic!("unexpected receiver request"),
        }
        let applications = if self.running {
            json!([{"appId":APP,"transportId":TRANSPORT,"sessionId":TRANSPORT}])
        } else {
            json!([])
        };
        json!({"type":"RECEIVER_STATUS","status":{"applications":applications,"volume":self.volume}})
    }

    async fn media(&mut self, request: Value) -> io::Result<Value> {
        assert!(self.running);
        match request["type"].as_str() {
            Some("LOAD") => {
                self.load_seen = true;
                self.note(Event::Load);
                if self.load == Load::Hang {
                    // The acknowledgement echoes the item, still loading.
                    let mut entry = json!({"mediaSessionId":MEDIA_ID, "playerState":"IDLE"});
                    entry["media"] = request["media"].clone();
                    return Ok(json!({"type":"MEDIA_STATUS","status":[entry]}));
                }
                if matches!(self.load, Load::Refuse | Load::RefuseKeepApp) {
                    return Ok(json!({"type":"LOAD_FAILED"}));
                }
                self.media = request["media"].clone();
                match self.load {
                    Load::ExpectUrl(url) | Load::ProviderError(url) => {
                        assert_eq!(self.media["contentId"], url);
                        assert_eq!(self.media["contentType"], "application/x-mpegurl");
                    }
                    Load::ExpectRelay => {
                        let url =
                            url::Url::parse(self.media["contentId"].as_str().unwrap()).unwrap();
                        assert_eq!(url.host_str(), Some("127.0.0.1"));
                        assert_eq!(self.media["contentType"], "application/x-mpegurl");
                        return Ok(json!({"type":"LOAD_FAILED"}));
                    }
                    _ => {}
                }
                if matches!(self.load, Load::ProviderError(_)) {
                    self.state = Some("BUFFERING");
                    return Ok(json!({"type":"MEDIA_STATUS","status":[{
                        "mediaSessionId":MEDIA_ID, "playerState":"BUFFERING", "media":self.media,
                    }]}));
                }
                if matches!(self.load, Load::FetchRelay | Load::FetchDashRelay) {
                    let url = self.media["contentId"].as_str().unwrap();
                    let expected: &[u8] = if self.load == Load::FetchDashRelay {
                        assert!(url.ends_with("/stream.mpd"));
                        assert_eq!(self.media["contentType"], "application/dash+xml");
                        b"<MPD"
                    } else {
                        b"#EXTM3U"
                    };
                    fetch_relay(url, expected).await?;
                    self.note(Event::FetchedRelay);
                }
                self.state = Some("PLAYING");
            }
            Some("PLAY") => {
                assert_eq!(request["mediaSessionId"], MEDIA_ID);
                self.note(Event::Playing);
                self.state = Some("PLAYING");
            }
            Some("PAUSE") => {
                assert_eq!(request["mediaSessionId"], MEDIA_ID);
                self.note(Event::Paused);
                self.state = Some("PAUSED");
            }
            Some("STOP") => {
                assert_eq!(request["mediaSessionId"], MEDIA_ID);
                self.note(Event::Stop);
                if let Some(release) = self.reject_stop.take() {
                    let _ = release.await;
                    return Ok(json!({"type":"INVALID_REQUEST"}));
                }
                self.state = None;
            }
            Some("GET_STATUS") => {
                if self.state == Some("BUFFERING") && matches!(self.load, Load::ProviderError(_)) {
                    self.state = None;
                    return Ok(json!({"type":"MEDIA_STATUS","status":[{
                        "mediaSessionId":MEDIA_ID, "playerState":"IDLE", "idleReason":"ERROR",
                        "media":self.media,
                    }]}));
                }
            }
            _ => panic!("unexpected media request"),
        }
        let entry = self.state.map(|state| {
            json!({
                "mediaSessionId":MEDIA_ID, "playerState":state, "media":self.media,
                "currentTime":4.0, "supportedMediaCommands":1,
            })
        });
        Ok(json!({"type":"MEDIA_STATUS","status":entry.into_iter().collect::<Vec<_>>()}))
    }

    fn note(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }
}

async fn fetch_relay(url: &str, expected: &[u8]) -> io::Result<()> {
    let url = url::Url::parse(url).map_err(io::Error::other)?;
    let address = SocketAddr::new(
        url.host_str()
            .unwrap_or("")
            .parse()
            .map_err(io::Error::other)?,
        url.port().ok_or(io::ErrorKind::InvalidInput)?,
    );
    if !address.ip().is_loopback() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut socket = TcpStream::connect(address).await?;
    socket
        .write_all(
            format!(
                "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                url.path(),
                address
            )
            .as_bytes(),
        )
        .await?;
    let mut reply = Vec::new();
    socket.read_to_end(&mut reply).await?;
    if !reply.starts_with(b"HTTP/1.1 200")
        || !reply
            .windows(expected.len())
            .any(|prefix| prefix == expected)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hanging_load_acknowledgement_belongs_to_its_control_connection() {
        let (mut peer, socket) = tokio::io::duplex(1024);
        let events = Arc::new(Mutex::new(vec![Event::Load]));
        let mut receiver = ReceiverState::new(Load::Hang, events.clone());
        receiver.running = true;
        let worker = tokio::spawn(receiver.serve(socket));
        let media = json!({"contentId":"http://example.test/generated.m3u8"});
        send(
            &mut peer,
            "sender-0",
            MEDIA,
            TRANSPORT,
            json!({"type":"LOAD","requestId":1,"media":media}),
        )
        .await
        .unwrap();
        let size = tokio::time::timeout(std::time::Duration::from_secs(2), peer.read_u32())
            .await
            .unwrap()
            .unwrap();
        let mut response = vec![0; size as usize];
        peer.read_exact(&mut response).await.unwrap();
        let envelope = Envelope::decode(response.as_slice()).unwrap();
        let payload: Value = serde_json::from_str(envelope.message.as_deref().unwrap()).unwrap();
        assert_eq!(payload["status"][0]["media"], media);
        assert_eq!(*events.lock().unwrap(), [Event::Load, Event::Load]);
        drop(peer);
        worker.await.unwrap().unwrap();
    }

    async fn reply_after_peer_close(namespace: &str, kind: &str) -> io::Result<()> {
        let (mut peer, socket) = tokio::io::duplex(1024);
        send(
            &mut peer,
            "sender-0",
            namespace,
            "receiver-0",
            json!({"type": kind}),
        )
        .await?;
        drop(peer);
        ReceiverState::new(Load::Immediate, Default::default())
            .serve(socket)
            .await
    }

    #[tokio::test]
    async fn a_peer_can_close_before_the_optional_pong_reply() {
        reply_after_peer_close(HEARTBEAT, "PING").await.unwrap();
    }

    #[tokio::test]
    async fn a_peer_close_still_fails_a_required_status_reply() {
        let error = reply_after_peer_close(RECEIVER, "GET_STATUS")
            .await
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }
}
