//! The last channel before the guide: at a cold start the stored source's
//! last channel starts from its one stored row as soon as the store is
//! open ([`early`], from `data::start`), in parallel with reading the
//! catalog and the guide window, as the reference app puts video first.
//! Until the guide arrives the full-screen player plays that stream with
//! no catalog channel behind it (`Ui::playing` is `None`); when the guide
//! is shown, [`adopt`] finds the channel in it by key and makes it the
//! playing channel without opening the stream again.
//!
//! Only streams that resolve without the network start early (M3U, and
//! Xtream with the stored account's details); a Stalker channel, a
//! blocked one, or one the store no longer has starts as before, once the
//! guide is shown (`player::source_ready`).

use crate::playback::player::TuneGroup;
use iptv_core::playback::PlaySource;
use iptv_guide::playback::{Resolution, resolve};
use iptv_library::StoredSource;
use iptv_providers::id::ContentId;
use nsh_core::prelude::Owner;

use crate::{Playback, ViewMode};

/// The stream surface 0 plays before the guide arrived.
#[derive(Clone, Debug, PartialEq)]
pub struct Early {
    /// The channel's content key (finds it in the guide).
    pub key: String,
    group: Option<String>,
    pub source_id: i64,
    pub source: PlaySource,
    pub authority: iptv_guide::playback::ResolutionAuthority,
}

/// Startup, with the store open: starts `stored`'s last channel full
/// screen when it may resume and resolves from the store alone. False
/// when it does not start (the guide's arrival resumes it, if anything).
pub async fn early(ui: nsh_core::prelude::Owner, stored: &StoredSource) -> bool {
    let generation = crate::wiring::runtime_owner::runtime().browser_generation();
    if !crate::wiring::settings::flag(iptv_settings::keys::RESUME_LAST_CHANNEL)
        || crate::root::wizard::is_open_untracked(ui)
        || crate::root::player::playing_untracked(ui).is_some()
        || crate::root::player::player(ui)
            .recorded
            .with_untracked(Option::is_some)
        || crate::root::player::player(ui)
            .vod
            .with_untracked(Option::is_some)
        || !crate::root::player::player(ui).resume.get_untracked()
    {
        return false;
    }
    let Some(context) = iptv_runtime::Runtime::stored_playback_context(&stored.source.config)
    else {
        return false;
    };
    let Some(iptv_runtime::model::LastWatched {
        channel: key,
        group,
    }) = super::load_last_channel(Some(stored.id))
    else {
        return false;
    };
    let id = stored.id;
    let content = ContentId::from_stored(key.clone());
    let row = match iptv_runtime::commands::channel(
        &crate::wiring::runtime_owner::runtime(),
        id,
        content,
    )
    .await
    {
        Ok(Some(row)) if !row.blocked => row,
        Ok(_) => return false,
        Err(e) => {
            log::warn!("iptv player: the last channel's row: {e}");
            return false;
        }
    };
    let Some(player) = crate::root::player::try_player(ui) else {
        return false;
    };
    if crate::wiring::runtime_owner::runtime().browser_generation() != generation
        || crate::root::wizard::is_open_untracked(ui)
        || crate::root::player::playing_untracked(ui).is_some()
        || player.recorded.with_untracked(Option::is_some)
        || player.vod.with_untracked(Option::is_some)
        || !player.resume.get_untracked()
    {
        return false;
    }
    let source = match resolve(Some(&context), &row.channel, None, super::clock(None)) {
        Resolution::Play(source) => source,
        Resolution::StalkerLink(_) | Resolution::Unavailable(_) => return false,
    };
    if !crate::wiring::runtime_owner::runtime().reserve_live_viewing(0, stored.id, &key) {
        return false;
    }
    log::info!("iptv player: resuming the last channel before the guide");
    crate::kit::startup::mark("last channel resolved");
    let main = crate::root::player::player(ui).main();
    let mut session = 0;
    let now = crate::root::shared::now_ms(ui);
    main.health.update(|h| session = h.start(true, now));
    crate::root::player::player(ui).resume.set(false);
    crate::root::player::command(
        ui,
        crate::root::player::PlayerCommand::SetPlayback(Playback::Live),
    );
    let authority = iptv_runtime::Runtime::stored_source_authority(stored).resolve(&row.channel);
    crate::root::player::player(ui).early.set(Some(Early {
        authority: authority.clone(),
        source_id: stored.id.0,
        key,
        group,
        source: source.clone(),
    }));
    super::load_authorized(ui, 0, session, source, Some(authority));
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::EnterFullscreen),
    );
    true
}

/// Whether surface 0 plays an early stream (no catalog channel yet).
pub fn playing(owner: Owner) -> bool {
    crate::root::player::player(owner)
        .early
        .with(Option::is_some)
}

/// The early stream to open again (a retry before the guide arrived).
pub fn source(owner: Owner) -> Option<Early> {
    crate::root::player::player(owner).early.get_untracked()
}

/// The guide is on screen: the early stream's channel becomes the playing
/// channel, found by key, with its channel banner. True when there was an early
/// stream (also when its channel is gone and it stopped).
pub fn adopt(ui: nsh_core::prelude::Owner) -> bool {
    let Some(early) = crate::root::player::player(ui).early.get_untracked() else {
        return false;
    };
    let main = crate::root::player::player(ui).main();
    let Some(channel) = crate::wiring::runtime_owner::schedule().find_channel(&early.key) else {
        log::info!("iptv player: the early channel is not in the guide; stopping");
        crate::root::player::player(ui).early.set(None);
        super::stop(ui);
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToBrowse),
        );
        return true;
    };
    if crate::wiring::runtime_owner::schedule().channel_block(channel)
        != iptv_core::organization::Block::None
    {
        super::stop(ui);
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToBrowse),
        );
        return true;
    }
    // Preparing the early stream already owns this request, even before a
    // native source is published. Adopting its catalog identity keeps that
    // health session and its in-flight preparation.
    let requested = main.source.with_untracked(Option::is_some)
        || main.health.with_untracked(|health| {
            matches!(
                health.phase(),
                iptv_presentation::playback_health::Phase::Resolving
            )
        });
    nsh_core::prelude::batch(|| {
        main.key.set(Some(early.key.clone()));
        crate::root::player::player(ui)
            .history
            .update(|h| h.played(&early.key));
        crate::root::player::command(
            ui,
            crate::root::player::PlayerCommand::SetPlaying(Some(channel)),
        );
        crate::root::player::player(ui).early.set(None);
    });
    crate::guide::favorites::played(&early.key);
    crate::guide::lists::show_resumed(ui, channel, early.group.as_deref());
    if !requested {
        // It closed meanwhile (stopped, or failed for good): start it as
        // the guide has it.
        crate::playback::player::play(ui, channel, Playback::Live, TuneGroup::Saved(early.group));
    }
    if crate::root::chrome::mode_untracked(ui) == ViewMode::Fullscreen {
        crate::root::panels::show_playing(ui);
    }
    true
}
