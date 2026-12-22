//! Projects the active chooser and revalidates a selection across touch handling.

use crate::kit::facts::TouchHook;
use crate::stores::chooser::{ChooserRow, ChooserStore, PresentedPick, RowKey};
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct ChooserModel {
    pub(crate) store: ChooserStore,
    pub(crate) touch: TouchHook,
    pub(crate) shown: Memo<bool>,
    pub(crate) covered: Memo<bool>,
    pub(crate) style: Memo<ChooserStyle>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChooserStyle {
    pub(crate) keys_shown: bool,
    pub(crate) row_height: f32,
    pub(crate) row_gap: f32,
    pub(crate) row_inset: f32,
    pub(crate) font_size: f32,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct ChooserChoice {
    pub index: u32,
    pub label: String,
    pub checked: bool,
    pub disabled: bool,
    pub focused: bool,
    pub is_action: bool,
}

#[derive(Clone, PartialEq)]
struct Ticket {
    key: RowKey,
    presented: Option<PresentedPick>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct ActionRows {
    opening: u32,
    covered: bool,
    tickets: Vec<Option<Ticket>>,
}

pub(crate) struct Choice {
    index: usize,
    opening: u32,
    ticket: Ticket,
}

impl ActionRows {
    pub(crate) fn resolve(&self, index: usize) -> Option<Choice> {
        let ticket = self.tickets.get(index)?.clone().filter(|_| !self.covered)?;
        Some(Choice {
            index,
            opening: self.opening,
            ticket,
        })
    }
}

impl ChooserModel {
    pub(crate) fn visible(self) -> bool {
        self.shown.get()
    }

    pub(crate) fn rows<const LEAVE: bool>(self) -> (ChooserStyle, Vec<ChooserChoice>) {
        let style = self.style.get();
        let rows = (0..self.store.count(LEAVE))
            .filter_map(|index| {
                let ChooserRow {
                    label,
                    checked,
                    disabled,
                    focused,
                    is_action,
                } = self.store.row(index)?;
                Some(ChooserChoice {
                    index: index as u32,
                    label,
                    checked,
                    disabled,
                    focused: style.keys_shown && focused,
                    is_action,
                })
            })
            .collect();
        (style, rows)
    }

    pub(crate) fn actions<const LEAVE: bool>(self) -> ActionRows {
        let store = self.store;
        ActionRows {
            opening: store.opening(),
            covered: self.covered.get(),
            tickets: store
                .row_keys(LEAVE)
                .into_iter()
                .enumerate()
                .map(|(index, key)| self.ticket_at(index, key))
                .collect(),
        }
    }

    pub(crate) fn select<const LEAVE: bool>(self, choice: Choice) {
        let Choice {
            index,
            opening,
            ticket,
        } = choice;
        if untracked(|| self.still_offered::<LEAVE>(opening, &ticket)) {
            self.store.press_row_guarded(
                index,
                ticket.presented.clone(),
                move || self.touch.notify(),
                || untracked(|| self.still_offered::<LEAVE>(opening, &ticket)),
            );
        }
    }

    fn ticket_at(self, index: usize, key: RowKey) -> Option<Ticket> {
        let store = self.store;
        store.row(index).filter(|row| !row.disabled)?;
        Some(Ticket {
            key,
            presented: store.presented_pick(index),
        })
    }

    fn still_offered<const LEAVE: bool>(self, opening: u32, ticket: &Ticket) -> bool {
        let store = self.store;
        !self.covered.get()
            && self.visible()
            && store.opening() == opening
            && store
                .row_keys(LEAVE)
                .into_iter()
                .enumerate()
                .any(|(index, key)| {
                    key == ticket.key && self.ticket_at(index, key).as_ref() == Some(ticket)
                })
    }
}
