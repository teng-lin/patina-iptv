//! Live-tune root coordinator: pairs parental verification (`ParentalStore`),
//! atomic runtime admission + capacity reservation
//! (`Runtime::admit_and_reserve_viewing`), and playback start across surfaces.
//!
//! A denied, capacity-full, superseded, or late-returning tune never revokes
//! the previous channel's parental unlock or starts playback on another
//! surface.

use iptv_core::guide::Schedule;
use iptv_core::parental::Target;
use iptv_runtime::Runtime;
use iptv_runtime::model::SourceId;
use iptv_runtime::parental::{VerifiedGrant, ViewingAdmission};
use nsh_core::prelude::{Owner, Stored, provide_context, set_interval, stored, use_context};

use crate::Playback;
use crate::stores::window::WindowStores;

/// Per-window generation counter for live-tune requests.
///
/// Installed on each window's NSH [`Owner`] so superseding a tune on one
/// surface invalidates any in-flight parental prompt for that window without
/// affecting other windows.
#[derive(Clone, Copy)]
pub(crate) struct LiveTuneEpoch {
    owner: Owner,
    epoch: Stored<u64>,
}

impl LiveTuneEpoch {
    pub(crate) fn new() -> Self {
        Self {
            owner: Owner::current(),
            epoch: stored(0),
        }
    }

    pub(crate) fn provide(self) {
        provide_context(self);
    }

    pub(crate) fn of(owner: Owner) -> Option<Self> {
        owner.run(use_context::<Self>)
    }

    pub(crate) fn advance(self) -> u64 {
        if !self.owner.is_live() {
            return 0;
        }
        self.epoch
            .try_with(|epoch| {
                *epoch = epoch.wrapping_add(1).max(1);
                *epoch
            })
            .unwrap_or(0)
    }

    pub(crate) fn is_current(self, ticket: u64) -> bool {
        ticket != 0 && self.owner.is_live() && self.epoch.try_with(|epoch| *epoch) == Some(ticket)
    }
}

/// OK or a tap on the focused program: a live one plays (OK on the
/// channel already playing goes full screen). An available replay plays
/// from the archive. Other listings open their details.
pub(crate) fn watch_focused(ui: nsh_core::prelude::Owner) {
    let view = crate::guide::lists::view(ui);
    let focus = crate::root::guide::focus(ui);
    let (row, program, now) = (focus.channel, focus.program(&view), focus.now);
    let Some(channel) = view.channel(row) else {
        return;
    };
    let live = (crate::root::player::playback(ui) == Playback::Live)
        .then(|| crate::root::player::playing(ui))
        .flatten();
    let mut selection = crate::guide::ProgramSelection::for_program(
        &program,
        now,
        view.catchup_days(row),
        channel,
        live,
    );
    // A player window plays live only: a past program shows its details.
    if crate::root::player::surface(ui) != 0 && selection == crate::guide::ProgramSelection::Replay
    {
        selection = crate::guide::ProgramSelection::Unavailable;
    }
    match selection {
        crate::guide::ProgramSelection::AlreadyLive
            if crate::playback::external_player::maybe_open(ui, channel, None) => {}
        crate::guide::ProgramSelection::AlreadyLive => {
            crate::root::chrome::apply(
                ui,
                crate::root::chrome::ChromeCommand::ApplyMode(
                    crate::kit::mode::Action::EnterFullscreen,
                ),
            );
            crate::root::panels::show_playing(ui);
        }
        crate::guide::ProgramSelection::Live => crate::playback::browse_playback::select(ui),
        crate::guide::ProgramSelection::Replay => {
            let list = {
                let list = crate::root::guide::list_rc_untracked(ui);
                iptv_presentation::lists::ListId::of(
                    list.entry(),
                    &*crate::wiring::runtime_owner::schedule(),
                )
            };
            crate::playback::archive_playback::select(ui, list, channel, program, false);
        }
        crate::guide::ProgramSelection::Upcoming | crate::guide::ProgramSelection::Unavailable => {
            let origin = iptv_presentation::menu::Origin {
                channel,
                program_start: program.start,
            };
            if selection == crate::guide::ProgramSelection::Upcoming {
                crate::root::recordings::remember(ui, origin);
            }
            crate::root::menu::open_description(ui, origin);
        }
    }
}

