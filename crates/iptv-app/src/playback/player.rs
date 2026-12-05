//! The playback driver: resolves the playing channel to a stream (off the
//! UI thread when the provider needs a round trip), feeds it to its player
//! surface (`video.rs`), and runs the core's health machine per surface:
//! retry with backoff for live streams, stall detection, the error and
//! waiting overlays (`player_panels::status`, `multiview_view`). Also
//! previous channel, back to live, and the last channel on startup.
//!
//! Surface 0 is the persistent player of the guide's preview and full
//! screen; it plays [`Ui::playing`] as [`Ui::playback`] says. Multiview
//! (`multiview.rs`) adds surfaces 1 to [`SURFACES`] − 1, each playing its
//! [`Stream::channel`] live; every surface has its own [`Stream`]: stream,
//! retries, position, size and tracks.
//!
//! The last channel starts at a cold start as soon as the store is open,
//! before the guide is read (`resume.rs`); else (a Stalker channel) after
//! the startup refresh of a stored source shows the guide (never under the
//! first-run wizard). Each playlist has its own: a
//! one-line file, `last_channel-<source id>` in [`crate::wiring::data::data_dir`],
//! holding the channel's content key (never a list index); builds before
//! that kept one `last_channel` file, still read when a playlist has none.
//! It moves to the store's history once the store keeps one for playback.

use crate::kit::i18n::key;

use std::rc::Rc;
use std::time::Duration;

use iptv_core::playback::{ErrorKind, PlaySource};
use iptv_core::tracks::Tracks;
use iptv_guide::EpgSchedule;
use iptv_guide::playback::{Clock, Resolution, Unavailable};
use iptv_presentation::playback::ChannelHistory;
use iptv_presentation::playback_health::Health;
use iptv_presentation::playback_health::Retry;
use iptv_presentation::player_info::StreamFormat as Format;
use iptv_presentation::tracks::Choice;
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;

use crate::playback::seek;
use crate::root::live_tune::{admit_and_reserve_for_play, admitted as live_admitted, live_target};
use crate::wiring::runtime_owner::runtime;
use crate::{Playback, ViewMode};
use iptv_core::guide::Schedule;
use iptv_runtime::Runtime;
use iptv_runtime::model::{ImportErrorKind, ResolveFailure, StreamPurpose};

mod recover;
pub(crate) mod resume;
pub(crate) mod watch_time;

use recover::{fail, watch_stall};
pub use recover::{failed, on_error, on_state, retry, retry_surface, surface_failed};

/// Starts `channel` live or from the archive.
pub fn play(owner: Owner, channel: usize, playback: Playback) {
    crate::root::live_tune::tune(owner, channel, playback);
}

/// Starts an already-admitted channel on a secondary player window's surface.
pub(crate) fn start_secondary_admitted(owner: Owner, channel: usize) {
    crate::root::player::command(
        owner,
        crate::root::player::PlayerCommand::SetPendingZap(None),
    );
    if start_surface_admitted(owner, crate::root::player::surface(owner), channel) {
        // Accepted: the viewer's playback now (`interruption.rs`).
        crate::root::player::command(
            owner,
            crate::root::player::PlayerCommand::StartSecondaryAdmitted,
        );
    }
}

/// Starts an already-admitted channel on the main player surface.
pub(crate) fn start_main_admitted(owner: Owner, channel: usize, playback: Playback) {
    // Accepted: the viewer's playback now (`interruption.rs`).
    seek::cancel(owner);
    crate::playback::on_demand::flush(owner, false);
    crate::root::player::command(
        owner,
        crate::root::player::PlayerCommand::StartMainAdmitted { channel, playback },
    );
    runtime().close_recording_playback();
    start(&owner, channel);
}

/// Player surfaces: the full-screen one and multiview's others.
pub const SURFACES: usize = iptv_core::multiview::MAX_SURFACES;

/// One player surface's playback (signals are `Copy`).
#[derive(Clone, Copy)]
pub struct Stream {
    pub health: Signal<Health>,
    /// What the player has open (`None` until resolved).
    pub source: Signal<Option<PlaySource>>,
    /// Bumped on every open, so a retry reopens even the same URL.
    pub token: Signal<u64>,
    publication: Signal<iptv_core::playback::Publication>,
    /// The open stream is live (not catch-up): the player bridges
    /// connections the server closes.
    pub live: Signal<bool>,
    /// The open is a retry of a stream that played: the player keeps its
    /// last frame instead of going black.
    pub reconnect: Signal<bool>,
    /// On hosts with video under the page, the `firstRender` token still
    /// showing a picture (`video::backdrop_clear`). Picture loss or error
    /// clears it.
    pub rendered: Signal<Option<u64>>,
    /// The last token whose `firstRender` was logged: one line per open,
    /// however often the player reports its first frame again.
    pub(crate) render_logged: Signal<u64>,
    /// The playing channel's key (live or catch-up): finds it again in a
    /// new schedule.
    pub key: Signal<Option<String>>,
    /// What surfaces other than 0 play (catalog), always live; surface 0
    /// plays [`Ui::playing`].
    pub channel: Signal<Option<usize>>,
    /// The video's size, as the player reported it.
    pub size: Signal<Option<(u32, u32)>>,
    /// Where the open stream is (ms from where it was opened), as the
    /// player last reported.
    pub position_ms: Signal<u64>,
    pub timeline: Signal<iptv_presentation::on_demand::Timeline>,
    pub seek: Signal<Option<iptv_player_mpv::SeekProps>>,
    pub resume_ms: Signal<Option<u64>>,
    pub finished: Signal<bool>,
    /// A retry that came due while the app was away ([`recover::resume`]).
    parked: Signal<Option<Retry>>,
    /// What the open stream offers and what the viewer chose (`media.rs`).
    pub tracks: Signal<Tracks>,
    pub choice: Signal<Choice>,
    /// Frame rate and audio channels; the size is [`Stream::size`].
    pub format: Signal<Format>,
    /// The host's latest `pacing` report for the open stream (`pacing.rs`).
    pub pacing: Signal<Option<iptv_player_mpv::Pacing>>,
    /// Its `pacing` reports summed per stream session, for the log.
    pub(crate) pacing_log: Stored<crate::playback::pacing::Log>,
}

impl Stream {
    pub(crate) fn native_published(self) -> bool {
        self.publication.with(|publication| {
            publication.accepts(self.health.with(|health| health.session()), None)
        })
    }
    pub(crate) fn accepts_native(self, token: Option<u64>) -> bool {
        untracked(|| {
            let Some(publication) = self.publication.try_get() else {
                return false;
            };
            let Some(health) = self.health.try_get() else {
                return false;
            };
            publication.accepts(health.session(), token)
        })
    }
    fn new() -> Self {
        Stream {
            health: signal(Health::default()),
            source: signal(None),
            token: signal(0),
            publication: signal(Default::default()),
            live: signal(true),
            reconnect: signal(false),
            rendered: signal(None),
            render_logged: signal(0),
            key: signal(None),
            channel: signal(None),
            size: signal(None),
            position_ms: signal(0),
            timeline: signal(Default::default()),
            seek: signal(None),
            resume_ms: signal(None),
            finished: signal(false),
            parked: signal(None),
            tracks: signal(Tracks::default()),
            choice: signal(Choice::default()),
            format: signal(Format::default()),
            pacing: signal(None),
            pacing_log: stored(Default::default()),
        }
    }
}

