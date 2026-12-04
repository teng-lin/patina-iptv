//! Standalone store for "Choose guide data…" (`guide_assign_view`).
//!
//! Owns the modal picker state and request epoch privately under its window's
//! NSH owner, talks to the runtime and shell through [`GuideAssignPort`], and
//! exposes typed commands and read-only view projections.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use iptv_nav::Action;
use iptv_presentation::library::guide_assign::{Effect, Key, Picker, Row, Subject};
use iptv_presentation::request_state::Epoch;
use iptv_runtime::data::assign::{Applied, Choice, Current};
use iptv_runtime::model::{GuideChannel, SourceId};
use nsh_core::prelude::{Signal, Stored, signal, stored};

use crate::kit::i18n::{tr, trf};

pub(crate) type BoxFuture<T> = Pin<Box<dyn Future<Output = T>>>;

/// Resolved playlist channel for opening the guide-data chooser.
pub(crate) struct ResolvedChannel {
    pub(crate) playlist: SourceId,
    pub(crate) key: String,
    pub(crate) name: String,
}

/// Loaded guide candidates, source titles in priority order, and current binding.
pub(crate) struct LoadedGuideData {
    pub(crate) channels: Vec<GuideChannel>,
    pub(crate) feeds: Vec<(iptv_epg::FeedId, String)>,
    pub(crate) current: Current,
}

/// Narrow host/runtime boundary for [`GuideAssignStore`].
pub(crate) trait GuideAssignPort {
    fn resolve_channel(&self, channel: usize) -> Option<ResolvedChannel>;
    fn load(&self, playlist: SourceId, key: String) -> BoxFuture<LoadedGuideData>;
    fn choose(
        &self,
        playlist: SourceId,
        key: String,
        choice: Choice,
        on_done: Box<dyn FnOnce(Applied)>,
    );
    fn spawn(&self, task: BoxFuture<()>);
    fn notify(&self, message: &'static str);
    fn dismiss_keyboard(&self);
}

/// Feature store for the guide-data assignment modal.
#[derive(Clone, Copy)]
pub(crate) struct GuideAssignStore {
    picker: Signal<Option<Picker>>,
    epoch: Stored<Epoch>,
    port: Stored<Rc<dyn GuideAssignPort>>,
}

impl GuideAssignStore {
    pub(crate) fn new(port: impl GuideAssignPort + 'static) -> Self {
        Self {
            picker: signal(None),
            epoch: stored(Epoch::default()),
            port: stored(Rc::new(port) as Rc<dyn GuideAssignPort>),
        }
    }

    pub(crate) fn is_open(self) -> bool {
        self.is_alive() && self.picker.with(Option::is_some)
    }

    /// Opens the chooser for catalog channel `channel` of the playlist on
    /// screen, or shows a notice when none is available.
    pub(crate) fn open(self, channel: usize) {
        let Some(port) = self.port_ref() else {
            return;
        };
        let Some(resolved) = port.resolve_channel(channel) else {
            let _ = self.next_request();
            port.notify(tr("No playlist on screen"));
            return;
        };
        let request = self.next_request();
        self.picker.set(Some(Picker::new(Subject {
            playlist: resolved.playlist,
            current: Current::default(),
            name: resolved.name.clone(),
            key: resolved.key.clone(),
            channels: Vec::new(),
            feeds: Vec::new(),
        })));
        let playlist = resolved.playlist;
        let key = resolved.key;
        let name = resolved.name;
        let load_future = port.load(playlist, key.clone());
        port.spawn(Box::pin(async move {
            let mut loaded = load_future.await;
            if !self.is_current(request) {
                return;
            }
            if loaded.channels.is_empty() {
                self.close();
                if let Some(port) = self.port_ref() {
                    port.notify(tr("No guide data is stored yet: update the guide first"));
                }
                return;
            }
            // The sources in the user's order (the first one wins), each by name.
            loaded.channels.sort_by_key(|c| {
                loaded
                    .feeds
                    .iter()
                    .position(|(f, _)| *f == c.feed)
                    .unwrap_or(usize::MAX)
            });
            let subject = Subject {
                playlist,
                current: loaded.current,
                name,
                key,
                channels: loaded.channels,
                feeds: loaded.feeds,
            };
            self.picker.set(Some(Picker::new(subject)));
        }));
    }

