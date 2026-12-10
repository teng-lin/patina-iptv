//! Scoped authority while a Wrong game write is pending or admission is in flight.
use iptv_library::inspection::SportsDismissal;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

#[derive(Default)]
pub(crate) struct State(RefCell<BTreeMap<SportsDismissal, Weak<Stamp>>>);

#[derive(Default)]
struct Stamp {
    revision: AtomicU64,
    pending: AtomicUsize,
}

#[derive(Clone)]
pub(super) struct Admission {
    stamp: Arc<Stamp>,
    revision: u64,
}

pub(super) struct Write {
    stamp: Arc<Stamp>,
}

impl State {
    fn stamp(&self, dismissal: &SportsDismissal) -> Arc<Stamp> {
        let mut stamps = self.0.borrow_mut();
        stamps.retain(|_, stamp| stamp.strong_count() != 0);
        if let Some(stamp) = stamps.get(dismissal).and_then(Weak::upgrade) {
            return stamp;
        }
        let stamp = Arc::new(Stamp::default());
        stamps.insert(dismissal.clone(), Arc::downgrade(&stamp));
        stamp
    }

    pub(super) fn admit(&self, dismissal: &SportsDismissal) -> Option<Admission> {
        let stamp = self.stamp(dismissal);
        let revision = stamp.revision.load(Ordering::SeqCst);
        let admission = Admission { stamp, revision };
        admission.current().then_some(admission)
    }

    pub(super) fn begin_write(&self, dismissal: &SportsDismissal) -> Write {
        let stamp = self.stamp(dismissal);
        stamp.pending.fetch_add(1, Ordering::SeqCst);
        stamp.revision.fetch_add(1, Ordering::SeqCst);
        Write { stamp }
    }
}

impl Admission {
    pub(super) fn current(&self) -> bool {
        self.stamp.pending.load(Ordering::SeqCst) == 0
            && self.stamp.revision.load(Ordering::SeqCst) == self.revision
    }
}

impl Drop for Write {
    fn drop(&mut self) {
        self.stamp.pending.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_library::{SourceId, inspection::ChannelRef};
    use iptv_providers::ContentId;

    #[test]
    fn dismissal_invalidates_only_matching_admissions_even_if_write_finishes() {
        let original = SportsDismissal {
            channel: ChannelRef {
                source: SourceId(1),
                content: ContentId::from_stored("generated"),
            },
            source_incarnation: "generated-owner".into(),
            event: "generated-event".into(),
            revision: "generated-evidence".into(),
        };
        let alternative = SportsDismissal {
            revision: "generated-alternative".into(),
            ..original.clone()
        };
        let state = State::default();
        let first = state.admit(&original).unwrap();
        let other = state.admit(&alternative).unwrap();
        let write = state.begin_write(&original);
        let duplicate = state.begin_write(&original);
        assert!(other.current());
        assert!(!first.current());
        assert!(state.admit(&original).is_none());
        drop(write);
        assert!(state.admit(&original).is_none());
        drop(duplicate);
        assert!(!first.current());
        assert!(
            state.admit(&original).unwrap().current(),
            "the durable decision is checked separately"
        );
    }
}
