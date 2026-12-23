//! Player panels over full-screen video for the remote (and keys), as
//! available through the info key and custom bindings: a top bar (the playing channel's
//! group; live state, sleep timer, date and time), the info card (`card`:
//! logo, number and name, badges, program, one time line, next
//! program), action cards and the legacy control strip. A channel change
//! shows a compact banner. The card's time line is the
//! only one: a replay's card shows its seek bar there. A pointer (desktop
//! mouse, tablet touch) and the default TV keys use the shared play bar
//! instead (`play_bar.rs`). State lives in `iptv_presentation::panels`; keys in `player_keys.rs`;
//! this draws them and schedules their idle deadline. Panels are views over
//! the video SurfaceView. [`status`] draws the waiting and error
//! states of `player.rs`.

use iptv_core::tracks::Kind as Track;
use iptv_presentation::capabilities::MultiviewOffer;
use iptv_presentation::panels::{Control, QUICK_ACTIONS, QuickAction, Shown};
use iptv_presentation::player_info::date_time;
use iptv_presentation::sound::delay_label;
use iptv_presentation::tracks::audio_layout_in;
use nsh_core::prelude::*;

use crate::PlayingKind;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{OSD_BADGE, OSD_DETAIL, OSD_TEXT};
use crate::kit::i18n::{tr, trf};
use crate::kit::playback_words;
use crate::kit::presentation::finish;
use crate::stores::panels::{PanelCommand, PanelsStore};
use crate::theme::{FOCUS_ALPHA, RADIUS, RADIUS_LARGE, RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::{ViewMode, tint};

mod card;
pub(crate) use card::InfoBody;
#[cfg(feature = "mixed-screens")]
pub use card::{MediaInfoFrame, PlayerBannerFrame, PlayerInfoFrame};
#[cfg(feature = "mixed-screens")]
pub(crate) mod pilot;
mod status;
mod words;

#[cfg(feature = "mixed-screens")]
pub use status::PlayerStatusFrame;
#[cfg(not(feature = "mixed-screens"))]
pub use status::status;
#[cfg(feature = "mixed-screens")]
pub(crate) use status::{
    PlayerStatusRenderer, StatusActionIdentity, StatusActionStamp, StatusModel, mixed_status,
};

/// Passive content only. A strip item has no command or position in JS.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlayerChromeFrame {
    pub part: String,
    pub label: String,
    pub group: String,
    pub clock: String,
    pub sleep: String,
    pub paused: bool,
    pub focused: bool,
    pub hovered: bool,
    pub dim: bool,
    pub text_size: f32,
    pub detail_size: f32,
    pub badge_size: f32,
}

#[cfg(feature = "mixed-screens")]
impl PlayerChromeFrame {
    fn new(part: &str, label: String) -> Self {
        Self {
            part: part.to_owned(),
            label,
            text_size: OSD_TEXT,
            detail_size: OSD_DETAIL,
            badge_size: OSD_BADGE,
            ..Self::default()
        }
    }
}

const WHITE: u32 = 0xFFFFFF;
/// Panel fill over video: the theme's panel color, mostly opaque.
const PANEL_ALPHA: u8 = 0xE0;

/// "Name · value", or the name alone.
fn with(name: &str, value: Option<String>) -> String {
    match value {
        Some(v) if !v.is_empty() => format!("{name} · {v}"),
        _ => name.to_owned(),
    }
}