/// Playback state beside [`Ui`]'s `playing`/`playback` (signals are `Copy`).
#[derive(Clone, Copy)]
pub struct Player {
    pub vod: Signal<Option<(iptv_core::vod::Playing, PlaySource)>>,
    pub recorded: Signal<Option<(iptv_core::recording::Job, PlaySource)>>,
    /// By surface; 0 is the full-screen player.
    pub streams: [Stream; SURFACES],
    pub history: Signal<ChannelHistory>,
    watching: Stored<Option<watch_time::Session>>,
    /// The last channel still starts on its own until something plays.
    resume: Signal<bool>,
    /// What surface 0 plays before the guide arrived (`resume.rs`).
    early: Signal<Option<resume::Early>>,
    /// The app's owner: retry and stall timers outlive the effect or
    /// handler that armed them.
    owner: Owner,
}

impl Player {
    pub fn new() -> Self {
        let streams: [Stream; SURFACES] = std::array::from_fn(|_| Stream::new());
        Self {
            recorded: signal(None),
            vod: signal(None),
            streams,
            history: signal(ChannelHistory::default()),
            watching: stored(None),
            resume: signal(true),
            early: signal(None),
            owner: Owner::current(),
        }
    }

    /// A fresh window presentation controlling an existing persistent surface.
    /// Only native streams and their task owner cross the window boundary;
    /// on-demand targets, history and startup-resume state remain independent.
    pub(crate) fn for_window(self, surface: usize) -> Self {
        let mut streams = self.streams;
        streams[0] = self.stream(surface);
        Self {
            vod: signal(None),
            recorded: signal(None),
            streams,
            history: signal(ChannelHistory::default()),
            watching: stored(None),
            resume: signal(false),
            early: signal(None),
            owner: self.owner,
        }
    }

    /// The full-screen player's (surface 0).
    pub fn main(&self) -> Stream {
        self.streams[0]
    }

    pub fn stream(&self, surface: usize) -> Stream {
        self.streams[surface.min(SURFACES - 1)]
    }
}

/// What `surface` plays: surface 0 the playing channel as `playback`
/// says, the others their channel live.
pub fn target(owner: Owner, surface: usize) -> Option<(usize, Playback)> {
    if surface == 0 {
        Some((
            crate::root::player::playing_untracked(owner)?,
            crate::root::player::playback_untracked(owner),
        ))
    } else {
        let channel = crate::root::player::player(owner)
            .stream(surface)
            .channel
            .get_untracked()?;
        Some((channel, Playback::Live))
    }
}

/// `f` after `delay`, under the app's owner.
fn later(owner: Owner, delay: Duration, f: impl FnOnce() + 'static) {
    let Some(player) = crate::root::player::try_player(owner) else {
        return;
    };
    player.owner.run(|| {
        let _task = set_timeout(delay, move || {
            if crate::root::player::try_player(owner).is_some() {
                f();
            }
        });
    });
}

/// The viewer's clock, with the local UTC offset at `at` (the program's
/// start for catch-up: date placeholders describe that instant).
fn clock(at: Option<i64>) -> Clock {
    let now = crate::kit::clock::wall_unix();
    iptv_runtime::time::playback_clock(now, at)
}

/// Identity and UTC survive a catalog reorder or a different guide epoch.
pub(crate) struct PendingArchive {
    key: String,
    at: i64,
    offset: i32,
    authority: Option<iptv_guide::playback::ResolutionAuthority>,
    guide_offset: i32,
}
impl PendingArchive {
    pub(crate) fn capture(
        schedule: &dyn Schedule,
        channel: usize,
        start: i32,
        offset: i32,
    ) -> Option<Self> {
        Some(Self {
            key: schedule.channel_key(channel)?,
            at: iptv_core::guide::unix_of(schedule, start),
            offset,
            authority: resolution_authority(schedule, channel),
            guide_offset: guide_offset(schedule, channel),
        })
    }
    pub(crate) fn remap(&self, schedule: &dyn Schedule) -> Option<(usize, Playback)> {
        let channel = schedule.find_channel(&self.key)?;
        if guide_offset(schedule, channel) != self.guide_offset {
            return None;
        }
        let authority = resolution_authority(schedule, channel);
        match (&self.authority, &authority) {
            (Some(before), Some(after))
                if before.source() == after.source()
                    && before.incarnation() == after.incarnation()
                    && before.config() == after.config() => {}
            (None, None) => {}
            _ => return None,
        }
        let seconds = self.at.checked_sub(schedule.epoch_unix())?;
        if seconds.rem_euclid(60) != 0 {
            return None;
        }
        let start = i32::try_from(seconds.div_euclid(60)).ok()?;
        Some((
            channel,
            Playback::CatchUp {
                start,
                offset: self.offset,
            },
        ))
    }
}

pub(crate) fn guide_offset(schedule: &dyn Schedule, channel: usize) -> i32 {
    iptv_guide::combined::epg_channel(schedule, channel)
        .map_or(0, |(epg, channel)| epg.epg_offset_minutes(channel))
}

/// Old archive start positions cannot address a different listing after a
/// clock correction, including on seek and health retries.
pub(crate) fn stop_archive_after_clock_edit(
    ui: nsh_core::prelude::Owner,
    before: &dyn Schedule,
    after: &dyn Schedule,
) {
    if !matches!(
        crate::root::player::playback_untracked(ui),
        Playback::CatchUp { .. }
    ) {
        return;
    }
    let Some(key) = crate::root::player::player(ui).main().key.get_untracked() else {
        return;
    };
    if let (Some(old), Some(new)) = (before.find_channel(&key), after.find_channel(&key))
        && guide_offset(before, old) != guide_offset(after, new)
    {
        crate::playback::player_keys::stopped(ui);
    }
}

fn real_schedule(s: &Rc<dyn Schedule>) -> Option<&EpgSchedule> {
    s.as_any()?.downcast_ref::<EpgSchedule>()
}

/// Called by [`Ui::play`] after it set `channel` playing and the playback:
/// opens the stream with a fresh health session.
pub fn start(ui: &nsh_core::prelude::Owner, channel: usize) {
    let ui = *ui;
    let live = crate::root::player::playback_untracked(ui) == Playback::Live;
    let now = crate::root::shared::now_ms(ui);
    let mut session = 0;
    let main = crate::root::player::player(ui).main();
    main.health.update(|h| session = h.start(live, now));
    crate::root::player::player(ui).resume.set(false);
    let key = crate::wiring::runtime_owner::schedule().channel_key(channel);
    main.key.set(key.clone());
    if live && let Some(key) = key {
        let changed = crate::root::player::player(ui)
            .history
            .with_untracked(|h| h.current() != Some(&key));
        crate::root::player::player(ui)
            .history
            .update(|h| h.played(&key));
        if changed {
            if crate::wiring::data::combined::active(&crate::wiring::runtime_owner::runtime()) {
                if let Some((source, local)) = crate::wiring::data::combined::owner(
                    &crate::wiring::runtime_owner::runtime(),
                    &key,
                ) {
                    save_last_channel(Some(source), &local);
                }
                crate::wiring::runtime_owner::runtime().save_combined_channel(&key);
            } else {
                save_last_channel(crate::root::shared::library_shown_untracked(ui), &key);
            }
            crate::guide::favorites::played(&key);
            crate::root::shared::apply(ui, crate::root::shared::SharedCommand::BumpListVersion);
        }
    }
    open(ui, 0, session);
}

