//! Root coordinator for [`PlayerStore`] and per-window [`Player`] handles.

use std::rc::Rc;

use iptv_core::interruption::Interruption;
use iptv_player_mpv::{PlayerEvent, PlayerEventError, PlayerEventKind, SourceProps};
use iptv_presentation::browse_playback::Target as ZapTarget;
use iptv_presentation::interruption::Response as InterruptionResponse;
use iptv_presentation::playback::Reopen;
use nsh_core::prelude::*;

use crate::kit::tune_ticket::TuneIntent;
use crate::playback::player::Player;
pub(crate) use crate::stores::player::{
    PlaybackFacts, PlayerCommand, PlayerHooks, PlayerListener, PlayerReport, PlayerStore,
};
use crate::stores::window::WindowSet;
use crate::{Playback, SurfacePlay, ViewMode};

/// Surface `surface`'s `paused` prop. The main one's also says paused for a
/// finished item in the system's picture-in-picture window.
pub(crate) fn surface_paused(owner: Owner, surface: usize) -> bool {
    (surface == 0 && (paused(owner) || crate::playback::pip::finished_in_system_window(owner)))
        || crate::playback::multiview::paused(owner, surface)
}

fn build_hooks(owner: Owner, listener: PlayerListener) -> PlayerHooks {
    let coord = VideoCoord(owner);
    PlayerHooks {
        surface_rect: Rc::new(move |surface| layout_rect(owner, surface)),
        source_prop: Rc::new(move |surface| coord.source_prop(surface)),
        surface_paused: Rc::new(move |surface| surface_paused(owner, surface)),
        surface_seek: Rc::new(move |surface| {
            try_player(owner).and_then(|p| p.stream(surface).seek.get())
        }),
        picture_size: Rc::new(move |surface| {
            let identity = crate::wiring::navigation::picture_identity(owner, surface);
            crate::root::shared::picture_for_channel(owner, identity.as_deref())
                .key()
                .to_owned()
        }),
        video_track: Rc::new(move |surface| {
            try_player(owner)
                .map(|p| p.stream(surface).choice.with(|c| c.video.clone()))
                .unwrap_or_default()
        }),
        audio_track: Rc::new(move |surface| {
            try_player(owner)
                .map(|p| p.stream(surface).choice.with(|c| c.audio.clone()))
                .unwrap_or_default()
        }),
        text_track: Rc::new(move |surface| {
            try_player(owner)
                .map(|p| p.stream(surface).choice.with(|c| c.text.clone()))
                .unwrap_or_default()
        }),
        surface_volume: Rc::new(move |surface| {
            crate::root::player_windows::on_surface(owner, surface)
                .map(|s| s.volume.level)
                .unwrap_or_else(|| crate::root::media::volume_level(owner))
        }),
        // A player is muted when the sound owner has its sound off; a
        // window's own Mute is that sound (`player_windows`'s `SetVolume`),
        // and the main player's Mute is on top of its own sound only: it
        // never silences a tile or a window.
        surface_muted: Rc::new(move |surface| {
            (matches!(
                crate::root::media::player_on(owner, surface),
                Some(iptv_presentation::heard::Player::Main)
            ) && crate::root::media::is_local_muted(owner))
                || !crate::playback::multiview::audible(owner, surface)
        }),
        surface_audio_delay: Rc::new(move |surface| {
            crate::root::player_windows::on_surface(owner, surface)
                .map(|s| s.audio_delay)
                .unwrap_or_else(|| crate::root::media::delay_ms(owner))
        }),
        surface_pip: Rc::new(move |surface| crate::playback::pip::prop(owner, surface)),
        on_native_event: Rc::new(move |surface, e| coord.on_native_event(surface, e)),
        listener,
    }
}

/// A window nobody listens in (a test's, mostly): see
/// [`build_player_store_with`] for one with a listener.
#[cfg(test)]
pub(crate) fn build_player_store() -> (PlayerStore, Player) {
    build_player_store_with(PlayerListener::default())
}

/// The window's main player, reporting to `listener`.
pub(crate) fn build_player_store_with(listener: PlayerListener) -> (PlayerStore, Player) {
    let owner = Owner::current();
    let player = Player::new();
    provide_context(player);
    let store = PlayerStore::new(
        0,
        player.stream(0).play,
        player.stream(0).key,
        player.main().key,
        player.main().channel_target,
        player.vod,
        player.recorded,
        build_hooks(owner, listener),
    );
    (store, player)
}