    pub(crate) fn close(self) {
        let Some(_) = self.epoch.try_with(Epoch::advance) else {
            return;
        };
        let was_open = self.picker.with_untracked(Option::is_some);
        if was_open {
            self.picker.set(None);
            if let Some(port) = self.port_ref() {
                port.dismiss_keyboard();
            }
        }
    }

    /// A remote action while the chooser is open.
    pub(crate) fn key(self, action: Action) {
        let key = match action {
            Action::MoveUp => Key::Up,
            Action::MoveDown => Key::Down,
            Action::PageUp | Action::ChannelUp => Key::PageUp,
            Action::PageDown | Action::ChannelDown => Key::PageDown,
            Action::Select => Key::Ok,
            Action::Back | Action::ShowMenu => Key::Back,
            _ => return,
        };
        self.apply(|picker| picker.key(key));
    }

    /// The platform's Back: ends typing, then closes.
    pub(crate) fn back(self) -> bool {
        self.key(Action::Back);
        true
    }

    pub(crate) fn tap(self, index: usize) {
        self.apply(|picker| picker.tap(index));
    }

    pub(crate) fn set_query(self, text: &str) {
        if !self.is_alive() {
            return;
        }
        let changed = self
            .picker
            .with_untracked(|state| state.as_ref().is_some_and(|picker| picker.query() != text));
        if changed {
            self.apply(|picker| {
                picker.set_query(text);
                None
            });
        }
    }

    pub(crate) fn submit(self) {
        if !self.is_alive() || self.picker.with_untracked(Option::is_none) {
            return;
        }
        self.apply(|picker| {
            picker.submit();
            None
        });
        if let Some(port) = self.port_ref() {
            port.dismiss_keyboard();
        }
    }

    pub(crate) fn set_typing(self, typing: bool) {
        if !self.is_alive() {
            return;
        }
        let changed = self.picker.with_untracked(|state| {
            state
                .as_ref()
                .is_some_and(|picker| picker.typing() != typing)
        });
        if changed {
            self.apply(|picker| {
                picker.set_typing(typing);
                None
            });
        }
    }

    // --- Read-only view projections ----------------------------------------

    pub(crate) fn title(self) -> String {
        self.read(|picker| {
            trf(
                "Guide data for {channel}",
                &[("channel", (&picker.subject().name).into())],
            )
        })
        .unwrap_or_default()
    }

    pub(crate) fn now_line(self) -> String {
        self.read(format_now_line).unwrap_or_default()
    }

    pub(crate) fn is_busy(self) -> bool {
        self.read(Picker::busy).unwrap_or(false)
    }

    pub(crate) fn row_count(self) -> usize {
        self.read(Picker::len).unwrap_or(0)
    }

    pub(crate) fn focus_index(self) -> Option<usize> {
        self.read(Picker::focus_index)
    }

    pub(crate) fn is_typing(self) -> bool {
        self.read(Picker::typing).unwrap_or(false)
    }

    pub(crate) fn query(self) -> String {
        self.read(|picker| picker.query().to_owned())
            .unwrap_or_default()
    }

    pub(crate) fn row_is_current(self, index: usize) -> bool {
        self.read(|picker| picker.row(index).is_some_and(|row| picker.is_current(&row)))
            .unwrap_or(false)
    }