/// An explicit Play or Pause is idempotent on every host. The play bar uses
/// toggle_pause; dedicated media keys use this same local/remote dispatch.
pub(crate) fn set_paused(ui: nsh_core::prelude::Owner, paused: bool) {
    crate::playback::interruption::viewer_acted(ui);
    if crate::root::cast::hold_paused(ui, paused) {
        return;
    }
    if untracked(|| crate::root::cast::is_remote(ui)) {
        crate::root::cast::set_paused(ui, paused);
    } else if !paused
        && crate::playback::on_demand::active(ui)
        && crate::root::player::player(ui)
            .main()
            .finished
            .get_untracked()
        && crate::root::player::player(ui).main().accepts_native(None)
    {
        crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPaused(false));
        retry_surface(ui, 0);
    } else if crate::root::player::paused_untracked(ui) != paused {
        crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPaused(paused));
        crate::playback::on_demand::flush(ui, false);
    }
}

pub fn toggle_pause(ui: nsh_core::prelude::Owner) {
    let replay = !untracked(|| crate::root::cast::is_remote(ui))
        && crate::playback::on_demand::active(ui)
        && crate::root::player::player(ui)
            .main()
            .finished
            .get_untracked()
        && crate::root::player::player(ui).main().accepts_native(None);
    set_paused(ui, !replay && !crate::root::cast::paused_now(ui));
}

/// Applies the guide's user-controlled playback block before any PIN check.
pub fn allow_guide_channel(channel: usize) -> bool {
    use iptv_core::organization::Block;
    match crate::wiring::runtime_owner::schedule().channel_block(channel) {
        Block::None => true,
        Block::Channel => {
            crate::kit::toast::notify(crate::kit::i18n::tr("Unblock this channel to play it."));
            false
        }
        Block::Group => {
            crate::kit::toast::notify(crate::kit::i18n::tr(
                "Unblock the group to play this channel.",
            ));
            false
        }
    }
}

/// Applies newly published guide blocks to live and catch-up sessions.
pub(crate) fn enforce_guide_blocks(ui: nsh_core::prelude::Owner, schedule: &dyn Schedule) {
    if let Some(early) = resume::source(ui)
        && early_guide_blocked(&early)
    {
        stop_surface(ui, 0);
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToBrowse),
        );
    }
    let mut stopped = false;
    for surface in 0..SURFACES {
        let channel = crate::root::player::player(ui)
            .stream(surface)
            .key
            .get_untracked()
            .and_then(|key| schedule.find_channel(&key));
        if channel.is_some_and(|channel| {
            schedule.channel_block(channel) != iptv_core::organization::Block::None
        }) {
            stop_surface(ui, surface);
            stopped = true;
        }
    }
    if stopped {
        crate::playback::multiview::follow(ui);
    }
}

fn early_guide_blocked(early: &resume::Early) -> bool {
    let owner = crate::wiring::runtime_owner::runtime();
    let schedule = crate::wiring::runtime_owner::schedule();
    let key = if crate::wiring::data::combined::active(&owner) {
        iptv_guide::combined::qualified_key(early.source_id, &early.key)
    } else if owner
        .shown_source()
        .is_some_and(|source| source.0 == early.source_id)
    {
        early.key.clone()
    } else {
        return false;
    };
    schedule.find_channel(&key).is_some_and(|channel| {
        schedule.channel_block(channel) != iptv_core::organization::Block::None
    })
}

/// Surface `surface` (not 0) plays `channel` live, with a fresh health
/// session; the channel history is the full-screen player's only.
/// Returns false when the provider connection cannot be reserved.
pub fn start_surface(ui: nsh_core::prelude::Owner, surface: usize, channel: usize) -> bool {
    start_surface_with_grant(ui, surface, channel, None)
}

pub(crate) fn start_surface_with_grant(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    channel: usize,
    grant: Option<iptv_runtime::parental::VerifiedGrant>,
) -> bool {
    if surface == 0 {
        crate::root::live_tune::tune_with_grant(ui, channel, Playback::Live, grant);
        return crate::root::player::playing_untracked(ui) == Some(channel);
    }
    if !allow_guide_channel(channel)
        || !admit_and_reserve_for_play(ui, surface, channel, Playback::Live, grant)
    {
        let previous = crate::root::player::player(ui)
            .stream(surface)
            .channel
            .get_untracked();
        crate::root::multiview::command(
            ui,
            crate::root::multiview::MultiviewCommand::RollbackSurface { surface, previous },
        );
        return false;
    }
    start_surface_admitted(ui, surface, channel)
}

fn start_surface_admitted(ui: nsh_core::prelude::Owner, surface: usize, channel: usize) -> bool {
    let stream = crate::root::player::player(ui).stream(surface);
    let now = crate::root::shared::now_ms(ui);
    let mut session = 0;
    stream.health.update(|h| session = h.start(true, now));
    stream.channel.set(Some(channel));
    stream
        .key
        .set(crate::wiring::runtime_owner::schedule().channel_key(channel));
    log::info!("iptv player {surface}: starting");
    open(ui, surface, session);
    true
}

/// Nothing plays: the player closes.
pub fn stop(ui: nsh_core::prelude::Owner) {
    stop_current(ui, None);
}

pub(crate) fn stop_for_handoff(ui: nsh_core::prelude::Owner, target: &iptv_core::parental::Target) {
    stop_current(ui, Some(target));
}

fn stop_current(ui: nsh_core::prelude::Owner, handoff: Option<&iptv_core::parental::Target>) {
    crate::playback::seek::cancel(ui);
    crate::root::player::player(ui).resume.set(false);
    crate::root::player::player(ui).early.set(None);
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPendingZap(None));
    crate::root::guide::command(ui, crate::root::guide::GuideCommand::ResetBrowsePlayback);
    crate::playback::on_demand::flush(ui, false);
    if let Some(target) = handoff {
        crate::wiring::runtime_owner::runtime().parental_content_transferred(target);
    } else {
        crate::wiring::runtime_owner::runtime().parental_content_closed();
    }
    crate::root::player::player(ui).vod.set(None);
    crate::root::player::player(ui).recorded.set(None);
    crate::wiring::runtime_owner::runtime().close_recording_playback();
    close(ui, 0);
}

pub fn play_recording(
    ui: nsh_core::prelude::Owner,
    job: iptv_core::recording::Job,
    source: PlaySource,
) {
    if crate::root::cast::local_blocked(ui) {
        return;
    }
    crate::playback::seek::cancel(ui);
    crate::playback::on_demand::flush(ui, false);
    crate::root::player::player(ui).vod.set(None);
    crate::playback::multiview::close(ui);
    cancel_resolve(0);
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPendingZap(None));
    crate::root::guide::command(ui, crate::root::guide::GuideCommand::ResetBrowsePlayback);
    crate::root::player::player(ui).resume.set(false);
    crate::root::player::player(ui).early.set(None);
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPlaying(None));
    crate::root::player::player(ui).main().key.set(None);
    crate::root::player::command(
        ui,
        crate::root::player::PlayerCommand::SetPlayback(Playback::Live),
    );
    crate::root::player::player(ui)
        .recorded
        .set(Some((job, source.clone())));
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPaused(false));
    crate::wiring::runtime_owner::runtime().release_viewing(0);
    let mut session = 0;
    crate::root::player::player(ui)
        .main()
        .health
        .update(|h| session = h.start(false, crate::root::shared::now_ms(ui)));
    load(ui, 0, session, source);
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::EnterFullscreen),
    );
}

