//! Intent handling for the Cast picker and remote.
use crate::{
    Playback, Ui,
    kit::i18n::{tr, trf},
    kit::toast::notify,
    wiring::navigation::{ChooserKind, close_chooser, open_chooser, show_cast_receivers},
    wiring::runtime_owner::{runtime, schedule},
};
use iptv_core::{
    capabilities::FormFactor,
    cast::{Command, Controls, Error, NetworkProtocol, Receiver, RemoteState, Target},
};
use iptv_presentation::cast::{Prompt, State};
use iptv_runtime::model::{ResolveFailure, StreamPurpose};
use nsh_core::prelude::{Memo, Signal, Stored, computed, set_timeout, signal, stored};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(crate) struct CastUi {
    pub(crate) state: Signal<State>,
    pub(crate) busy: Memo<bool>,
    /// The viewer's Play or Pause waiting for the cast to settle.
    pub(crate) paused_intent: Memo<Option<bool>>,
    pub(crate) controls: Memo<Controls>,
    pub(crate) picker_open: Memo<bool>,
    pub(crate) discovering: Memo<bool>,
    pub(crate) remote: Memo<bool>,
    pub(crate) prompt: Memo<Option<Prompt>>,
    pub(crate) pairing: Stored<Option<iptv_runtime::cast::PairingRequest>>,
    /// Apple's route detector found AirPlay destinations (macOS).
    pub(crate) airplay_routes: Signal<bool>,
    /// Bumped to open Apple's AirPlay menu from a key or the remote, which
    /// reach Patina's control rather than Apple's button (`airplay::overlay`).
    pub(crate) airplay_menu: Signal<u64>,
    /// The last scan, tagged with the AirPlay setting it ran under: the host
    /// drops its routes when that setting changes, so older entries cannot start.
    pub(crate) cached_receivers: Stored<(bool, Vec<Receiver>)>,
    /// Receiver IDs evicted as unreachable while a discovery scan may still be
    /// in flight, so the completing scan cannot restore a stale observation.
    pub(crate) evicted_receivers: Stored<std::collections::HashSet<String>>,
    pub(crate) external: crate::playback::external_player::ExternalUi,
}

/// Whether a cast handoff is in flight (for tests). The play bar's Cast
/// control shows it only while the bar shows, and the bar hides on its own.
#[cfg(feature = "test-support")]
pub fn busy_now() -> bool {
    BUSY.load(std::sync::atomic::Ordering::Relaxed)
}
#[cfg(feature = "test-support")]
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl CastUi {
    pub(crate) fn new() -> Self {
        let state = signal(State::default());
        let busy = computed(move || state.with(|state| state.busy));
        #[cfg(feature = "test-support")]
        nsh_core::prelude::effect(move || {
            BUSY.store(busy.get(), std::sync::atomic::Ordering::Relaxed);
        });
        Self {
            state,
            busy,
            paused_intent: computed(move || state.with(|state| state.paused_intent)),
            controls: computed(move || state.with(|state| state.controls)),
            picker_open: computed(move || state.with(|state| state.picker_open)),
            discovering: computed(move || state.with(|state| state.discovering)),
            remote: computed(move || state.with(|state| state.remote)),
            prompt: computed(move || state.with(State::prompt)),
            pairing: stored(None),
            airplay_routes: signal(false),
            airplay_menu: signal(0),
            cached_receivers: stored((false, Vec::new())),
            evicted_receivers: stored(std::collections::HashSet::new()),
            external: crate::playback::external_player::ExternalUi::new(),
        }
    }
}

pub(crate) fn available(ui: Ui) -> bool {
    runtime().cast_available()
        && crate::wiring::device::host().form_factor != FormFactor::Tv
        && ui.playback.player_surface == 0
        && !crate::playback::multiview::is_open(ui.playback)
        && !crate::playback::pip::in_window(ui.playback)
        && (ui.cast.remote.get()
            || (ui.playback.playing.get().is_some()
                && ui.playback.playback.get() == Playback::Live))
}

