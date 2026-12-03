//! Media sent to a Chromecast as paced audio and video datagrams.
use std::{net::SocketAddr, sync::Arc, time::Duration};

use futures_util::{Stream, StreamExt, pin_mut};
use tokio::{sync::watch, task::JoinHandle, time};
use tokio_util::sync::CancellationToken;
use tvpipe::{Event, H264, Options, SessionState, Written};

mod media;
mod transport_stream;

use self::media::{Frame, FrameData, Media};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(16);
// tvpipe 0.4.1 declares Cast lost after 5 seconds without receiver RTCP.
// Allow time for its UDP worker to send and for its sink to observe that loss.
const FEEDBACK_WINDOW_MS: u64 = 6_000;
const RECEIVE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_STARTUP_LAG: Duration = Duration::from_secs(4);
const MAX_STARTUP_PICTURE_AGE: Duration = Duration::from_secs(2);

/// The current state of the provider-to-receiver media path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamingState {
    Starting,
    Playing,
    Ended,
    Failed,
}

/// Owns the media worker, including closing its sender when stopped.
pub struct Streaming {
    cancel: CancellationToken,
    state: watch::Receiver<StreamingState>,
    worker: Option<JoinHandle<bool>>,
    cleaned_up: bool,
}

impl Streaming {
    /// Sends TS chunks to the selected receiver. The input must provide complete
    /// TS packets and remains owned by the worker until it exits.
    pub fn start<S>(receiver: SocketAddr, input: S) -> Self
    where
        S: Stream<Item = Arc<[u8]>> + Send + 'static,
    {
        let cancel = CancellationToken::new();
        let signal = cancel.clone();
        let (publish, state) = watch::channel(StreamingState::Starting);
        let worker = tokio::spawn(async move {
            let (state, cleaned_up) = run(receiver, input, &signal, &publish).await;
            publish.send_replace(state);
            cleaned_up
        });
        Self {
            cancel,
            state,
            worker: Some(worker),
            cleaned_up: false,
        }
    }

    /// Waits for the sender to sustain delivery through its feedback timeout.
    pub async fn ready(&self) -> bool {
        let mut state = self.state.clone();
        time::timeout(
            STARTUP_TIMEOUT,
            state.wait_for(|state| *state != StreamingState::Starting),
        )
        .await
        .is_ok_and(|result| result.is_ok_and(|state| *state == StreamingState::Playing))
    }

    /// Reads the last status without contacting the TV.
    pub fn state(&self) -> StreamingState {
        let state = *self.state.borrow();
        if matches!(state, StreamingState::Starting | StreamingState::Playing)
            && self.state.has_changed().is_err()
        {
            StreamingState::Failed
        } else {
            state
        }
    }

    /// Observes updates without keeping the sender alive.
    pub fn subscribe(&self) -> watch::Receiver<StreamingState> {
        self.state.clone()
    }

    /// Stops the packet sender and reports whether local cleanup was joined.
    pub async fn stop(&mut self) -> bool {
        self.cancel.cancel();
        if let Some(worker) = self.worker.as_mut() {
            self.cleaned_up = worker.await.unwrap_or(false);
            self.worker = None;
        }
        self.cleaned_up
    }
}