/// Plays a movie or an episode on surface 0: full screen, or (`full_screen`
/// false) where the screen shows the player now, the preview behind a
/// series' details for its next episode (#187).
pub fn play_vod(
    ui: nsh_core::prelude::Owner,
    playing: iptv_core::vod::Playing,
    source: PlaySource,
    full_screen: bool,
) {
    if crate::root::cast::local_blocked(ui) {
        return;
    }
    crate::playback::interruption::viewer_acted(ui);
    crate::playback::seek::cancel(ui);
    crate::playback::on_demand::flush(ui, false);
    let resume = playing.progress.resume_ms();
    crate::playback::multiview::close(ui);
    cancel_resolve(0);
    crate::wiring::runtime_owner::runtime().close_recording_playback();
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPendingZap(None));
    crate::root::guide::command(ui, crate::root::guide::GuideCommand::ResetBrowsePlayback);
    crate::root::player::player(ui).resume.set(false);
    crate::root::player::player(ui).early.set(None);
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPlaying(None));
    crate::root::player::player(ui).main().key.set(None);
    crate::root::player::command(
        ui,
        crate::root::player::PlayerCommand::SetPlayback(Playback::Live),
    );
    crate::root::player::player(ui).recorded.set(None);
    crate::root::player::player(ui)
        .vod
        .set(Some((playing, source.clone())));
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPaused(false));
    let mut session = 0;
    crate::root::player::player(ui)
        .main()
        .health
        .update(|h| session = h.start(false, crate::root::shared::now_ms(ui)));
    load(ui, 0, session, source);
    if resume > 0 {
        crate::root::player::player(ui)
            .main()
            .resume_ms
            .set(Some(resume));
    }
    if full_screen {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(
                crate::kit::mode::Action::EnterFullscreen,
            ),
        );
    }
}

/// Surface `surface` plays nothing (surface 0 keeps its channel's key;
/// [`stop`] is its own).
pub fn stop_surface(ui: nsh_core::prelude::Owner, surface: usize) {
    if surface == 0 {
        crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPlaying(None));
        stop(ui);
        return;
    }
    let stream = crate::root::player::player(ui).stream(surface);
    stream.channel.set(None);
    stream.key.set(None);
    close(ui, surface);
    // A player window's stream ended (Stop, a refused or locked channel):
    // the window stays, playing nothing.
    if let Some(id) = crate::playback::player_windows::session_on(ui, surface) {
        crate::root::player_windows::command(
            ui,
            crate::root::player_windows::WindowCommand::Stop(id),
        );
    }
}

fn close(owner: Owner, surface: usize) {
    crate::wiring::runtime_owner::runtime().release_viewing(surface);
    cancel_resolve(surface);
    let stream = crate::root::player::player(owner).stream(surface);
    stream.publication.update(|publication| publication.clear());
    stream.health.update(Health::stop);
    stream.parked.set(None);
    stream.source.set(None);
    stream.timeline.set(Default::default());
    stream.seek.set(None);
    stream.resume_ms.set(None);
    if stream.size.with_untracked(Option::is_some) {
        stream.size.set(None);
    }
    crate::playback::media::reset(owner, surface);
}

/// Resume through fresh authorization, separate from transport recovery/backoff.
pub(crate) fn reauthorize(ui: nsh_core::prelude::Owner, surface: usize, allowed: bool) {
    let stream = crate::root::player::player(ui).stream(surface);
    if !allowed {
        stop_surface(ui, surface);
        // Said in the window whose stream stopped.
        crate::kit::toast::notify_on(
            surface,
            crate::kit::i18n::tr("Provider connection reserved for recording"),
        );
        return;
    }
    let mut session = None;
    stream
        .health
        .update(|health| session = health.reauthorize(crate::root::shared::now_ms(ui)));
    if let Some(session) = session {
        stream.parked.set(None);
        if surface == 0 {
            recover::resume_position(ui);
        }
        #[cfg(feature = "test-support")]
        let _prep_hint = iptv_runtime::Runtime::source_preparation_hint(surface, "reauthorize");
        open(ui, surface, session);
    }
}

/// Resolves what `surface` plays and hands the stream to its player.
fn open(ui: nsh_core::prelude::Owner, surface: usize, session: u64) {
    let stream = crate::root::player::player(ui).stream(surface);
    if stream.health.with_untracked(|health| health.session()) != session {
        return;
    }
    #[cfg(feature = "test-support")]
    iptv_runtime::Runtime::bind_source_preparation_session(surface, session);
    stream.publication.update(|publication| publication.clear());
    if surface == 0
        && let Some((playing, _)) = crate::root::player::player(ui).vod.get_untracked()
    {
        let position = if crate::root::player::player(ui)
            .main()
            .finished
            .get_untracked()
        {
            0
        } else {
            crate::root::player::player(ui)
                .main()
                .resume_ms
                .get_untracked()
                .unwrap_or_else(|| {
                    crate::root::player::player(ui)
                        .main()
                        .timeline
                        .get_untracked()
                        .position_ms
                })
        };
        let key = playing.key.clone();
        crate::wiring::tasks::spawn_in_app(async move {
            let owner = crate::wiring::runtime_owner::runtime();
            let resolved = owner.vod_play(playing.details, key.clone(), false).await;
            let Some(player) = crate::root::player::try_player(ui) else {
                return;
            };
            if player.main().health.with_untracked(|h| h.session()) != session
                || !player
                    .vod
                    .with_untracked(|p| p.as_ref().is_some_and(|(p, _)| p.key == key))
            {
                return;
            }
            match resolved {
                Ok((mut playing, source))
                    if owner.reserve_viewing(0, iptv_library::SourceId(key.source)) =>
                {
                    playing.progress.position_ms = position;
                    crate::root::player::player(ui)
                        .vod
                        .set(Some((playing, source.clone())));
                    load(ui, 0, session, source);
                    if position > 0 {
                        crate::root::player::player(ui)
                            .main()
                            .resume_ms
                            .set(Some(position));
                    }
                }
                Ok(_) => fail(
                    ui,
                    0,
                    session,
                    ErrorKind::Http(429),
                    crate::kit::i18n::tr("Provider connection reserved for recording").into(),
                ),
                Err(_) => {
                    let allowed = crate::root::player::player(ui).vod.with_untracked(|p| {
                        p.as_ref().is_some_and(|(p, _)| {
                            owner.parental_allowed(&Runtime::vod_target(&p.key))
                                && p.parent.as_ref().is_none_or(|key| {
                                    owner.parental_allowed(&Runtime::vod_target(key))
                                })
                        })
                    });
                    if allowed {
                        fail(
                            ui,
                            0,
                            session,
                            ErrorKind::Resolve,
                            crate::kit::i18n::tr("On-demand playback unavailable").into(),
                        );
                    } else {
                        stop_surface(ui, 0);
                    }
                }
            }
        });
        return;
    }

    if let Some((channel, _)) = target(ui, surface)
        && let Some(target) = live_target(ui, channel)
    {
        crate::wiring::tasks::spawn_in_app(async move {
            let owner = crate::wiring::runtime_owner::runtime();
            let allowed = owner
                .live_channel_allowed(iptv_library::SourceId(target.source), target.id)
                .await
                .unwrap_or(false);
            let Some(player) = crate::root::player::try_player(ui) else {
                return;
            };
            if player
                .stream(surface)
                .health
                .with_untracked(|h| h.session())
                != session
            {
                return;
            }
            if allowed {
                open_allowed(ui, surface, session);
            } else {
                stop_surface(ui, surface);
            }
        });
    } else {
        open_allowed(ui, surface, session);
    }
}
fn open_recorded(ui: nsh_core::prelude::Owner, surface: usize, session: u64) -> bool {
    let Some((job, source)) = crate::root::player::player(ui)
        .recorded
        .get_untracked()
        .filter(|_| surface == 0)
    else {
        return false;
    };
    let main = crate::root::player::player(ui).main();
    let position = if main.finished.get_untracked() {
        0
    } else {
        main.resume_ms
            .get_untracked()
            .unwrap_or_else(|| main.timeline.get_untracked().position_ms)
    };
    let owner = crate::wiring::runtime_owner::runtime();
    crate::wiring::tasks::spawn_in_app(async move {
        let target = iptv_core::parental::Target::live(job.request.source, job.request.channel);
        let allowed = owner.parental_check(&target).await.is_ok();
        let Some(player) = crate::root::player::try_player(ui) else {
            return;
        };
        if player.main().health.with_untracked(|h| h.session()) != session {
            return;
        }
        if allowed {
            load(ui, surface, session, source);
            crate::root::player::player(ui)
                .main()
                .resume_ms
                .set(Some(position));
        } else {
            stop(ui);
        }
    });
    true
}