/// Starts `channel` live or from the archive, coordinating cast guards,
/// external-player cancellation, parental + capacity admission, and handover.
pub(crate) fn tune(ui: nsh_core::prelude::Owner, channel: usize, playback: Playback) {
    tune_with_grant(ui, channel, playback, None);
}

/// Starts `channel` with an optional pre-verified parental grant.
pub(crate) fn tune_with_grant(
    ui: nsh_core::prelude::Owner,
    channel: usize,
    playback: Playback,
    grant: Option<VerifiedGrant>,
) {
    if nsh_core::prelude::untracked(|| crate::root::cast::is_busy(ui)) {
        crate::kit::toast::notify(crate::kit::i18n::tr(
            "Wait for the current cast request to finish.",
        ));
        return;
    }
    if playback != Playback::Live && crate::root::cast::local_blocked(ui) {
        return;
    }
    crate::playback::external_player::cancel_pending(ui);
    if !crate::playback::player::allow_guide_channel(channel) {
        return;
    }
    if !admit_and_reserve_for_play(
        ui,
        crate::root::player::surface(ui),
        channel,
        playback,
        grant,
    ) {
        return;
    }
    if crate::root::player::surface(ui) == 0
        && playback == Playback::Live
        && crate::root::cast::change(ui, channel)
    {
        return;
    }
    if crate::root::player::surface(ui) != 0 {
        crate::playback::player::start_secondary_admitted(ui, channel);
        return;
    }
    crate::root::guide::command(ui, crate::root::guide::GuideCommand::ResetBrowsePlayback);
    crate::playback::player::start_main_admitted(ui, channel, playback);
}

/// Closes multiview and stops the local player for cast handoff.
pub(crate) fn cast_stop_local(ui: nsh_core::prelude::Owner, target: &Target) {
    crate::playback::multiview::close(ui);
    crate::playback::player::stop_for_handoff(ui, target);
}

/// Records that remote cast playback is now active on `key` / `channel`.
pub(crate) fn cast_remote_active(
    ui: nsh_core::prelude::Owner,
    key: String,
    channel: Option<usize>,
    paused: bool,
) {
    crate::root::player::command(
        ui,
        crate::root::player::PlayerCommand::SetCastRemoteActive {
            key,
            channel,
            paused,
        },
    );
}

/// Applies a pause-state change during cast or local playback handoff.
pub(crate) fn cast_set_paused(ui: nsh_core::prelude::Owner, paused: bool, local_player: bool) {
    if local_player {
        crate::playback::player::set_paused(ui, paused);
    } else {
        crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPaused(paused));
    }
}

/// Ends remote cast playback on surface 0 and optionally returns to local live playback.
pub(crate) fn cast_end(
    ui: nsh_core::prelude::Owner,
    return_channel: Option<usize>,
    restore_paused: Option<bool>,
) {
    if let Some(old_paused) = restore_paused {
        crate::root::player::command(
            ui,
            crate::root::player::PlayerCommand::SetPaused(old_paused),
        );
    }
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPlaying(None));
    if let Some(channel) = return_channel {
        #[cfg(feature = "test-support")]
        let _prep_hint = iptv_runtime::Runtime::source_preparation_hint(0, "cast_return");
        tune(ui, channel, Playback::Live);
        if let Some(old_paused) = restore_paused
            && crate::root::player::playing_untracked(ui) == Some(channel)
        {
            crate::root::player::command(
                ui,
                crate::root::player::PlayerCommand::SetPaused(old_paused),
            );
        }
    }
}