#[cfg(test)]
pub(crate) fn build_secondary_player_store(parent: Owner, surface: usize) -> (PlayerStore, Player) {
    build_secondary_player_store_with(parent, surface, PlayerListener::default())
}

/// A player window's player, reporting to its own window's `listener`.
pub(crate) fn build_secondary_player_store_with(
    parent: Owner,
    surface: usize,
    listener: PlayerListener,
) -> (PlayerStore, Player) {
    let owner = Owner::current();
    let parent_player = player(parent);
    let local = parent_player.for_window(surface);
    provide_context(local);
    let store = PlayerStore::new(
        surface,
        parent_player.stream(surface).play,
        local.stream(surface).key,
        local.main().key,
        local.main().channel_target,
        local.vod,
        local.recorded,
        build_hooks(owner, listener),
    );
    (store, local)
}

fn store(owner: Owner) -> Option<PlayerStore> {
    owner.run(WindowSet::lookup).player()
}

/// A secondary stream may join an existing live broadcast only once the
/// main player has published it and reached Playing. A picker opened from
/// replay can still retune to live before creating a grid.
pub(crate) fn published_main_live(owner: Owner) -> Option<PlaybackFacts> {
    if !owner.is_live() {
        return None;
    }
    let store = store(owner)?;
    if store.surface() != 0 || store.playback() != Playback::Live {
        return None;
    }
    let player = try_player(owner)?;
    let main = player.main();
    if crate::playback::player::cast_playback(owner)
        .restriction()
        .is_some()
        || player.vod.with(Option::is_some)
        || player.recorded.with(Option::is_some)
        || !main.native_published()
        || !main.health.with(|health| {
            matches!(
                health.phase(),
                iptv_presentation::playback_health::Phase::Playing
            )
        })
    {
        return None;
    }
    Some(store.facts())
}

pub(crate) fn surface(owner: Owner) -> Option<usize> {
    store(owner).map(|s| s.surface())
}

pub(crate) fn player(owner: Owner) -> Player {
    owner
        .run(use_context::<Player>)
        .expect("Player context must be installed on window owner")
}

pub(crate) fn try_player(owner: Owner) -> Option<Player> {
    owner.run(use_context::<Player>)
}

pub(crate) fn set_surface_channel(owner: Owner, surface: usize, channel: Option<usize>) {
    if let Some(p) = try_player(owner) {
        p.stream(surface).play.set_row(channel);
    }
}

/// A channel, a movie, an episode or a recording plays here (a read
/// tracks the channel and both on-demand signals).
pub(crate) fn has_active_playback(owner: Owner) -> bool {
    facts(owner).is_some_and(|facts| facts.has_active_playback())
}

enum ReturnSource {
    Stream,
    InterruptedCast,
}

// Availability callers need no subscriptions to stream identity.
fn return_source(owner: Owner) -> Option<ReturnSource> {
    if has_active_playback(owner) {
        Some(ReturnSource::Stream)
    } else {
        crate::root::cast::store(owner)
            .is_some_and(|cast| cast.interrupted())
            .then_some(ReturnSource::InterruptedCast)
    }
}

