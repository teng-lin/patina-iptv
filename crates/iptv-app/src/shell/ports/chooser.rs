//! Live shell port for `ChooserStore`.

use std::rc::Rc;

use iptv_core::cast::{Receiver, Target};
use iptv_presentation::i18n::Language;
use iptv_runtime::Runtime;
use iptv_runtime::model::SourceId;

use crate::stores::chooser::{ChooserPort, HistoryItem};
use crate::stores::ports::BoxFuture;

/// Live implementation of [`ChooserPort`] backed by an explicit [`Runtime`].
pub(crate) struct LiveChooserPort {
    runtime: Rc<Runtime>,
}

impl LiveChooserPort {
    pub(crate) fn new(runtime: Rc<Runtime>) -> Self {
        Self { runtime }
    }
}

impl ChooserPort for LiveChooserPort {
    fn active_cast_receiver(&self) -> Option<Receiver> {
        match self.runtime.cast_target() {
            Some((Target::Network(current), _)) => Some(current),
            _ => None,
        }
    }

    fn history_entries(
        &self,
        playing: Option<usize>,
        now_minute: i32,
    ) -> (Vec<HistoryItem>, Option<usize>) {
        let schedule = self.runtime.schedule();
        let recent = self.runtime.recent_channels();
        let history = iptv_presentation::favorites::history(recent, playing);
        let items = history
            .channels
            .iter()
            .map(|&ch| {
                let p = schedule.program_at(ch, now_minute);
                HistoryItem {
                    channel: ch,
                    name: schedule.channel_name(ch),
                    listing: schedule.listing(ch, p),
                    key: schedule.channel_key(ch).unwrap_or_default(),
                }
            })
            .collect();
        (items, history.playing)
    }

    fn favorite_channel_of(&self, key: &str) -> Option<usize> {
        self.runtime.favorites_channel_of(key)
    }

    fn remove_missing_favorites(&self, keys: Vec<(SourceId, String)>) -> BoxFuture<()> {
        let removed = self.runtime.remove_missing_favorites(keys);
        Box::pin(async move {
            removed.await;
        })
    }

    fn leave_app(&self) {
        crate::shell::back::leave();
    }

    fn language(&self) -> &'static Language {
        crate::kit::i18n::language()
    }
}