/// Plays a recent channel live, full screen, focusing it in the guide and showing its banner.
pub(crate) fn play_recent(ui: nsh_core::prelude::Owner, channel: usize) {
    crate::guide::lists::show_channel(ui, channel);
    if !crate::root::player::facts(ui).is_some_and(|f| f.is_playing_live_untracked(channel)) {
        tune(ui, channel, Playback::Live);
    }
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::EnterFullscreen),
    );
    crate::root::panels::command(ui, crate::root::panels::PanelCommand::HideAndShowBanner);
}

/// Resolves the parental target for a live channel index in the active guide.
pub(crate) fn live_target(owner: Owner, channel: usize) -> Option<Target> {
    let key = crate::wiring::runtime_owner::schedule().channel_key(channel)?;
    if crate::wiring::data::combined::active(&crate::wiring::runtime_owner::runtime()) {
        let (source, id) =
            crate::wiring::data::combined::owner(&crate::wiring::runtime_owner::runtime(), &key)?;
        Some(Target::live(source.0, id))
    } else {
        Some(Target::live(
            crate::root::shared::library_shown_untracked(owner)?.0,
            key,
        ))
    }
}

/// Resolves the `(SourceId, channel_key)` used for viewing capacity reservation.
pub(crate) fn reservation_source(channel: usize) -> Option<(SourceId, String)> {
    crate::wiring::runtime_owner::schedule()
        .channel_key(channel)
        .and_then(|key| {
            crate::wiring::data::combined::owner(&crate::wiring::runtime_owner::runtime(), &key)
        })
}

/// Runs `start` once live `channel` may play: at once, or after its PIN
/// (never when the PIN is canceled). `start` still plays through
/// [`admit_and_reserve_for_play`], which then admits it.
pub(crate) fn admitted(
    ui: nsh_core::prelude::Owner,
    channel: usize,
    start: impl FnOnce() + 'static,
) {
    let Some(parental) = WindowStores::of(ui).parental else {
        start();
        return;
    };
    match live_target(ui, channel) {
        Some(target) if !crate::wiring::runtime_owner::runtime().parental_allowed(&target) => {
            let tune_epoch = LiveTuneEpoch::of(ui);
            let ticket = tune_epoch.map(LiveTuneEpoch::advance).unwrap_or(0);
            let still_current = move || tune_epoch.is_none_or(|epoch| epoch.is_current(ticket));
            parental.request_if(target, still_current, start);
        }
        _ => start(),
    }
}

/// Single synchronous admission-and-reservation gate for `Ui::play` and
/// `player::start_surface`.
///
/// Returns `true` only when parental admission and viewing capacity reservation
/// both succeed on `surface` (atomically consuming `grant` and leaving the
/// previous channel on surface 0 if different). On
/// [`ViewingAdmission::ParentalRequired`], opens the window's parental prompt
/// in grant-handoff mode and retries with the resulting [`VerifiedGrant`] if
/// the tune is still current.
pub(crate) fn admit_and_reserve_for_play(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    channel: usize,
    playback: Playback,
    grant: Option<VerifiedGrant>,
) -> bool {
    let tune_epoch = LiveTuneEpoch::of(ui);
    let ticket = tune_epoch.map(LiveTuneEpoch::advance).unwrap_or(0);
    let owner = crate::wiring::runtime_owner::runtime();
    let target = live_target(ui, channel);

    // Secondary player windows check their stream budget before consuming any
    // VerifiedGrant so a capacity-full secondary window never unlocks content.
    if surface != 0
        && crate::root::player::surface(ui) == surface
        && !crate::playback::player_windows::stream_fits(ui, channel)
    {
        crate::kit::toast::notify_on(
            surface,
            crate::kit::i18n::tr(
                "No provider connection available; stop another stream or check Streams at once",
            ),
        );
        return false;
    }

    let casting_live = surface == 0 && playback == Playback::Live && owner.cast_target().is_some();
    let leaving = if surface == 0 {
        crate::root::player::playing_untracked(ui)
            .filter(|old| *old != channel)
            .and_then(|old| live_target(ui, old))
    } else {
        None
    };
    let source = if !casting_live {
        reservation_source(channel)
    } else {
        None
    };

    match owner.admit_and_reserve_viewing(
        surface,
        source.as_ref().map(|(s, k)| (*s, k.as_str())),
        matches!(playback, Playback::Live),
        target.as_ref(),
        leaving.as_ref(),
        grant,
    ) {
        ViewingAdmission::Admitted => true,
        ViewingAdmission::CapacityFull => {
            crate::kit::toast::notify(crate::kit::i18n::tr(
                "No provider connection available while recording; stop a recording or check Streams at once",
            ));
            false
        }
        ViewingAdmission::ParentalRequired(required) => {
            prompt_for_tune(ui, surface, required, channel, playback, tune_epoch, ticket);
            false
        }
    }
}