/// The control strip's labels (ours), with the current value where the
/// reference shows one.
fn label(store: PanelsStore, control: Control) -> String {
    use Control::*;
    let hooks = store.hooks();
    match control {
        Search => tr("Search").to_owned(),
        ChannelList => tr("Channels").to_owned(),
        Recordings => tr("Recordings").to_owned(),
        Record => if (hooks.recording_active)() {
            tr("Stop recording")
        } else {
            tr("Record")
        }
        .to_owned(),
        Multiview if (hooks.multiview_detour)() => tr("Back to multiview").to_owned(),
        // Disabled with its reason (a TV at the account's limit, #279).
        Multiview => with(
            tr("Multiview"),
            match (hooks.multiview_offer)() {
                MultiviewOffer::Disabled(reason) => Some(playback_words::reason(reason).to_owned()),
                _ => None,
            },
        ),
        PictureInPicture => with(
            tr("Picture in picture"),
            (hooks.pip_disabled_reason)().map(|reason| playback_words::reason(reason).to_owned()),
        ),
        VideoTracks => {
            let f = (hooks.stream_format)();
            let playing = (f.height > 0).then(|| format!("{}p", f.height));
            with(tr("Video"), (hooks.track_summary)(Track::Video).or(playing))
        }
        AudioTracks => {
            let ch = (hooks.stream_format)().channels;
            let layout = (ch > 0).then(|| audio_layout_in(ch, crate::kit::i18n::language()));
            with(tr("Audio"), (hooks.track_summary)(Track::Audio).or(layout))
        }
        AudioOffset => with(
            tr("Audio delay"),
            Some(delay_label(
                crate::kit::i18n::language(),
                (hooks.audio_delay_ms)(),
            )),
        ),
        Captions => with(
            tr("Subtitles"),
            Some((hooks.track_summary)(Track::Text).unwrap_or_else(|| tr("Off").to_owned())),
        ),
        Scaling => with(tr("Picture size"), Some((hooks.picture_name)().into())),
        SleepTimer => with(
            tr("Sleep timer"),
            Some(
                (hooks.sleep_remaining_minutes)().map_or(tr("Off").to_owned(), |m| {
                    trf("{minutes} min", &[("minutes", m.into())])
                }),
            ),
        ),
        Favorite if (hooks.is_favorite)() => tr("★ Favorite").to_owned(),
        Favorite => tr("☆ Favorite").to_owned(),
    }
}

/// The panels as shown: hidden outside full screen and in multiview.
fn shown(store: PanelsStore) -> Shown {
    let hooks = store.hooks();
    if (hooks.mode)() == ViewMode::Fullscreen && !(hooks.multiview_open)() {
        store.shown()
    } else {
        Shown::Hidden
    }
}

/// `PointerEvents::None` while hidden: nothing in a hidden layer may say
/// `Auto` or `BoxNone` (NSH's pointer events inherit as CSS's, so either
/// would take presses through it).
fn events(hidden: bool, open: PointerEvents) -> PointerEvents {
    if hidden { PointerEvents::None } else { open }
}