impl Drop for Streaming {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

async fn run<S>(
    receiver: SocketAddr,
    input: S,
    signal: &CancellationToken,
    state: &watch::Sender<StreamingState>,
) -> (StreamingState, bool)
where
    S: Stream<Item = Arc<[u8]>>,
{
    pin_mut!(input);
    let mut media = Media::new();
    let mut stream = None;
    let send = async {
        let (connected_tx, mut connected) = watch::channel(false);
        let (feedback_tx, mut feedback) = watch::channel(StreamingState::Starting);
        let mut window = FeedbackWindow::default();
        let mut options = Some(
            Options::new()
                .to(format!("cast:{receiver}"))
                .reconnect(Duration::ZERO)
                .on_event(move |event| match event {
                    Event::Connected(_) => {
                        connected_tx.send_replace(true);
                    }
                    Event::Stats(stats) => {
                        let accepted = stats.receivers.first().map_or(0, |receiver| {
                            receiver.pushed.saturating_sub(receiver.dropped)
                        });
                        if window.advance(stats.elapsed_ms, accepted) {
                            feedback_tx.send_if_modified(|state| {
                                if *state != StreamingState::Starting {
                                    return false;
                                }
                                *state = StreamingState::Playing;
                                true
                            });
                        }
                    }
                    Event::Receiver(event)
                        if matches!(
                            event.state,
                            tvpipe::events::ReceiverState::Failed
                                | tvpipe::events::ReceiverState::Lost
                                | tvpipe::events::ReceiverState::GaveUp
                                | tvpipe::events::ReceiverState::Ended
                        ) =>
                    {
                        feedback_tx.send_replace(StreamingState::Failed);
                    }
                    Event::Error(_) | Event::End(_) => {
                        feedback_tx.send_replace(StreamingState::Failed);
                    }
                    _ => {}
                }),
        );
        let mut clock = Clock::default();
        loop {
            let delivery = *feedback.borrow_and_update();
            match delivery {
                StreamingState::Failed => return Err(()),
                StreamingState::Playing
                    if clock
                        .last_picture
                        .is_some_and(|last| last.elapsed() < MAX_STARTUP_PICTURE_AGE) =>
                {
                    state.send_if_modified(|state| {
                        if *state != StreamingState::Starting {
                            return false;
                        }
                        *state = StreamingState::Playing;
                        true
                    });
                }
                _ => {}
            }
            let bytes = tokio::select! {
                biased;
                status = feedback.changed(), if stream.is_some() => {
                    status.map_err(|_| ())?;
                    continue;
                }
                bytes = time::timeout_at(clock.receive_deadline(), input.next()) => {
                    bytes.map_err(|_| ())?.ok_or(())?
                }
            };
            let frames = media.push(&bytes)?;
            if let Some(format) = media.format()
                && let Some(config) = options.take()
            {
                let session = tvpipe::Stream::start(
                    config
                        .h264(format.width, format.height, format.fps)
                        .audio(format.rate, format.channels),
                )
                .map_err(|_| ())?;
                let _session = stream.insert(session);
                tokio::select! {
                    biased;
                    _ = feedback.wait_for(|state| *state == StreamingState::Failed) => {
                        return Err(());
                    }
                    ready = connected.wait_for(|connected| *connected) => {
                        ready.map_err(|_| ())?;
                    }
                }
            }
            if let Some(stream) = &mut stream {
                if stream.state() == SessionState::Ended {
                    return Err::<(), _>(());
                }
                for frame in frames {
                    time::timeout_at(clock.receive_deadline(), clock.send(stream, frame))
                        .await
                        .map_err(|_| ())??;
                }
            }
        }
    };
    let stopped = tokio::select! {
        biased;
        () = signal.cancelled() => true,
        _ = send => false,
    };
    let closed = match stream {
        Some(stream) => tokio::task::spawn_blocking(move || {
            // tvpipe joins its sender threads even when it returns an earlier
            // playback error. Local cleanup completes when this task joins.
            let _ = stream.stop();
        })
        .await
        .is_ok(),
        None => true,
    };
    let playback = if stopped && closed {
        StreamingState::Ended
    } else {
        StreamingState::Failed
    };
    (playback, closed)
}

#[derive(Default)]
struct FeedbackWindow {
    first_accepted_ms: Option<u64>,
    last_accepted: u64,
}

impl FeedbackWindow {
    fn advance(&mut self, elapsed_ms: u64, accepted: u64) -> bool {
        if accepted <= self.last_accepted {
            return false;
        }
        self.last_accepted = accepted;
        elapsed_ms.saturating_sub(*self.first_accepted_ms.get_or_insert(elapsed_ms))
            >= FEEDBACK_WINDOW_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;
    use std::net::TcpListener;

    mod receiver;

    #[test]
    fn queued_frames_alone_cannot_confirm_streaming_startup() {
        let mut window = FeedbackWindow::default();
        assert!(!window.advance(1_000, 0));
        assert!(!window.advance(2_000, 40));
        assert!(!window.advance(7_000, 140));
        assert!(!window.advance(8_000, 140));
        assert!(window.advance(9_000, 200));
    }

    #[tokio::test]
    async fn unsupported_input_never_launches_cast_streaming() {
        let receiver = TcpListener::bind("127.0.0.1:0").unwrap();
        receiver.set_nonblocking(true).unwrap();
        let mut sender = Streaming::start(
            receiver.local_addr().unwrap(),
            stream::iter([Arc::from(&b"not a transport stream"[..])]),
        );
        assert!(!sender.ready().await);
        assert_eq!(sender.state(), StreamingState::Failed);
        assert!(sender.stop().await);
        assert!(sender.stop().await);
        assert_eq!(
            receiver.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[tokio::test]
    async fn stopping_does_not_wait_for_input() {
        let receiver = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut sender = Streaming::start(receiver.local_addr().unwrap(), stream::pending());
        assert!(sender.stop().await);
        assert_eq!(sender.state(), StreamingState::Ended);
    }

    #[tokio::test]
    async fn an_interrupted_worker_never_reports_active_playback() {
        let receiver = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut sender = Streaming::start(receiver.local_addr().unwrap(), stream::pending());
        let worker = sender.worker.take().unwrap();
        worker.abort();
        assert!(worker.await.unwrap_err().is_cancelled());
        assert!(!sender.ready().await);
        assert_eq!(sender.state(), StreamingState::Failed);
    }
}

#[derive(Default)]
struct Clock {
    first: Option<Duration>,
    anchor: Option<(Duration, time::Instant)>,
    last_picture: Option<time::Instant>,
}

impl Clock {
    fn receive_deadline(&self) -> time::Instant {
        self.last_picture.unwrap_or_else(time::Instant::now) + RECEIVE_TIMEOUT
    }

    async fn send(&mut self, stream: &mut tvpipe::Stream, frame: Frame) -> Result<(), ()> {
        let keyframe = matches!(&frame.data, FrameData::Video { keyframe: true, .. });
        let now = time::Instant::now();
        let deadline = self.anchor.and_then(|(origin, wall)| {
            frame
                .pts
                .checked_sub(origin)
                .map(|relative| wall + relative)
        });
        if deadline.is_none() && self.anchor.is_some() {
            return Ok(());
        }
        let deadline = match deadline {
            Some(deadline) if deadline.max(now) - deadline.min(now) <= MAX_STARTUP_LAG => deadline,
            _ if keyframe => {
                self.anchor = Some((frame.pts, now));
                now
            }
            _ => {
                self.anchor = None;
                return Ok(());
            }
        };
        let pts = frame.pts - *self.first.get_or_insert(frame.pts);
        time::sleep_until(deadline).await;
        match frame.data {
            FrameData::Video { data, keyframe } => {
                if stream
                    .write_h264(&data, H264::new(pts, keyframe, true))
                    .map_err(|_| ())?
                    == Written::Queued
                {
                    self.last_picture = Some(time::Instant::now());
                } else if keyframe {
                    self.anchor = None;
                }
            }
            FrameData::Audio(pcm) => stream.write_audio(&pcm, pts).map_err(|_| ())?,
        }
        Ok(())
    }
}
