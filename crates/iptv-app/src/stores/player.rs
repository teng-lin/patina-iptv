//! Core per-window player state store and read-only playback facts.
//!
//! Owns the window's active player surface index, playing channel, live/archive
//! playback mode, and pause/status/seek/pending-zap/touch-zap/interruption
//! signals. Secondary desktop player windows bind to an auxiliary surface's
//! channel signal while keeping per-window pause/seek/zap state independent.

use std::rc::Rc;

use iptv_core::interruption::Interruption;
use iptv_core::playback::PlaySource;
use iptv_player_mpv::{PipProps, SeekProps, SourceProps};
use iptv_presentation::browse_playback::Target as ZapTarget;
use iptv_presentation::interruption::{Interruptions, Response as InterruptionResponse};
use nsh_core::prelude::*;

use crate::Playback;

/// Read-only projection of one window's playback state.
#[derive(Clone, Copy)]
pub(crate) struct PlaybackFacts {
    surface: usize,
    playing: Signal<Option<usize>>,
    playback: Signal<Playback>,
    paused: Signal<bool>,
    stream_key: Signal<Option<String>>,
    main_key: Signal<Option<String>>,
    vod: Signal<Option<(iptv_core::vod::Playing, PlaySource)>>,
    recorded: Signal<Option<(iptv_core::recording::Job, PlaySource)>>,
}

impl PlaybackFacts {
    pub(crate) fn playing_channel(self) -> Option<usize> {
        self.playing.get()
    }

    pub(crate) fn is_playing_live_untracked(self, channel: usize) -> bool {
        self.playing.get_untracked() == Some(channel)
            && self.playback.get_untracked() == Playback::Live
    }

    pub(crate) fn is_paused(self) -> bool {
        self.paused.get()
    }

    pub(crate) fn stream_key(self) -> Option<String> {
        if self.surface == 0 && self.is_on_demand() {
            return None;
        }
        self.stream_key.get()
    }

    pub(crate) fn main_stream_key(self) -> Option<String> {
        self.main_key.get()
    }

    pub(crate) fn main_stream_key_untracked(self) -> Option<String> {
        self.main_key.get_untracked()
    }

    pub(crate) fn can_cast_live(self, pip_in_window: bool, multiview_open: bool) -> bool {
        self.surface == 0
            && !multiview_open
            && !pip_in_window
            && self.playing.get().is_some()
            && self.playback.get() == Playback::Live
    }

    pub(crate) fn is_on_demand(self) -> bool {
        self.recorded.with(Option::is_some) || self.vod.with(Option::is_some)
    }

    pub(crate) fn is_on_demand_untracked(self) -> bool {
        self.recorded.with_untracked(Option::is_some) || self.vod.with_untracked(Option::is_some)
    }

    pub(crate) fn has_active_playback(self) -> bool {
        self.playing.get().is_some() || self.is_on_demand()
    }

    pub(crate) fn has_active_playback_untracked(self) -> bool {
        self.playing.get_untracked().is_some() || self.is_on_demand_untracked()
    }
}

/// Cross-owner hooks for [`PlayerStore`] video surfaces.
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub(crate) struct PlayerHooks {
    pub(crate) surface_rect: Rc<dyn Fn(usize) -> (f32, f32, f32, f32)>,
    pub(crate) source_prop: Rc<dyn Fn(usize) -> Option<SourceProps>>,
    pub(crate) surface_paused: Rc<dyn Fn(usize) -> bool>,
    pub(crate) surface_seek: Rc<dyn Fn(usize) -> Option<SeekProps>>,
    pub(crate) picture_size: Rc<dyn Fn(usize) -> String>,
    pub(crate) video_track: Rc<dyn Fn(usize) -> String>,
    pub(crate) audio_track: Rc<dyn Fn(usize) -> String>,
    pub(crate) text_track: Rc<dyn Fn(usize) -> String>,
    pub(crate) surface_volume: Rc<dyn Fn(usize) -> u8>,
    pub(crate) surface_muted: Rc<dyn Fn(usize) -> bool>,
    pub(crate) surface_audio_delay: Rc<dyn Fn(usize) -> i32>,
    pub(crate) surface_pip: Rc<dyn Fn(usize) -> Option<PipProps>>,
    pub(crate) on_native_event: Rc<dyn Fn(usize, &NativeEvent)>,
}

