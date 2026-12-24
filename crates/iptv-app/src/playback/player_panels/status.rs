//! Waiting and error states over the video (`player.rs`'s health): a
//! small pill while loading, buffering or reconnecting; a card with Try
//! again once retries stopped (OK retries too). Compact in the guide's
//! preview.

#[cfg(feature = "mixed-screens")]
use std::rc::Rc;

use iptv_presentation::panels::Shown;
use nsh_core::platform::Idiom;
use nsh_core::prelude::*;

use super::{PANEL_ALPHA, WHITE};
use crate::PlayingKind;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{OSD_BADGE, OSD_TEXT, OSD_TITLE};
use crate::kit::i18n::{tr, trf};
use crate::kit::playback_words::{failure_message, waiting_text};
use crate::stores::panels::{MainHealthFact, PanelsStore};
use crate::theme::{FOCUS_ALPHA, RADIUS, RADIUS_LARGE, TEXT_SECONDARY_ALPHA};
use crate::{ViewMode, tint};

/// What the status layer shows over the video.
#[derive(Clone, Debug, PartialEq)]
enum Status {
    Hidden,
    /// The small pill: what playback waits for, or that it is paused.
    Waiting(String),
    Failed {
        title: String,
        message: String,
        detail: String,
        allow_downgrade: bool,
        try_channel: Option<String>,
    },
    /// A replayed program reached its end.
    Over {
        fixture_replay: bool,
    },
}

// Compact previews omit the detail line. Promote only known app messages
// that explain the failure better than the generic error category.
fn primary_failure_message(
    kind: &iptv_core::playback::ErrorKind,
    detail: &str,
) -> Option<&'static str> {
    if *kind == iptv_core::playback::ErrorKind::Unavailable {
        // The guide resolver passes already localized text.
        for message in [
            tr("Guide time changed. Choose the program again."),
            tr("Program guide could not be loaded"),
        ] {
            if detail == message {
                return Some(message);
            }
        }
    }
    match detail {
        "Emby sign-in expired. Edit the source and enter your password again." => Some(tr(
            "Emby sign-in expired. Edit the source and enter your password again.",
        )),
        "Cannot reach the Emby server. Check the connection and try again." => Some(tr(
            "Cannot reach the Emby server. Check the connection and try again.",
        )),
        _ => None,
    }
}

