use super::{CustomGroupsStore, ordinary_count};
use iptv_library::{ChannelScope, SourceId};
use iptv_presentation::custom_groups::Page;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(crate) enum OrdinaryAction {
    Close,
    Control(usize),
}

/// The target of a render's bounded controls. Member and group rows stay
/// in the native virtual lists.
#[derive(Clone, PartialEq)]
pub(crate) struct OrdinaryControls {
    source: SourceId,
    page: Page,
    scope: ChannelScope,
    epoch: u64,
    members_revision: u64,
    query: String,
    selected: BTreeSet<String>,
    pub(crate) len: usize,
}

impl CustomGroupsStore {
    pub(crate) fn ordinary_controls(self) -> Option<OrdinaryControls> {
        if !self.owner.is_live() {
            return None;
        }
        self.state.with(|open| {
            let s = open.as_ref().filter(|s| s.editing.is_none())?;
            Some(OrdinaryControls {
                source: s.source,
                page: s.page.clone(),
                scope: s.scope.clone(),
                epoch: self.current_epoch(),
                members_revision: self.members_revision.get(),
                query: s.members.query().to_owned(),
                selected: s.members.selected.clone(),
                len: ordinary_count(s),
            })
        })
    }

    pub(crate) fn press_ordinary(self, expected: &OrdinaryControls, action: OrdinaryAction) {
        if self.ordinary_controls().as_ref() != Some(expected) {
            return;
        }
        match action {
            OrdinaryAction::Close => self.close(),
            OrdinaryAction::Control(at) if at < expected.len => self.act(at),
            OrdinaryAction::Control(_) => {}
        }
    }
}