pub(crate) fn layer(
    store: PanelsStore,
    kit: Kit,
    touch: TouchHook,
    info_body: InfoBody,
    actions: impl Fn() -> AnyElement + 'static,
) -> impl IntoElement {
    let hooks = store.hooks();
    let shown = computed(move || shown(store));
    let style = finish();
    let panel = move || kit.with_theme(|t| tint(style.panel(t.background.panel), PANEL_ALPHA));
    let hidden = move || shown.get() == Shown::Hidden;
    let banner = move || shown.get() == Shown::Banner;
    let card = move || matches!(shown.get(), Shown::Info | Shown::Card);
    let cards = move || shown.get() == Shown::Card;
    let controls = move || shown.get() == Shown::Controls;
    let any_overlay = hooks.any_overlay_open.clone();
    let unverified_badge = hooks.unverified_badge.clone();
    let badge = computed(move || if banner() { None } else { unverified_badge() });
    let hide_top_bar = move || banner() || (hidden() && !badge.with(Option::is_some));
    let recorded = hooks.recorded_info.clone();
    let kind = hooks.playing_kind.clone();
    view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .px(px(32.0))
        .pb(px(24.0))
        .test_id("player-panels")
        .accessibility_elements_hidden(move || {
            (hidden() && badge.with(Option::is_none)) || any_overlay()
        })
        .opacity(move || {
            if hidden() && badge.with(Option::is_none) {
                0.0_f32
            } else {
                1.0
            }
        })
        .pointer_events(move || events(hidden(), PointerEvents::BoxNone))
        .child(
            top_bar(store, kit, panel, hidden, badge, info_body)
                .accessibility_elements_hidden(hide_top_bar)
                .opacity(move || if hide_top_bar() { 0.0_f32 } else { 1.0 }),
        )
        .child(view().flex_1().pointer_events(PointerEvents::None))
        .child(
            view()
                .gap(px(10.0))
                .pointer_events(move || events(hidden(), PointerEvents::BoxNone))
                .child(when(banner, move || {
                    card::banner(store, kit, panel, info_body)
                }))
                .child(when(card, move || {
                    let recorded = recorded.clone();
                    let kind = kind.clone();
                    when(
                        move || recorded().is_some() || kind() == PlayingKind::Vod,
                        move || card::media_card(store, kit, info_body),
                    )
                    .otherwise(move || card::info_card(store, kit, panel, info_body))
                }))
                .child(when(cards, actions))
                .child(
                    // Mounted while hidden: the strip keeps its scroll.
                    view()
                        .px(px(8.0))
                        .py(move || px(if controls() { 6.0 } else { 0.0 }))
                        .rounded(px(style.radius(RADIUS_LARGE)))
                        .bg(panel)
                        .test_id("player-controls")
                        .accessibility_elements_hidden(move || !controls())
                        .opacity(move || if controls() { 1.0_f32 } else { 0.0 })
                        .pointer_events(move || events(!controls(), PointerEvents::Auto))
                        .child(
                            strip(store, kit, touch, controls, info_body)
                                .h(move || px(if controls() { 44.0 } else { 0.0 })),
                        ),
                )
                .child(hint_line(store, kit, shown, info_body)),
        )
}

/// The playing channel's group at the left; live state, sleep timer, date
/// and time at the right.
fn top_bar(
    store: PanelsStore,
    kit: Kit,
    panel: impl Fn() -> Rgba + Copy + 'static,
    badge_only: impl Fn() -> bool + Copy + 'static,
    badge: Memo<Option<String>>,
    body: InfoBody,
) -> View {
    view()
        .test_id("player-top-bar")
        .mt(px(16.0))
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(14.0))
        .px(move || px(if badge_only() { 0.0 } else { 20.0 }))
        .py(move || px(if badge_only() { 0.0 } else { 10.0 }))
        .rounded(px(finish().radius(RADIUS_LARGE)))
        .bg(move || if badge_only() { tint(0, 0) } else { panel() })
        .child(
            top_contents(store, kit, body)
                .accessibility_elements_hidden(badge_only)
                .opacity(move || if badge_only() { 0.0_f32 } else { 1.0 }),
        )
        .child(when(
            move || badge.with(Option::is_some),
            move || {
                text(move || badge.get().unwrap_or_default())
                    .test_id("game-unverified-tag")
                    .flex_shrink_0()
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(RADIUS))
                    .bg(panel)
                    .text_size(move || crate::kit::scale::tv_hint_size(px(OSD_DETAIL)))
                    .text_color(rgb(WHITE))
            },
        ))
}

#[derive(Clone, PartialEq)]
struct TopLine {
    group: String,
    status: &'static str,
    paused: bool,
    sleep: String,
    clock: String,
}