fn open_early_resume(ui: nsh_core::prelude::Owner, surface: usize, session: u64) {
    let Some(early) = resume::source(ui).filter(|_| surface == 0) else {
        close(ui, surface);
        return;
    };
    crate::wiring::tasks::spawn_in_app(async move {
        let owner = crate::wiring::runtime_owner::runtime();
        let source = iptv_library::SourceId(early.source_id);
        let channel = iptv_providers::ContentId::from_stored(early.key.clone());
        let allowed = iptv_runtime::commands::channel(&owner, source, channel)
            .await
            .is_ok_and(|row| row.is_some_and(|r| !r.blocked));
        let Some(player) = crate::root::player::try_player(ui) else {
            return;
        };
        if player.main().health.with_untracked(|h| h.session()) != session {
            return;
        }
        if !allowed {
            stop(ui);
            return;
        }
        if owner.reserve_live_viewing(0, source, &early.key) {
            load_authorized(ui, 0, session, early.source, Some(early.authority));
        } else {
            fail(
                ui,
                0,
                session,
                ErrorKind::Http(429),
                crate::kit::i18n::tr("Provider connection reserved for recording").into(),
            );
        }
    });
}

fn open_allowed(ui: nsh_core::prelude::Owner, surface: usize, session: u64) {
    if open_recorded(ui, surface, session) {
        return;
    }
    // What the surface asked for before is no longer wanted.
    cancel_resolve(surface);
    let Some((channel, playback)) = target(ui, surface) else {
        open_early_resume(ui, surface, session);
        return;
    };
    if !crate::root::live_tune::try_reserve_viewing(
        surface,
        channel,
        matches!(playback, Playback::Live),
    ) {
        fail(
            ui,
            surface,
            session,
            ErrorKind::Http(429),
            crate::kit::i18n::tr("Provider connection reserved for recording").into(),
        );
        return;
    }
    let schedule = crate::wiring::runtime_owner::schedule();
    // An older day's program: capture semantic identity and UTC before
    // waiting. A catalog replacement can synchronously complete this waiter before
    // the deferred follow_playing effect has remapped the numeric row.
    if let Playback::CatchUp { start, offset } = playback {
        let pending = PendingArchive::capture(&*schedule, channel, start, offset);
        if !crate::wiring::data::pages::ready(
            &crate::wiring::runtime_owner::runtime(),
            &schedule,
            channel,
            iptv_core::guide::unix_of(&*schedule, start),
            move |result| {
                if crate::root::player::player(ui)
                    .stream(surface)
                    .health
                    .with_untracked(|h| h.session())
                    != session
                    || (surface == 0 && crate::root::player::playback_untracked(ui) != playback)
                {
                    return;
                }
                let target = result.ok().and_then(|()| {
                    pending.and_then(|pending| {
                        pending.remap(&*crate::wiring::runtime_owner::schedule())
                    })
                });
                if let Some((channel, playback)) = target {
                    batch(|| {
                        if surface == 0 {
                            crate::root::player::command(
                                ui,
                                crate::root::player::PlayerCommand::SetPlaying(Some(channel)),
                            );
                            crate::root::player::command(
                                ui,
                                crate::root::player::PlayerCommand::SetPlayback(playback),
                            );
                        } else {
                            crate::root::player::player(ui)
                                .stream(surface)
                                .channel
                                .set(Some(channel));
                        }
                    });
                    open(ui, surface, session);
                } else {
                    fail(
                        ui,
                        surface,
                        session,
                        ErrorKind::Unavailable,
                        crate::kit::i18n::tr("Program guide could not be loaded").into(),
                    );
                }
            },
        ) {
            return;
        }
    }
    let (archive, offset) = match playback {
        Playback::Live => (None, 0),
        Playback::CatchUp { start, offset } => (Some(schedule.program_at(channel, start)), offset),
    };
    let combined = schedule
        .as_any()
        .and_then(|s| s.downcast_ref::<iptv_guide::combined::CombinedSchedule>());
    if real_schedule(&schedule).is_none() && combined.is_none() {
        // The synthetic guide plays the local test streams (debug builds).
        match crate::playback::video::synthetic_url(channel, playback) {
            Some(url) => load(ui, surface, session, PlaySource::new(url)),
            None => fail(
                ui,
                surface,
                session,
                ErrorKind::Unavailable,
                key("no stream").into(),
            ),
        }
        return;
    };
    let at = archive.map(|p| iptv_core::guide::unix_of(&*schedule, p.start));
    let resolution = match combined {
        Some(s) => s.resolve_from(channel, archive, i64::from(offset), clock(at)),
        None => real_schedule(&schedule).unwrap().resolve_from(
            channel,
            archive,
            i64::from(offset),
            clock(at),
        ),
    };
    let authority = resolution_authority(&*schedule, channel);
    match resolution {
        Resolution::Play(source) => load_authorized(ui, surface, session, source, authority),
        resolution @ Resolution::StalkerLink(_) => resolve_link(
            ui,
            surface,
            session,
            resolution,
            schedule.clone(),
            authority,
        ),
        Resolution::Unavailable(why) => {
            let detail = match why {
                Unavailable::NoChannel => key("no channel").to_owned(),
                Unavailable::NeedsAccount => key("no account").to_owned(),
                Unavailable::NoArchive(e) => format!("{e:?}"),
            };
            fail(ui, surface, session, ErrorKind::Unavailable, detail);
        }
    }
}

fn source_allowed(ui: nsh_core::prelude::Owner, surface: usize) -> bool {
    let owner = crate::wiring::runtime_owner::runtime();
    if surface == 0
        && let Some((playing, _)) = crate::root::player::player(ui).vod.get_untracked()
    {
        owner.parental_allowed(&Runtime::vod_target(&playing.key))
            && playing
                .parent
                .as_ref()
                .is_none_or(|p| owner.parental_allowed(&Runtime::vod_target(p)))
    } else if surface == 0
        && let Some((job, _)) = crate::root::player::player(ui).recorded.get_untracked()
    {
        owner.parental_allowed(&iptv_core::parental::Target::live(
            job.request.source,
            job.request.channel,
        ))
    } else if let Some((channel, _)) = target(ui, surface) {
        crate::wiring::runtime_owner::schedule().channel_block(channel)
            == iptv_core::organization::Block::None
            && live_target(ui, channel).is_none_or(|t| owner.parental_allowed(&t))
    } else if let Some(early) = resume::source(ui) {
        !early_guide_blocked(&early)
            && owner.parental_allowed(&iptv_core::parental::Target::live(
                early.source_id,
                early.key,
            ))
    } else {
        true
    }
}

