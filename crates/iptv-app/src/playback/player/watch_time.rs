//! Live watch time is sampled from the native player while it advances.
use crate::{Playback, Ui, ViewMode};
use iptv_core::playback::WatchTime;
use iptv_library::SourceId;
use iptv_presentation::playback_health::Phase;
use nsh_core::{platform::Lifecycle, prelude::*};

#[derive(Clone, Debug)]
pub(super) struct Session {
    token: u64,
    source: SourceId,
    key: String,
    time: WatchTime,
}

impl Session {
    fn save(&mut self) {
        let elapsed_ms = self.time.take_ms();
        if elapsed_ms > 0 {
            crate::wiring::runtime_owner::runtime().add_channel_watch_time(
                self.source,
                self.key.clone(),
                elapsed_ms,
            );
        }
    }
}

pub(crate) fn bind(ui: Ui) {
    let stream = crate::root::player::player(ui.owner).main();
    let eligible = computed(move || {
        (crate::root::chrome::mode(ui.owner) == ViewMode::Fullscreen
            && lifecycle() == Lifecycle::Active
            && crate::root::player::playback(ui.owner) == Playback::Live
            && crate::root::player::playing(ui.owner).is_some()
            && !crate::root::player::paused(ui.owner)
            && stream
                .health
                .with(|health| matches!(health.phase(), Phase::Playing)))
        .then(|| stream.token.get())
    });
    effect(move || {
        let token = eligible.get();
        crate::root::player::player(ui.owner)
            .watching
            .with(|watching| {
                if watching
                    .as_ref()
                    .is_some_and(|session| Some(session.token) == token)
                {
                    return;
                }
                if let Some(mut session) = watching.take() {
                    session.save();
                }
                if let Some(token) = token
                    && let Some(key) = stream.key.get_untracked()
                    && let Some((source, key)) = crate::wiring::data::combined::owner(
                        &crate::wiring::runtime_owner::runtime(),
                        &key,
                    )
                {
                    *watching = Some(Session {
                        source,
                        key,
                        token,
                        time: WatchTime::default(),
                    });
                }
            });
    });

    let guide = computed(move || {
        (crate::root::chrome::mode(ui.owner) != ViewMode::Fullscreen).then(|| {
            let focus = crate::root::guide::focus(ui.owner);
            (focus.group, focus.pane)
        })
    });
    effect(move || {
        if guide.get().is_some() {
            // A mode change can schedule this effect before the playback effect.
            flush(ui.owner);
            crate::wiring::runtime_owner::runtime().refresh_watch_order();
        }
    });
}

pub(crate) fn flush(owner: Owner) {
    if let Some(player) = crate::root::player::try_player(owner)
        && let Some(mut session) = player.watching.replace(None)
    {
        session.save();
    }
}

pub(crate) fn reset(owner: Owner) {
    if let Some(player) = crate::root::player::try_player(owner) {
        player.watching.with(|watching| {
            if let Some(session) = watching {
                session.time = WatchTime::default();
            }
        });
    }
}

pub(crate) fn observe(ui: Ui, surface: usize, position_ms: u64) {
    if surface == 0 && crate::root::player::surface(ui.owner) == 0 {
        crate::root::player::player(ui.owner)
            .watching
            .with(|watching| {
                if let Some(session) = watching
                    && session.token
                        == crate::root::player::player(ui.owner)
                            .main()
                            .token
                            .get_untracked()
                {
                    session.time.sample(ui.now_ms(), position_ms);
                    if session.time.pending_ms() >= 15_000 {
                        session.save();
                    }
                }
            });
    }
}