fn top_line(store: PanelsStore) -> TopLine {
    let hooks = store.hooks();
    (hooks.guide_data)();
    let group = (hooks.playing_channel)().map_or_else(String::new, |ch| card::group_of(store, ch));
    let paused = (hooks.is_paused)();
    let kind = (hooks.playing_kind)();
    let status = if kind == PlayingKind::Vod {
        if paused { tr("Paused") } else { tr("Video") }
    } else if (hooks.recorded_info)().is_some() {
        if paused { tr("PAUSED") } else { tr("Recorded") }
    } else {
        match (kind, paused) {
            (_, true) => tr("PAUSED"),
            (PlayingKind::CatchUp, false) => tr("CATCH-UP"),
            _ => tr("LIVE"),
        }
    };
    let sleep = (hooks.sleep_remaining_minutes)().map_or_else(String::new, |m| {
        trf("Sleep {minutes} min", &[("minutes", m.into())])
    });
    let unix = iptv_core::guide::unix_of(&*(hooks.catalog)(), (hooks.focus_now)());
    let clock = date_time(
        unix,
        crate::kit::clock::offset_minutes(unix),
        crate::kit::i18n::clock_style(),
    );
    TopLine {
        group,
        status,
        paused,
        sleep,
        clock,
    }
}

fn top_contents(store: PanelsStore, kit: Kit, _body: InfoBody) -> View {
    let line = computed(move || top_line(store));
    let native = move || top_bar_details(line, kit);
    #[cfg(feature = "mixed-screens")]
    if _body.chrome_renderer.is_some() {
        return view().flex_1().min_w(px(0.0)).child(_body.place(
            _body.chrome_renderer,
            "top",
            move || {
                if matches!(shown(store), Shown::Hidden | Shown::Banner) {
                    return None;
                }
                let t = line.get();
                Some(PlayerChromeFrame {
                    group: t.group,
                    clock: t.clock,
                    sleep: t.sleep,
                    paused: t.paused,
                    ..PlayerChromeFrame::new("top", t.status.to_owned())
                })
            },
            move || view().flex_row().child(native()),
        ));
    }
    native()
}

fn top_bar_details(line: Memo<TopLine>, kit: Kit) -> View {
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .child(
            text(move || line.with(|t| t.group.clone()))
                .flex_1()
                .number_of_lines(1)
                .text_size(px(OSD_TEXT))
                .text_color(rgb(WHITE)),
        )
        .child(
            text(move || line.with(|t| t.status))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .text_size(px(OSD_BADGE))
                .font_weight(FontWeight::BOLD)
                .text_color(move || {
                    if line.with(|t| t.paused) {
                        rgb(WHITE)
                    } else {
                        rgb(crate::theme::FOCUSED_TEXT)
                    }
                })
                .bg(move || {
                    if line.with(|t| t.paused) {
                        tint(WHITE, RESTING_ALPHA * 3)
                    } else {
                        kit.with_theme(|t| rgb(t.accent.light))
                    }
                }),
        )
        .child(
            text(move || line.with(|t| t.sleep.clone()))
                .text_size(px(OSD_DETAIL))
                .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA)),
        )
        .child(
            text(move || line.with(|t| t.clock.clone()))
                .text_size(px(OSD_TEXT))
                .text_color(rgb(WHITE)),
        )
}

/// A pill button; `focused` draws the key focus, `dim` a disabled one.
fn pill(
    kit: Kit,
    touch: TouchHook,
    label: impl Fn() -> String + 'static,
    focused: impl Fn() -> bool + Clone + 'static,
    dim: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> Text {
    let focused_bg = focused.clone();
    text(label)
        .px(px(14.0))
        .py(px(8.0))
        .rounded(px(RADIUS))
        .text_size(px(OSD_DETAIL))
        .text_color(move || tint(WHITE, if dim() { 0x60 } else { 0xFF }))
        .border(px(2.0))
        .border_color(move || {
            kit.with_theme(|t| tint(t.accent.light, if focused() { 255 } else { 0 }))
        })
        .bg(move || {
            if focused_bg() {
                kit.with_theme(|t| tint(t.accent.main, FOCUS_ALPHA))
            } else {
                tint(WHITE, RESTING_ALPHA)
            }
        })
        .on_press(move || {
            touch.notify();
            press();
        })
}

/// The action cards under the info card (a pointer has the play bar,
/// `play_bar.rs`): none focused until Left or Right.
pub(crate) fn quick_row(store: PanelsStore, kit: Kit, touch: TouchHook) -> AnyElement {
    quick_row_frame(kit)
        .children(QUICK_ACTIONS.iter().enumerate().map(move |(i, action)| {
            let action = *action;
            let offered = move || store.panels_snapshot().offers_quick(action);
            when(offered, move || quick_card(store, kit, touch, i, action))
        }))
        .into_element()
}

fn quick_row_frame(kit: Kit) -> View {
    let style = finish();
    view()
        .test_id("player-actions")
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(style.radius(RADIUS_LARGE)))
        .bg(move || kit.with_theme(|t| tint(style.panel(t.background.panel), PANEL_ALPHA)))
        .self_start()
}