/// Admission refused the stream for the playlist's streams at once (other
/// streams, recordings or a cast hold them). The channel resolved; its
/// address is present.
fn fail_capacity(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    session: u64,
    error: &iptv_runtime::Error,
) -> bool {
    if !error.provider_capacity() {
        return false;
    }
    // A player window's stream past the playlist's streams at once: retrying
    // Patina's own refusal only reconnects forever. Say so, as the check
    // before playing does, and leave the window on its guide.
    if surface != 0 && crate::playback::player_windows::mounted(ui, surface) {
        if crate::root::player::player(ui)
            .stream(surface)
            .health
            .with_untracked(|h| h.session())
            == session
        {
            // Said in that window, wherever the viewer is now.
            crate::kit::toast::notify_on(
                surface,
                crate::kit::i18n::tr(
                    "No provider connection available; stop another stream or check Streams at once",
                ),
            );
            stop_surface(ui, surface);
        }
        return true;
    }
    // Patina's own refusal: a card that says so and does not retry (#482).
    // The viewer stops another stream or raises Streams at once, then
    // tries again.
    fail(
        ui,
        surface,
        session,
        ErrorKind::StreamLimit,
        crate::kit::i18n::tr("No provider connection available; check Streams at once").into(),
    );
    true
}

fn resolution_authority(
    schedule: &dyn Schedule,
    channel: usize,
) -> Option<iptv_guide::playback::ResolutionAuthority> {
    Runtime::playback_authority(schedule, channel)
}

fn load(ui: nsh_core::prelude::Owner, surface: usize, session: u64, source: PlaySource) {
    let authority = target(ui, surface)
        .and_then(|(channel, _)| {
            resolution_authority(&*crate::wiring::runtime_owner::schedule(), channel)
        })
        .or_else(|| resume::source(ui).map(|early| early.authority));
    load_authorized(ui, surface, session, source, authority);
}

fn load_authorized(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    session: u64,
    mut source: PlaySource,
    authority: Option<iptv_guide::playback::ResolutionAuthority>,
) {
    let stream = crate::root::player::player(ui).stream(surface);
    if stream.health.with_untracked(|h| h.session()) != session {
        return; // the viewer moved on
    }
    let may_probe = stream
        .publication
        .with_untracked(|publication| publication.may_probe_replacement());
    stream.publication.update(|publication| publication.clear());
    // Recheck timed grants after asynchronous resolution, before the decoder
    // sees a stream. The runtime already checked current durable membership.
    let owner = crate::wiring::runtime_owner::runtime();
    let allowed = source_allowed(ui, surface);
    if !allowed {
        stop_surface(ui, surface);
        return;
    }

    owner.apply_user_agent(&mut source.headers);
    // Callers set a resume request immediately after load(). Preparation may
    // finish later, so clear the previous session before that request is set.
    stream.resume_ms.set(None);
    let identity = if stream.health.with_untracked(|h| h.live()) {
        target(ui, surface)
            .and_then(|(channel, _)| {
                crate::wiring::runtime_owner::schedule()
                    .channel_key(channel)
                    .and_then(|key| crate::wiring::data::combined::owner(&owner, &key))
            })
            .or_else(|| {
                resume::source(ui).map(|early| (iptv_library::SourceId(early.source_id), early.key))
            })
    } else {
        None
    };
    if let Some((source_id, channel)) = identity.clone().filter(|_| may_probe) {
        let Some(authority) = authority else {
            fail(
                ui,
                surface,
                session,
                ErrorKind::Unavailable,
                crate::kit::i18n::tr("Channel unavailable").into(),
            );
            return;
        };
        #[cfg(feature = "test-support")]
        iptv_runtime::Runtime::stage_source_preparation_phase(
            surface,
            session,
            if surface > 0 {
                "multiview_tile"
            } else {
                "live"
            },
        );
        let prepared = owner.prepare_live_source(surface, source_id, channel, source, authority);
        crate::wiring::tasks::spawn_in_app(async move {
            let result = prepared.await;
            if crate::root::player::try_player(ui).is_none() {
                return;
            }
            match result {
                Ok(source) => publish_source(ui, surface, session, source),
                Err(error) => {
                    if !fail_capacity(ui, surface, session, &error) {
                        fail(
                            ui,
                            surface,
                            session,
                            ErrorKind::Unavailable,
                            crate::kit::i18n::tr("Channel unavailable").into(),
                        );
                    }
                }
            }
        });
    } else {
        let vod_authority = if surface == 0
            && let Some((playing, _)) = crate::root::player::player(ui).vod.get_untracked()
        {
            match owner.vod_publication_authority(&playing) {
                Ok(authority) => Some(owner.validate_vod_publication(authority)),
                Err(_) => {
                    stop_surface(ui, surface);
                    return;
                }
            }
        } else {
            None
        };
        let provider = identity.or_else(|| {
            if surface == 0
                && let Some((playing, _)) = crate::root::player::player(ui).vod.get_untracked()
            {
                Some((
                    iptv_library::SourceId(playing.key.source),
                    format!("vod:{:?}:{}", playing.key.kind, playing.key.id),
                ))
            } else if crate::root::player::player(ui)
                .recorded
                .with_untracked(Option::is_none)
            {
                target(ui, surface)
                    .and_then(|(channel, _)| {
                        crate::wiring::runtime_owner::schedule().channel_key(channel)
                    })
                    .and_then(|key| crate::wiring::data::combined::owner(&owner, &key))
            } else {
                None
            }
        });
        #[cfg(feature = "test-support")]
        iptv_runtime::Runtime::stage_source_preparation_phase(
            surface,
            session,
            if surface > 0 {
                "multiview_tile"
            } else {
                "independent"
            },
        );
        let prepared = owner.prepare_independent_source(surface, provider, source, authority);
        crate::wiring::tasks::spawn_in_app(async move {
            let result = prepared.await;
            if crate::root::player::try_player(ui).is_none() {
                return;
            }
            let source = match result {
                Ok(source) => source,
                Err(error) => {
                    if !fail_capacity(ui, surface, session, &error)
                        && stream.health.with_untracked(|health| health.session()) == session
                    {
                        stop_surface(ui, surface);
                    }
                    return;
                }
            };
            if let Some(authority) = vod_authority {
                let authorized = authority.await;
                if crate::root::player::try_player(ui).is_none() {
                    return;
                }
                if !authorized {
                    if stream.health.with_untracked(|health| health.session()) == session {
                        stop_surface(ui, surface);
                    }
                    return;
                }
            }
            publish_source(ui, surface, session, source);
        });
    }
}

fn publish_source(ui: nsh_core::prelude::Owner, surface: usize, session: u64, source: PlaySource) {
    let stream = crate::root::player::player(ui).stream(surface);
    if stream.health.with_untracked(|h| h.session()) != session {
        log::debug!(target: "iptv_app::source_publication", "prepared source superseded");
        return;
    }
    if !source_allowed(ui, surface) {
        log::debug!(target: "iptv_app::source_publication", "prepared source denied");
        stop_surface(ui, surface);
        return;
    }
    let (live, reconnect) = stream
        .health
        .with_untracked(|h| (h.live(), h.reconnecting()));
    if surface == 0 {
        crate::kit::startup::mark("player opened");
    }
    // The token this open publishes: its `firstRender` line names it.
    let token = stream.token.get_untracked() + 1;
    log::info!(
        "iptv player {surface} open: session {session}, token {token}, {} header(s){}",
        source.headers.len(),
        if reconnect { ", reconnecting" } else { "" }
    );
    let ownership = if surface == 0
        && crate::root::player::player(ui)
            .recorded
            .with_untracked(Option::is_some)
    {
        iptv_core::playback::SourceOwnership::Local
    } else if crate::wiring::runtime_owner::runtime().owns_viewing_source(surface, &source) {
        iptv_core::playback::SourceOwnership::RuntimeProvider
    } else {
        iptv_core::playback::SourceOwnership::NativeProvider
    };
    // One write for the player: the `source` prop must never see the new
    // token with the old url (a host would open the old stream again
    // first, as leaving multiview did).
    batch(|| {
        stream.live.set(live);
        stream.reconnect.set(reconnect);
        stream.token.set(token);
        stream
            .publication
            .update(|publication| publication.publish(session, token, ownership));
        stream.position_ms.set(0);
        stream.finished.set(false);
        stream.timeline.set(Default::default());
        stream.seek.set(None);
        // A new stream: its own tracks, from the default choices.
        crate::playback::media::reset(ui, surface);
        stream.source.set(Some(source));
    });
    log::debug!(target: "iptv_app::source_publication", "published source to player");
    let now = crate::root::shared::now_ms(ui);
    stream.health.update(|h| h.resolved(now));
    watch_stall(ui, surface);
}