pub(crate) fn can_return(owner: Owner) -> bool {
    return_source(owner).is_some()
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn return_target(owner: Owner) -> Option<crate::kit::play_signal::ReturnTarget> {
    use crate::kit::play_signal::ReturnTarget;
    match return_source(owner)? {
        ReturnSource::Stream => {
            let stream = try_player(owner)?.stream(surface(owner)?);
            Some(ReturnTarget::Stream {
                session: stream.health.try_get()?.session(),
                token: stream.token.try_get()?,
            })
        }
        ReturnSource::InterruptedCast => Some(ReturnTarget::InterruptedCast),
    }
}

pub(crate) fn facts(owner: Owner) -> Option<PlaybackFacts> {
    store(owner).map(|s| s.facts())
}

/// What this window's main surface plays (tracked): `Nothing`-like without a
/// player. See [`PlaybackFacts::surface`].
pub(crate) fn surface_play(owner: Owner) -> SurfacePlay {
    facts(owner).map_or(
        SurfacePlay::new(None, Playback::Live, false, false),
        PlaybackFacts::surface,
    )
}

/// [`surface_play`] tracking only the channel row and the mode (see
/// [`PlaybackFacts::surface_channel_mode`]).
pub(crate) fn surface_channel_mode(owner: Owner) -> SurfacePlay {
    facts(owner).map_or(
        SurfacePlay::new(None, Playback::Live, false, false),
        PlaybackFacts::surface_channel_mode,
    )
}

/// [`surface_play`], read without subscribing.
pub(crate) fn surface_play_untracked(owner: Owner) -> SurfacePlay {
    untracked(|| surface_play(owner))
}

pub(crate) fn playing(owner: Owner) -> Option<usize> {
    store(owner).and_then(|s| s.playing())
}

pub(crate) fn playing_untracked(owner: Owner) -> Option<usize> {
    store(owner).and_then(|s| s.playing_untracked())
}

/// VOD or a recording plays here (tracks only those two signals).
pub(crate) fn is_on_demand(owner: Owner) -> bool {
    facts(owner).is_some_and(PlaybackFacts::is_on_demand)
}

/// The one classification of this window's playback (`Nothing` without a player).
pub(crate) fn kind(owner: Owner) -> crate::PlayingKind {
    facts(owner).map_or(crate::PlayingKind::Nothing, |f| f.surface().content())
}

pub(crate) fn playback(owner: Owner) -> Playback {
    store(owner).map_or(Playback::Live, |s| s.playback())
}

pub(crate) fn playback_untracked(owner: Owner) -> Playback {
    store(owner).map_or(Playback::Live, |s| s.playback_untracked())
}

/// A live surface can still have no selected row. Let callers opt in to
/// tracking the playing channel only after checking the recording state.
pub(crate) fn live_surface(owner: Owner) -> Option<PlaybackFacts> {
    store(owner)
        .filter(|s| s.playback() == Playback::Live)
        .map(|s| s.facts())
}

pub(crate) fn paused(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.paused())
}

pub(crate) fn paused_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.paused_untracked())
}

pub(crate) fn pending_zap(owner: Owner) -> Option<ZapTarget> {
    store(owner).and_then(|s| s.pending_zap())
}

pub(crate) fn pending_zap_untracked(owner: Owner) -> Option<ZapTarget> {
    store(owner).and_then(|s| s.pending_zap_untracked())
}

pub(crate) fn touch_zapped_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.touch_zapped_untracked())
}

pub(crate) fn seek_target(owner: Owner) -> Option<i32> {
    seek_draft(owner).map(|draft| draft.target)
}

pub(crate) fn seek_draft(owner: Owner) -> Option<crate::kit::play_signal::SeekDraft> {
    store(owner).and_then(|s| s.seek_draft())
}

pub(crate) fn seek_draft_untracked(owner: Owner) -> Option<crate::kit::play_signal::SeekDraft> {
    store(owner).and_then(|s| s.seek_draft_untracked())
}

pub(crate) fn report_interruption(
    owner: Owner,
    interruption: Interruption,
    stream_id: u64,
    playing: bool,
) -> Option<InterruptionResponse> {
    store(owner).and_then(|s| s.report_interruption(interruption, stream_id, playing))
}

/// Tells the window what the player did; it is dropped when the window has
/// no player store.
pub(crate) fn report(owner: Owner, report: PlayerReport) {
    if let Some(store) = store(owner) {
        (store.hooks().listener.report)(report);
    }
}

/// The opener of `surface`'s `session` takes its reopen (see
/// [`PlayerListener::reopen`]): `true` when it did.
pub(crate) fn opener_reopens(owner: Owner, surface: usize, session: u64, kind: Reopen) -> bool {
    store(owner).is_some_and(|store| (store.hooks().listener.reopen)(surface, session, kind))
}

/// Whether an opener holds `surface`'s `session`.
pub(crate) fn opener_holds(owner: Owner, surface: usize, session: u64) -> bool {
    store(owner).is_some_and(|store| (store.hooks().listener.opener_holds)(surface, session))
}

/// Whether the main surface waits on staged work or a parked resume for the
/// session on screen: a question the window's listener answers, so a retry
/// of that surface must not open over it.
pub(crate) fn main_choice_staged(owner: Owner) -> bool {
    store(owner).is_some_and(|store| {
        (store.hooks().listener.staged_on_main)(untracked(|| {
            crate::playback::player::main_session(owner)
        }))
    })
}

/// A playback path's request to start; dropped when the window has no player
/// store.
pub(crate) fn request_start(owner: Owner, intent: TuneIntent) {
    if let Some(store) = store(owner) {
        (store.hooks().listener.start)(intent);
    }
}

