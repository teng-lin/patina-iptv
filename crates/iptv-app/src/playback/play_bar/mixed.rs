//! Ordinary bar actions for the opt-in TSX renderer. Layout, action admission,
//! pointer behavior and remote selection remain owned by the native bar.

use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;

use super::{
    Control, LIVE_GAMES_LABEL_SIZE, Layout, Measures, RESTING_ALPHA, TEXT_DISABLED_ALPHA, WHITE,
    button_accessibility, control_id, control_label_tr, destination_active, destination_open, icon,
    measures, order, press_control,
};
use crate::stores::play_bar::ActionTarget;
use crate::{
    kit::{
        facts::{Kit, TouchHook},
        playback_words,
        ui_kit::icons,
    },
    stores::play_bar::PlayBarStore,
};
use nsh_core::Checked;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlayBarItem {
    pub id: String,
    pub title: String,
    pub action: u32,
    pub width: f32,
    pub icon_markup: String,
    pub text_label: Option<String>,
    pub opacity: f32,
    pub border_color: String,
    pub background: String,
    pub selected: bool,
    pub disabled: bool,
    pub busy: bool,
    pub pressed: Option<bool>,
    pub expanded: Option<bool>,
    pub has_popup: bool,
    pub description: Option<String>,
    pub volume: bool,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlayBarGroup {
    pub items: Vec<PlayBarItem>,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlayBarFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub button_size: f32,
    pub button_gap: f32,
    pub group_gap: f32,
    pub text_size: f32,
    pub leading_width: f32,
    pub trailing_width: f32,
    pub groups: Vec<PlayBarGroup>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: PlayBarFrame,
    // Keep level changes out of action identity and the bar's render loop.
    // Rebuilding the slider for every sample would lose its pointer capture.
    pub(crate) volume: Option<Memo<u32>>,
    actions: Vec<Control>,
    target: Option<ActionTarget>,
    playing: (crate::PlayingKind, Option<usize>, Option<usize>),
    overflow: Vec<Control>,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let control = *self.actions.get(index.checked_sub(1)? as usize)?;
        Some(move |model: Model| model.apply(control))
    }
}

type ItemMemos = [Vec<(Control, Memo<PlayBarItem>)>; 5];

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    measures: Measures,
    text_size: f32,
    leading_width: f32,
    trailing_width: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: PlayBarStore,
    touch: TouchHook,
    layout: Memo<Layout>,
    visible: Memo<bool>,
    geometry: Memo<Geometry>,
    target: Memo<Option<ActionTarget>>,
    playing: Memo<(crate::PlayingKind, Option<usize>, Option<usize>)>,
    window: Stored<WindowRef>,
    items: Stored<ItemMemos>,
    volume: Memo<u32>,
}