    pub(crate) fn row_title(self, index: usize) -> String {
        self.read(|picker| match picker.row(index) {
            Some(Row::Filter) => {
                if picker.all() {
                    tr("Showing every guide channel").to_owned()
                } else {
                    tr("Showing only guide channels no channel uses").to_owned()
                }
            }
            Some(Row::Automatic) => tr("Automatic").to_owned(),
            Some(Row::NoGuide) => tr("No guide data").to_owned(),
            Some(Row::Channel(..)) => picker
                .channel(index)
                .map(|c| c.name.clone().unwrap_or_else(|| c.epg_channel.clone()))
                .unwrap_or_default(),
            _ => String::new(),
        })
        .unwrap_or_default()
    }

    pub(crate) fn row_detail(self, index: usize) -> String {
        self.read(|picker| match picker.row(index) {
            Some(Row::Filter) => trf(
                "{count} shown · OK to switch",
                &[("count", picker.matches().into())],
            ),
            Some(Row::Automatic) => tr("Matched by its guide id and name").to_owned(),
            Some(Row::NoGuide) => tr("The guide shows no programs for it").to_owned(),
            Some(Row::Channel(..)) => picker
                .channel(index)
                .map(|c| format_channel_detail(picker, c))
                .unwrap_or_default(),
            _ => String::new(),
        })
        .unwrap_or_default()
    }

    // --- Private helpers ---------------------------------------------------

    fn port_ref(self) -> Option<Rc<dyn GuideAssignPort>> {
        self.port.try_with(|port| Rc::clone(port))
    }

    fn next_request(self) -> u64 {
        self.epoch.try_with(|epoch| epoch.advance()).unwrap_or(0)
    }

    fn is_current(self, request: u64) -> bool {
        self.epoch.try_with(|current| current.current()) == Some(request)
    }

    fn is_alive(self) -> bool {
        self.epoch.try_with(|_| ()).is_some()
    }

    fn read<R>(self, read: impl FnOnce(&Picker) -> R) -> Option<R> {
        if !self.is_alive() {
            return None;
        }
        self.picker.with(|state| state.as_ref().map(read))
    }

    fn apply(self, edit: impl FnOnce(&mut Picker) -> Option<Effect>) {
        if !self.is_alive() || self.picker.with_untracked(Option::is_none) {
            return;
        }
        let mut pending = None;
        self.picker.update(|state| {
            if let Some(picker) = state.as_mut() {
                let subject = picker.subject();
                let (playlist, key) = (subject.playlist, subject.key.clone());
                pending = edit(picker).map(|effect| (playlist, key, effect));
            }
        });
        if let Some((playlist, key, effect)) = pending {
            self.perform(playlist, key, effect);
        }
    }

    fn perform(self, playlist: SourceId, key: String, effect: Effect) {
        match effect {
            Effect::Type => {}
            Effect::Close => self.close(),
            Effect::Choose(choice) => {
                log::info!("iptv guide choice: {}", choice_name(&choice));
                let request = self.next_request();
                let Some(port) = self.port_ref() else {
                    return;
                };
                port.choose(
                    playlist,
                    key,
                    choice,
                    Box::new(move |applied| {
                        if self.is_current(request) {
                            if let Some(port) = self.port_ref() {
                                port.notify(applied_words(applied));
                            }
                            self.close();
                        }
                    }),
                );
            }
        }
    }
}

/// What the channel's guide is now.
fn format_now_line(picker: &Picker) -> String {
    let subject = picker.subject();
    let bound = subject.current.bound.as_ref().map(|(feed, id, kind)| {
        let name = subject
            .channels
            .iter()
            .find(|c| c.feed == *feed && c.epg_channel == *id)
            .and_then(|c| c.name.clone())
            .unwrap_or_else(|| id.clone());
        let args = [
            ("name", (&name).into()),
            ("source", picker.feed_name(*feed).into()),
        ];
        match kind {
            iptv_epg::MatchKind::Override => trf("Now: {name} ({source}, chosen by you)", &args),
            _ => trf("Now: {name} ({source}, matched automatically)", &args),
        }
    });
    match (&subject.current.choice, bound) {
        (Some(Choice::NoGuide), _) => tr("Now: no guide data (chosen by you)").to_owned(),
        (_, Some(bound)) => bound,
        (Some(Choice::Channel { .. }), None) => {
            tr("Now: chosen by you; shows after the next guide update").to_owned()
        }
        _ => tr("Now: no guide channel matches it").to_owned(),
    }
}

fn format_channel_detail(picker: &Picker, channel: &GuideChannel) -> String {
    let feed = picker.feed_name(channel.feed);
    let args = [
        ("id", (&channel.epg_channel).into()),
        ("source", feed.into()),
    ];
    if channel.assigned {
        trf("{id} · {source} · in use", &args)
    } else {
        format!("{} · {feed}", channel.epg_channel)
    }
}

/// For the log: the kind of choice, no ids.
fn choice_name(choice: &Choice) -> &'static str {
    match choice {
        Choice::Automatic => "automatic",
        Choice::NoGuide => "no guide",
        Choice::Channel { .. } => "a guide channel",
    }
}

