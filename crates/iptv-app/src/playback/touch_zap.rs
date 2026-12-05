//! Changing channel by touch over full-screen live video (#285): a
//! vertical swipe on the video, the play bar's channel buttons and the
//! video's accessibility actions. All three zap as Ch± does
//! ([`crate::playback::browse_playback::zap_by`]): the banner names the new channel
//! at once and the stream tunes after `guide.switch_delay`, so a burst of
//! swipes opens only the last channel's stream. A touch's banner shows
//! whatever `player.info_on_switch` says.
//!
//! The swipe is heard on the full-screen tap catcher above the video
//! (`ui_layers`' "video" view), never on the player's own view. Whether
//! touches are a swipe, which way and whether it commits is
//! `iptv_presentation::touch_zap`'s; this module feeds it the first
//! finger's touches and acts on its outcomes. Replays, on-demand titles,
//! multiview and anything open over the video take no swipe;
//! `playback.swipe_to_zap` turns the swipe off, not the buttons.

use iptv_presentation::touch_zap::{Direction, Outcome, Swipe};
use iptv_settings::keys;
use nsh_core::prelude::*;

use crate::kit::fonts::OSD_TEXT;
use crate::theme::RADIUS_LARGE;
use crate::{Playback, ViewMode, channel_name, tint};

const WHITE: u32 = 0xFFFFFF;
const PANEL_ALPHA: u8 = 0xE0;
/// The preview banner's height, about: it is centered on the finger.
const PREVIEW_HEIGHT: f32 = 76.0;

/// Swiping over video needs a touch-capable layout. Outside a running
/// app, where no device is known, offer the setting.
pub(crate) fn swipe_offered() -> bool {
    try_os().is_none() || crate::playback::play_bar::pointer_available()
}

/// Shared by the video and its UI ancestor, so a second finger on a
/// sibling control cancels the video's gesture too.
#[derive(Clone, Copy)]
pub(crate) struct Gesture {
    swipe: Stored<Swipe>,
    pub swiped: Stored<bool>,
}

impl Gesture {
    pub(crate) fn new() -> Self {
        Self {
            swipe: stored(Swipe::default()),
            swiped: stored(false),
        }
    }

    /// Observe starts anywhere in the UI without admitting a new swipe.
    /// Keep the original pointer ignored until it lifts: resetting here
    /// could let the second finger start a new gesture on the video.
    pub(crate) fn observe(self, ui: nsh_core::prelude::Owner, event: &nsh_core::TouchEvent) {
        for point in event
            .points
            .iter()
            .filter(|point| point.changed && point.pointer_type == nsh_core::PointerType::Touch)
        {
            if event.phase != nsh_core::TouchPhase::Start {
                if matches!(
                    event.phase,
                    nsh_core::TouchPhase::End | nsh_core::TouchPhase::Cancel
                ) {
                    // The video's handler already processed its own lift.
                    // A sibling's lift reaches only this ancestor, and must
                    // also release the portable gesture's cancellation lock.
                    let outcome = self.swipe.with(|swipe| swipe.cancel(point.id));
                    apply(ui, outcome, point.page.y.0);
                }
                continue;
            }
            let outcome = self.swipe.with(|swipe| {
                if swipe.pointer().is_some_and(|id| id != point.id) {
                    let size = crate::kit::viewport::size();
                    swipe.down(
                        point.id,
                        (point.page.x.0, point.page.y.0),
                        event.timestamp,
                        (size.width.0, size.height.0),
                    )
                } else {
                    Outcome::None
                }
            });
            if outcome != Outcome::None {
                self.swiped.with(|swiped| *swiped = true);
            }
            apply(ui, outcome, point.page.y.0);
        }
    }
}

/// The banner a swipe under way drags: the channel it would change to.
pub(crate) use crate::root::panels::SwipePreview as Preview;

/// Whether full-screen video plays a live channel that a channel change
/// applies to: not a replay, a recording or an on-demand title, and not
/// multiview's tiles.
pub(crate) fn live(ui: nsh_core::prelude::Owner) -> bool {
    crate::root::chrome::mode(ui) == ViewMode::Fullscreen
        && crate::root::player::playing(ui).is_some()
        && changes_channel(ui)
        && !crate::playback::multiview::is_open(ui)
}

/// Whether what plays is a live channel, which Ch± changes (not a replay
/// or an on-demand title): the video then has the channel actions.
pub(crate) fn changes_channel(owner: Owner) -> bool {
    crate::root::player::playback(owner) == Playback::Live
        && !crate::playback::on_demand::active(owner)
}

/// Whether a swipe on the video may change channel now: live video with
/// nothing open over it, the setting on.
fn takes_swipes(ui: nsh_core::prelude::Owner) -> bool {
    live(ui)
        && !crate::wiring::navigation::any_overlay_open(ui)
        && crate::playback::pip::ui_shown(ui)
        && crate::wiring::settings::flag(keys::SWIPE_TO_ZAP)
}