fn status_of(store: PanelsStore) -> Status {
    let hooks = store.hooks();
    let protect = hooks.score_privacy.clone();
    let channel = (hooks.playing_channel)();
    let demand = (hooks.playing_kind)().is_on_demand();
    if (hooks.mode)() == ViewMode::Overlay {
        return Status::Hidden; // the guide covers the video
    }
    if (hooks.multiview_open)() {
        return Status::Hidden; // each tile shows its own
    }
    let detail_text = |detail: &str| match detail {
        "no stream" => tr("no stream").to_owned(),
        "no channel" => tr("no channel").to_owned(),
        "no account" => tr("no account").to_owned(),
        _ => detail.to_owned(),
    };
    let catch_up = (hooks.playing_kind)() == PlayingKind::CatchUp;
    let health = (hooks.main_health_status)();
    let startup_channel = match &health {
        MainHealthFact::Waiting {
            startup_channel, ..
        }
        | MainHealthFact::Failed {
            startup_channel, ..
        } => startup_channel.as_ref(),
        _ => None,
    };
    if channel.is_none() && startup_channel.is_none() && !demand {
        return Status::Hidden;
    }
    match health {
        // A TV's paused picture says so, except under the bar and the card,
        // which say it themselves: else it is a frozen picture.
        MainHealthFact::Hidden
            if idiom() == Idiom::Tv
                && (hooks.mode)() == ViewMode::Fullscreen
                && (hooks.is_paused)()
                && !(hooks.play_bar_captures)()
                && matches!(store.shown(), Shown::Hidden | Shown::Banner) =>
        {
            Status::Waiting(tr("Paused").to_owned())
        }
        MainHealthFact::Hidden => Status::Hidden,
        MainHealthFact::Over => Status::Over {
            fixture_replay: (hooks.replay_labels)()
                .is_some_and(|replay| replay.fixture_replay.is_some()),
        },
        MainHealthFact::Waiting {
            reason,
            startup_channel,
        } => {
            let waiting = waiting_text(&reason);
            Status::Waiting(match startup_channel {
                Some(name) => {
                    let name = crate::kit::listing_labels::channel_label(&name, None, protect());
                    format!("{name} · {waiting}")
                }
                None => waiting,
            })
        }
        MainHealthFact::Failed {
            kind,
            detail,
            attempts,
            retrying,
            account_limit,
            try_channel,
            startup_channel,
        } => {
            let primary = primary_failure_message(&kind, &detail);
            Status::Failed {
                title: trf(
                    "Can't play {name}",
                    &[(
                        "name",
                        (hooks.on_demand_title)()
                            .or(startup_channel)
                            .unwrap_or_else(|| {
                                let ch = channel.unwrap_or(0);
                                crate::kit::listing_labels::channel_label(
                                    &(hooks.channel_name)(ch),
                                    None,
                                    protect(),
                                )
                            })
                            .as_str()
                            .into(),
                    )],
                ),
                message: primary
                    .map(str::to_owned)
                    .unwrap_or_else(|| failure_message(&kind, catch_up, account_limit)),
                detail: match (attempts, retrying) {
                    _ if primary.is_some() => String::new(),
                    (_, true) => trf(
                        "{detail} · still trying",
                        &[("detail", detail_text(&detail).as_str().into())],
                    ),
                    (0, false) => detail_text(&detail),
                    (n, false) => trf(
                        "{count, plural, one {{detail} · tried # time} \
                     other {{detail} · tried # times}}",
                        &[
                            ("detail", detail_text(&detail).as_str().into()),
                            ("count", n.into()),
                        ],
                    ),
                },
                allow_downgrade: kind == iptv_core::playback::ErrorKind::HttpsDowngrade,
                try_channel,
            }
        }
    }
}

