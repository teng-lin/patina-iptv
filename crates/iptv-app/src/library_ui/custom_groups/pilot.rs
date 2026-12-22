use super::{caption, control_label, status_text, summary_text};
use crate::kit::facts::Kit;
use crate::kit::i18n::tr;
use crate::kit::list_rows::{self, Mark};
use crate::kit::{fonts, scale::Scale, ui_kit};
use crate::stores::custom_groups::{
    CustomGroupsStore, CustomGroupsView, OrdinaryAction, OrdinaryControls,
};
use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct CustomGroupsAction {
    pub action: u32,
    pub id: String,
    pub label: String,
    pub focused: bool,
    pub background: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct CustomGroupsFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub title: String,
    pub caption: String,
    pub status: String,
    pub summary: String,
    pub close: Option<String>,
    pub font: String,
    pub title_size: f32,
    pub caption_size: f32,
    pub body_size: f32,
    pub summary_size: f32,
    pub item_size: f32,
    pub button_size: f32,
    pub gap: f32,
    pub row_height: f32,
    pub row_margin: f32,
    pub row_padding: f32,
    pub actions_height: f32,
    pub close_height: f32,
    pub close_padding: f32,
    pub close_background: String,
    pub radius: f32,
    pub text: String,
    pub secondary: String,
    pub actions: Vec<CustomGroupsAction>,
}

fn css(color: Rgba) -> String {
    format!("#{:08x}", u32::from(color))
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: CustomGroupsStore,
    kit: Kit,
    covered: Memo<bool>,
    visual: Memo<CustomGroupsFrame>,
    actions: Memo<Option<OrdinaryControls>>,
}

impl Model {
    pub(crate) fn new(
        store: CustomGroupsStore,
        facts: Memo<Option<CustomGroupsView>>,
        kit: Kit,
        size: Scale,
        covered: impl Fn() -> bool + 'static,
    ) -> Self {
        Self {
            store,
            kit,
            covered: computed(covered),
            actions: computed(move || store.ordinary_controls()),
            visual: computed(move || {
                let Some(view) = facts.get() else {
                    return CustomGroupsFrame::default();
                };
                let keys = kit.keys_shown();
                let actions = (0..view.ordinary_len)
                    .filter_map(|at| {
                        let label = control_label(store.control_at(at)?);
                        let focused = keys && view.focused_control == Some(at);
                        let mark = Mark::of(focused, false);
                        Some(CustomGroupsAction {
                            action: at as u32 + 1,
                            id: format!("custom-control-{at}"),
                            label,
                            focused,
                            background: css(mark.bg()),
                            color: css(mark.text()),
                        })
                    })
                    .collect();
                let pitch = list_rows::pitch(size, list_rows::ROW)().0;
                let margin = size.whole(list_rows::GAP);
                let actions_height = pitch * view.ordinary_len as f32;
                CustomGroupsFrame {
                    title: tr("Custom groups").into(),
                    caption: caption().into(),
                    status: status_text(view.status),
                    summary: summary_text(view.summary),
                    close: kit.back_controls().then(|| tr("Close").to_owned()),
                    font: fonts::SANS.to_owned(),
                    title_size: size.text_px(fonts::TITLE).0,
                    caption_size: size.text_px(fonts::CAPTION).0,
                    body_size: size.text_px(fonts::LIST_SECONDARY).0,
                    summary_size: size.text_px(fonts::SECTION).0,
                    item_size: size.text_px(fonts::LIST_ITEM).0,
                    button_size: size.text_px(ui_kit::BUTTON).0,
                    gap: size.of(12.0),
                    row_height: pitch - 2.0 * margin,
                    row_margin: margin,
                    row_padding: size.of(list_rows::INSET),
                    actions_height: if view.on_members_page {
                        actions_height.min(size.of(260.0))
                    } else {
                        actions_height
                    },
                    close_height: size.whole(ui_kit::TOUCH),
                    close_padding: size.of(20.0),
                    close_background: css(ui_kit::button_resting_fill()),
                    radius: crate::theme::RADIUS,
                    text: css(Mark::Plain.text()),
                    secondary: css(ui_kit::secondary()),
                    actions,
                    ..CustomGroupsFrame::default()
                }
            }),
        }
    }

    pub(crate) fn visual(self) -> CustomGroupsFrame {
        self.visual.get()
    }

    pub(crate) fn actions(self) -> Option<OrdinaryControls> {
        self.actions.get()
    }

    pub(crate) fn interactive(self) -> bool {
        !self.covered.get() && self.actions.with(Option::is_some)
    }

    pub(crate) fn press(self, expected: &OrdinaryControls, action: OrdinaryAction) {
        if self.interactive()
            && (!matches!(action, OrdinaryAction::Close) || self.kit.back_controls())
        {
            self.store.press_ordinary(expected, action);
        }
    }
}