/// Whether the main surface waits on a choice: a displaced transport's
/// restore then waits for it. A question the window's listener answers.
pub(crate) fn main_choice_waiting(owner: Owner) -> bool {
    owner.is_live() && store(owner).is_some_and(|store| (store.hooks().listener.waiting_on_main)())
}

pub(crate) fn command(owner: Owner, cmd: PlayerCommand) {
    if let Some(store) = store(owner) {
        store.command(cmd);
    }
}

pub(crate) fn layout_rect(owner: Owner, surface: usize) -> (f32, f32, f32, f32) {
    if crate::playback::pip::fills_app(owner) {
        let w = crate::kit::viewport::size();
        return match surface {
            0 => (0.0, 0.0, w.width.0, w.height.0),
            _ => (0.0, 0.0, 0.0, 0.0),
        };
    }
    if crate::playback::multiview::is_open(owner) {
        return crate::playback::multiview::surface_rect(owner, surface)
            .unwrap_or((0.0, 0.0, 0.0, 0.0));
    }
    if surface != 0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let w = crate::kit::viewport::size();
    let mode = crate::root::chrome::mode(owner);
    // Laid over the video, a page that paints around the corner still needs
    // the picture inside it.
    #[cfg(feature = "mixed-screens")]
    let corner = mode == ViewMode::Overlay
        && (crate::wiring::navigation::guide_corner()
            || crate::root::guide::store(owner)
                .and_then(|store| store.remote_corner())
                .is_some());
    #[cfg(not(feature = "mixed-screens"))]
    let corner = false;
    if mode != ViewMode::Guide && !corner {
        crate::root::channels_list::preview_rect(owner, w.width.0, w.height.0)
            .unwrap_or((0.0, 0.0, w.width.0, w.height.0))
    } else {
        crate::root::guide::preview_rect(owner)
    }
}

#[derive(Clone, Copy)]
struct VideoCoord(Owner);

impl VideoCoord {
    fn plays(self, surface: usize) -> bool {
        let Some(p) = try_player(self.0) else {
            return false;
        };
        if surface == 0 {
            playing(self.0).is_some()
                || crate::playback::player::resume::playing(self.0)
                || p.recorded.with(Option::is_some)
                || p.vod.with(Option::is_some)
        } else {
            p.stream(surface).play.row().is_some()
                || crate::playback::player::surface_context(self.0, surface).is_some_and(
                    |(owner, local)| {
                        crate::playback::player::is_window_primary(owner, surface)
                            && (local.vod.with(Option::is_some)
                                || local.recorded.with(Option::is_some))
                    },
                )
        }
    }

    fn source_prop(self, surface: usize) -> Option<SourceProps> {
        let p = try_player(self.0)?;
        let stream = p.stream(surface);
        // A new token can belong to a newly mounted regular window.
        let token = stream.token.get();
        if !self.plays(surface) {
            return None;
        }
        let live = stream.live.get_untracked();
        let reconnect = stream.reconnect.get_untracked();
        stream
            .source
            .with(|s| s.as_ref().map(|s| native_source(s, token, live, reconnect)))
    }

    fn on_native_event(self, surface: usize, e: &NativeEvent) {
        #[cfg(feature = "test-support")]
        if e.name.as_ref() == "test.parental.lock" {
            if self.0.is_live() {
                crate::wiring::runtime_owner::runtime().parental_lock();
            }
            return;
        }
        match PlayerEvent::decode(&e.name, &e.data) {
            Ok(event) => self.on_event(surface, event, e.data["token"].as_u64()),
            Err(error) => self.on_unread(surface, error, e.data["token"].as_u64()),
        }
    }

    fn on_unread(self, surface: usize, error: PlayerEventError, source_token: Option<u64>) {
        let Some(player) = try_player(self.0) else {
            return;
        };
        let stream = player.stream(surface);
        if !stream.accepts_native(source_token) {
            return;
        }
        let (kind, status) = match error {
            PlayerEventError::UnknownName
            | PlayerEventError::NoPosition
            | PlayerEventError::NoRenderToken => return,
            PlayerEventError::NoPacing(field) => {
                crate::playback::pacing::on_malformed(stream, surface, field);
                return;
            }
            PlayerEventError::UnknownAction(action) => {
                log::info!("iptv pip: {action}");
                return;
            }
            PlayerEventError::UnknownAudio(change) => {
                log::info!("iptv audio: {change}");
                return;
            }
            PlayerEventError::UnknownState(name) => (PlayerEventKind::State, name),
            PlayerEventError::NoSize { width, height } => {
                if surface == 0 {
                    crate::kit::startup::mark("video size");
                }
                (PlayerEventKind::Size, format!("{width}×{height}"))
            }
        };
        self.report(surface, kind, status);
    }