#[cfg(any(test, not(patina_embedded_ui)))]
/// The status over the video, in the player's rectangle.
pub fn status(
    store: PanelsStore,
    kit: Kit,
    touch: TouchHook,
    cast_ended: impl Fn() -> bool + 'static,
    cast_inset: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let hooks = store.hooks();
    let status = computed(move || status_of(store));
    let cast_mode = hooks.mode.clone();
    let cast_visible = move || cast_mode() != ViewMode::Overlay && cast_ended();
    let any_overlay_hidden = hooks.any_overlay_open.clone();
    let rect_x = hooks.video_rect.clone();
    let rect_y = hooks.video_rect.clone();
    let rect_w = hooks.video_rect.clone();
    let rect_h = hooks.video_rect.clone();
    view()
        .accessibility_elements_hidden(move || any_overlay_hidden())
        .absolute()
        .left(move || px(rect_x().0))
        .top(move || px(rect_y().1))
        .w(move || px(rect_w().2))
        .h(move || px(rect_h().3))
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(native_status_children(
            store,
            kit,
            touch,
            status,
            cast_visible,
            cast_inset,
        ))
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_status_children(
    store: PanelsStore,
    kit: Kit,
    touch: TouchHook,
    status: Memo<Status>,
    cast_visible: impl Fn() -> bool + 'static,
    cast_inset: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let hooks = store.hooks();
    let mode = hooks.mode.clone();
    let compact = move || mode() == ViewMode::Guide;
    let panel = move || kit.with_theme(|t| tint(t.background.panel, PANEL_ALPHA));
    let compact_size = compact.clone();
    let size = move |full: f32| px(if compact_size() { full * 0.6 } else { full });
    let waiting = move || matches!(status.get(), Status::Waiting(_));
    let card = move || matches!(status.get(), Status::Failed { .. } | Status::Over { .. });
    let secondary = move || tint(WHITE, TEXT_SECONDARY_ALPHA);
    let any_overlay_retry = hooks.any_overlay_open.clone();
    let play_bar_captures = hooks.play_bar_captures.clone();
    let retry_active =
        move || !any_overlay_retry() && !play_bar_captures() && !store.captures_input();
    let keys_shown = hooks.keys_shown.clone();
    let retry_active_keys = retry_active.clone();
    let retry_keys = move || keys_shown() && retry_active_keys();
    let on_demand_full = hooks.playing_kind.clone();
    let on_demand_title = hooks.playing_kind.clone();
    let on_demand_msg = hooks.playing_kind.clone();
    let on_demand_btn = hooks.playing_kind.clone();
    let on_demand_press = hooks.playing_kind.clone();
    let toggle_pause = hooks.toggle_pause.clone();
    let retry_playback = hooks.retry_playback.clone();
    let size_waiting = size.clone();
    let size_cast = size.clone();
    let cast_compact = compact.clone();
    let size_card = size;
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(cast_visible, move || {
            let size_text = size_cast.clone();
            let compact = cast_compact.clone();
            announce_for_accessibility(tr("Casting ended."));
            text(|| tr("Casting ended."))
                .test_id("cast-ended-status")
                .absolute()
                .left(px(12.0))
                .bottom(move || px(if compact() { 8.0 } else { cast_inset() }))
                .max_w(percentage(90.0))
                .px(size_cast(14.0))
                .py(size_cast(8.0))
                .rounded(px(RADIUS_LARGE))
                .bg(panel)
                .text_size(move || size_text(OSD_TEXT))
                .text_color(rgb(WHITE))
                .pointer_events(PointerEvents::None)
        }))
        .child(when(waiting, move || {
            let size_px = size_waiting.clone();
            let size_py = size_waiting.clone();
            let size_text = size_waiting.clone();
            text(move || match status.get() {
                Status::Waiting(t) => t,
                _ => String::new(),
            })
            .px(size_px(18.0))
            .py(size_py(8.0))
            .rounded(px(RADIUS_LARGE))
            .bg(panel)
            .text_size(move || size_text(OSD_TEXT))
            .text_color(rgb(WHITE))
            // Taps go through to the video (the play bar).
            .pointer_events(PointerEvents::None)
        }))
        .child(when(card, move || {
            let failed = move || matches!(status.get(), Status::Failed { .. });
            let on_demand_full = on_demand_full.clone();
            let compact = compact.clone();
            let full = move || (failed() || on_demand_full().is_on_demand()) && !compact();
            let on_demand_title = on_demand_title.clone();
            let on_demand_msg = on_demand_msg.clone();
            let on_demand_btn = on_demand_btn.clone();
            let on_demand_press = on_demand_press.clone();
            let retry_keys = retry_keys.clone();
            let retry_active = retry_active.clone();
            let toggle_pause = toggle_pause.clone();
            let retry_playback = retry_playback.clone();
            let size_gap = size_card.clone();
            let size_px = size_card.clone();
            let size_py = size_card.clone();
            let size_title = size_card.clone();
            let size_msg = size_card.clone();
            view()
                .items_center()
                .gap(size_gap(10.0))
                .px(size_px(28.0))
                .py(size_py(20.0))
                .rounded(px(RADIUS_LARGE))
                .bg(panel)
                .pointer_events(PointerEvents::Auto)
                .child(
                    text(move || match status.get() {
                        Status::Failed { title, .. } => title,
                        Status::Over {
                            fixture_replay: true,
                        } => tr("The replay has ended").into(),
                        _ if on_demand_title().is_on_demand() => tr("Playback finished").into(),
                        _ => tr("The program has ended").to_owned(),
                    })
                    .text_size(move || size_title(OSD_TITLE))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(WHITE)),
                )
                .child(
                    text(move || match status.get() {
                        Status::Failed { message, .. } => message,
                        Status::Over {
                            fixture_replay: true,
                        } => String::new(),
                        _ if on_demand_msg().is_on_demand() => String::new(),
                        _ => tr("Next (⏭) returns to live.").to_owned(),
                    })
                    .text_size(move || size_msg(OSD_TEXT))
                    .text_color(secondary()),
                )
                .child(when(full.clone(), move || {
                    text(move || match status.get() {
                        Status::Failed { detail, .. } => detail,
                        _ => String::new(),
                    })
                    .text_size(px(OSD_BADGE))
                    .text_color(secondary())
                }))
                .child(when(full, move || {
                    let on_demand_btn = on_demand_btn.clone();
                    let on_demand_press = on_demand_press.clone();
                    let retry_keys_label = retry_keys.clone();
                    let retry_keys_state = retry_keys.clone();
                    let retry_active_bg = retry_active.clone();
                    let retry_active_border = retry_active.clone();
                    let toggle_pause = toggle_pause.clone();
                    let retry_playback = retry_playback.clone();
                    let allow_downgrade = move || {
                        matches!(
                            status.get(),
                            Status::Failed {
                                allow_downgrade: true,
                                ..
                            }
                        )
                    };
                    text(move || {
                        if on_demand_btn().is_on_demand() && !failed() {
                            tr("Play again").to_owned()
                        } else if allow_downgrade() {
                            if retry_keys_label() {
                                tr("OK  Allow HTTPS to HTTP redirects").to_owned()
                            } else {
                                tr("Allow HTTPS to HTTP redirects").to_owned()
                            }
                        } else if let Status::Failed {
                            try_channel: Some(channel),
                            ..
                        } = status.get()
                        {
                            trf("Try {channel}", &[("channel", channel.as_str().into())])
                        } else if retry_keys_label() {
                            tr("OK  Try again").to_owned()
                        } else {
                            tr("Try again").to_owned()
                        }
                    })
                    .test_id("player-retry")
                    .role(AccessibilityRole::Button)
                    .accessibility_state(move || AccessibilityState {
                        selected: retry_keys_state(),
                        ..Default::default()
                    })
                    .mt(px(6.0))
                    .px(px(20.0))
                    .py(px(8.0))
                    .rounded(px(RADIUS))
                    .text_size(px(OSD_TEXT))
                    .text_color(rgb(WHITE))
                    .bg(move || {
                        kit.with_theme(|t| {
                            tint(
                                t.accent.main,
                                if retry_active_bg() {
                                    FOCUS_ALPHA
                                } else {
                                    crate::theme::RESTING_ALPHA
                                },
                            )
                        })
                    })
                    .border(px(2.0))
                    .border_color(move || {
                        kit.with_theme(|t| {
                            tint(t.accent.light, if retry_active_border() { 255 } else { 0 })
                        })
                    })
                    .on_press(move || {
                        touch.notify();
                        if on_demand_press().is_on_demand() && !failed() {
                            toggle_pause();
                        } else {
                            retry_playback();
                        }
                    })
                }))
        }))
}

