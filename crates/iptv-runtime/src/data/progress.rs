use super::*;
use crate::imports::{Imported, Msg, Streams, pipeline};
use crate::store_service::Services;
use crate::time::now_unix;
use iptv_core::add_playlist::{FailureKind, ImportFailure, ImportProgress};
use iptv_import::CancelToken;
use std::cell::Cell;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::unbounded_channel;

pub fn start_import(
    owner: &std::rc::Rc<crate::Runtime>,
    job: Job,
    on_update: impl Fn(Update) + 'static,
) -> CancelToken {
    let cancel = CancelToken::new();
    start_import_with(owner, job, cancel.clone(), owner.services(), on_update);
    cancel
}

/// [`start_import`] with the caller's cancel token and storage admission.
pub(crate) fn start_import_with(
    owner: &std::rc::Rc<crate::Runtime>,
    job: Job,
    cancel: CancelToken,
    services: Services,
    on_update: impl Fn(Update) + 'static,
) {
    if !owner.has_tasks() {
        on_update(Update::Done(Err(ImportFailure::new(
            FailureKind::Unavailable,
        ))));
        return;
    }
    // The import pool can be backlogged. An edit must keep its original
    // identity until the worker can capture its publication authority.
    let expected = job
        .stored
        .filter(|_| job.edit)
        .map(|id| library::mutation_incarnation(owner, id));
    let purpose = job.purpose;
    let mut import_source = job.stored;
    let completion = crate::library::import_completion(cancel.clone());
    if let Some(source) = import_source {
        crate::library::track_import(owner, source, &completion);
    }
    let previous = Cell::new(
        (purpose == Purpose::Add)
            .then(|| ready_single(owner))
            .flatten(),
    );
    let shows = purpose.shows() && !combined::active(owner);
    let generation = if shows {
        let generation = next_generation(owner, owner.catalog.shown_source());
        owner.imports.generation_owner.set(import_source);
        generation
    } else {
        owner.imports.generation.with(Cell::get)
    };
    if purpose.shows_stored_first()
        && let Some(source) = import_source
        && combined_includes(owner, source)
    {
        completion.stored_catalog_generation.set(Some(generation));
    }
    // Only the startup refresh may start the last channel.
    let resume = purpose == Purpose::Startup;
    let (tx, mut rx) = unbounded_channel();
    {
        let cancel = cancel.clone();
        let revoked = completion.guide.clone();
        let visible = job
            .stored
            .is_some_and(|source| source_is_visible(owner, source))
            || matches!(
                purpose,
                Purpose::Add | Purpose::Startup | Purpose::Switch | Purpose::Refresh
            );
        owner.spawn({
            let owner = owner.clone();
            async move {
                let opens_stored = job.purpose.shows_stored_first() && job.stored.is_some();
                if !services.can_import() && !opens_stored {
                    // A new import cannot run on this host; nothing is read
                    // for it.
                    let _ = tx.send(Msg::Playlist(Err(ImportFailure::new(
                        FailureKind::Unavailable,
                    ))));
                    return;
                }
                let authorization = owner.parental_snapshot();
                let expected = if let Some(expected) = expected {
                    match expected.await {
                        Ok(incarnation) => Some(incarnation),
                        Err(error) => {
                            let kind = match error {
                                crate::error::AdapterError::SourceNotFound(_) => {
                                    FailureKind::Canceled
                                }
                                _ => FailureKind::Storage,
                            };
                            let _ = tx.send(Msg::Playlist(Err(ImportFailure::new(kind))));
                            return;
                        }
                    }
                } else {
                    None
                };
                let auth = authorization.clone();
                let admission = services
                    .parental()
                    .import_allowed_for(job.stored, job.source.config.clone(), job.edit, auth)
                    .await;
                let failure = match admission {
                    _ if cancel.is_canceled() || !services.is_current() => {
                        Some(FailureKind::Canceled)
                    }
                    Ok(true) => None,
                    Ok(false) => Some(FailureKind::Auth),
                    Err(error) => {
                        log::warn!("iptv data: import admission could not read the store: {error}");
                        Some(FailureKind::Storage)
                    }
                };
                if let Some(kind) = failure {
                    let _ = tx.send(Msg::Playlist(Err(ImportFailure::new(kind))));
                    return;
                }
                if job.purpose.shows_stored_first()
                    && let Some(id) = job.stored
                    && opening::send_stored(&services, &job, id, now_unix(), &tx, &cancel, &revoked)
                        .await
                {
                    return;
                }
                if cancel.is_canceled() {
                    let _ = tx.send(Msg::Playlist(Err(ImportFailure::new(
                        FailureKind::Canceled,
                    ))));
                    return;
                }
                if !services.can_import() {
                    // Imports cannot run on this host: not a passing
                    // condition to retry.
                    let _ = tx.send(Msg::Playlist(Err(ImportFailure::new(
                        FailureKind::Unavailable,
                    ))));
                    return;
                }
                let failed = tx.clone();
                let failed_if_worker_unavailable = tx.clone();
                // A new source with a typed guide waits for its terminal
                // result even after Cancel. Waiting for an unrelated import
                // on the browser lane should not delay that result.
                let cancel_while_queued =
                    (job.stored.is_none() && job.has_required_guide()).then(|| cancel.clone());
                if !services.submit_import(
                    visible,
                    cancel_while_queued,
                    [cancel.clone(), revoked.clone()],
                    move |worker| async move {
                        pipeline(
                            &worker,
                            job,
                            &tx,
                            &cancel,
                            &revoked,
                            &authorization,
                            expected,
                        )
                        .await;
                        #[cfg(feature = "test-support")]
                        crate::boundary_delay::wait("import_worker", "exit", None).await;
                    },
                    move || {
                        let _ = failed_if_worker_unavailable.send(Msg::Playlist(Err(
                            ImportFailure::new(FailureKind::Unavailable),
                        )));
                    },
                ) {
                    let _ = failed.send(Msg::Playlist(Err(ImportFailure::new(FailureKind::Busy))));
                }
            }
        });
    }
    let merge_requested = Cell::new(false);
    let job = completion.clone();
    let show = {
        let owner = owner.clone();
        async move |imported: Box<Imported>, held: Option<opening::Held>| {
            let _ = library::refresh_cache(&owner).await;
            if owner.imports.generation.with(Cell::get) != generation {
                return;
            }
            if shows || combined::active(&owner) {
                let merge = purpose == Purpose::Add
                    && !combined::active(&owner)
                    && !merge_requested.get()
                    && has_multiple_enabled(&owner);
                let source = imported.source;
                #[cfg(feature = "test-support")]
                let window = purpose == Purpose::Startup && held.is_none();
                #[cfg(feature = "test-support")]
                let before = owner.catalog.schedule_revision();
                show_part(&owner, imported, generation, resume, held, Some(&job)).await;
                // The first screen can already show current programs while the
                // stored window is still being read. Observe its adoption too.
                #[cfg(feature = "test-support")]
                if window && owner.catalog.schedule_revision() != before {
                    owner
                        .services()
                        .mark("guide window shown", format_args!(""));
                }
                if merge {
                    merge_requested.set(true);
                    join_after_add(&owner, source, generation, previous.take());
                }
            }
        }
    };
    owner.spawn({
        let owner = owner.clone();
        async move {
            let mut finished = false;
            let mut failed = false;
            // Whether this job set the source's next guide check, or settled
            // that the policy asks for none.
            let mut answered = false;
            // The next check this job asked for after its handoff was revoked.
            let mut unscheduled = None;
            // Progress that came during the last frame, and the message that
            // ended that frame early: handled first by the next pass.
            let mut carried = None;
            let mut pending = None;
            let mut pace = Pace::default();
            loop {
                let mut progress = carried.take();
                let mut open = true;
                let mut next = match pending.take() {
                    Some(next) => next,
                    // Progress came during the frame: report it now.
                    None if progress.is_some() => rx.try_recv(),
                    // Sleeps until the import sends: its send wakes this task.
                    None => rx.recv().await.ok_or(TryRecvError::Disconnected),
                };
                loop {
                    match next {
                        Ok(Msg::Progress(p)) => progress = Some(p),
                        Ok(Msg::Playlist(result)) => {
                            #[cfg(feature = "test-support")]
                            if matches!(&result, Ok((_, imported)) if imported.fresh_playlist) {
                                crate::boundary_delay::wait(
                                    "import_publication",
                                    import_publication_phase(purpose),
                                    None,
                                )
                                .await;
                            }
                            completion.playlist_done();
                            if import_source.is_none()
                                && owner.imports.generation.with(Cell::get) == generation
                                && let Ok((_, imported)) = &result
                            {
                                import_source = Some(imported.source);
                                crate::library::track_added_import(
                                    &owner,
                                    imported.source,
                                    &completion,
                                );
                                // A new playlist may have a deleted one's id:
                                // it starts from the global settings.
                                if let Err(error) = crate::settings::forget_import_switches(
                                    &owner,
                                    Some(&[imported.source]),
                                    &[],
                                ) {
                                    log::warn!(
                                        "iptv data: an old playlist's settings stay: {error}"
                                    );
                                }
                            }
                            if import_source.is_some_and(|source| {
                                !crate::library::import_is_current(&owner, source, &completion)
                            }) {
                                // A guide action can revoke handoff while authentication
                                // is still running. Keep its successful playback metadata,
                                // then cancel the superseded post-playlist guide phase.
                                completion.cancel_guide();
                            }
                            if let Some(p) = progress.take() {
                                on_update(Update::Progress(p));
                            }
                            finished = true;
                            let result = match result {
                                Ok((counts, imported)) => {
                                    show(imported, None).await;
                                    Ok(counts)
                                }
                                Err(error) => Err(error),
                            };
                            completion.stored_catalog_generation.set(None);
                            failed = result.is_err();
                            on_update(Update::Done(result));
                        }
                        Ok(Msg::Guide(imported)) => {
                            let stored_catalog = matches!(&imported.playback, Streams::New(..));
                            if crate::library::import_is_current(
                                &owner,
                                imported.source,
                                &completion,
                            ) {
                                show(imported, None).await;
                            }
                            if stored_catalog {
                                // This cached catalog may have been discarded
                                // while hidden. A network refresh can still fail.
                                completion.stored_catalog_generation.set(None);
                            }
                        }
                        Ok(Msg::FirstScreen(imported, held, shown)) => {
                            show(imported, Some(held)).await;
                            // Only now may the opening read the whole window.
                            drop(shown);
                        }
                        Ok(Msg::NextCheck { source, at })
                            if (shows || combined_includes(&owner, source))
                                && crate::library::import_is_current(
                                    &owner,
                                    source,
                                    &completion,
                                ) =>
                        {
                            // Not when a newer generation began meanwhile
                            // (an Add, a switch): should that fail and leave
                            // this playlist on screen, this is what it is owed.
                            if !schedule_check(&owner, source, at, generation) {
                                owner.owe_guide_check(source, at);
                            }
                            answered = true;
                        }
                        Ok(Msg::NextCheck { at, .. }) => unscheduled = Some(at),
                        Ok(Msg::NoCheck { source }) => {
                            if crate::library::import_is_current(&owner, source, &completion) {
                                // Nothing is owed any more: the policy answered.
                                owner.take_owed_guide_check(source);
                                answered = true;
                            }
                        }
                        Ok(Msg::WorkerUnavailable) => {}
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            open = false;
                            break;
                        }
                    }
                    // What else came meanwhile, in one go (progress coalesces).
                    next = rx.try_recv();
                }
                if !open {
                    // The import ended: its last progress is drawn before
                    // the failure, whatever frame runs.
                    pace = Pace::default();
                }
                if let Some(p) = progress.filter(|_| !finished) {
                    if pace.paint(|| owner.delay(PROGRESS_FRAME)) {
                        on_update(Update::Progress(p));
                    } else {
                        // The frame that started with the last repaint runs on.
                        carried = Some(p);
                    }
                }
                if !open {
                    if !finished {
                        failed = true;
                        let kind = if cancel.is_canceled() {
                            FailureKind::Canceled
                        } else {
                            log::warn!("iptv data: import ended without a result");
                            FailureKind::Network
                        };
                        on_update(Update::Done(Err(ImportFailure::new(kind))));
                    }
                    break;
                }
                pending = pace.wait(&mut rx, &mut carried).await;
            }
            completion.finish();
            // This job canceled the source's timer when it started and did
            // not answer for it: it failed, a guide action revoked its handoff
            // (its NextCheck was dropped), or it could not read the store.
            // Newer work that replaced it answers instead.
            if let Some(source) = import_source
                && !answered
                && (shows || combined_includes(&owner, source))
                && !completion.superseded.get()
            {
                keep_guide_check(&owner, source, generation, unscheduled);
            }
            // A shown job starts a generation, which ends every timer. When it
            // fails before showing its source (a wizard's Add, a switch), the
            // playlist that stays on screen would have none.
            if failed
                && shows
                && let Some(still_shown) = owner.catalog.shown_source()
                && Some(still_shown) != import_source
            {
                keep_shown_check(&owner, still_shown, generation);
            }
            #[cfg(feature = "test-support")]
            crate::boundary_delay::wait_for_hold(
                "import_finished",
                import_publication_phase(purpose),
            )
            .await;
        }
    });
}

