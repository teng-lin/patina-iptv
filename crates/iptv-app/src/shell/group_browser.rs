use crate::stores::{
    channels_list::{ChannelsListStore, EntryTarget},
    guide::{GuideCommand, GuideStore},
};
use iptv_nav::Action;
use iptv_presentation::channel_list::ListPane;

use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct BrowserGroup {
    pub name: String,
    pub expanded: Option<bool>,
    pub options: bool,
}
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GroupBrowserFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub player: bool,
    pub selected: i32,
    pub title: String,
    pub close_label: String,
    pub options_label: String,
    pub rows: Vec<BrowserGroup>,
    pub inputs: Vec<GroupInput>,
}
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct GroupInput {
    pub sequence: u32,
    pub step: i32,
    pub page: bool,
    pub choose: bool,
    pub options: bool,
}
#[derive(Clone, Copy)]
pub(crate) struct Browser {
    guide: GuideStore,
    channels: ChannelsListStore,
    visible: Memo<bool>,
    player: bool,
    pub(crate) inputs: Signal<Vec<GroupInput>>,
}
#[derive(Clone, PartialEq)]
pub(crate) struct Snapshot {
    targets: Vec<EntryTarget>,
    pub(crate) frame: GroupBrowserFrame,
}

impl Browser {
    pub(crate) fn new(guide: GuideStore, channels: ChannelsListStore, visible: Memo<bool>) -> Self {
        Self {
            guide,
            channels,
            visible,
            player: channels.is_open_untracked(),
            inputs: signal(Vec::new()),
        }
    }
    pub(crate) fn visible(self) -> bool {
        self.visible.get()
    }
    pub(crate) fn project(self) -> Snapshot {
        use crate::kit::i18n::tr;
        let hooks = self.guide.hooks();
        (hooks.guide_data)();
        let catalog = (hooks.catalog)();
        let current = self.channels.current_entry();
        let (targets, rows): (Vec<_>, Vec<_>) = (0..self.channels.visible_entries().len())
            .filter_map(|i| {
                let (target, name) = self.channels.entry_row(i)?;
                let expanded =
                    crate::kit::listing_labels::playlist_expanded(target.entry, &*catalog);
                let options = !self.player || self.channels.has_group_options(target.entry);
                Some((
                    target,
                    BrowserGroup {
                        name,
                        expanded,
                        options,
                    },
                ))
            })
            .unzip();
        let selected = targets
            .iter()
            .position(|t| t.entry == current)
            .map_or(-1, |i| i as i32);
        Snapshot {
            targets,
            frame: GroupBrowserFrame {
                selected,
                player: self.player,
                rows,
                title: tr("Groups").into(),
                close_label: tr("Close").into(),
                options_label: tr("More").into(),
                ..Default::default()
            },
        }
    }
    pub(crate) fn apply(self, snapshot: &Snapshot, index: usize, options: bool, close: bool) {
        let b = self;
        let selected = if close {
            None
        } else {
            if options && !snapshot.frame.rows.get(index).is_some_and(|r| r.options) {
                return;
            }
            let Some(target) = snapshot.targets.get(index).cloned() else {
                return;
            };
            Some(target)
        };
        let Some(target) = selected else {
            if b.player {
                b.channels.back()
            } else {
                b.guide
                    .command(GuideCommand::CloseColumns { clear_hint: true })
            }
            return;
        };
        if !b
            .channels
            .entry_row(index)
            .is_some_and(|(t, _)| t == target)
        {
            return;
        }
        let entry = target.entry;
        if b.player {
            if options {
                b.channels.open_group_options(entry);
            } else {
                b.channels.tap_entry(entry);
                if b.channels
                    .state()
                    .is_some_and(|s| s.pane == ListPane::Groups)
                {
                    b.channels.key(Action::MoveRight);
                }
            }
        } else {
            let hooks = b.guide.hooks();
            if options {
                (hooks.open_group_options)(entry);
            } else {
                (hooks.activate_entry)(entry);
            }
        }

        // The native columns stay beside empty lists. A modal drawer hides
        // the explanation, so dismiss it once this exact empty list is shown.
        if !options
            && b.guide.list_entry_untracked() == entry
            && untracked(|| b.guide.list_len()) == 0
        {
            if b.player
                && b.channels
                    .state()
                    .is_some_and(|s| s.pane == ListPane::Groups)
            {
                b.channels.back();
            }
            b.guide
                .command(GuideCommand::CloseColumns { clear_hint: true });
        }
    }
}
