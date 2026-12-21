//! Projects the app's effective settings into reactive UI state.

use std::sync::Arc;

use iptv_core::capabilities::FormFactor;
use iptv_presentation::panels::Timeouts;
use iptv_presentation::play_bar::layout::Visibility;
use iptv_settings::{Settings, Target, keys};
use nsh_core::prelude::*;

use crate::wiring::device::Recommended;
use crate::wiring::settings;

/// [`settings::get`], subscribing the calling reactive closure to changes.
pub fn read(owner: Owner) -> Arc<Settings> {
    crate::root::shared::settings_version(owner);
    settings::get()
}

/// How far each desktop player reads ahead: `playback.desktop_buffer` in the
/// player's own terms, so the player never reads settings and the settings
/// never name the player.
pub(crate) fn bind_player_buffer(ui: Owner) -> Signal<iptv_player_mpv::BufferSize> {
    let buffer = signal(iptv_player_mpv::BufferSize::default());
    effect(move || buffer.set(player_buffer(&read(ui))));
    buffer
}

fn player_buffer(settings: &Settings) -> iptv_player_mpv::BufferSize {
    use iptv_player_mpv::BufferSize;
    match settings.choice(keys::DESKTOP_BUFFER, &Target::Global) {
        "low_memory" => BufferSize::LowMemory,
        "large" => BufferSize::Large,
        _ => BufferSize::Standard,
    }
}

/// Refreshes UI observers after a settings-dependent screen action.
pub(crate) fn refresh(owner: Owner) {
    crate::root::shared::apply(owner, crate::root::shared::SharedCommand::BumpSettings);
}

/// Binds app-wide settings projections once on the application-lifetime owner:
/// the shared settings revision handle, host language updates, and shared
/// theme/play-bar appearance.
pub fn bind_app(ui: nsh_core::prelude::Owner) {
    if let Some(rev) = crate::root::shared::settings_facts(ui) {
        settings::bind_revision(rev);
    }
    if crate::host::NOTIFICATIONS_FOLLOW_LANGUAGE {
        effect(move || crate::host::language_changed(crate::kit::i18n::language().tag));
    }
    effect(move || {
        let s = read(ui);
        let theme = crate::theme::theme_of(&s);
        let play_bar = play_bar_visibility(&s);
        untracked(|| {
            crate::root::shared::apply(
                ui,
                crate::root::shared::SharedCommand::SetAppearance { theme, play_bar },
            );
        });
    });
}

/// Binds per-window settings projections for an independent regular window:
/// playback diagnostics, guide visible span, and player panel timeouts.
/// Does not overwrite the app-wide settings revision binding or duplicate
/// global appearance effects.
pub fn bind_window(ui: nsh_core::prelude::Owner) -> Signal<bool> {
    let playback_diagnostics = signal(false);
    effect(move || {
        let s = read(ui);
        playback_diagnostics.set(s.bool(keys::PLAYBACK_DIAGNOSTICS, &Target::Global));
        let timeouts = timeouts_of(
            &s,
            crate::wiring::device::recommended(),
            crate::wiring::device::host().form_factor,
        );
        let span = s.int(iptv_settings::keys::GUIDE_VISIBLE_MINUTES, &Target::Global) as i32;
        untracked(|| {
            if crate::root::guide::focus_untracked(ui).visible != span {
                let view = crate::guide::lists::view(ui);
                crate::root::guide::command(
                    ui,
                    crate::root::guide::GuideCommand::SetVisibleSpan { span, view },
                );
            }
            crate::root::panels::command(
                ui,
                crate::root::panels::PanelCommand::SetTimeouts(timeouts),
            );
        });
    });
    playback_diagnostics
}

/// Applies the settings that live in presentation state: app-wide appearance
/// and language plus this window's guide span and panel timeouts.
pub fn bind(ui: nsh_core::prelude::Owner) -> Signal<bool> {
    bind_app(ui);
    bind_window(ui)
}

fn play_bar_visibility(settings: &Settings) -> Visibility {
    let show = |key| settings.bool(key, &Target::Global);
    Visibility {
        picture: show(keys::PLAY_BAR_DISPLAY),
        search: show(keys::PLAY_BAR_SEARCH),
        record: show(keys::PLAY_BAR_RECORD),
        multiview: show(keys::PLAY_BAR_MULTIVIEW),
    }
}