#[cfg(feature = "mixed-screens")]
fn css(color: Rgba) -> String {
    format!("#{:08X}", u32::from(color))
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlayerStatusFrame {
    pub open: bool,
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub compact: bool,
    pub panel_bg: String,
    pub text_color: String,
    pub secondary_color: String,
    pub cast_ended: Option<String>,
    pub cast_bottom: f32,
    pub cast_px: f32,
    pub cast_py: f32,
    pub cast_font_size: f32,
    pub waiting: Option<String>,
    pub waiting_px: f32,
    pub waiting_py: f32,
    pub waiting_font_size: f32,
    pub card_title: Option<String>,
    pub card_message: String,
    pub card_detail: Option<String>,
    pub card_gap: f32,
    pub card_px: f32,
    pub card_py: f32,
    pub card_title_size: f32,
    pub card_message_size: f32,
    pub card_detail_size: f32,
    pub action_label: Option<String>,
    pub action_selected: bool,
    pub action_disabled: bool,
    pub action_bg: String,
    pub action_border: String,
    pub action_font_size: f32,
    pub radius: f32,
    pub radius_large: f32,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StatusActionKind {
    Retry {
        allow_downgrade: bool,
        try_channel: Option<String>,
    },
    PlayAgainOnDemand,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StatusActionIdentity {
    player: Option<(u64, u64)>,
    kind: StatusActionKind,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StatusActionStamp {
    pub(crate) surface: u32,
    pub(crate) mount: u32,
    pub(crate) version: u32,
}

#[cfg(feature = "mixed-screens")]
impl StatusActionIdentity {
    pub(crate) fn resolve(&self) -> Option<impl FnOnce(StatusModel) -> bool + use<>> {
        let is_play_again = matches!(self.kind, StatusActionKind::PlayAgainOnDemand);
        let expected = self.clone();
        Some(move |model: StatusModel| {
            // Re-verify live eligibility and live (session, token, action_kind)
            // before invoking retry_playback() or toggle_pause().
            if model.action_identity() != Some(expected) {
                return false;
            }
            let hooks = model.store.hooks();
            if is_play_again {
                (hooks.toggle_pause)();
            } else {
                (hooks.retry_playback)();
            }
            true
        })
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct StatusModel {
    surface: u32,
    store: PanelsStore,
    kit: Kit,
    status: Memo<Status>,
    player: Memo<Option<(u64, u64)>>,
    covered: Memo<bool>,
    cast_visible: Memo<bool>,
    cast_inset: Memo<f32>,
}

#[cfg(feature = "mixed-screens")]
impl StatusModel {
    /// Action eligibility & identity for `Sessions`: completely decoupled from
    /// visual-only repaints (`cast_ended`, `cast_inset`, `keys_shown`) so
    /// pointer-down focus changes or Cast pills never retire a valid retry stamp.
    pub(crate) fn action_identity(self) -> Option<StatusActionIdentity> {
        let hooks = self.store.hooks();
        if (hooks.mode)() != ViewMode::Fullscreen
            || (hooks.multiview_open)()
            || (hooks.any_overlay_open)()
            || (hooks.play_bar_captures)()
            || self.store.captures_input()
            || self.covered.get()
        {
            return None;
        }
        let kind = match self.status.get() {
            Status::Failed {
                allow_downgrade,
                try_channel,
                ..
            } => StatusActionKind::Retry {
                allow_downgrade,
                try_channel,
            },
            Status::Over { .. } if (hooks.playing_kind)().is_on_demand() => {
                StatusActionKind::PlayAgainOnDemand
            }
            Status::Hidden | Status::Waiting(_) | Status::Over { .. } => return None,
        };
        Some(StatusActionIdentity {
            player: self.player.get(),
            kind,
        })
    }

    pub(crate) fn action_visible(self) -> bool {
        self.action_identity().is_some()
    }

    pub(crate) fn project_action(self) -> Option<StatusActionIdentity> {
        self.action_identity()
    }

    pub(crate) fn visual_frame(self, stamp: StatusActionStamp) -> PlayerStatusFrame {
        let hooks = self.store.hooks();
        let current = self.status.get();
        let cast_visible = self.cast_visible.get();
        let compact = (hooks.mode)() == ViewMode::Guide;
        let scale = |full: f32| if compact { full * 0.6 } else { full };
        let panel_bg = css(self
            .kit
            .with_theme(|t| tint(t.background.panel, PANEL_ALPHA)));
        let text_color = css(rgb(WHITE));
        let secondary_color = css(tint(WHITE, TEXT_SECONDARY_ALPHA));
        let covered = (hooks.any_overlay_open)() || self.covered.get();
        let retry_active = stamp.mount != 0
            && !covered
            && !(hooks.play_bar_captures)()
            && !self.store.captures_input();
        let retry_keys = (hooks.keys_shown)() && retry_active;
        let on_demand = (hooks.playing_kind)().is_on_demand();

        let cast_ended = cast_visible.then(|| tr("Casting ended.").to_owned());
        let waiting = match &current {
            Status::Waiting(label) => Some(label.clone()),
            _ => None,
        };

        let (card_title, card_message, card_detail, action_label) = match &current {
            Status::Failed {
                title,
                message,
                detail,
                allow_downgrade,
                try_channel,
            } => {
                let full = !compact;
                let detail_out = full.then(|| detail.clone());
                let label = full.then(|| {
                    if *allow_downgrade {
                        if retry_keys {
                            tr("OK  Allow HTTPS to HTTP redirects").to_owned()
                        } else {
                            tr("Allow HTTPS to HTTP redirects").to_owned()
                        }
                    } else if let Some(channel) = try_channel {
                        trf("Try {channel}", &[("channel", channel.as_str().into())])
                    } else if retry_keys {
                        tr("OK  Try again").to_owned()
                    } else {
                        tr("Try again").to_owned()
                    }
                });
                (Some(title.clone()), message.clone(), detail_out, label)
            }
            Status::Over { fixture_replay } => {
                let title = if *fixture_replay {
                    tr("The replay has ended").to_owned()
                } else if on_demand {
                    tr("Playback finished").to_owned()
                } else {
                    tr("The program has ended").to_owned()
                };
                let message = if *fixture_replay || on_demand {
                    String::new()
                } else {
                    tr("Next (⏭) returns to live.").to_owned()
                };
                let full = on_demand && !compact;
                let label = full.then(|| tr("Play again").to_owned());
                (Some(title), message, full.then(String::new), label)
            }
            Status::Hidden | Status::Waiting(_) => (None, String::new(), None, None),
        };

        let action_bg = css(self.kit.with_theme(|t| {
            tint(
                t.accent.main,
                if retry_active {
                    FOCUS_ALPHA
                } else {
                    crate::theme::RESTING_ALPHA
                },
            )
        }));
        let action_border = css(self
            .kit
            .with_theme(|t| tint(t.accent.light, if retry_active { 255 } else { 0 })));

        PlayerStatusFrame {
            open: cast_visible || !matches!(current, Status::Hidden),
            surface: self.surface,
            mount: stamp.mount,
            version: stamp.version,
            compact,
            panel_bg,
            text_color,
            secondary_color,
            cast_ended,
            cast_bottom: if compact { 8.0 } else { self.cast_inset.get() },
            cast_px: scale(14.0),
            cast_py: scale(8.0),
            cast_font_size: scale(OSD_TEXT),
            waiting,
            waiting_px: scale(18.0),
            waiting_py: scale(8.0),
            waiting_font_size: scale(OSD_TEXT),
            card_title,
            card_message,
            card_detail,
            card_gap: scale(10.0),
            card_px: scale(28.0),
            card_py: scale(20.0),
            card_title_size: scale(OSD_TITLE),
            card_message_size: scale(OSD_TEXT),
            card_detail_size: OSD_BADGE,
            action_label,
            action_selected: retry_keys,
            action_disabled: stamp.mount == 0,
            action_bg,
            action_border,
            action_font_size: OSD_TEXT,
            radius: RADIUS,
            radius_large: RADIUS_LARGE,
        }
    }
}

#[cfg(feature = "mixed-screens")]
pub(crate) type PlayerStatusRenderer = Prop<Option<Renderer<PlayerStatusFrame>>>;

#[cfg(feature = "mixed-screens")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn mixed_status(
    surface: usize,
    render: Option<PlayerStatusRenderer>,
    bind: impl Fn(StatusModel) -> Memo<StatusActionStamp> + Copy + 'static,
    store: PanelsStore,
    kit: Kit,
    touch: TouchHook,
    player: Memo<Option<(u64, u64)>>,
    covered: impl Fn() -> bool + 'static,
    cast_ended: impl Fn() -> bool + 'static,
    cast_inset: impl Fn() -> f32 + Copy + 'static,
) -> AnyElement {
    #[cfg(all(patina_embedded_ui, not(test)))]
    let render = {
        // Screens supplies this binding for every player window. Treat an
        // absent route like a dropped prop, within the same video rectangle.
        let _ = touch;
        render.unwrap_or_else(|| Prop::new(None))
    };
    #[cfg(any(test, not(patina_embedded_ui)))]
    let Some(render) = render else {
        return status(store, kit, touch, cast_ended, cast_inset).into_element();
    };
    let hooks = store.hooks();
    let current_status = computed(move || status_of(store));
    let cast_mode = hooks.mode.clone();
    let cast_ended = Rc::new(cast_ended);
    let cast_visible_memo = computed({
        let cast_ended = Rc::clone(&cast_ended);
        move || cast_mode() != ViewMode::Overlay && cast_ended()
    });
    let cast_inset_memo = computed(cast_inset);
    let covered_memo = computed(covered);
    let any_overlay_hidden = hooks.any_overlay_open.clone();
    let rect_x = hooks.video_rect.clone();
    let rect_y = hooks.video_rect.clone();
    let rect_w = hooks.video_rect.clone();
    let rect_h = hooks.video_rect.clone();
    let model = StatusModel {
        surface: surface as u32,
        store,
        kit,
        status: current_status,
        player,
        covered: covered_memo,
        cast_visible: cast_visible_memo,
        cast_inset: cast_inset_memo,
    };

    view()
        .accessibility_elements_hidden(move || any_overlay_hidden())
        .absolute()
        .left(move || px(rect_x().0))
        .top(move || px(rect_y().1))
        .w(move || px(rect_w().2))
        .h(move || px(rect_h().3))
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            when(
                move || render.get().is_some(),
                move || {
                    let was_cast = std::cell::Cell::new(false);
                    effect(move || {
                        let visible = cast_visible_memo.get();
                        if visible && !was_cast.replace(true) {
                            announce_for_accessibility(tr("Casting ended."));
                        } else if !visible {
                            was_cast.set(false);
                        }
                    });
                    let stamp = bind(model);
                    let frame = computed(move || model.visual_frame(stamp.get()));
                    dynamic(move || {
                        let render = render.get()?;
                        let frame = frame.get();
                        frame.open.then(|| {
                            let key = format!("player-status:{}", frame.surface);
                            let interactive = frame.card_title.is_some();
                            let pe = if interactive {
                                PointerEvents::BoxNone
                            } else {
                                PointerEvents::None
                            };
                            view().absolute().inset_0().pointer_events(pe).child(
                                render
                                    .render(key, frame)
                                    .absolute()
                                    .inset_0()
                                    .pointer_events(pe),
                            )
                        })
                    })
                },
            )
            .otherwise(move || {
                #[cfg(all(patina_embedded_ui, not(test)))]
                return when(
                    move || {
                        cast_visible_memo.get() || !matches!(current_status.get(), Status::Hidden)
                    },
                    move || crate::kit::missing_renderer(move || covered_memo.get()),
                )
                .into_element();
                #[cfg(any(test, not(patina_embedded_ui)))]
                native_status_children(
                    store,
                    kit,
                    touch,
                    current_status,
                    move || cast_visible_memo.get(),
                    cast_inset,
                )
            }),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::primary_failure_message;
    use crate::kit::i18n::tr;
    use iptv_core::playback::ErrorKind;

    #[test]
    fn guide_recovery_reaches_the_message_even_when_preview_omits_detail() {
        for detail in [
            tr("Guide time changed. Choose the program again."),
            tr("Program guide could not be loaded"),
        ] {
            assert_eq!(
                primary_failure_message(&ErrorKind::Unavailable, detail),
                Some(detail)
            );
            assert_eq!(primary_failure_message(&ErrorKind::Network, detail), None);
        }
        assert_eq!(
            primary_failure_message(&ErrorKind::Unavailable, "no stream"),
            None
        );
    }
}