/// Changes channel the way `direction` goes, as Ch± does, from a touch:
/// the banner names the new channel at once (the play bar's own line does
/// while the bar shows).
pub(crate) fn zap(ui: nsh_core::prelude::Owner, direction: Direction) {
    if !untracked(|| live(ui)) {
        log::info!("iptv touch zap: {direction:?}: no live channel");
        return;
    }
    let Some(to) = untracked(|| crate::playback::player_keys::zap_target(ui, direction.step()))
    else {
        log::info!("iptv touch zap: {direction:?}: no channel");
        return;
    };
    log::info!("iptv touch zap: {direction:?} to {to}");
    // The play bar stays usable over its popups (a chooser, the program's
    // details), which are about the channel it leaves: they go, so the
    // player owns input again and the pending zap tunes.
    if crate::root::chooser::is_any_open_untracked(ui) {
        crate::wiring::navigation::close_chooser(ui);
    }
    if crate::root::menu::is_description_open_untracked(ui) {
        crate::root::menu::close_description(ui);
    }
    crate::playback::browse_playback::zap_by(ui, to, true);
    if untracked(|| crate::playback::play_bar::shows(ui)) {
        crate::playback::play_bar::used(ui);
    } else {
        crate::root::panels::show_playing(ui);
    }
}

/// A touch used the video or the bar: as [`Ui::touched`], except that a
/// zap waiting for its switch delay stays, so the next one starts from
/// it (a burst of swipes or presses skips channels).
pub(crate) fn touched(ui: nsh_core::prelude::Owner) {
    crate::playback::browse_playback::activity(ui);
    crate::root::chrome::apply(ui, crate::root::chrome::ChromeCommand::UseLastPress);
}

/// The touches on `video` (the full-screen tap catcher): the first
/// finger's swipe. `swiped` holds from a swipe's first move past the
/// threshold until the next finger goes down or the view's next pointer
/// press, which a platform may still report when the finger lifts inside
/// the view (Android's does, the view filling the screen): that press is
/// then no tap. A keyboard's or a screen reader's press always is.
pub(crate) fn watch<E: Interactive>(video: E, ui: nsh_core::prelude::Owner, gesture: Gesture) -> E {
    let Gesture { swipe, swiped, .. } = gesture;
    // An overlay can take touch delivery before the video sees End/Cancel.
    // Clear the gesture as soon as video stops admitting it.
    effect(move || {
        if !takes_swipes(ui) {
            untracked(|| {
                swipe.with(Swipe::reset);
                crate::root::panels::clear_swipe(ui);
            });
        }
    });
    // Made again mid-swipe (live video turned into a replay): its banner
    // goes with it.
    cleanup(move || {
        swipe.with(Swipe::reset);
        swiped.with(|swiped| *swiped = false);
        crate::root::panels::clear_swipe(ui);
    });
    video.on_touch(move |e: &nsh_core::TouchEvent| {
        for p in e.points.iter().filter(|p| p.changed) {
            let (id, at, t) = (p.id, (p.page.x.0, p.page.y.0), e.timestamp);
            let outcome = match e.phase {
                nsh_core::TouchPhase::Start => {
                    let finger = p.pointer_type == nsh_core::PointerType::Touch;
                    // Native reports include unchanged contacts too. Unlike
                    // cached IDs, this snapshot cannot retain a lift lost
                    // when a modal interrupts delivery.
                    let alone = e.points.iter().all(|point| {
                        point.pointer_type != nsh_core::PointerType::Touch || point.id == id
                    });
                    let admitted = finger && alone && untracked(|| takes_swipes(ui));
                    if admitted {
                        // A one-contact Start is authoritative, even when its
                        // ID is reused. Retire any interrupted sequence and its
                        // preview before admitting the new touch.
                        apply(ui, swipe.with(Swipe::reset), at.1);
                    }
                    swipe.with(|s| {
                        if !s.swiping() {
                            swiped.with(|w| *w = false);
                        }
                        // Another finger down still cancels a swipe under
                        // way (a pinch is none).
                        if admitted || s.swiping() {
                            let size = crate::kit::viewport::size();
                            s.down(id, at, t, (size.width.0, size.height.0))
                        } else {
                            s.reset()
                        }
                    })
                }
                // Something opened over the video, or it stopped being live,
                // mid-swipe: no change, even at the lift.
                nsh_core::TouchPhase::Move | nsh_core::TouchPhase::End
                    if !untracked(|| takes_swipes(ui)) =>
                {
                    swipe.with(Swipe::reset)
                }
                nsh_core::TouchPhase::Move => swipe.with(|s| s.moved(id, at, t)),
                nsh_core::TouchPhase::End => swipe.with(|s| s.up(id, at, t)),
                nsh_core::TouchPhase::Cancel => swipe.with(|s| s.cancel(id)),
            };
            // A lift can be the swipe's first report past the threshold
            // (no move between): it swiped as much as a followed one.
            if outcome != Outcome::None {
                swiped.with(|w| *w = true);
            }
            apply(ui, outcome, at.1);
        }
    })
}