/// Cancels `surface`'s link request in flight, if any: the viewer zapped,
/// the surface reopens or plays nothing.
fn cancel_resolve(surface: usize) {
    crate::wiring::runtime_owner::runtime()
        .cancel_stream_resolution(StreamPurpose::Surface(surface));
}

fn resolve_failure(failure: ResolveFailure) -> (ErrorKind, String) {
    match failure {
        ResolveFailure::Network => (ErrorKind::Network, crate::kit::i18n::tr("Network").into()),
        ResolveFailure::TimedOut => (
            ErrorKind::Network,
            crate::kit::i18n::tr("The request timed out").into(),
        ),
        ResolveFailure::Portal(ImportErrorKind::AuthFailed) => (
            ErrorKind::Account,
            crate::kit::i18n::tr("Portal authentication unavailable").into(),
        ),
        ResolveFailure::Portal(_) => (ErrorKind::Resolve, crate::kit::i18n::tr("Portal").into()),
        ResolveFailure::Unavailable | ResolveFailure::Cancelled => (
            ErrorKind::Unavailable,
            crate::kit::i18n::tr("Channel unavailable").into(),
        ),
    }
}

/// Resolves a Stalker stream on the runtime's network executor; the result
/// comes back to the UI thread. Opening anything else on the surface, or
/// closing it, cancels the request (`cancel_resolve`).
fn resolve_link(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    session: u64,
    resolution: Resolution,
    schedule: Rc<dyn Schedule>,
    authority: Option<iptv_guide::playback::ResolutionAuthority>,
) {
    let context =
        target(ui, surface).and_then(|(channel, _)| Runtime::playback_context(&*schedule, channel));
    let owner = crate::wiring::runtime_owner::runtime();
    let request = owner.resolve_stream(StreamPurpose::Surface(surface), resolution, context);
    let _task = crate::root::player::player(ui).owner.run(|| {
        spawn(crate::wiring::runtime_owner::in_runtime(async move {
            let resolved = request.await;
            let Some(player) = crate::root::player::try_player(ui) else {
                return;
            };
            if player
                .stream(surface)
                .health
                .with_untracked(|h| h.session())
                != session
            {
                return;
            }
            match resolved {
                Ok(source) => load_authorized(ui, surface, session, source, authority),
                Err(ResolveFailure::Cancelled) => {}
                Err(failure) => {
                    let (kind, detail) = resolve_failure(failure);
                    fail(ui, surface, session, kind, detail);
                }
            }
        }))
    });
}

/// Plays the channel before the current one (again: back).
pub fn previous_channel(ui: nsh_core::prelude::Owner) {
    let Some(key) = crate::root::player::player(ui)
        .history
        .with_untracked(|h| h.previous().map(str::to_owned))
    else {
        return;
    };
    let Some(channel) = crate::wiring::runtime_owner::schedule().find_channel(&key) else {
        return;
    };
    show_channel(ui, channel);
    crate::playback::player::play(ui, channel, Playback::Live);
    if crate::root::chrome::mode_untracked(ui) == ViewMode::Fullscreen
        && crate::wiring::settings::flag(iptv_settings::keys::INFO_ON_SWITCH)
    {
        crate::root::panels::show_playing(ui);
    }
}

/// From catch-up back to the live stream of the playing channel.
pub fn go_live(ui: nsh_core::prelude::Owner) {
    if let (Some(channel), Playback::CatchUp { .. }) = (
        crate::root::player::playing_untracked(ui),
        crate::root::player::playback_untracked(ui),
    ) {
        crate::playback::player::play(ui, channel, Playback::Live);
        if crate::root::chrome::mode_untracked(ui) == ViewMode::Fullscreen {
            crate::root::panels::show_playing(ui);
        }
    }
}

fn show_channel(ui: nsh_core::prelude::Owner, channel: usize) {
    crate::guide::lists::show_channel(ui, channel);
}

/// Playlist `source` was deleted: its last channel goes too (after any
/// write still queued for it).
pub fn forget_source(source: iptv_runtime::model::SourceId) {
    crate::wiring::runtime_owner::runtime().forget_last_channel(source);
}
/// The last channel of playlist `source` (the shared one of older builds
/// for none), a write still queued included.
fn load_last_channel(source: Option<iptv_runtime::model::SourceId>) -> Option<String> {
    crate::wiring::runtime_owner::runtime().load_last_channel(source)
}
/// Queues the write: a zap never waits for the disk.
fn save_last_channel(source: Option<iptv_runtime::model::SourceId>, key: &str) {
    crate::wiring::runtime_owner::runtime().save_last_channel(source, key);
}

/// Another playlist is about to be shown (`data.rs`): what plays and the
/// channel history belong to the old one (channel keys are unique only
/// within a playlist, so the new one may reuse the playing key).
pub fn source_changed(ui: nsh_core::prelude::Owner) {
    crate::playback::player_windows::close_all(ui);
    crate::playback::multiview::close(ui);
    if crate::root::player::playing_untracked(ui).is_some() {
        log::info!("iptv player: another playlist is shown; stopping");
        crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPlaying(None));
        stop(ui);
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToBrowse),
        );
    }
    crate::root::player::player(ui).main().key.set(None);
    crate::root::player::player(ui)
        .history
        .set(ChannelHistory::default());
}

/// Data changes keep the playing channel (found again by key); stall
/// checks pause while paused (full screen's pause, or a multiview tile's).
pub fn bind(ui: nsh_core::prelude::Owner) {
    let player = crate::root::player::player(ui);
    cleanup(move || crate::playback::on_demand::flush_player(ui, player, false));
    effect(move || {
        crate::root::shared::data_version(ui);
        // Out of the effect: following the row writes signals.
        later(ui, Duration::ZERO, move || follow_playing(ui));
    });
    // Changes only when a tile's pause does, not on every multiview step.
    let tiles_paused = computed(move || {
        std::array::from_fn::<bool, SURFACES, _>(|s| crate::playback::multiview::paused(ui, s))
    });
    effect(move || {
        let paused = crate::root::player::paused(ui);
        let tiles_paused = tiles_paused.get();
        let away = stopped_in_background(lifecycle());
        let now = crate::root::shared::now_ms(ui);
        untracked(|| {
            if paused || away {
                crate::playback::on_demand::flush(ui, false);
            }
            for (surface, tile_paused) in tiles_paused.into_iter().enumerate() {
                let held = away || (surface == 0 && paused) || tile_paused;
                crate::root::player::player(ui)
                    .stream(surface)
                    .health
                    .update(|h| h.set_paused(held, now));
                if !held {
                    watch_stall(ui, surface);
                }
                if !away {
                    // Out of the effect: a retry opens the stream.
                    later(ui, Duration::ZERO, move || recover::resume(ui, surface));
                }
            }
        });
    });
}

