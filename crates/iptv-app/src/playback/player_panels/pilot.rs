//! Project the native Info panel's quick actions for the mixed view.

use super::{
    PanelsStore, QUICK_ACTIONS, Shown, press_card, quick_disabled, quick_label, quick_reason,
    quick_row, quick_row_frame, shown,
};
use crate::kit::facts::{Kit, TouchHook};
use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct PlayerPanelAction {
    pub action: u32,
    pub label: String,
    pub description: Option<String>,
    pub focused: bool,
    pub disabled: bool,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct PlayerPanelFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub actions: Vec<PlayerPanelAction>,
    pub focus_border: String,
    pub focus_fill: String,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Projection {
    // Keep this private. A retune or reopen can preserve every displayed label.
    player: Option<(u64, u64)>,
    pub(crate) frame: PlayerPanelFrame,
}

impl Projection {
    pub(crate) fn resolve(&self, id: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let index = id as usize;
        let action = *QUICK_ACTIONS.get(index)?;
        self.player?;
        // An offered, dimmed Multiview pill still dispatches to press_card.
        // The live action hook denies opening and explains why.
        self.frame.actions.iter().find(|item| item.action == id)?;
        Some(move |model: Model| {
            press_card(model.panels, index, action);
            true
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    player: Memo<Option<(u64, u64)>>,
    covered: Memo<bool>,
    panels: PanelsStore,
    kit: Kit,
}

impl Model {
    pub(crate) fn mount(
        panels: PanelsStore,
        kit: Kit,
        player: Memo<Option<(u64, u64)>>,
        covered: impl Fn() -> bool + 'static,
    ) -> Self {
        Self {
            player,
            covered: computed(covered),
            panels,
            kit,
        }
    }

    pub(crate) fn visible(self) -> bool {
        shown(self.panels) == Shown::Card
            && !(self.panels.hooks().any_overlay_open)()
            && !self.covered.get()
    }

    pub(crate) fn native(self, touch: TouchHook) -> AnyElement {
        quick_row(self.panels, self.kit, touch)
    }

    pub(crate) fn row(self) -> View {
        quick_row_frame(self.kit)
    }

    pub(crate) fn paint_focus(self, frame: &mut PlayerPanelFrame) {
        if !(self.panels.hooks().keys_shown)() {
            for action in &mut frame.actions {
                action.focused = false;
            }
        }
    }

    pub(crate) fn project(self) -> Projection {
        let panels = self.panels.panels_snapshot();
        let actions = QUICK_ACTIONS
            .into_iter()
            .enumerate()
            .filter(|&(_, action)| panels.offers_quick(action))
            .map(|(index, action)| PlayerPanelAction {
                action: index as u32,
                label: quick_label(self.panels, action).to_owned(),
                description: quick_reason(self.panels, action).map(str::to_owned),
                focused: panels.quick == Some(index),
                disabled: quick_disabled(self.panels, action),
            })
            .collect();
        let accent = self.kit.with_theme(|theme| theme.accent);
        Projection {
            player: self.player.get(),
            frame: PlayerPanelFrame {
                actions,
                focus_border: format!("#{:06x}", accent.light),
                focus_fill: format!("#{:06x}", accent.main),
                ..PlayerPanelFrame::default()
            },
        }
    }
}