/// Paces an import's progress repaints: at most one per [`PROGRESS_FRAME`].
/// Progress comes as fast as a local file reads; a repaint starts a frame and
/// further progress waits it out. Every other message is handled at once and
/// leaves the frame running. The result (`Msg::Playlist`) or the import's end
/// also ends the frame: a throttle may delay intermediate updates, never the
/// last one, so no import needs the app clock to finish.
#[derive(Default)]
struct Pace {
    frame: Option<std::pin::Pin<Box<dyn Future<Output = ()>>>>,
}

impl Pace {
    /// Whether progress may be repainted now, starting a frame with `delay`
    /// if so; not while the last repaint's frame runs.
    fn paint<F: Future<Output = ()> + 'static>(&mut self, delay: impl FnOnce() -> F) -> bool {
        if self.frame.is_some() {
            return false;
        }
        self.frame = Some(Box::pin(delay()));
        true
    }

    /// While a frame runs: takes progress into `carried` until the frame
    /// ends (then `None`) or another message comes, which is returned for
    /// the next pass. No wait while no frame runs.
    async fn wait(
        &mut self,
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<Msg>,
        carried: &mut Option<ImportProgress>,
    ) -> Option<Result<Msg, TryRecvError>> {
        let frame = self.frame.as_mut()?;
        loop {
            let woke = std::future::poll_fn(|cx| {
                if let std::task::Poll::Ready(message) = rx.poll_recv(cx) {
                    return std::task::Poll::Ready(Some(message));
                }
                frame.as_mut().poll(cx).map(|()| None)
            })
            .await;
            match woke {
                Some(Some(Msg::Progress(p))) => *carried = Some(p),
                Some(Some(result @ Msg::Playlist(_))) => {
                    self.frame = None;
                    return Some(Ok(result));
                }
                // Handled at once; the frame runs on for the progress.
                Some(Some(message)) => return Some(Ok(message)),
                Some(None) => {
                    self.frame = None;
                    return Some(Err(TryRecvError::Disconnected));
                }
                None => {
                    self.frame = None;
                    return None;
                }
            }
        }
    }
}