fn quick_label(store: PanelsStore, action: QuickAction) -> &'static str {
    let hooks = store.hooks();
    words::quick_label(action, (hooks.is_favorite)(), (hooks.multiview_detour)())
}

fn quick_reason(store: PanelsStore, action: QuickAction) -> Option<&'static str> {
    if action == QuickAction::Multiview
        && let MultiviewOffer::Disabled(reason) = (store.hooks().multiview_offer)()
    {
        return Some(playback_words::reason(reason));
    }
    None
}

fn quick_disabled(store: PanelsStore, action: QuickAction) -> bool {
    action == QuickAction::Multiview && !(store.hooks().multiview_available)()
}

fn press_card(store: PanelsStore, index: usize, action: QuickAction) {
    store.command(PanelCommand::FocusQuick(index));
    (store.hooks().press_quick)(action);
}

/// Action card `i` of [`QUICK_ACTIONS`].
fn quick_card(
    store: PanelsStore,
    kit: Kit,
    touch: TouchHook,
    i: usize,
    action: QuickAction,
) -> impl IntoElement {
    let keys_shown = store.hooks().keys_shown;
    let focused = move || keys_shown() && store.is_quick_focused(i);
    pill(
        kit,
        touch,
        move || quick_label(store, action).to_owned(),
        focused,
        move || quick_disabled(store, action),
        move || press_card(store, i, action),
    )
    // Why a dimmed Multiview cannot open, said on focus (#279).
    .optional_accessibility_description(move || quick_reason(store, action).map(SharedString::from))
}

/// What the keys do now, under the panels (keys only).
fn hint_line(store: PanelsStore, kit: Kit, shown: Memo<Shown>, _body: InfoBody) -> AnyElement {
    let hooks = store.hooks();
    let keys_shown = hooks.keys_shown.clone();
    let playing_kind = hooks.playing_kind.clone();
    let seek_keys_choice = hooks.seek_keys_choice.clone();
    let words = move || {
        if !keys_shown() {
            return "";
        }
        let focused = store.panels_snapshot().quick.is_some();
        // Catch-up only, unlike the seek keys (`player_keys::remap`), which
        // seek in every replay: kept as found, see the pilot report.
        let replay = playing_kind() == PlayingKind::CatchUp;
        let seek = replay.then(|| seek_keys_choice());
        words::hint(crate::kit::input::PROFILE, shown.get(), focused, seek)
    };
    let hint = computed(words);
    let native = move || {
        view().child(
            text(move || hint.get())
                .px(px(8.0))
                .rounded(px(RADIUS))
                .bg(move || kit.with_theme(|t| tint(t.background.panel, PANEL_ALPHA)))
                .text_size(px(OSD_DETAIL))
                .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA)),
        )
    };
    #[cfg(feature = "mixed-screens")]
    let content = _body.place(
        _body.chrome_renderer,
        "hint",
        move || {
            let label = hint.get();
            (!label.is_empty()).then(|| PlayerChromeFrame::new("hint", label.to_owned()))
        },
        native,
    );
    #[cfg(not(feature = "mixed-screens"))]
    let content = native();
    view()
        .accessibility_elements_hidden(move || hint.get().is_empty())
        .opacity(move || if hint.get().is_empty() { 0.0_f32 } else { 1.0 })
        .pointer_events(PointerEvents::None)
        .child(content)
        .into_element()
}