/// Typed state transitions for [`PlayerStore`].
pub(crate) enum PlayerCommand {
    SetPlaying(Option<usize>),
    SetPlayback(Playback),
    SetPaused(bool),
    TogglePaused,
    SetStatus(String),
    SchedulePendingZap {
        target: ZapTarget,
        touch: bool,
    },
    CancelPendingZap,
    SetSeekTarget(Option<i32>),
    ViewerActed,
    ObservedInterruption {
        paused: bool,
        stream_id: u64,
    },
    StartMainAdmitted {
        channel: usize,
        playback: Playback,
    },
    StartSecondaryAdmitted,
    CastRemoteActivated {
        key: String,
        channel: Option<usize>,
        paused: bool,
    },
}

/// Per-window player state.
#[derive(Clone, Copy)]
pub(crate) struct PlayerStore {
    player_surface: usize,
    playing: Signal<Option<usize>>,
    playback: Signal<Playback>,
    paused: Signal<bool>,
    player_status: Signal<String>,
    pending_zap: Signal<Option<ZapTarget>>,
    touch_zapped: Signal<bool>,
    seek_target: Signal<Option<i32>>,
    interruptions: Signal<Interruptions>,
    stream_key: Signal<Option<String>>,
    main_key: Signal<Option<String>>,
    vod: Signal<Option<(iptv_core::vod::Playing, PlaySource)>>,
    recorded: Signal<Option<(iptv_core::recording::Job, PlaySource)>>,
    hooks: Stored<PlayerHooks>,
}

impl PlayerStore {
    pub(crate) fn new(
        surface: usize,
        playing: Signal<Option<usize>>,
        stream_key: Signal<Option<String>>,
        main_key: Signal<Option<String>>,
        vod: Signal<Option<(iptv_core::vod::Playing, PlaySource)>>,
        recorded: Signal<Option<(iptv_core::recording::Job, PlaySource)>>,
        hooks: PlayerHooks,
    ) -> Self {
        Self {
            player_surface: surface,
            playing,
            playback: signal(Playback::Live),
            paused: signal(false),
            player_status: signal("idle".to_owned()),
            pending_zap: signal(None),
            touch_zapped: signal(false),
            seek_target: signal(None),
            interruptions: signal(Interruptions::default()),
            stream_key,
            main_key,
            vod,
            recorded,
            hooks: stored(hooks),
        }
    }

    pub(crate) fn hooks(&self) -> PlayerHooks {
        self.hooks.with(|h| h.clone())
    }

    pub(crate) fn surface(&self) -> usize {
        self.player_surface
    }

    pub(crate) fn facts(&self) -> PlaybackFacts {
        PlaybackFacts {
            surface: self.player_surface,
            playing: self.playing,
            playback: self.playback,
            paused: self.paused,
            stream_key: self.stream_key,
            main_key: self.main_key,
            vod: self.vod,
            recorded: self.recorded,
        }
    }

    pub(crate) fn playing(&self) -> Option<usize> {
        self.playing.get()
    }

    pub(crate) fn playing_untracked(&self) -> Option<usize> {
        self.playing.get_untracked()
    }

    pub(crate) fn playback(&self) -> Playback {
        self.playback.get()
    }

    pub(crate) fn playback_untracked(&self) -> Playback {
        self.playback.get_untracked()
    }

    pub(crate) fn paused(&self) -> bool {
        self.paused.get()
    }

    pub(crate) fn paused_untracked(&self) -> bool {
        self.paused.get_untracked()
    }

    pub(crate) fn pending_zap(&self) -> Option<ZapTarget> {
        self.pending_zap.get()
    }

    pub(crate) fn pending_zap_untracked(&self) -> Option<ZapTarget> {
        self.pending_zap.get_untracked()
    }

    pub(crate) fn touch_zapped_untracked(&self) -> bool {
        self.touch_zapped.get_untracked()
    }

    pub(crate) fn seek_target(&self) -> Option<i32> {
        self.seek_target.get()
    }

    pub(crate) fn seek_target_untracked(&self) -> Option<i32> {
        self.seek_target.get_untracked()
    }

    pub(crate) fn report_interruption(
        &self,
        interruption: Interruption,
        stream_id: u64,
        playing: bool,
    ) -> Option<InterruptionResponse> {
        let mut response = None;
        self.interruptions
            .update(|p| response = p.report(interruption, stream_id, playing));
        response
    }