#[cfg(feature = "test-support")]
fn import_publication_phase(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Add => "add",
        Purpose::Startup => "startup",
        Purpose::Switch => "switch",
        Purpose::Refresh => "refresh",
        Purpose::Background => "background",
        Purpose::Combined => "combined",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::add_playlist::ImportStage;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    fn progress(done: u64) -> Msg {
        Msg::Progress(ImportProgress {
            stage: ImportStage::Parsing,
            done,
            total: None,
        })
    }

    /// Nothing is left to read or to draw.
    fn message_was_last(
        rx: &tokio::sync::mpsc::UnboundedReceiver<Msg>,
        carried: &Option<ImportProgress>,
    ) -> bool {
        rx.is_empty() && carried.is_none()
    }

    /// The loop's protocol, as `start_import` runs it, over `Pace`: each
    /// message returned by `wait` is a pass, after which the progress
    /// carried so far is repainted if `paint` allows. The frame never ends,
    /// as an app clock that nobody moves.
    #[test]
    fn messages_mid_frame_never_repaint_progress_before_the_frame_ends() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let frames = Rc::new(RefCell::new(0));
        let started = frames.clone();
        let mut frame = move || {
            *started.borrow_mut() += 1;
            std::future::pending::<()>()
        };
        let mut pace = Pace::default();
        let mut paints = 0;
        assert!(
            pace.paint(&mut frame),
            "the first progress is drawn at once"
        );
        paints += 1;
        // First screen, guide, next-check: several non-progress messages
        // mid-frame, each with progress behind it.
        for i in 1..=3 {
            tx.send(Msg::WorkerUnavailable).unwrap();
            tx.send(progress(i)).unwrap();
            tx.send(Msg::NoCheck {
                source: iptv_library::SourceId(7),
            })
            .unwrap();
            tx.send(Msg::NextCheck {
                source: iptv_library::SourceId(7),
                at: 1_800_000_000,
            })
            .unwrap();
        }
        let mut carried = None;
        let mut handled = 0;
        let mut context = Context::from_waker(Waker::noop());
        loop {
            let waited = std::pin::pin!(pace.wait(&mut rx, &mut carried)).poll(&mut context);
            let message = match waited {
                Poll::Ready(Some(Ok(message))) => Some(message),
                Poll::Ready(Some(Err(error))) => panic!("the channel is open: {error:?}"),
                // No frame runs: the next pass reads the import itself.
                Poll::Ready(None) => match rx.try_recv() {
                    Ok(Msg::Progress(p)) => {
                        carried = Some(p);
                        None
                    }
                    Ok(message) => Some(message),
                    Err(_) => None,
                },
                // The frame runs and nothing came: the step is over.
                Poll::Pending => break,
            };
            if let Some(message) = message {
                assert!(!matches!(message, Msg::Progress(_)));
                handled += 1;
            }
            if carried.is_some() && pace.paint(&mut frame) {
                paints += 1;
                carried = None;
            } else if message_was_last(&rx, &carried) {
                break;
            }
        }
        assert_eq!(handled, 9, "every other message is handled at once");
        assert_eq!(
            (paints, *frames.borrow()),
            (1, 1),
            "progress is drawn at most once a frame"
        );
        assert!(matches!(&carried, Some(ImportProgress { done: 3, .. })));
        // The result ends the frame: its progress, then Done, at once.
        tx.send(Msg::Playlist(Err(ImportFailure::new(FailureKind::Network))))
            .unwrap();
        let waited = std::pin::pin!(pace.wait(&mut rx, &mut carried)).poll(&mut context);
        assert!(matches!(waited, Poll::Ready(Some(Ok(Msg::Playlist(_))))));
        assert!(pace.paint(&mut frame), "no frame runs after the result");
    }
}