impl Model {
    pub(crate) fn mount(
        store: PlayBarStore,
        kit: Kit,
        touch: TouchHook,
        layout: Memo<Layout>,
        ui_visible: Memo<bool>,
    ) -> Self {
        let window = stored(nsh_core::element::desktop::current_window());
        let hooks = store.hooks();
        let target_hook = hooks.action_target.clone();
        // The source key is a memo of its own. A title's progress updates can
        // change the underlying player signal while leaving its identity equal.
        let target = computed(move || target_hook());
        let shows = hooks.shows.clone();
        let covered = hooks.layer_accessibility_hidden.clone();
        let visible = computed(move || {
            ui_visible.get()
                && shows()
                && !covered()
                && !store.strip_open()
                && target.with(Option::is_some)
        });
        let geometry = computed(move || {
            let extra = super::record_caption(store, layout).map_or(0.0, |(_, extra)| extra);
            let layout = layout.get();
            let size = measures(layout.label_live_games);
            Geometry {
                measures: size,
                text_size: crate::kit::scale::font_px(LIVE_GAMES_LABEL_SIZE).0,
                leading_width: size.side(order::ADJUST, order::BROWSE, &layout.row),
                trailing_width: size.side(order::PROGRAM, order::VIEW, &layout.row) + extra,
            }
        });
        let playing = computed(move || {
            (
                (hooks.playing_kind)(),
                (hooks.playing_channel)(),
                (hooks.pending_channel)(),
            )
        });
        let volume = computed(move || u32::from((hooks.audible_volume)().min(100)));
        let items = stored(order::GROUPS.map(|group| {
            group
                .iter()
                .copied()
                .map(|control| {
                    (
                        control,
                        computed(move || item(store, kit, control, layout, window)),
                    )
                })
                .collect()
        }));
        Self {
            store,
            touch,
            layout,
            visible,
            geometry,
            target,
            playing,
            window,
            items,
            volume,
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.visible.get()
    }

    pub(crate) fn volume_offered(self) -> bool {
        self.layout
            .with(|layout| layout.row.contains(&Control::Volume))
    }

    fn volume_enabled(self) -> bool {
        let hooks = self.store.hooks();
        (hooks.control_shown)(Control::Volume) && (hooks.control_enabled)(Control::Volume)
    }

    pub(crate) fn set_volume(self, level: i32) -> bool {
        if !self.visible() || !self.volume_offered() || !self.volume_enabled() {
            return false;
        }
        (self.store.hooks().set_volume)(level);
        self.store.command(super::PlayBarCommand::Used);
        true
    }

    pub(crate) fn render_volume(self, current: impl Fn() -> bool + 'static) -> AnyElement {
        super::volume(self.store, current).into_element()
    }

    pub(crate) fn project(self) -> Projection {
        let layout = self.layout.get();
        let geometry = self.geometry.get();
        let size = geometry.measures;
        let mut actions = Vec::new();
        let groups = self.items.with(|groups| {
            groups
                .iter()
                .map(|group| PlayBarGroup {
                    items: group
                        .iter()
                        .filter(|(control, _)| layout.row.contains(control))
                        .map(|(control, memo)| {
                            let mut item = memo.get();
                            if !item.volume {
                                actions.push(*control);
                                item.action = actions.len() as u32;
                            }
                            item
                        })
                        .collect(),
                })
                .collect()
        });
        Projection {
            frame: PlayBarFrame {
                open: true,
                button_size: size.button,
                button_gap: size.button_gap,
                group_gap: size.group_gap,
                text_size: geometry.text_size,
                leading_width: geometry.leading_width,
                trailing_width: geometry.trailing_width,
                groups,
                ..PlayBarFrame::default()
            },
            volume: (layout.row.contains(&Control::Volume) && self.volume_enabled())
                .then_some(self.volume),
            actions,
            target: self.target.get(),
            playing: self.playing.get(),
            overflow: layout.more,
        }
    }

    fn apply(self, control: Control) -> bool {
        if !self.visible()
            || !self.layout.with(|layout| layout.row.contains(&control))
            || !(self.store.hooks().control_shown)(control)
        {
            return false;
        }
        let window =
            matches!(control, Control::More | Control::Fullscreen).then(|| self.window.get());
        press_control(self.store, self.touch, control, window);
        true
    }
}

fn item(
    store: PlayBarStore,
    kit: Kit,
    control: Control,
    layout: Memo<Layout>,
    window: Stored<WindowRef>,
) -> PlayBarItem {
    let size = measures(control == Control::LiveGames && layout.with(|l| l.label_live_games));
    if control == Control::Volume {
        return PlayBarItem {
            id: control_id(control).into(),
            width: size.volume,
            title: control_label_tr(control).into(),
            disabled: !(store.hooks().control_shown)(control)
                || !(store.hooks().control_enabled)(control),
            volume: true,
            ..PlayBarItem::default()
        };
    }
    let hooks = store.hooks();
    let accessibility = button_accessibility(store, &hooks, control);
    let enabled = (hooks.control_enabled)(control);
    let color = if control == Control::Record && (hooks.recording_active)() {
        crate::theme::RECORDING
    } else if destination_active(store, control) {
        kit.with_theme(|t| t.accent.light)
    } else {
        WHITE
    };
    let border = kit.with_theme(|t| t.accent.light);
    let ring = accessibility.selected || destination_open(store, control);
    let (text_label, extra) = match control {
        Control::LiveGames if layout.with(|l| l.label_live_games) => {
            (Some(control_label_tr(control).to_owned()), 0.0)
        }
        Control::Record => super::record_caption(store, layout)
            .map_or((None, 0.0), |(label, extra)| (Some(label), extra)),
        _ => (None, 0.0),
    };
    let icon_markup = if text_label.is_some() {
        String::new()
    } else {
        let icon = window.with(|window| icon(store, control, Some(window)));
        icons::markup(icon).replace("currentColor", &format!("#{color:06X}"))
    };
    PlayBarItem {
        id: control_id(control).into(),
        title: (hooks.control_label)(control).into(),
        width: size.control(control) + extra,
        icon_markup,
        text_label: text_label.clone(),
        opacity: if enabled {
            1.0
        } else {
            f32::from(TEXT_DISABLED_ALPHA) / 255.0
        },
        border_color: format!("#{border:06X}{:02X}", if ring { 255 } else { 0 }),
        background: if control == Control::PlayPause {
            format!("#FFFFFF{:02X}", RESTING_ALPHA * 2)
        } else {
            "#FFFFFF00".into()
        },
        selected: accessibility.selected,
        disabled: !(hooks.control_shown)(control),
        busy: accessibility.busy,
        pressed: accessibility.pressed.map(|p| p == Checked::True),
        expanded: accessibility.expanded,
        has_popup: accessibility.has_popup,
        description: if control == Control::Record {
            text_label
        } else {
            (control == Control::Multiview)
                .then(|| {
                    (hooks.multiview_disabled_reason)()
                        .map(|why| playback_words::reason(why).to_owned())
                })
                .flatten()
        },
        ..PlayBarItem::default()
    }
}