fn applied_words(applied: Applied) -> &'static str {
    match applied {
        Applied::Now => tr("Guide data changed"),
        Applied::Downloading => tr("Saved; the guide is downloading to show it"),
        Applied::Later => tr("Saved; it shows after the next guide update"),
        Applied::Failed => tr("The choice could not be saved"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::task::{Context, Poll, Waker};

    use futures_channel::oneshot;
    use nsh_core::element::create_root;

    type ChooseCallback = Box<dyn FnOnce(Applied)>;

    #[derive(Default)]
    struct FakePort {
        resolved: RefCell<VecDeque<Option<ResolvedChannel>>>,
        loads: RefCell<VecDeque<oneshot::Receiver<LoadedGuideData>>>,
        tasks: RefCell<Vec<BoxFuture<()>>>,
        chosen: RefCell<Vec<(SourceId, String, Choice)>>,
        completions: RefCell<Vec<ChooseCallback>>,
        notices: RefCell<Vec<&'static str>>,
        keyboard_dismissals: Cell<usize>,
    }

    impl FakePort {
        fn push_channel(&self, playlist: SourceId, key: &str, name: &str) {
            self.resolved.borrow_mut().push_back(Some(ResolvedChannel {
                playlist,
                key: key.to_owned(),
                name: name.to_owned(),
            }));
        }

        fn push_missing_channel(&self) {
            self.resolved.borrow_mut().push_back(None);
        }

        fn push_load(&self) -> oneshot::Sender<LoadedGuideData> {
            let (tx, rx) = oneshot::channel();
            self.loads.borrow_mut().push_back(rx);
            tx
        }

        fn poll_tasks(&self) {
            let mut pending = Vec::new();
            let mut tasks = std::mem::take(&mut *self.tasks.borrow_mut());
            let mut cx = Context::from_waker(Waker::noop());
            for mut task in tasks.drain(..) {
                if task.as_mut().poll(&mut cx) == Poll::Pending {
                    pending.push(task);
                }
            }
            self.tasks.borrow_mut().extend(pending);
        }

        fn complete_oldest_save(&self, applied: Applied) {
            let cb = self.completions.borrow_mut().remove(0);
            cb(applied);
        }
    }

    impl GuideAssignPort for Rc<FakePort> {
        fn resolve_channel(&self, _channel: usize) -> Option<ResolvedChannel> {
            self.resolved.borrow_mut().pop_front().flatten()
        }

        fn load(&self, _playlist: SourceId, _key: String) -> BoxFuture<LoadedGuideData> {
            let rx = self
                .loads
                .borrow_mut()
                .pop_front()
                .expect("test queued a load receiver");
            Box::pin(async move { rx.await.expect("test sent loaded guide data") })
        }

        fn choose(
            &self,
            playlist: SourceId,
            key: String,
            choice: Choice,
            on_done: Box<dyn FnOnce(Applied)>,
        ) {
            self.chosen.borrow_mut().push((playlist, key, choice));
            self.completions.borrow_mut().push(on_done);
        }

        fn spawn(&self, task: BoxFuture<()>) {
            self.tasks.borrow_mut().push(task);
        }

        fn notify(&self, message: &'static str) {
            self.notices.borrow_mut().push(message);
        }

        fn dismiss_keyboard(&self) {
            self.keyboard_dismissals
                .set(self.keyboard_dismissals.get() + 1);
        }
    }

    fn sample_loaded() -> LoadedGuideData {
        LoadedGuideData {
            channels: vec![
                GuideChannel {
                    feed: iptv_epg::FeedId(2),
                    epg_channel: "alt-news".into(),
                    name: Some("Alt News".into()),
                    assigned: false,
                },
                GuideChannel {
                    feed: iptv_epg::FeedId(1),
                    epg_channel: "one".into(),
                    name: Some("Guide One".into()),
                    assigned: true,
                },
            ],
            feeds: vec![
                (iptv_epg::FeedId(1), "Main Guide".into()),
                (iptv_epg::FeedId(2), "Alt Guide".into()),
            ],
            current: Current::default(),
        }
    }

    #[test]
    fn the_log_names_no_channel_and_every_outcome_has_words() {
        let chosen = Choice::Channel {
            feed: iptv_epg::FeedId(1),
            epg_channel: "private.id".into(),
        };
        assert_eq!(choice_name(&chosen), "a guide channel");
        assert_eq!(choice_name(&Choice::Automatic), "automatic");
        assert_eq!(choice_name(&Choice::NoGuide), "no guide");
        assert_eq!(applied_words(Applied::Now), "Guide data changed");
        assert_eq!(
            applied_words(Applied::Failed),
            "The choice could not be saved"
        );
    }

    #[test]
    fn open_loads_channels_in_feed_order_and_narrows_with_filter_and_query() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let port = Rc::new(FakePort::default());
            port.push_channel(SourceId(1), "ch-3", "Test Channel Three");
            let load_tx = port.push_load();

            let store = GuideAssignStore::new(Rc::clone(&port));
            assert!(!store.is_open());
            store.open(2);
            assert!(store.is_open());
            assert_eq!(store.title(), "Guide data for Test Channel Three");

            load_tx.send(sample_loaded()).ok();
            port.poll_tasks();

            // Feed 1 ("Guide One") is sorted ahead of Feed 2 ("Alt News").
            assert_eq!(store.row_count(), 6);
            assert_eq!(store.row_title(4), "Guide One");
            assert_eq!(store.row_detail(4), "one · Main Guide · in use");
            assert_eq!(store.row_title(5), "Alt News");
            assert_eq!(store.row_detail(5), "alt-news · Alt Guide");

            // Toggle unused-only filter (row 1).
            store.tap(1);
            assert_eq!(
                store.row_title(1),
                "Showing only guide channels no channel uses"
            );
            assert_eq!(store.row_count(), 5);
            assert_eq!(store.row_title(4), "Alt News");

            // Narrow by query and submit.
            store.set_typing(true);
            assert!(store.is_typing());
            store.set_query("alt");
            assert_eq!(store.query(), "alt");
            store.submit();
            assert!(!store.is_typing());
            assert_eq!(port.keyboard_dismissals.get(), 1);
        });
        owner.dispose();
    }

    #[test]
    fn open_without_playlist_or_guide_channels_notifies_and_stays_closed() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let port = Rc::new(FakePort::default());
            port.push_missing_channel();
            let store = GuideAssignStore::new(Rc::clone(&port));

            store.open(0);
            assert!(!store.is_open());
            assert_eq!(*port.notices.borrow(), vec!["No playlist on screen"]);

            port.push_channel(SourceId(1), "ch-1", "Channel One");
            let empty_tx = port.push_load();
            store.open(0);
            assert!(store.is_open());
            empty_tx
                .send(LoadedGuideData {
                    channels: Vec::new(),
                    feeds: Vec::new(),
                    current: Current::default(),
                })
                .ok();
            port.poll_tasks();
            assert!(!store.is_open());
            assert_eq!(
                port.notices.borrow().last().copied(),
                Some("No guide data is stored yet: update the guide first")
            );
        });
        owner.dispose();
    }

    #[test]
    fn reopening_while_load_is_pending_drops_retired_reply() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let port = Rc::new(FakePort::default());
            port.push_channel(SourceId(1), "ch-1", "First Channel");
            let first_load = port.push_load();
            port.push_channel(SourceId(1), "ch-2", "Second Channel");
            let second_load = port.push_load();

            let store = GuideAssignStore::new(Rc::clone(&port));
            store.open(0);
            port.poll_tasks();
            assert_eq!(store.title(), "Guide data for First Channel");

            // Close and reopen for a different channel before the first load returns.
            store.close();
            store.open(1);
            port.poll_tasks();
            assert_eq!(store.title(), "Guide data for Second Channel");

            // Resolving the retired first load with empty data must not close or overwrite.
            first_load
                .send(LoadedGuideData {
                    channels: Vec::new(),
                    feeds: Vec::new(),
                    current: Current::default(),
                })
                .ok();
            port.poll_tasks();
            assert!(store.is_open());
            assert_eq!(store.title(), "Guide data for Second Channel");
            assert!(port.notices.borrow().is_empty());

            // Resolving the current second load populates the reopened dialog.
            second_load.send(sample_loaded()).ok();
            port.poll_tasks();
            assert!(store.is_open());
            assert_eq!(store.row_count(), 6);
        });
        owner.dispose();
    }

    #[test]
    fn reopening_while_save_is_pending_drops_retired_completion_while_save_completes() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let port = Rc::new(FakePort::default());
            port.push_channel(SourceId(1), "ch-3", "Channel Three");
            let load1 = port.push_load();
            port.push_channel(SourceId(1), "ch-3", "Channel Three");
            let load2 = port.push_load();

            let store = GuideAssignStore::new(Rc::clone(&port));
            store.open(2);
            load1.send(sample_loaded()).ok();
            port.poll_tasks();

            // Choose "No guide data" (row 3): save is accepted and pending.
            store.tap(3);
            assert!(store.is_busy());
            assert_eq!(port.chosen.borrow().len(), 1);
            assert_eq!(port.chosen.borrow()[0].2, Choice::NoGuide);

            // Close and reopen while save is still in flight.
            store.close();
            store.open(2);
            load2.send(sample_loaded()).ok();
            port.poll_tasks();
            assert!(store.is_open());
            assert!(!store.is_busy());

            // When the retired save completes, it must neither close nor toast.
            port.complete_oldest_save(Applied::Now);
            assert!(store.is_open());
            assert!(port.notices.borrow().is_empty());
        });
        owner.dispose();
    }

    #[test]
    fn back_ends_typing_before_closing_and_disposing_owner_ignores_late_callbacks() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let port = Rc::new(FakePort::default());
        let (owner, store) = create_root(|| {
            port.push_channel(SourceId(1), "ch-3", "Channel Three");
            let load = port.push_load();
            let store = GuideAssignStore::new(Rc::clone(&port));
            store.open(2);
            load.send(sample_loaded()).ok();
            port.poll_tasks();

            store.set_typing(true);
            assert!(store.is_typing());
            assert!(store.back());
            assert!(store.is_open());
            assert!(!store.is_typing());

            // Start a save, then dispose the owner before the save finishes.
            store.tap(3);
            assert_eq!(port.chosen.borrow().len(), 1);
            store
        });

        owner.dispose();
        // Late callback and direct store calls after owner disposal must be safe no-ops.
        port.complete_oldest_save(Applied::Now);
        store.close();
        store.tap(1);
        store.set_query("ignored");
        store.set_typing(true);
        store.submit();
        assert!(!store.is_open());
        assert!(port.notices.borrow().is_empty());
    }
}