/// The player panels' auto-hide delays: fixed defaults except for TV
/// Advanced settings, never shorter than the system recommends to this viewer
/// ([`Recommended`], Android's accessibility timeout): the banner and the
/// info card by its time to read, the card's actions, the control strip
/// and the mouse's card by its time to act.
fn timeouts_of(s: &Settings, recommended: Recommended, form: FormFactor) -> Timeouts {
    let ms = |key| u64::try_from(s.duration_ms(key, &Target::Global)).unwrap_or(0);
    let fixed = Timeouts::default();
    Timeouts {
        banner_ms: fixed.banner_ms.max(recommended.text_ms),
        info_ms: (if form == FormFactor::Tv {
            ms(keys::INFO_PANEL_TIMEOUT)
        } else {
            fixed.info_ms
        })
        .max(recommended.text_ms),
        controls_ms: (if form == FormFactor::Tv {
            ms(keys::CONTROLS_PANEL_TIMEOUT)
        } else {
            fixed.controls_ms
        })
        .max(recommended.controls_ms),
        // Not a setting: the desktop's controls hide soon after the mouse rests.
        pointer_ms: fixed.pointer_ms.max(recommended.controls_ms),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_settings::Value;

    /// Each choice the catalog offers is its own size, and the untouched
    /// default is the size the player has always used.
    #[test]
    fn every_buffer_choice_is_a_distinct_player_size() {
        use iptv_player_mpv::BufferSize;
        assert_eq!(player_buffer(&Settings::new()), BufferSize::Standard);
        let sizes: Vec<_> = iptv_settings::catalog::choices::PLAYER_BUFFER
            .variants
            .iter()
            .map(|variant| {
                let mut s = Settings::new();
                s.set("playback.desktop_buffer", Value::choice(variant))
                    .unwrap();
                player_buffer(&s)
            })
            .collect();
        assert_eq!(
            sizes,
            [
                BufferSize::LowMemory,
                BufferSize::Standard,
                BufferSize::Large
            ]
        );
    }

    #[test]
    fn play_bar_visibility_starts_at_the_catalog_defaults() {
        assert_eq!(play_bar_visibility(&Settings::new()), Visibility::default());
    }

    #[test]
    fn panel_timeouts_follow_the_player_settings() {
        let none = Recommended::default();
        let mut s = Settings::new();
        assert_eq!(timeouts_of(&s, none, FormFactor::Tv), Timeouts::default());
        s.set("player.info_panel_timeout", Value::secs(9)).unwrap();
        s.set("player.controls_panel_timeout", Value::secs(20))
            .unwrap();
        assert_eq!(
            timeouts_of(&s, none, FormFactor::Tv),
            Timeouts {
                info_ms: 9_000,
                controls_ms: 20_000,
                ..Timeouts::default()
            }
        );
    }

    #[test]
    fn panel_timeouts_wait_as_long_as_the_system_recommends() {
        // Android's "time to take action": 30 s to act, 10 s to read.
        let recommended = Recommended {
            controls_ms: 30_000,
            text_ms: 10_000,
        };
        let mut s = Settings::new();
        assert_eq!(
            timeouts_of(&s, recommended, FormFactor::Tv),
            Timeouts {
                banner_ms: 10_000,
                info_ms: 10_000,
                controls_ms: 30_000,
                pointer_ms: 30_000,
            }
        );
        // A longer timeout of the viewer's own still wins.
        s.set("player.controls_panel_timeout", Value::secs(60))
            .unwrap();
        assert_eq!(
            timeouts_of(&s, recommended, FormFactor::Tv).controls_ms,
            60_000
        );
    }

    #[test]
    fn hidden_panel_timeout_values_are_ignored_after_loading_or_restoring() {
        let mut s = Settings::new();
        s.set("player.info_panel_timeout", Value::secs(9)).unwrap();
        s.set("player.controls_panel_timeout", Value::secs(60))
            .unwrap();
        for form in [FormFactor::Phone, FormFactor::Tablet, FormFactor::Desktop] {
            assert_eq!(
                timeouts_of(&s, Recommended::default(), form),
                Timeouts::default()
            );
            let recommended = Recommended {
                controls_ms: 30_000,
                text_ms: 10_000,
            };
            let actual = timeouts_of(&s, recommended, form);
            assert_eq!(actual.controls_ms, 30_000);
            assert_eq!(actual.info_ms, 10_000);
        }
    }
}
