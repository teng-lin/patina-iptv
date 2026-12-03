use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use super::{
    Availability, Command, Confirmation, Delivery, Diagnostic, Driver, Error, ErrorKind, Link,
    Media, Observation, PeerTrust, Playback, Snapshot, Stage, StopOutcome, service::Runtime,
};

const LOAD_TIMEOUT: Duration = Duration::from_secs(30);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
const STOP_TIMEOUT: Duration = Duration::from_secs(15);

/// An idle receiver connection. A load consumes this handle.
pub struct Connection {
    driver: Option<Box<dyn Driver>>,
    runtime: Runtime,
}

impl Connection {
    pub(super) fn new(driver: Box<dyn Driver>, runtime: Runtime) -> Self {
        Self {
            driver: Some(driver),
            runtime,
        }
    }

    pub fn control_addrs(&self) -> Option<(std::net::SocketAddr, std::net::SocketAddr)> {
        self.driver.as_ref().unwrap().control_addrs()
    }

    pub fn peer_trust(&self) -> PeerTrust {
        self.driver.as_ref().unwrap().peer_trust()
    }

    /// Validate and submit the load locally. Receiver acknowledgement arrives
    /// through the new session's updates.
    pub fn load(mut self, media: Media) -> Result<Session, Error> {
        self.runtime.check(Stage::Load)?;
        self.driver.as_ref().unwrap().validate(&media)?;
        Ok(Session::start(
            self.driver.take().unwrap(),
            media,
            &self.runtime,
        ))
    }

    /// Close without loading. A receiver application this connection started
    /// is closed again unless media has arrived on it in the meantime.
    pub async fn close(mut self) {
        // A spawned worker finishes even if the close future is cancelled.
        let _ = self.close_on_runtime().await;
    }

    fn close_on_runtime(&mut self) -> JoinHandle<()> {
        let mut driver = self.driver.take().unwrap();
        self.runtime.handle.spawn(async move {
            if driver.launched() {
                driver.release().await;
            }
            driver.close().await;
        })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if self.driver.is_some() {
            self.close_on_runtime();
        }
    }
}

const QUEUED: u8 = 0;
const DISPATCHED: u8 = 1;
const CANCELLED: u8 = 2;

/// The last local point where retiring a queued load can suppress its send.
#[derive(Default)]
pub(crate) struct Dispatch(AtomicU8);

impl Dispatch {
    #[cfg_attr(
        not(any(test, feature = "googlecast", feature = "airplay")),
        expect(dead_code, reason = "requires a backend")
    )]
    pub(crate) fn mark_sent(&self) -> Result<(), Error> {
        match self
            .0
            .compare_exchange(QUEUED, DISPATCHED, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => Ok(()),
            Err(CANCELLED) => Err(Error::new(
                ErrorKind::Cancelled,
                Stage::Load,
                Delivery::NotSent,
            )),
            Err(_) => Err(Error::new(
                ErrorKind::Protocol,
                Stage::Load,
                Delivery::MayHaveReachedReceiver,
            )),
        }
    }

    fn cancel_queued(&self) {
        let _ = self
            .0
            .compare_exchange(QUEUED, CANCELLED, Ordering::AcqRel, Ordering::Acquire);
    }

    fn sent(&self) -> bool {
        self.0.load(Ordering::Acquire) == DISPATCHED
    }
}

#[derive(Clone, Copy)]
enum Action {
    Close,
    Stop,
    End,
}

type CommandResult = Result<Confirmation, Error>;

struct Request {
    command: Command,
    started: Arc<AtomicBool>,
    reply: oneshot::Sender<CommandResult>,
}

pub struct Session {
    snapshot: watch::Receiver<Snapshot>,
    commands: mpsc::Sender<Request>,
    action: Option<oneshot::Sender<Action>>,
    dispatch: Arc<Dispatch>,
    worker: Option<JoinHandle<Result<StopOutcome, Error>>>,
}