/// Whether the host stops its players in `lifecycle`: Android's does while
/// the activity is stopped (`TvActivity`, `PlayerComponent.background`) and
/// reopens them after, and so does iOS's (`mpv/ios.rs`), so waiting then
/// is no stall. Desktop players play on in a minimized window.
fn stopped_in_background(lifecycle: Lifecycle) -> bool {
    (crate::host::ANDROID || crate::host::IPAD) && lifecycle == Lifecycle::Background
}

fn follow_playing(ui: nsh_core::prelude::Owner) {
    if crate::playback::multiview::follow(ui) {
        return; // multiview follows its tiles, surface 0's too
    }
    let Some(playing) = crate::root::player::playing_untracked(ui) else {
        return;
    };
    let key = crate::root::player::player(ui).main().key.get_untracked();
    match key.and_then(|k| crate::wiring::runtime_owner::schedule().find_channel(&k)) {
        // The guide keeps its own focus by identity (`lists::restore`).
        Some(row) => {
            if row != playing {
                crate::root::player::command(
                    ui,
                    crate::root::player::PlayerCommand::SetPlaying(Some(row)),
                );
            }
        }
        // Another source (or the channel left it): its row now means
        // another channel, so nothing plays.
        None => gone(ui),
    }
}

/// The playing channel is not in the new guide: nothing plays, the guide
/// shows.
fn gone(ui: nsh_core::prelude::Owner) {
    log::info!("iptv player: the playing channel is not in the new guide; stopping");
    crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPlaying(None));
    crate::root::player::player(ui).main().key.set(None);
    stop(ui);
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToBrowse),
    );
}

/// The replacement guide has fewer rows than the playing
/// channel's: it is found again by key, as [`follow_playing`] finds it,
/// else nothing plays (multiview follows its tiles itself).
pub(crate) fn row_dropped(ui: nsh_core::prelude::Owner, schedule: &dyn Schedule) {
    let key = crate::root::player::player(ui).main().key.get_untracked();
    match key.and_then(|k| schedule.find_channel(&k)) {
        Some(row) => crate::root::player::command(
            ui,
            crate::root::player::PlayerCommand::SetPlaying(Some(row)),
        ),
        None if crate::playback::multiview::session(ui) => {
            crate::root::player::command(ui, crate::root::player::PlayerCommand::SetPlaying(None))
        }
        None => gone(ui),
    }
}

/// `data.rs` put an imported source's schedule on screen. After the
/// startup refresh of a stored source (`refresh`), and with no wizard open,
/// the last channel starts once (`general.resume_last_channel`), unless
/// something already plays.
pub fn source_ready(ui: nsh_core::prelude::Owner, refresh: bool) {
    if crate::root::player::player(ui)
        .recorded
        .with_untracked(Option::is_some)
        || crate::root::player::player(ui)
            .vod
            .with_untracked(Option::is_some)
    {
        return;
    }
    if resume::adopt(ui) {
        return;
    }
    if !refresh
        || !crate::wiring::settings::flag(iptv_settings::keys::RESUME_LAST_CHANNEL)
        || !crate::root::player::player(ui).resume.get_untracked()
        || crate::root::player::playing_untracked(ui).is_some()
        || crate::root::wizard::is_open_untracked(ui)
    {
        return;
    }
    let last = load_last_channel(crate::root::shared::library_shown_untracked(ui));
    let Some(channel) =
        last.and_then(|k| crate::wiring::runtime_owner::schedule().find_channel(&k))
    else {
        return;
    };
    if crate::wiring::runtime_owner::schedule().channel_block(channel)
        != iptv_core::organization::Block::None
    {
        return;
    }
    log::info!("iptv player: resuming the last channel");
    crate::kit::startup::mark("last channel resolved");
    // The guide's list follows only playback the parental lock admitted
    // (at once, or after its PIN): a canceled PIN leaves the guide as it
    // was.
    live_admitted(ui, channel, move || {
        crate::playback::player::play(ui, channel, Playback::Live);
        if crate::root::player::playing_untracked(ui) != Some(channel) {
            return;
        }
        crate::guide::lists::show_resumed(ui, channel);
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(
                crate::kit::mode::Action::EnterFullscreen,
            ),
        );
        crate::root::panels::show_playing(ui);
    });
}

#[cfg(test)]
mod pending_archive_regressions {
    use super::*;
    use iptv_providers::{
        SecretUrl,
        model::{M3uSourceConfig, SourceConfig},
    };

    fn guide(reversed: bool, epoch: i64, incarnation: &str) -> EpgSchedule {
        let parsed = iptv_providers::m3u::parse_m3u(concat!(
            "#EXTM3U\n",
            "#EXTINF:-1 tvg-id=\"generated-one\" catchup=\"shift\" catchup-days=\"3\",Generated one\n",
            "https://example.test/one.ts\n",
            "#EXTINF:-1 tvg-id=\"generated-two\" catchup=\"shift\" catchup-days=\"3\",Generated two\n",
            "https://example.test/two.ts\n",
        ));
        let mut channels = parsed.channels.items;
        if reversed {
            channels.reverse();
        }
        let authority = iptv_guide::playback::SourceAuthority::new(
            7,
            incarnation.into(),
            SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new("https://example.test/generated.m3u"),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        );
        EpgSchedule::from_catalog(
            &parsed.groups,
            &channels,
            iptv_epg::GuideStore::default(),
            epoch,
        )
        .with_source_authority(Some(std::sync::Arc::new(authority)))
    }

    #[test]
    fn pending_catchup_remaps_identity_and_utc_before_replacement_retry() {
        let before = guide(false, 1_800_000_000, "generated-original");
        let pending = PendingArchive::capture(&before, 0, -1800, 73).unwrap();
        // Simulate a successful replacement wakeup for a request captured
        // against old row 0 and minute -1800.
        let after = guide(true, before.epoch_unix() + 86400, "generated-original");
        assert_eq!(before.channel_count(), after.channel_count());
        assert_ne!(before.channel_key(0), after.channel_key(0));
        let (row, playback) = pending.remap(&after).unwrap();
        assert_eq!(row, 1);
        assert_eq!(before.channel_key(0), after.channel_key(row));
        let Playback::CatchUp { start, offset } = playback else {
            panic!("catch-up retry");
        };
        assert_eq!(start, -1800 - 1440);
        assert_eq!(offset, 73);
        assert_eq!(
            iptv_core::guide::unix_of(&after, start),
            iptv_core::guide::unix_of(&before, -1800)
        );
        // Matching content/numeric source IDs cannot bind to a recreated source.
        let recreated = guide(true, after.epoch_unix(), "generated-replacement");
        assert!(pending.remap(&recreated).is_none());
        let removed = iptv_core::guide::SyntheticSchedule;
        assert!(pending.remap(&removed).is_none());
    }

    #[test]
    fn pending_catchup_expires_after_a_guide_time_correction() {
        use iptv_core::organization::GroupPreferences;

        let schedule = guide(false, 1_800_000_000, "generated-original");
        let pending = PendingArchive::capture(&schedule, 0, -60, 0).unwrap();
        schedule.set_organization(iptv_guide::Organization {
            group_preferences: [(
                "__other__".into(),
                GroupPreferences {
                    epg_offset_minutes: 30,
                    ..GroupPreferences::default()
                },
            )]
            .into(),
            ..iptv_guide::Organization::default()
        });
        assert_eq!(guide_offset(&schedule, 0), 30);
        assert!(pending.remap(&schedule).is_none());
    }
}