    fn report(self, surface: usize, kind: PlayerEventKind, status: String) {
        log::info!("iptv player {surface} {}: {status}", kind.wire());
        if surface == 0 {
            command(self.0, PlayerCommand::SetStatus(status));
        }
    }

    fn on_event(self, surface: usize, event: PlayerEvent, source_token: Option<u64>) {
        let ui = self.0;
        let Some(player) = try_player(ui) else {
            return;
        };
        let stream = player.stream(surface);
        let accepts = match &event {
            PlayerEvent::Reauthorize { token, .. }
            | PlayerEvent::Timeline { token, .. }
            | PlayerEvent::FirstRender { token } => stream.accepts_native(Some(*token)),
            PlayerEvent::Pip { .. } | PlayerEvent::PipAction(_) | PlayerEvent::Audio(_) => true,
            PlayerEvent::Pacing(_) => true,
            // Hosts may carry the source token outside the typed event payload.
            _ => stream.accepts_native(source_token),
        };
        if !accepts {
            #[cfg(feature = "test-support")]
            if let PlayerEvent::Reauthorize { token, .. } = event {
                crate::test_support::playback::acknowledge_now(
                    surface,
                    crate::PlaybackContinuation::ReauthorizationRejected { token },
                );
            }
            return;
        }
        let kind = event.kind();
        let status = match event {
            PlayerEvent::Reauthorize { allowed, .. } => {
                crate::playback::player::reauthorize(ui, surface, allowed);
                return;
            }
            PlayerEvent::Position { ms } => {
                stream.position_ms.set(ms);
                crate::playback::player::watch_time::observe(ui, surface, ms);
                return;
            }
            PlayerEvent::Timeline {
                token,
                seek_id,
                ms,
                duration_ms,
                seekable,
            } => {
                crate::playback::on_demand::observe(
                    ui,
                    surface,
                    token,
                    seek_id,
                    ms,
                    duration_ms,
                    seekable,
                );
                return;
            }
            PlayerEvent::Tracks(tracks) => {
                return crate::playback::media::on_tracks(stream, surface, tracks);
            }
            PlayerEvent::Format { fps, channels } => {
                return crate::playback::media::on_format(stream, fps, channels);
            }
            PlayerEvent::Pip {
                supported,
                tv,
                active,
            } => return crate::playback::pip::on_state(ui, supported, tv, active),
            PlayerEvent::PipAction(action) => return crate::playback::pip::on_action(ui, action),
            PlayerEvent::Audio(change) => {
                return crate::playback::interruption::on_change(ui, surface, change);
            }
            PlayerEvent::Pacing(pacing) => {
                if surface == 0 && stream.accepts_native(Some(pacing.token)) {
                    crate::root::rate_match::pacing(ui, &pacing);
                }
                return crate::playback::pacing::on_pacing(stream, surface, pacing);
            }
            PlayerEvent::FirstRender { token } => {
                #[cfg(feature = "test-support")]
                crate::wiring::performance_probe::rendered(ui, surface, token);
                if token == stream.token.get_untracked() {
                    if surface == 0 {
                        crate::kit::startup::mark("video rendered");
                        player.finish_startup();
                    }
                    if stream.render_logged.get_untracked() != token {
                        stream.render_logged.set(token);
                        log::info!("iptv player {surface} {}: {token}", kind.wire());
                    }
                }
                return;
            }
            PlayerEvent::State(state) => {
                if surface == 0
                    && state == iptv_core::playback::PlayerState::Ready
                    && (!crate::host::ANDROID
                        || stream
                            .tracks
                            .with_untracked(|t| t.video.is_empty() && !t.audio.is_empty()))
                {
                    player.finish_startup();
                }
                crate::playback::player::on_state(ui, surface, state);
                state.name().to_owned()
            }
            PlayerEvent::Size { width, height } => {
                stream.size.set(Some((width as u32, height as u32)));
                if surface == 0 {
                    crate::kit::startup::mark("video size");
                }
                format!("{width}×{height}")
            }
            PlayerEvent::Error { code, http } => {
                crate::playback::player::on_error(ui, surface, &code, http);
                format!("error {code}")
            }
        };
        self.report(surface, kind, status);
    }
}