fn prompt_for_tune(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    target: Target,
    channel: usize,
    playback: Playback,
    tune_epoch: Option<LiveTuneEpoch>,
    ticket: u64,
) {
    let Some(parental) = WindowStores::of(ui).parental else {
        return;
    };
    let still_current = move || tune_epoch.is_none_or(|epoch| epoch.is_current(ticket));
    match playback {
        Playback::CatchUp { start, offset } => {
            let schedule = crate::wiring::runtime_owner::schedule();
            if let Some(pending) =
                crate::playback::player::PendingArchive::capture(&*schedule, channel, start, offset)
            {
                parental.request_grant_if(target, still_current, move |grant| {
                    if let Some((channel, playback)) =
                        pending.remap(&*crate::wiring::runtime_owner::schedule())
                    {
                        tune_with_grant(ui, channel, playback, grant);
                    } else {
                        crate::kit::toast::notify(crate::kit::i18n::tr(
                            "Guide time changed. Choose the program again.",
                        ));
                    }
                });
            }
        }
        Playback::Live => {
            // Capture channel identity so a guide refresh during PIN entry
            // never tunes a different channel that moved into the old row index.
            let channel_key = crate::wiring::runtime_owner::schedule().channel_key(channel);
            parental.request_grant_if(target, still_current, move |grant| {
                let resolved = match &channel_key {
                    Some(key) => crate::wiring::runtime_owner::schedule().find_channel(key),
                    None => Some(channel),
                };
                let Some(channel) = resolved else {
                    return;
                };
                if surface == crate::root::player::surface(ui) {
                    tune_with_grant(ui, channel, playback, grant);
                } else {
                    crate::playback::player::start_surface_with_grant(ui, surface, channel, grant);
                }
            });
        }
    }
}

/// Enforces parental blocks across external playback, VOD, recordings, and all
/// live surfaces.
pub(crate) fn enforce(ui: nsh_core::prelude::Owner) {
    crate::playback::external_player::enforce(ui);
    let owner = crate::wiring::runtime_owner::runtime();
    if let Some(vod) = WindowStores::of(ui).vod {
        vod.enforce_parental(|key| owner.parental_allowed(&Runtime::vod_target(key)));
    }

    let Some(player) = crate::root::player::try_player(ui) else {
        return;
    };
    if let Some((playing, _)) = player.vod.get_untracked()
        && (!owner.parental_allowed(&Runtime::vod_target(&playing.key))
            || playing
                .parent
                .as_ref()
                .is_some_and(|parent| !owner.parental_allowed(&Runtime::vod_target(parent))))
    {
        crate::playback::player::stop(ui);
    }
    if let Some((job, _)) = player.recorded.get_untracked() {
        let target = Target::live(job.request.source, job.request.channel.as_str());
        if !owner.parental_allowed(&target) {
            crate::playback::player::stop(ui);
        }
    }
    for surface in 0..crate::playback::player::SURFACES {
        if let Some((channel, _)) = crate::playback::player::target(ui, surface)
            && let Some(target) = live_target(ui, channel)
            && !owner.parental_allowed(&target)
        {
            crate::playback::player::stop_surface(ui, surface);
        }
    }
}