impl Session {
    fn start(driver: Box<dyn Driver>, media: Media, runtime: &Runtime) -> Self {
        let (publish, snapshot) = watch::channel(Snapshot::pending(media.is_live()));
        let (commands, requests) = mpsc::channel(1);
        let (action, retire) = oneshot::channel();
        let dispatch = Arc::new(Dispatch::default());
        let worker = runtime.handle.spawn(run(
            driver,
            media,
            publish,
            requests,
            retire,
            dispatch.clone(),
        ));
        Self {
            snapshot,
            commands,
            action: Some(action),
            dispatch,
            worker: Some(worker),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.borrow().clone()
    }

    pub fn subscribe(&self) -> Updates {
        let mut receiver = self.snapshot.clone();
        let initial = receiver.borrow_and_update().clone();
        Updates {
            receiver,
            initial: Some(initial),
        }
    }

    pub async fn command(&mut self, command: Command) -> CommandResult {
        check_command(&self.snapshot(), command)?;
        let (reply, response) = oneshot::channel();
        let started = Arc::new(AtomicBool::new(false));
        let unavailable = || {
            check_command(&self.snapshot(), command)
                .err()
                .unwrap_or_else(|| command_error(ErrorKind::Unavailable))
        };
        self.commands
            .send(Request {
                command,
                started: started.clone(),
                reply,
            })
            .await
            .map_err(|_| unavailable())?;
        response.await.unwrap_or_else(|_| {
            if started.load(Ordering::Acquire) {
                Err(interrupted_command(ErrorKind::Unavailable))
            } else {
                Err(unavailable())
            }
        })
    }

    pub async fn stop(mut self) -> Result<StopOutcome, Error> {
        self.retire(Action::Stop);
        let delivery = if self.dispatch.sent() {
            Delivery::MayHaveReachedReceiver
        } else {
            Delivery::NotSent
        };
        self.worker
            .take()
            .unwrap()
            .await
            .map_err(|_| stop_error(ErrorKind::Unavailable, delivery))?
    }

    /// Stop like [`stop`](Self::stop), then close the receiver application
    /// when no other media item remains on it, so the display returns to the
    /// receiver's idle screen. Use `stop` when another load on the same
    /// receiver follows immediately.
    pub async fn end(mut self) -> Result<StopOutcome, Error> {
        self.retire(Action::End);
        let delivery = if self.dispatch.sent() {
            Delivery::MayHaveReachedReceiver
        } else {
            Delivery::NotSent
        };
        self.worker
            .take()
            .unwrap()
            .await
            .map_err(|_| stop_error(ErrorKind::Unavailable, delivery))?
    }

    pub async fn close(mut self) {
        self.retire(Action::Close);
        let _ = self.worker.take().unwrap().await;
    }

    fn retire(&mut self, action: Action) {
        self.dispatch.cancel_queued();
        if let Some(sender) = self.action.take() {
            let _ = sender.send(action);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.retire(Action::Close);
    }
}

pub struct Updates {
    receiver: watch::Receiver<Snapshot>,
    initial: Option<Snapshot>,
}

impl Updates {
    pub async fn next(&mut self) -> Option<Snapshot> {
        if let Some(initial) = self.initial.take() {
            return Some(initial);
        }
        self.receiver.changed().await.ok()?;
        Some(self.receiver.borrow_and_update().clone())
    }
}

async fn run(
    mut driver: Box<dyn Driver>,
    media: Media,
    publish: watch::Sender<Snapshot>,
    mut commands: mpsc::Receiver<Request>,
    mut retire: oneshot::Receiver<Action>,
    dispatch: Arc<Dispatch>,
) -> Result<StopOutcome, Error> {
    let mut snapshot = publish.borrow().clone();
    let load = tokio::select! {
        biased;
        action = &mut retire => return finish_action(
            &mut *driver, action.unwrap_or(Action::Close), &publish, snapshot, &dispatch,
        ).await,
        result = tokio::time::timeout(LOAD_TIMEOUT, driver.load(media, &dispatch)) => {
            result.unwrap_or_else(|_| Err(Error::new(
                ErrorKind::TimedOut, Stage::Load, if dispatch.sent() {
                    Delivery::MayHaveReachedReceiver
                } else {
                    Delivery::NotSent
                }
            )))
        }
    };
    match load {
        Ok(observation) => snapshot.apply(observation),
        Err(error) => {
            let rejected = error.delivery() == Delivery::Acknowledged
                && error.diagnostic() == Some(&Diagnostic::MediaLoadFailed);
            // A caller that explicitly closes concurrently with a failed
            // load has chosen local-only teardown. Otherwise reconcile once.
            snapshot.apply(Observation::playback(Playback::Failed(error)));
            let close = matches!(retire.try_recv(), Ok(Action::Close));
            let abandoned = if close || !dispatch.sent() {
                None
            } else {
                driver.abandon_launch().await
            };
            let result = if close {
                Err(stop_error(ErrorKind::Unavailable, Delivery::NotSent))
            } else if rejected {
                Ok(StopOutcome::AlreadyEnded)
            } else if let Some(outcome) = abandoned {
                Ok(outcome)
            } else {
                stop_owned(&mut *driver, &dispatch).await
            };
            // Release the application even when this connection attached to it:
            // a failed replacement must not leave an idle receiver app behind.
            // `release` keeps it open while other media is loading or active.
            if !close && abandoned.is_none() {
                release(&mut *driver, &result).await;
            }
            return finish(&mut *driver, &publish, snapshot, result).await;
        }
    }

    loop {
        if let Some(result) = terminal_result(&snapshot) {
            if driver.launched() && snapshot.link() != Link::Disconnected {
                release(&mut *driver, &result).await;
            }
            return finish(&mut *driver, &publish, snapshot, result).await;
        }
        publish.send_if_modified(|published| {
            if snapshot.revision() == published.revision() {
                return false;
            }
            *published = snapshot.clone();
            true
        });
        tokio::select! {
            biased;
            action = &mut retire => {
                return finish_action(
                    &mut *driver, action.unwrap_or(Action::Close), &publish, snapshot, &dispatch,
                ).await;
            }
            request = commands.recv() => {
                let Some(request) = request else {
                    return finish_action(&mut *driver, Action::Close, &publish, snapshot, &dispatch).await;
                };
                if request.reply.is_closed() { continue; }
                if let Err(error) = check_command(&snapshot, request.command) {
                    let _ = request.reply.send(Err(error));
                    continue;
                }
                let command = async {
                    request.started.store(true, Ordering::Release);
                    driver.command(request.command).await
                };
                let result = tokio::select! {
                    biased;
                    action = &mut retire => Err(action.unwrap_or(Action::Close)),
                    result = tokio::time::timeout(COMMAND_TIMEOUT, command) => {
                        Ok(result.unwrap_or_else(|_| Err(interrupted_command(ErrorKind::TimedOut))))
                    }
                };
                let result = match result {
                    Ok(result) => result,
                    Err(action) => {
                        let error = if request.started.load(Ordering::Acquire) {
                            interrupted_command(ErrorKind::Cancelled)
                        } else {
                            command_error(ErrorKind::Cancelled)
                        };
                        let _ = request.reply.send(Err(error));
                        return finish_action(&mut *driver, action, &publish, snapshot, &dispatch).await;
                    }
                };
                let _ = request.reply.send(result);
            }
            observation = driver.observe() => {
                match observation {
                    Ok(observation) => snapshot.apply(observation),
                    Err(error) => snapshot.apply(Observation::link(Link::Disconnected, Some(error))),
                }
            }
        }
    }
}

async fn finish_action(
    driver: &mut dyn Driver,
    action: Action,
    publish: &watch::Sender<Snapshot>,
    mut snapshot: Snapshot,
    dispatch: &Dispatch,
) -> Result<StopOutcome, Error> {
    // Closing an application this connection launched also cancels a load
    // the receiver never acknowledged, without waiting on its media status.
    let abandoned = if matches!(action, Action::End) && dispatch.sent() {
        driver.abandon_launch().await
    } else {
        None
    };
    let result = match (action, abandoned) {
        (_, Some(outcome)) => Ok(outcome),
        (Action::Stop | Action::End, None) => stop_owned(driver, dispatch).await,
        (Action::Close, None) => Err(stop_error(ErrorKind::Unavailable, Delivery::NotSent)),
    };
    if matches!(action, Action::End) && abandoned.is_none() && snapshot.link() != Link::Disconnected
    {
        release(driver, &result).await;
    }
    if result.as_ref().is_ok_and(|outcome| {
        *outcome == StopOutcome::StopRequested(Confirmation::ReceiverConfirmed)
    }) {
        snapshot.apply(Observation::playback(Playback::Ended));
    }
    finish(driver, publish, snapshot, result).await
}

/// Another sender's replacement owns the receiver application now.
async fn release(driver: &mut dyn Driver, result: &Result<StopOutcome, Error>) {
    if !result
        .as_ref()
        .is_err_and(|error| error.kind() == ErrorKind::OwnershipLost)
    {
        driver.release().await;
    }
}

async fn stop_owned(driver: &mut dyn Driver, dispatch: &Dispatch) -> Result<StopOutcome, Error> {
    if !dispatch.sent() {
        return Ok(StopOutcome::CancelledBeforeSend);
    }
    tokio::time::timeout(STOP_TIMEOUT, driver.stop())
        .await
        .unwrap_or_else(|_| {
            Err(stop_error(
                ErrorKind::TimedOut,
                Delivery::MayHaveReachedReceiver,
            ))
        })
}

fn terminal_result(snapshot: &Snapshot) -> Option<Result<StopOutcome, Error>> {
    match snapshot.playback() {
        Playback::Ended | Playback::NoLongerPresent => Some(Ok(StopOutcome::AlreadyEnded)),
        Playback::OwnershipLost => {
            Some(Err(stop_error(ErrorKind::OwnershipLost, Delivery::NotSent)))
        }
        Playback::Failed(error) if error.diagnostic() == Some(&Diagnostic::MediaPlaybackFailed) => {
            Some(Ok(StopOutcome::AlreadyEnded))
        }
        Playback::Failed(error) => Some(Err(stop_error(error.kind(), Delivery::NotSent))),
        _ if snapshot.link() == Link::Disconnected => {
            let kind = snapshot
                .link_error()
                .map_or(ErrorKind::Unavailable, Error::kind);
            Some(Err(stop_error(kind, Delivery::NotSent)))
        }
        _ => None,
    }
}

async fn finish(
    driver: &mut dyn Driver,
    publish: &watch::Sender<Snapshot>,
    mut snapshot: Snapshot,
    result: Result<StopOutcome, Error>,
) -> Result<StopOutcome, Error> {
    driver.close().await;
    let link_error = snapshot.link_error().cloned();
    snapshot.apply(Observation::link(Link::Disconnected, link_error));
    publish.send_replace(snapshot);
    result
}

fn check_command(snapshot: &Snapshot, command: Command) -> Result<(), Error> {
    if matches!(snapshot.playback(), Playback::OwnershipLost) {
        return Err(command_error(ErrorKind::OwnershipLost));
    }
    if snapshot.playback().is_terminal() || snapshot.link() != Link::Connected {
        return Err(command_error(ErrorKind::Unavailable));
    }
    if let Command::Output { scope, .. } = command {
        match snapshot.volume_scope() {
            Some(established) if established == scope => {}
            Some(_) => return Err(command_error(ErrorKind::Unsupported)),
            None => return Err(command_error(ErrorKind::Unavailable)),
        }
    }
    match snapshot.availability(command.feature()) {
        Availability::Unsupported => Err(command_error(ErrorKind::Unsupported)),
        Availability::Unavailable => Err(command_error(ErrorKind::Unavailable)),
        Availability::Available | Availability::Unknown => Ok(()),
    }
}

fn command_error(kind: ErrorKind) -> Error {
    Error::new(kind, Stage::Control, Delivery::NotSent)
}

fn interrupted_command(kind: ErrorKind) -> Error {
    Error::new(kind, Stage::Control, Delivery::MayHaveReachedReceiver)
}

fn stop_error(kind: ErrorKind, delivery: Delivery) -> Error {
    Error::new(kind, Stage::Stop, delivery)
}

#[cfg(test)]
mod dispatch_tests {
    use super::*;

    #[test]
    fn retirement_and_wire_dispatch_preserve_delivery() {
        let cancelled = Dispatch::default();
        cancelled.cancel_queued();
        let error = cancelled.mark_sent().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Cancelled);
        assert_eq!(error.stage(), Stage::Load);
        assert_eq!(error.delivery(), Delivery::NotSent);
        assert!(!cancelled.sent());

        let dispatched = Dispatch::default();
        dispatched.mark_sent().unwrap();
        dispatched.cancel_queued();
        assert!(dispatched.sent());
        let error = dispatched.mark_sent().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Protocol);
        assert_eq!(error.stage(), Stage::Load);
        assert_eq!(error.delivery(), Delivery::MayHaveReachedReceiver);
    }
}