/// What the native player is given of `source`.
fn native_source(
    source: &iptv_core::playback::PlaySource,
    token: u64,
    live: bool,
    reconnect: bool,
) -> SourceProps {
    SourceProps {
        url: source.url.clone(),
        public_only: source.public_only,
        allow_https_downgrade: source.allow_https_downgrade,
        headers: source.headers.iter().cloned().collect(),
        clear_keys: source.clear_keys.clone(),
        token,
        live,
        reconnect,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use nsh_core::element::{Runtime, create_root};

    use super::*;

    #[test]
    fn the_native_player_gets_every_part_of_a_source() {
        use iptv_core::playback::PlaySource;
        let bare = native_source(&PlaySource::new("http://a.example.test/"), 1, false, false);
        assert!(bare.clear_keys.is_empty() && bare.headers.is_empty());

        let mut source = PlaySource::new("http://a.example.test/")
            .with_headers(&[("X-Synthetic".into(), "fixture".into())]);
        source.public_only = !bare.public_only;
        source.allow_https_downgrade = !bare.allow_https_downgrade;
        assert!(source.clear_keys.insert(&"0".repeat(32), &"1".repeat(32)));
        let sent = native_source(&source, 7, true, true);
        assert_eq!(sent.url, source.url);
        assert_eq!(sent.clear_keys, source.clear_keys);
        assert_eq!(sent.headers["X-Synthetic"], "fixture");
        assert_ne!(sent.public_only, bare.public_only);
        assert_ne!(sent.allow_https_downgrade, bare.allow_https_downgrade);
        assert_eq!((sent.token, sent.live, sent.reconnect), (7, true, true));
    }

    #[test]
    fn live_channel_facts_short_circuit_when_missing_or_catchup() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let ui = Owner::current();
            crate::stores::window::FixtureStores::default().provide();
            assert!(live_surface(ui).is_none());
            assert_eq!(
                live_surface(ui).and_then(PlaybackFacts::playing_channel),
                None
            );

            let (player, _) = build_player_store();
            crate::stores::window::FixtureStores::default()
                .with(player)
                .provide();

            let catchup = Playback::CatchUp {
                start: 60,
                offset: 15,
                window: None,
            };
            player.command(PlayerCommand::SetPlayback(catchup));
            player.command(PlayerCommand::SetPlaying(Some(1)));

            let live_runs = Rc::new(Cell::new(0usize));
            let live_runs_in = Rc::clone(&live_runs);
            let live = computed(move || {
                live_runs_in.set(live_runs_in.get() + 1);
                live_surface(ui).is_some()
            });

            let channel_runs = Rc::new(Cell::new(0usize));
            let channel_runs_in = Rc::clone(&channel_runs);
            let live_channel = computed(move || {
                channel_runs_in.set(channel_runs_in.get() + 1);
                live_surface(ui).and_then(PlaybackFacts::playing_channel)
            });

            assert!(!live.get());
            assert_eq!(live_channel.get(), None);
            assert_eq!(live_runs.get(), 1);
            assert_eq!(channel_runs.get(), 1);

            // While in CatchUp, channel changes must not wake either computed.
            player.command(PlayerCommand::SetPlaying(Some(2)));
            assert!(!live.get());
            assert_eq!(live_channel.get(), None);
            assert_eq!(live_runs.get(), 1);
            assert_eq!(channel_runs.get(), 1);

            // Returning to Live wakes both and tracks channel updates.
            player.command(PlayerCommand::SetPlayback(Playback::Live));
            assert!(live.get());
            assert_eq!(live_channel.get(), Some(2));
            assert_eq!(live_runs.get(), 2);
            assert_eq!(channel_runs.get(), 2);

            player.command(PlayerCommand::SetPlaying(Some(3)));
            assert!(live.get());
            assert_eq!(live_channel.get(), Some(3));
            assert_eq!(live_runs.get(), 2, "live_surface must not track playing");
            assert_eq!(channel_runs.get(), 3);

            player.command(PlayerCommand::SetPlaying(None));
            assert_eq!(live_channel.get(), None);
        });
        owner.dispose();
    }
}