/// The control strip: a horizontal list of the controls offered here
/// that keeps the focused control on screen.
fn strip(
    store: PanelsStore,
    kit: Kit,
    touch: TouchHook,
    open: impl Fn() -> bool + Copy + 'static,
    _body: InfoBody,
) -> List {
    let list = element_ref();
    let focus = computed(move || {
        let p = store.panels_snapshot();
        p.controls().position(|c| c == p.focused()).unwrap_or(0)
    });
    effect(move || {
        let at = focus.get();
        if open() {
            list.scroll_to_index(at as u32, percentage(0.5), px(0.0), true);
        }
    });
    let count = computed(move || store.panels_snapshot().controls().count());
    nsh_core::element::list(count, move |at| {
        let hooks = store.hooks();
        let keys_shown = hooks.keys_shown.clone();
        let control_enabled = hooks.control_enabled.clone();
        let press_control = hooks.press_control.clone();
        // A recycled cell takes another row: read its index each time.
        let control = computed(move || {
            let index = at.index();
            store.panels_snapshot().controls().nth(index)
        });
        let focused = computed(move || {
            keys_shown()
                && store
                    .focused_strip_control()
                    .is_some_and(|focused| control.get() == Some(focused))
        });
        let title = computed(move || control.get().map(|c| label(store, c)).unwrap_or_default());
        let dim = computed(move || !control.get().is_some_and(|c| control_enabled(c)));
        let press = move || {
            let Some(control) = control.get_untracked() else {
                return;
            };
            store.command(PanelCommand::FocusControl(control));
            press_control(control);
        };
        let native_press = press.clone();
        let native = move || {
            pill(
                kit,
                touch,
                move || title.get(),
                move || focused.get(),
                move || dim.get(),
                native_press.clone(),
            )
            .mr(px(10.0))
        };
        #[cfg(feature = "mixed-screens")]
        if let Some(renderer) = _body.chrome_renderer {
            return when(
                move || renderer.get().is_some(),
                move || {
                    let hovered = signal(false);
                    let press = press.clone();
                    // A horizontal virtual list needs a width before JS delivers
                    // the child. Match the native 14-point insets and 2-point ring.
                    let width = computed(move || {
                        let measure = crate::kit::fonts::unscaled_text_width(
                            OSD_DETAIL,
                            crate::kit::fonts::SANS,
                            400,
                        );
                        title.with(|label| measure(label)) + 32.0
                    });
                    let frame = computed(move || {
                        if !open() {
                            return None;
                        }
                        control.get()?;
                        Some((
                            at.index(),
                            PlayerChromeFrame {
                                focused: focused.get(),
                                dim: dim.get(),
                                hovered: hovered.get(),
                                ..PlayerChromeFrame::new("control", title.get())
                            },
                        ))
                    });
                    view()
                        .role(AccessibilityRole::Button)
                        .accessible(true)
                        .accessibility_elements_hidden(move || !open())
                        .label(move || if open() { title.get() } else { String::new() })
                        .accessibility_state(move || AccessibilityState {
                            selected: focused.get(),
                            ..Default::default()
                        })
                        .w(move || px(width.get()))
                        .h(px(44.0))
                        .mr(px(10.0))
                        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
                        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
                        .on_press(move || {
                            if open() {
                                touch.notify();
                                press();
                            }
                        })
                        .child(dynamic(move || {
                            let render = renderer.get()?;
                            let (index, value) = frame.get()?;
                            let key = format!("player-strip:{}:{index}", _body.surface);
                            Some(
                                render
                                    .render(key, value)
                                    .accessibility_elements_hidden(true)
                                    .pointer_events(PointerEvents::None),
                            )
                        }))
                },
            )
            .otherwise(native)
            .into_element();
        }
        native().into_element()
    })
    .horizontal()
    .estimated_item_size(px(170.0))
    .element_ref(&list)
}