fn apply(ui: nsh_core::prelude::Owner, outcome: Outcome, y: f32) {
    match outcome {
        Outcome::None => {}
        Outcome::Follow {
            direction,
            committing,
            ..
        } => {
            let preview =
                untracked(|| crate::playback::player_keys::zap_target(ui, direction.step())).map(
                    |channel| Preview {
                        channel,
                        y,
                        committing,
                    },
                );
            crate::root::panels::set_swipe(ui, preview);
        }
        Outcome::Commit(direction) => {
            log::info!("iptv swipe: {direction:?}");
            crate::root::panels::set_swipe(ui, None);
            touched(ui);
            haptic(Haptic::Impact(HapticImpact::Light));
            zap(ui, direction);
        }
        Outcome::Cancel => {
            log::info!("iptv swipe: cancelled");
            crate::root::panels::set_swipe(ui, None);
        }
    }
}

/// The accessibility actions of the full-screen video: next and previous
/// channel, for a screen reader, which takes swipes for itself. On an
/// iPad the video is adjustable too, so VoiceOver's own swipe up and down
/// changes channel (Android reads `increment` and `decrement` as scroll
/// actions, which TalkBack's menu need not list: there they stay off).
pub(crate) fn actions() -> Vec<nsh_core::AccessibilityActionDef> {
    let mut actions = vec![
        nsh_core::AccessibilityActionDef {
            name: "next_channel".into(),
            label: Some(crate::kit::i18n::tr("Next channel").into()),
        },
        nsh_core::AccessibilityActionDef {
            name: "previous_channel".into(),
            label: Some(crate::kit::i18n::tr("Previous channel").into()),
        },
    ];
    if crate::IOS {
        for name in ["increment", "decrement"] {
            actions.push(nsh_core::AccessibilityActionDef {
                name: name.into(),
                label: None,
            });
        }
    }
    actions
}

/// A screen reader's action on the video ([`actions`]).
pub(crate) fn act(ui: nsh_core::prelude::Owner, action: &str) {
    match action {
        "next_channel" | "increment" => zap(ui, Direction::Next),
        "previous_channel" | "decrement" => zap(ui, Direction::Previous),
        _ => {}
    }
}

/// The banner a swipe drags over the video, centered on the finger: the
/// channel's number and name and its program on air. Faint until the
/// swipe has gone far enough to change channel.
pub(crate) fn layer(ui: nsh_core::prelude::Owner) -> impl IntoElement {
    // Only while the video takes swipes: one held as the video leaves full
    // screen (or a dialog opens over it) shows nothing until it ends.
    let preview =
        computed(move || crate::root::panels::swipe_preview(ui).filter(|_| takes_swipes(ui)));
    when(
        move || preview.with(Option::is_some),
        move || {
            let channel = move || preview.get().map_or(0, |p| p.channel);
            let schedule_now = crate::wiring::runtime_owner::schedule;
            let top = move || {
                let y = preview.get().map_or(0.0, |p| p.y);
                let (high, low) = (
                    safe_area().top.0 + 8.0,
                    crate::kit::viewport::size().height.0
                        - safe_area().bottom.0
                        - PREVIEW_HEIGHT
                        - 8.0,
                );
                px((y - PREVIEW_HEIGHT / 2.0).clamp(high, low.max(high)))
            };
            view()
                .test_id("swipe-preview")
                .absolute()
                .left(px(0.0))
                .right(px(0.0))
                .top(top)
                .items_center()
                .pointer_events(PointerEvents::None)
                .accessibility_elements_hidden(|| true)
                .child(
                    view()
                        .max_w(px(560.0))
                        .mx(px(24.0))
                        .gap(px(4.0))
                        .px(px(20.0))
                        .py(px(12.0))
                        .rounded(px(RADIUS_LARGE))
                        .bg(move || {
                            tint(crate::root::shared::theme(ui).background.panel, PANEL_ALPHA)
                        })
                        .opacity(move || {
                            if preview.get().is_some_and(|p| p.committing) {
                                1.0_f32
                            } else {
                                0.7
                            }
                        })
                        .child(
                            text(move || {
                                let channel = channel();
                                let schedule = schedule_now();
                                format!(
                                    "{}  {}",
                                    crate::root::guide::facts(ui)
                                        .map_or(0, |f| f.channel_number(channel, &*schedule)),
                                    channel_name(channel)
                                )
                            })
                            .test_id("swipe-preview-channel")
                            .number_of_lines(1)
                            .text_size(px(OSD_TEXT))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(WHITE)),
                        )
                        .child(
                            text(move || {
                                crate::root::shared::guide_data(ui);
                                let channel = channel();
                                let schedule = schedule_now();
                                let now = crate::root::guide::focus_now(ui);
                                crate::guide::listing_labels::listing(
                                    schedule.listing(channel, schedule.program_at(channel, now)),
                                )
                            })
                            .number_of_lines(1)
                            .text_size(px(OSD_TEXT))
                            .text_color(rgb(WHITE)),
                        ),
                )
        },
    )
}