pub(crate) fn local_blocked(cast: crate::screens::casting::CastUi) -> bool {
    if cast.remote.get_untracked() || cast.busy.get_untracked() {
        notify(tr("Stop casting before starting local playback."));
        true
    } else {
        false
    }
}

pub(crate) fn open(ui: Ui) {
    discover(ui);
}
pub(super) fn discover(ui: Ui) {
    if ui.cast.discovering.get_untracked() {
        return;
    }
    let airplay = crate::wiring::settings::flag(iptv_settings::keys::AIRPLAY_CASTING);
    let cached = ui.cast.cached_receivers.with(|(scanned_with, cached)| {
        if (crate::host::LINUX || crate::host::WINDOWS) && *scanned_with != airplay {
            Vec::new()
        } else {
            cached.clone()
        }
    });
    show_cast_receivers(ui, cached.clone());
    if !runtime().network_cast_available() {
        return;
    }
    ui.cast
        .evicted_receivers
        .replace(std::collections::HashSet::new());
    ui.cast.state.update(|state| state.discovering = true);
    let channel = ui.playback.player.main().key.get_untracked();
    let showing = move || {
        ui.screens.chooser.with_untracked(|open| {
            open.as_ref()
                .is_some_and(|open| open.kind == ChooserKind::Cast)
        }) && channel == ui.playback.player.main().key.get_untracked()
            && available(ui)
    };
    crate::wiring::tasks::spawn_in_app(async move {
        // List receivers as they answer. Until the scan completes, keep the
        // previous scan's entries that have not answered yet.
        let result = runtime()
            .cast_receivers_progressively(|found| {
                if showing() {
                    show_cast_receivers(ui, merge_found(found, &cached));
                }
            })
            .await;
        ui.cast.state.update(|state| state.discovering = false);
        if let Ok(mut receivers) = result {
            ui.cast.evicted_receivers.with(|evicted| {
                if !evicted.is_empty() {
                    receivers.retain(|receiver| !evicted.contains(&receiver.id));
                }
            });
            ui.cast
                .cached_receivers
                .replace((airplay, receivers.clone()));
            if showing() {
                show_cast_receivers(ui, receivers);
            }
        }
    });
}
/// Receivers found so far, followed by earlier ones that have not answered yet.
fn merge_found(mut found: Vec<Receiver>, previous: &[Receiver]) -> Vec<Receiver> {
    let missing: Vec<Receiver> = previous
        .iter()
        .filter(|receiver| !found.iter().any(|seen| seen.id == receiver.id))
        .cloned()
        .collect();
    found.extend(missing);
    found
}
/// While a handoff connects, the picker marks its receiver rather than this device.
pub(crate) fn destination_selected(cast: CastUi, value: &str) -> bool {
    if let Some(connecting) = cast.state.with(|state| state.connecting.clone()) {
        return value == connecting;
    }
    match runtime().cast_target() {
        None => value == "local",
        Some((Target::Network(receiver), _)) => value == receiver.id,
        Some((Target::AirPlay, _)) => false, // Selection is shown by Apple's named-device picker.
    }
}
pub(crate) fn play_here(ui: Ui) {
    if ui.cast.busy.get_untracked() {
        let owner = runtime();
        owner.cancel_stream_resolution(StreamPurpose::Cast);
        let ticket = if ui.cast.remote.get_untracked() {
            // Let an outstanding command finish on the current receiver.
            owner.cast_intent()
        } else {
            // The native port may not have begun preparing a generation yet.
            // Invalidate the runtime intent as well as any active native wait.
            let ticket = owner.next_cast_intent();
            owner.cancel_pending_native_cast();
            ticket
        };
        ui.cast.state.update(|state| {
            state.local_pending = Some(ticket);
            state.connecting = None;
        });
    } else if ui.cast.remote.get_untracked() {
        control(ui, Command::Stop, true);
    }
}
pub(crate) fn select(ui: Ui, receiver: Receiver) {
    if runtime().cast_target().is_some_and(
        |(target, _)| matches!(target, Target::Network(current) if current.id == receiver.id),
    ) {
        play_here(ui);
        return;
    }
    if receiver.protocol == NetworkProtocol::AirPlay
        && crate::host::airplay_firewall_notice()
        && !ui.cast.busy.get_untracked()
        && !runtime().airplay_firewall_acknowledged()
    {
        crate::screens::cast_pairing::show_airplay_setup(ui.cast, Some(receiver));
        return;
    }
    if let Some(channel) = ui.playback.playing.get_untracked() {
        start(ui, channel, Target::Network(receiver));
    }
}
pub(crate) fn select_airplay(ui: Ui) {
    if runtime().native_cast_available()
        && !ui.cast.busy.get_untracked()
        && !runtime()
            .cast_target()
            .is_some_and(|(target, _)| target == Target::AirPlay)
        && let Some(channel) = ui.playback.playing.get_untracked()
    {
        start(ui, channel, Target::AirPlay);
    }
}
pub(crate) fn change(ui: Ui, channel: usize) -> bool {
    if let Some((receiver, _)) = runtime().cast_target() {
        start(ui, channel, receiver);
        true
    } else {
        false
    }
}
fn start(ui: Ui, channel: usize, receiver: Target) {
    if ui.cast.busy.get_untracked() {
        return;
    }
    let airplay = receiver == Target::AirPlay;
    let guide = schedule();
    let Some(key) = guide.channel_key(channel) else {
        return;
    };
    let Some((epg, local)) = iptv_guide::combined::epg_channel(&*guide, channel) else {
        return;
    };
    let Some(authority) = iptv_runtime::Runtime::playback_authority(&*guide, channel) else {
        return;
    };
    let resolution = epg.resolve(
        local,
        None,
        iptv_runtime::time::playback_clock(crate::guide::clock::wall_unix(), None),
    );
    let context = iptv_runtime::Runtime::playback_context(&*guide, channel);
    let Some(target) = crate::screens::parental_view::live_target(ui.app, channel) else {
        return;
    };
    let owner = runtime();
    let previous = owner
        .cast_target()
        .map(|(_, key)| key)
        .or_else(|| ui.playback.player.main().key.get_untracked());
    let old_paused = ui.playback.paused.get_untracked();
    let ticket = owner.next_cast_intent();
    let current = move || runtime().cast_intent_current(ticket);
    ui.cast.state.update(|state| {
        state.busy = true;
        state.provider_stop_unconfirmed = false;
        state.connecting = match &receiver {
            Target::Network(network) => Some(network.id.clone()),
            Target::AirPlay => None,
        };
    });
    if let Target::Network(network) = &receiver {
        notify(&trf(
            "Connecting to {name}…",
            &[("name", (&network.name).into())],
        ));
    }
    if airplay && runtime().native_cast_view().is_none() {
        open_chooser(ui, ChooserKind::AirPlay);
    }
    crate::wiring::tasks::spawn_in_app(async move {
        let mut retired = false;
        let mut transferred = false;
        let mut evict_unavailable = false;
        let result = async {
            let check = || async {
                let grant = owner
                    .authorize_cast_playback(authority.clone())
                    .await
                    .ok()
                    .flatten()
                    .ok_or(Error::Denied)?;
                if !current() || !grant.is_current() {
                    return Err(Error::Denied);
                }
                Ok(grant)
            };
            check().await?;
            if !current() || pending_stop_current(ui.cast) || pending_local_current(ui.cast) {
                return Err(Error::Cancelled);
            }
            let mut source = owner
                .resolve_stream(StreamPurpose::Cast, resolution, context)
                .await
                .map_err(|failure| match failure {
                    ResolveFailure::Cancelled => Error::Cancelled,
                    ResolveFailure::Unavailable => Error::Unsupported,
                    ResolveFailure::Network
                    | ResolveFailure::TimedOut
                    | ResolveFailure::Portal(_) => Error::Unavailable,
                })?;
            check().await?;
            owner.apply_user_agent(&mut source.headers);
            // Revalidate network identity while an existing cast still owns
            // its relay. Preparing this connection does not bind the new relay.
            let prepared = if let Target::Network(network) = &receiver {
                let grant = check().await?;
                let pairing = crate::screens::cast_pairing::prompt(ui.cast, ticket);
                let prepared = owner
                    .prepare_cast(
                        ticket,
                        network.clone(),
                        iptv_runtime::cast::Source {
                            media: source.clone(),
                            format: owner.viewing_cast_format(&source, &authority),
                        },
                        &authority,
                        grant,
                        pairing,
                    )
                    .await;
                crate::screens::cast_pairing::close_for(ui.cast, ticket);
                let prepared = prepared.inspect_err(|error| {
                    evict_unavailable = *error == Error::Unavailable;
                })?;
                check().await?;
                Some(prepared)
            } else {
                None
            };
            if let Some((current, _)) = owner.cast_target() {
                if airplay && current == Target::AirPlay {
                    owner.replace_native_cast().await?;
                } else {
                    // The same receiver keeps its application for the next load.
                    let same = matches!(
                        (&current, &receiver),
                        (Target::Network(old), Target::Network(new)) if old.id == new.id
                    );
                    let result = if same {
                        owner.replace_network_cast().await
                    } else {
                        owner.cast_command(Command::Stop).await
                    };
                    match result {
                        Err(Error::StopUnconfirmed) => report(Error::StopUnconfirmed),
                        Err(Error::ProviderStopUnconfirmed) => {
                            ui.cast.state.update(|state| state.remote = false);
                            ui.playback.playing.set(None);
                            return Err(Error::ProviderStopUnconfirmed);
                        }
                        result => result?,
                    }
                }
                retired = true;
                ui.cast.state.update(|state| state.remote = false);
            }
            let prepared = match prepared {
                Some(prepared) => prepared,
                None => owner.prepare_native_cast(source).await?,
            };
            let grant = check().await?;
            let claim = owner
                .reserve_cast_viewing(iptv_library::SourceId(authority.source()))
                .ok_or(Error::Busy)?;
            ui.playback.paused.set(true);
            let prepared = owner.load_cast(ticket, prepared, grant).await?;
            check().await?;
            // A multiview session (its grid waiting while one tile plays
            // full screen) ends with the main player: its other tiles
            // would stream on, and Back would bring the grid over the cast.
            crate::playback::multiview::close(ui);
            crate::playback::player::stop_for_handoff(ui, &target);
            transferred = true;
            retired = true;
            owner.retire_viewing_inputs(0).await;
            let grant = check().await?;
            let paused = owner
                .admit_cast(
                    ticket,
                    prepared,
                    iptv_runtime::cast::Destination {
                        receiver: receiver.clone(),
                        key: key.clone(),
                        authority: authority.clone(),
                    },
                    claim,
                    grant,
                )
                .await
                .inspect_err(|error| {
                    evict_unavailable = *error == Error::Unavailable;
                })?;
            if !current() {
                if owner.cast_command(Command::Stop).await.is_err() {
                    monitor(ui, ticket);
                }
                // Active owns the transferred grant until clear_cast retires it.
                transferred = false;
                return Err(Error::Denied);
            }
            ui.playback.player.main().key.set(Some(key.clone()));
            ui.playback.playing.set(schedule().find_channel(&key));
            ui.cast
                .state
                .update(|state| state.controls = owner.cast_controls().unwrap_or(Controls::NONE));
            ui.cast.state.update(|state| state.remote = true);
            ui.playback.paused.set(paused);
            monitor(ui, ticket);
            Ok(())
        }
        .await;
        if airplay && result.is_err() {
            owner.flush_native_cast().await;
        }
        ui.cast.state.update(|state| {
            state.busy = false;
            state.connecting = None;
        });
        if let Err(e) = result {
            if evict_unavailable && let Target::Network(ref unavailable) = receiver {
                let updated = ui.cast.cached_receivers.with(|(scanned_with, cached)| {
                    let mut cached = cached.clone();
                    cached.retain(|entry| entry.id != unavailable.id);
                    (*scanned_with, cached)
                });
                ui.cast.cached_receivers.replace(updated);
                let evicted = ui.cast.evicted_receivers.with(|evicted| {
                    let mut evicted = evicted.clone();
                    evicted.insert(unavailable.id.clone());
                    evicted
                });
                ui.cast.evicted_receivers.replace(evicted);
            }
            let returning_local = pending_local_current(ui.cast);
            if matches!(e, Error::PairingIdentityChanged | Error::PairingInvalid)
                && current()
                && let Target::Network(receiver) = receiver
            {
                crate::screens::cast_pairing::offer_forget(ui.cast, ticket, receiver, e);
            } else if !returning_local || e == Error::ProviderStopUnconfirmed {
                report(e);
                if crate::host::LINUX
                    && current()
                    && let Some(peer_ip) = owner.cast_last_peer_ip()
                {
                    match e {
                        Error::NoRequest { relay_port } => {
                            crate::screens::cast_pairing::show_firewall_blocked(
                                ui.cast,
                                peer_ip,
                                Some(relay_port),
                                None,
                            );
                        }
                        Error::AirPlayTiming { port } => {
                            crate::screens::cast_pairing::show_firewall_blocked(
                                ui.cast,
                                peer_ip,
                                None,
                                Some(port),
                            );
                        }
                        _ => {}
                    }
                }
            }

            if retired && (pending_stop_current(ui.cast) || e == Error::ProviderStopUnconfirmed) {
                // Preserve Stop and avoid starting a second input while a TV may
                // still be fetching directly from the provider.
                ui.playback.playing.set(None);
            } else if current() || returning_local {
                ui.playback.paused.set(old_paused);
                if retired
                    && let Some(ch) = previous
                        .as_deref()
                        .and_then(|key| schedule().find_channel(key))
                {
                    ui.playback.playing.set(None);
                    #[cfg(feature = "test-support")]
                    let _prep_hint =
                        iptv_runtime::Runtime::source_preparation_hint(0, "cast_return");
                    ui.play(ch, Playback::Live);
                    if ui.playback.playing.get_untracked() == Some(ch) {
                        ui.playback.paused.set(old_paused);
                    }
                    if transferred
                        && ui.playback.playing.get_untracked() == Some(ch)
                        && crate::screens::parental_view::live_target(ui.app, ch).as_ref()
                            == Some(&target)
                    {
                        transferred = false;
                    }
                }
            }
            if e == Error::ProviderStopUnconfirmed {
                ui.cast
                    .state
                    .update(|state| state.provider_stop_unconfirmed = true);
            }
            if transferred {
                owner.parental_end_transfer(&target);
            }
        }
        if ui.screens.chooser.with_untracked(|open| {
            open.as_ref()
                .is_some_and(|open| matches!(open.kind, ChooserKind::AirPlay | ChooserKind::Cast))
        }) {
            close_chooser(ui);
        }
        finish_pending_stop(ui);
    });
}
fn monitor(ui: Ui, ticket: u64) {
    let _timer = set_timeout(Duration::from_secs(3), move || {
        if runtime().active_cast_ticket() != Some(ticket) {
            return;
        }
        crate::wiring::tasks::spawn_in_app(async move {
            match runtime().poll_cast(ticket).await {
                ended @ (Ok(RemoteState::Ended)
                | Err(Error::StopUnconfirmed | Error::ProviderStopUnconfirmed))
                    if runtime().cast_target().is_none() && ui.cast.remote.get_untracked() =>
                {
                    let unconfirmed = ended == Err(Error::ProviderStopUnconfirmed);
                    ui.cast.state.update(|state| {
                        state.remote = false;
                        state.provider_stop_unconfirmed = unconfirmed;
                    });
                    ui.playback.playing.set(None);
                    if let Err(error) = ended {
                        report(error);
                    }
                    if !unconfirmed && !ui.cast.busy.get_untracked() {
                        open_chooser(ui, ChooserKind::CastEnded);
                    }
                }
                Ok(state) => {
                    if runtime().active_cast_ticket() == Some(ticket) {
                        if let Some(controls) = runtime().cast_controls() {
                            ui.cast.state.update(|state| state.controls = controls);
                        }
                        if matches!(state, RemoteState::Playing | RemoteState::Paused) {
                            ui.playback.paused.set(state == RemoteState::Paused);
                        }
                        monitor(ui, ticket);
                    }
                }
                Err(_) if runtime().active_cast_ticket() == Some(ticket) => monitor(ui, ticket),
                Err(_) => {}
            }
        });
    });
}
/// The pause state Play/Pause shows: the viewer's latest Play or Pause
/// while a handoff or remote command is in flight, else the player's own.
pub(crate) fn paused(cast: CastUi, playback: crate::PlaybackUi) -> bool {
    cast.paused_intent
        .get()
        .unwrap_or_else(|| playback.paused.get())
}
/// [`paused`] for an input handler.
pub(crate) fn paused_now(cast: CastUi, playback: crate::PlaybackUi) -> bool {
    cast.state
        .with_untracked(|state| state.paused_intent)
        .unwrap_or_else(|| playback.paused.get_untracked())
}
/// While a handoff or remote command is in flight, keeps the viewer's Play
/// or Pause for when it settles (in [`finish_pending_stop`]) instead of
/// losing it. Returns whether the press waits for that: a remote one does,
/// while this device's player, until a handoff takes it, also pauses or
/// plays now.
pub(crate) fn hold_paused(cast: CastUi, paused: bool) -> bool {
    if !cast.busy.get_untracked() {
        return false;
    }
    cast.state
        .update(|state| state.paused_intent = Some(paused));
    cast.remote.get_untracked()
}
pub(crate) fn set_paused(ui: Ui, paused: bool) {
    let command = if paused {
        Command::Pause
    } else {
        Command::Play
    };
    if ui.playback.paused.get_untracked() != paused && supports(ui, command) {
        control(ui, command, false);
    }
}
pub(crate) fn supports(ui: Ui, command: Command) -> bool {
    !ui.cast.remote.get() || ui.cast.controls.with(|controls| controls.supports(command))
}
pub(crate) fn stop(ui: Ui) {
    runtime().cancel_stream_resolution(StreamPurpose::Cast);
    control(ui, Command::Stop, false);
}
fn control(ui: Ui, command: Command, resume_local: bool) {
    let paused = match command {
        Command::Pause => Some(true),
        Command::Play => Some(false),
        _ => None,
    };
    if ui.cast.busy.get_untracked() {
        // Play and Pause wait in `hold_paused` instead.
        if command == Command::Stop && !resume_local {
            runtime().cancel_stream_resolution(StreamPurpose::Cast);
            ui.cast
                .state
                .update(|state| state.stop_pending = Some(runtime().cast_intent()));
        }
        return;
    }
    let Some((_, key)) = runtime().cast_target() else {
        return;
    };
    ui.cast.state.update(|state| {
        state.busy = true;
        if paused.is_some() {
            state.paused_intent = paused;
        }
    });
    crate::wiring::tasks::spawn_in_app(async move {
        let result = runtime().cast_command(command).await;
        ui.cast.state.update(|state| {
            state.busy = false;
            // Answered, or reported: only a later, different press is left.
            if paused.is_some() && state.paused_intent == paused {
                state.paused_intent = None;
            }
        });
        match result {
            Ok(()) | Err(Error::StopUnconfirmed | Error::ProviderStopUnconfirmed)
                if command == Command::Stop =>
            {
                // The monitor may already have reported this result and cleared the cast.
                if ui.cast.remote.get_untracked()
                    && let Err(error) = result
                {
                    report(error);
                }
                ui.cast.state.update(|state| {
                    state.remote = false;
                    state.provider_stop_unconfirmed |=
                        result == Err(Error::ProviderStopUnconfirmed);
                });
                ui.playback.playing.set(None);
                if resume_local
                    && result != Err(Error::ProviderStopUnconfirmed)
                    && !pending_stop_current(ui.cast)
                    && let Some(ch) = schedule().find_channel(&key)
                {
                    #[cfg(feature = "test-support")]
                    let _prep_hint =
                        iptv_runtime::Runtime::source_preparation_hint(0, "cast_return");
                    ui.play(ch, Playback::Live);
                }
            }
            _ if command != Command::Stop && !ui.cast.remote.get_untracked() => {
                // The monitor ended the cast meanwhile and, this command
                // being busy, left its Play here unasked (a Stop queued
                // meanwhile wants nothing here).
                if ui.playback.playing.get_untracked().is_none()
                    && !pending_stop_current(ui.cast)
                    && !ui
                        .cast
                        .state
                        .with_untracked(|state| state.provider_stop_unconfirmed)
                {
                    open_chooser(ui, ChooserKind::CastEnded);
                }
            }
            Ok(()) => ui.playback.paused.set(command == Command::Pause),
            Err(e) => report(e),
        }
        finish_pending_stop(ui);
    });
}
fn pending_stop_current(cast: crate::screens::casting::CastUi) -> bool {
    cast.state
        .with_untracked(|state| state.stop_pending)
        .is_some_and(|ticket| runtime().cast_intent_current(ticket))
}
fn pending_local_current(cast: crate::screens::casting::CastUi) -> bool {
    cast.state
        .with_untracked(|state| state.local_pending)
        .is_some_and(|ticket| runtime().cast_intent_current(ticket))
}
pub(crate) fn finish_pending_stop(ui: Ui) {
    let stop_requested = pending_stop_current(ui.cast);
    ui.cast.state.update(|state| state.stop_pending = None);
    let local = pending_local_current(ui.cast)
        && !ui
            .cast
            .state
            .with_untracked(|state| state.provider_stop_unconfirmed);
    ui.cast.state.update(|state| state.local_pending = None);
    if ui.cast.remote.get_untracked() {
        if stop_requested {
            stop(ui);
        } else if local {
            close_chooser(ui);
            control(ui, Command::Stop, true);
        }
    } else if local
        && !stop_requested
        && ui.playback.playing.get_untracked().is_none()
        && let Some(key) = ui.playback.player.main().key.get_untracked()
        && let Some(channel) = schedule().find_channel(&key)
    {
        // The monitor retired the cast while its last command was still pending.
        if ui.screens.chooser.with_untracked(|open| {
            open.as_ref().is_some_and(|open| {
                matches!(
                    open.kind,
                    ChooserKind::Cast | ChooserKind::AirPlay | ChooserKind::CastEnded
                )
            })
        }) {
            close_chooser(ui);
        }
        #[cfg(feature = "test-support")]
        let _prep_hint = iptv_runtime::Runtime::source_preparation_hint(0, "cast_return");
        ui.play(channel, Playback::Live);
    }
    // Once nothing is in flight (a queued Stop or Play here may be now),
    // the viewer's latest Play or Pause goes to whichever player then plays:
    // the receiver, or this device's after a return or a failed handoff.
    // After a Stop nothing plays to apply it to.
    if !ui.cast.busy.get_untracked()
        && let Some(paused) = ui.cast.state.with_untracked(|state| state.paused_intent)
    {
        ui.cast.state.update(|state| state.paused_intent = None);
        if ui.playback.playing.get_untracked().is_some() {
            crate::playback::player::set_paused(ui, paused);
        }
    }
}
pub(crate) fn volume(ui: Ui, command: Command) -> bool {
    if !ui.cast.remote.get_untracked() {
        return false;
    }
    if supports(ui, command) {
        crate::wiring::tasks::spawn_in_app(async move {
            if let Err(error) = runtime().cast_command(command).await {
                report(error);
            }
        });
    }
    true
}
fn report(error: Error) {
    log::debug!("cast operation result: {error:?}");
    match error {
        Error::Cancelled => {}
        Error::NoRequest { relay_port } => notify(&trf(
            "The TV did not request the stream. Allow TCP port {port} from the TV in your firewall and check Wi-Fi client isolation.",
            &[("port", relay_port.into())],
        )),
        Error::AirPlayTiming { port } => notify(&trf(
            "AirPlay timing did not arrive. Allow UDP port {port} from the receiver.",
            &[("port", port.into())],
        )),
        Error::AirPlayTimingSocket { port: Some(port) } => notify(&trf(
            "AirPlay UDP timing failed on port {port}.",
            &[("port", port.into())],
        )),
        Error::AirPlayTimingSocket { port: None } => {
            notify(tr("Could not start AirPlay UDP timing."))
        }
        Error::AirPlayRelayAddress => {
            notify(tr("Patina cannot relay through a link-local IPv6 address."))
        }
        Error::InvalidAirPlayTimingPort => {
            notify(tr("Choose an AirPlay UDP timing port from 1 to 65535."))
        }
        Error::PairingRejected => notify(tr(
            "AirPlay pairing was denied or the code expired. Try again.",
        )),
        Error::PairingStorage => notify(tr("Could not access the AirPlay pairing.")),
        Error::PairingInvalid => notify(tr("The saved AirPlay pairing is invalid.")),
        Error::PairingIdentityChanged => notify(tr("The AirPlay receiver identity changed.")),
        Error::Unavailable | Error::Refused | Error::Unknown => {
            notify(tr("Could not start playback on the selected device."))
        }
        Error::Busy => notify(tr("No provider connection is available.")),
        Error::Denied => notify(tr("Playback is no longer authorized.")),
        Error::Unsupported => notify(tr("This channel cannot be cast.")),
        Error::StopUnconfirmed | Error::ProviderStopUnconfirmed => {
            notify(tr("Could not confirm that the TV stopped playback."))
        }
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    use nsh_core::prelude::*;

    #[component]
    fn CastProjections() -> impl IntoElement {
        let cast = CastUi::new();
        let remote_updates = signal(0);
        effect(move || {
            cast.remote.get();
            cast.controls.get();
            untracked(|| remote_updates.update(|updates| *updates += 1));
        });
        view()
            .child(text(move || {
                format!("Remote updates {}", remote_updates.get())
            }))
            .child(text(move || {
                format!("Discovery {}", cast.discovering.get())
            }))
            .child(
                view()
                    .label("Start discovery")
                    .h(px(40.0))
                    .on_press(move || cast.state.update(|state| state.discovering = true)),
            )
            .child(
                view()
                    .label("Connect remotely")
                    .h(px(40.0))
                    .on_press(move || cast.state.update(|state| state.remote = true)),
            )
    }

    #[test]
    fn receiver_discovery_does_not_notify_remote_controls() {
        let mut app = nsh_testing::Headless::start(nsh_engine::EngineConfig::new(
            nsh_core::element::Root::of::<CastProjections>(),
        ))
        .unwrap();
        app.wait_for("text:Remote updates 1").unwrap();
        app.press("label:Start discovery").unwrap();
        app.wait_for("text:Discovery true").unwrap();
        assert!(app.screen().matches("text:Remote updates 1").unwrap());
        app.press("label:Connect remotely").unwrap();
        app.wait_for("text:Remote updates 2").unwrap();
    }
}