    pub(crate) fn command(&self, cmd: PlayerCommand) {
        match cmd {
            PlayerCommand::SetPlaying(channel) => self.playing.set(channel),
            PlayerCommand::SetPlayback(playback) => self.playback.set(playback),
            PlayerCommand::SetPaused(paused) => self.paused.set(paused),
            PlayerCommand::TogglePaused => self.paused.update(|p| *p = !*p),
            PlayerCommand::SetStatus(status) => self.player_status.set(status),
            PlayerCommand::SchedulePendingZap { target, touch } => {
                self.touch_zapped.set(touch);
                self.pending_zap.set(Some(target));
            }
            PlayerCommand::CancelPendingZap => {
                self.pending_zap.set(None);
                self.touch_zapped.set(false);
            }
            PlayerCommand::SetSeekTarget(target) => self.seek_target.set(target),
            PlayerCommand::ViewerActed => {
                self.interruptions.update(Interruptions::viewer_acted);
            }
            PlayerCommand::ObservedInterruption { paused, stream_id } => {
                self.interruptions.update(|p| p.observed(paused, stream_id));
            }
            PlayerCommand::StartMainAdmitted { channel, playback } => {
                self.interruptions.update(Interruptions::viewer_acted);
                self.seek_target.set(None);
                self.vod.set(None);
                self.recorded.set(None);
                self.pending_zap.set(None);
                self.playback.set(playback);
                self.playing.set(Some(channel));
                self.paused.set(false);
            }
            PlayerCommand::StartSecondaryAdmitted => {
                self.interruptions.update(Interruptions::viewer_acted);
                self.playback.set(Playback::Live);
                self.paused.set(false);
            }
            PlayerCommand::CastRemoteActivated {
                key,
                channel,
                paused,
            } => {
                self.main_key.set(Some(key));
                self.playing.set(channel);
                self.paused.set(paused);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noop_hooks() -> PlayerHooks {
        PlayerHooks {
            surface_rect: Rc::new(|_| (0.0, 0.0, 0.0, 0.0)),
            source_prop: Rc::new(|_| None),
            surface_paused: Rc::new(|_| false),
            surface_seek: Rc::new(|_| None),
            picture_size: Rc::new(|_| String::new()),
            video_track: Rc::new(|_| String::new()),
            audio_track: Rc::new(|_| String::new()),
            text_track: Rc::new(|_| String::new()),
            surface_volume: Rc::new(|_| 100),
            surface_muted: Rc::new(|_| false),
            surface_audio_delay: Rc::new(|_| 0),
            surface_pip: Rc::new(|_| None),
            on_native_event: Rc::new(|_, _| {}),
        }
    }

    #[test]
    fn secondary_window_aliases_surface_channel_and_isolates_pause_and_seek() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            let aux_channel = signal(None);
            let main = PlayerStore::new(
                0,
                signal(None),
                signal(None),
                signal(None),
                signal(None),
                signal(None),
                noop_hooks(),
            );
            let aux = PlayerStore::new(
                1,
                aux_channel,
                signal(None),
                signal(None),
                signal(None),
                signal(None),
                noop_hooks(),
            );

            assert_eq!(main.surface(), 0);
            assert_eq!(aux.surface(), 1);

            aux_channel.set(Some(7));
            assert_eq!(aux.playing_untracked(), Some(7));
            assert_eq!(main.playing_untracked(), None);

            aux.command(PlayerCommand::SetPaused(true));
            assert!(aux.paused_untracked());
            assert!(!main.paused_untracked());

            main.command(PlayerCommand::StartMainAdmitted {
                channel: 3,
                playback: Playback::Live,
            });
            assert_eq!(main.playing_untracked(), Some(3));
            assert!(!main.paused_untracked());
            assert_eq!(aux.playing_untracked(), Some(7));
            assert!(aux.paused_untracked());

            let main_facts = main.facts();
            let aux_facts = aux.facts();
            assert!(main_facts.can_cast_live(false, false));
            assert!(!main_facts.can_cast_live(true, false));
            assert!(!main_facts.can_cast_live(false, true));
            assert!(!aux_facts.can_cast_live(false, false));
        });
        owner.dispose();
    }
}