/// Reserves viewing capacity for `surface` on `channel`'s owning playlist.
pub(crate) fn try_reserve_viewing(surface: usize, channel: usize, live: bool) -> bool {
    let source = crate::wiring::runtime_owner::schedule()
        .channel_key(channel)
        .and_then(|key| {
            crate::wiring::data::combined::owner(&crate::wiring::runtime_owner::runtime(), &key)
        });
    source.is_none_or(|(source, channel)| {
        if live {
            crate::wiring::runtime_owner::runtime().reserve_live_viewing(surface, source, &channel)
        } else {
            crate::wiring::runtime_owner::runtime().reserve_viewing(surface, source)
        }
    })
}

pub(crate) fn bind(ui: nsh_core::prelude::Owner) {
    let _task = set_interval(std::time::Duration::from_secs(1), move || enforce(ui));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::parental::{ParentalHooks, ParentalPort, ParentalStore};
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
    use iptv_core::parental::Pin;
    use iptv_runtime::parental::{CommittedCredential, Error};
    use nsh_core::element::create_root;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    #[derive(Default)]
    struct TestQueue(RefCell<Vec<BoxFuture<()>>>);
    impl TestQueue {
        fn pump(&self) {
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            loop {
                let pending: Vec<_> = self.0.borrow_mut().drain(..).collect();
                if pending.is_empty() {
                    break;
                }
                let mut progressed = false;
                let mut remaining = Vec::new();
                for mut fut in pending {
                    match fut.as_mut().poll(&mut cx) {
                        Poll::Ready(()) => progressed = true,
                        Poll::Pending => remaining.push(fut),
                    }
                }
                self.0.borrow_mut().extend(remaining);
                if !progressed {
                    break;
                }
            }
        }
    }

    #[derive(Clone)]
    struct QueuePort(Rc<TestQueue>);
    impl TaskPort for QueuePort {
        fn spawn(&self, task: BoxFuture<()>) {
            self.0.0.borrow_mut().push(task);
        }
    }

    #[derive(Clone, Default)]
    struct NoopNotice;
    impl NoticePort for NoopNotice {
        fn notify(&self, _notice: StoreNotice) {}
    }

    #[derive(Clone, Default)]
    struct NoopKeyboard;
    impl KeyboardPort for NoopKeyboard {
        fn dismiss_keyboard(&self) {}
    }

    struct StubParental {
        locked: bool,
    }
    impl ParentalPort for StubParental {
        fn has_pin(&self) -> bool {
            true
        }
        fn blocked_targets(&self) -> Vec<Target> {
            Vec::new()
        }
        fn target_name(&self, _target: &Target) -> Option<String> {
            None
        }
        fn lock(&self) {}
        fn lock_settings(&self) {}
        fn grant(&self, _grant: VerifiedGrant) -> Result<(), Error> {
            Ok(())
        }
        fn enable_protection(&self, _target: &Target) -> Result<(), ()> {
            Ok(())
        }
        fn refresh(&self) -> BoxFuture<Result<(), Error>> {
            Box::pin(async { Ok(()) })
        }
        fn check(&self, _target: Target) -> BoxFuture<Result<(), Error>> {
            let locked = self.locked;
            Box::pin(async move { if locked { Err(Error::Locked) } else { Ok(()) } })
        }
        fn verify_pin(
            &self,
            _target: Target,
            _pin: Pin,
        ) -> BoxFuture<Result<VerifiedGrant, Error>> {
            Box::pin(async { Err(Error::Locked) })
        }
        fn commit_change_pin(
            &self,
            _old: Option<Pin>,
            _new: Pin,
        ) -> BoxFuture<Result<CommittedCredential, Error>> {
            Box::pin(async { Err(Error::Locked) })
        }
        fn commit_recover_pin(
            &self,
            _code: zeroize::Zeroizing<String>,
            _new: Pin,
        ) -> BoxFuture<Result<CommittedCredential, Error>> {
            Box::pin(async { Err(Error::Locked) })
        }
        fn set_blocked(&self, _target: Target, _blocked: bool) -> BoxFuture<Result<(), Error>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[test]
    fn live_tune_epoch_isolates_surfaces_and_retires_replaced_and_disposed_tunes() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let queue = Rc::new(TestQueue::default());

        let (main_owner, (main_epoch, main_store)) = create_root(|| {
            let epoch = LiveTuneEpoch::new();
            epoch.provide();
            let store = ParentalStore::new(
                StubParental { locked: true },
                QueuePort(Rc::clone(&queue)),
                NoopNotice,
                NoopKeyboard,
                ParentalHooks::default(),
            );
            (epoch, store)
        });

        // Surface 0 starts tune A (blocked -> opens prompt).
        let ticket_a = main_epoch.advance();
        let started_a = Rc::new(Cell::new(false));
        main_store.request_grant_if(
            Target::live(1, "chan-a"),
            move || main_epoch.is_current(ticket_a),
            {
                let started_a = Rc::clone(&started_a);
                move |_| started_a.set(true)
            },
        );
        queue.pump();
        assert!(main_store.is_open());

        // Surface 0 replaces tune A with tune B: ticket_a is immediately stale.
        let ticket_b = main_epoch.advance();
        assert!(!main_epoch.is_current(ticket_a));
        assert!(main_epoch.is_current(ticket_b));

        // Surface 1 (secondary window) uses `locked: false` so the callback WOULD
        // fire if disposal or epoch retirement were broken (non-tautological).
        let (child_owner, (child_epoch, child_store)) = create_root(|| {
            let epoch = LiveTuneEpoch::new();
            epoch.provide();
            let store = ParentalStore::new(
                StubParental { locked: false },
                QueuePort(Rc::clone(&queue)),
                NoopNotice,
                NoopKeyboard,
                ParentalHooks::default(),
            );
            (epoch, store)
        });
        let child_ticket = child_epoch.advance();
        let child_started = Rc::new(Cell::new(false));
        child_store.request_grant_if(
            Target::live(1, "chan-child"),
            move || child_epoch.is_current(child_ticket),
            {
                let child_started = Rc::clone(&child_started);
                move |_| child_started.set(true)
            },
        );

        // Advancing surface 1's epoch must not affect surface 0's current ticket.
        assert!(main_epoch.is_current(ticket_b));
        assert!(child_epoch.is_current(child_ticket));

        // Disposing surface 1 before its async check completes retires the late event
        // without touching surface 0.
        child_owner.dispose();
        queue.pump();
        assert!(!child_epoch.is_current(child_ticket));
        assert!(
            !child_started.get(),
            "disposed window must drop even an unlocked check reply"
        );
        assert!(main_epoch.is_current(ticket_b));

        // Denied / cancelled tune on surface 0 never fires started_a.
        main_store.close();
        assert!(!started_a.get());

        // An unlocked request whose ticket is superseded before pump must not fire.
        let (sub_owner, (sub_epoch, sub_store)) = create_root(|| {
            let epoch = LiveTuneEpoch::new();
            epoch.provide();
            let store = ParentalStore::new(
                StubParental { locked: false },
                QueuePort(Rc::clone(&queue)),
                NoopNotice,
                NoopKeyboard,
                ParentalHooks::default(),
            );
            (epoch, store)
        });
        let t1 = sub_epoch.advance();
        let fired_t1 = Rc::new(Cell::new(false));
        sub_store.request_grant_if(
            Target::live(1, "chan-old"),
            move || sub_epoch.is_current(t1),
            {
                let fired_t1 = Rc::clone(&fired_t1);
                move |_| fired_t1.set(true)
            },
        );
        let t2 = sub_epoch.advance();
        let fired_t2 = Rc::new(Cell::new(false));
        sub_store.request_grant_if(
            Target::live(1, "chan-new"),
            move || sub_epoch.is_current(t2),
            {
                let fired_t2 = Rc::clone(&fired_t2);
                move |_| fired_t2.set(true)
            },
        );
        queue.pump();
        assert!(!fired_t1.get(), "superseded tune must not fire");
        assert!(fired_t2.get(), "replacing tune must proceed");

        sub_owner.dispose();
        main_owner.dispose();
    }
}
