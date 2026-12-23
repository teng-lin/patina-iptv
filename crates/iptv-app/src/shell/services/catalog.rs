//! A window's opt-in, independent channel directory. Its cursor never enters
//! the Guide. Only public labels and frame-local commands cross the bridge.
use super::playback_service;
use super::session::{Panel, Sessions, Stamp};
use crate::kit::listing_labels::{self, ScorePrivacy};
use crate::stores::guide::GuideStore;
use iptv_core::guide::{Listing, Schedule, unix_of};
use iptv_presentation::lists::FIRST_GROUP;
use nsh_core::prelude::*;

const PAGE: usize = 24;
/// The wait between two looks at the parental policy, as in the media service.
const LOOK: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct CatalogFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub visible: bool,
    pub groups: Vec<CatalogGroup>,
    pub group: String,
    pub rows: Vec<CatalogRow>,
    pub previous: u32,
    pub next: u32,
    pub back: u32,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct CatalogGroup {
    pub label: String,
    pub action: u32,
}

#[derive(Clone, Default, PartialEq, JsObject)]
pub struct CatalogRow {
    pub channel: String,
    pub state: String,
    pub title: String,
    pub start_offset_minutes: Option<i32>,
    pub end_offset_minutes: Option<i32>,
    pub next_title: String,
    pub tune: u32,
    pub preview: u32,
    pub record: u32,
}

#[derive(JsObject)]
pub struct CatalogCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Scope {
    destination: Option<(u32, u32)>,
    guide: u64,
    library: u64,
    settings: u64,
    access: (u64, u64, u64),
}

#[derive(Clone, Default, PartialEq)]
struct Cursor {
    scope: Scope,
    group: Option<(usize, String)>,
    offset: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Tune,
    Preview,
    Record(i32),
}

#[derive(Clone, PartialEq)]
enum Offer {
    Browse(Cursor),
    Play(Operation, usize, String),
}

#[derive(Clone, PartialEq)]
struct Projection {
    cursor: Cursor,
    frame: CatalogFrame,
    offers: Vec<Offer>,
}

impl Projection {
    fn offer(&mut self, offer: Offer) -> u32 {
        self.offers.push(offer);
        self.offers.len() as u32
    }

    fn resolve(&self, action: u32) -> Option<&Offer> {
        self.offers.get(action.checked_sub(1)? as usize)
    }

    fn page(&mut self, more: bool) {
        let offset = self.cursor.offset;
        if offset > 0 {
            self.frame.previous = self.offer(Offer::Browse(Cursor {
                offset: offset.saturating_sub(PAGE),
                ..self.cursor.clone()
            }));
        }
        if more {
            self.frame.next = self.offer(Offer::Browse(Cursor {
                offset: offset + PAGE,
                ..self.cursor.clone()
            }));
        }
    }
}

#[derive(Clone, Copy)]
struct Catalog {
    surface: usize,
    ui: Owner,
    /// The view that bound the service. It can go before its window does.
    owner: Owner,
    guide: GuideStore,
    enabled: Memo<bool>,
    now: Memo<i32>,
    cursor: Signal<Cursor>,
    /// The parental policy last seen. Its changes raise no signal.
    access: Signal<(u64, u64, u64)>,
    /// The lineup whose parental data has been read since it arrived. A new
    /// channel of a blocked group counts as allowed until then.
    checked: Signal<Option<Lineup>>,
    checking: Signal<bool>,
}

/// The data and library versions, which move with every new lineup.
type Lineup = (u64, u64);

fn readable(schedule: &dyn Schedule, channel: usize, minute: i32) -> bool {
    iptv_guide::combined::epg_channel(schedule, channel).is_none_or(|(epg, local)| {
        epg.loaded_from()
            .is_none_or(|from| epg.stored_epg_time(local, unix_of(schedule, minute)) >= from)
    })
}

/// Text a plugin may have: bounded, and nothing that looks like an address or
/// a credential. Empty when it may not.
pub(super) fn public(text: String) -> String {
    let folded = text.to_ascii_lowercase();
    if [
        "://",
        "@",
        "token=",
        "username=",
        "password=",
        "bearer ",
        "file:",
        "data:",
    ]
    .iter()
    .any(|pattern| folded.contains(pattern))
        || text.chars().any(char::is_control)
    {
        return String::new();
    }
    text.trim().chars().take(256).collect()
}

/// The state and public text of a programme, whose scores may be hidden.
pub(super) fn title(listing: Option<Listing>, privacy: ScorePrivacy) -> (&'static str, String) {
    match listing {
        Some(item @ (Listing::Title(_) | Listing::Live(_))) => {
            let text = public(listing_labels::listing_with_privacy(
                Some(item),
                true,
                privacy,
            ));
            (if text.is_empty() { "hidden" } else { "title" }, text)
        }
        Some(Listing::Gap) | None => ("gap", String::new()),
        Some(Listing::Loading) => ("loading", String::new()),
    }
}

fn row(
    schedule: &dyn Schedule,
    channel: usize,
    now: i32,
    privacy: ScorePrivacy,
) -> (CatalogRow, Option<i32>) {
    let mut row = CatalogRow {
        channel: public(listing_labels::list_channel_label(
            &schedule.channel_name(channel),
            None,
            true,
            privacy,
        )),
        state: "loading".to_owned(),
        ..CatalogRow::default()
    };
    if !readable(schedule, channel, now) {
        return (row, None);
    }
    let current = schedule.program_at(channel, now);
    if current.start > now || current.end <= now {
        return (row, None);
    }
    let (state, text) = title(schedule.listing(channel, current), privacy);
    row.state = state.to_owned();
    row.title = text;
    if state == "title" {
        row.start_offset_minutes = Some(current.start.saturating_sub(now));
        row.end_offset_minutes = Some(current.end.saturating_sub(now));
    }
    if current.end < i32::MAX && readable(schedule, channel, current.end) {
        let next = schedule.program_at(channel, current.end);
        if next.start >= current.end && next.end > next.start {
            row.next_title = title(schedule.listing(channel, next), privacy).1;
        }
    }
    (row, (state == "title").then_some(current.start))
}

impl Catalog {
    fn lineup(self) -> Lineup {
        let hooks = self.guide.hooks();
        ((hooks.data_version)(), (hooks.library_version)())
    }

    /// Keeps the parental data current while a plugin holds the service.
    fn start(self) {
        effect(move || {
            if self.visible() {
                let _look = set_interval(LOOK, move || self.look());
                untracked(|| self.look());
            }
        });
        effect(move || {
            let due = self.checked.get() != Some(self.lineup());
            if due && self.visible() && !self.checking.get() {
                untracked(|| self.check());
            }
        });
    }

    fn look(self) {
        let now = crate::wiring::runtime_owner::runtime().parental_access_revision();
        if self.access.get_untracked() != now {
            self.access.set(now);
        }
    }

    fn check(self) {
        let lineup = self.lineup();
        self.checking.set(true);
        crate::wiring::tasks::spawn_in_app(async move {
            let read = crate::wiring::runtime_owner::runtime()
                .parental_refresh()
                .await;
            if !self.owner.is_live() {
                return;
            }
            if read.is_err() {
                // List nothing, and read again after a while.
                timer(LOOK).await;
                if self.owner.is_live() {
                    self.checking.set(false);
                }
                return;
            }
            batch(|| {
                self.look();
                self.checked.set(Some(lineup));
                self.checking.set(false);
            });
        });
    }

    fn allowed(self, schedule: &dyn Schedule, channel: usize) -> bool {
        if channel >= schedule.channel_count()
            || !schedule.channel_usable(channel)
            || schedule.channel_hidden(channel)
            || !schedule.playback_eligibility(channel).is_allowed()
        {
            return false;
        }
        let Some(target) = crate::wiring::viewing::live_target(self.ui, channel) else {
            return false;
        };
        let runtime = crate::wiring::runtime_owner::runtime();
        // A temporary playback unlock is not a publication grant.
        runtime.parental_allowed(&target) && !runtime.parental_is_blocked(&target)
    }
}

impl Panel for Catalog {
    type Projection = Projection;
    type Frame = CatalogFrame;

    fn visible(self) -> bool {
        self.ui.is_live() && self.enabled.get() && crate::wiring::runtime_owner::has_runtime()
    }

    fn project(self) -> Projection {
        self.access.get();
        if self.checked.get() != Some(self.lineup()) {
            // Empty, not hidden: a plugin loses its grant when a frame goes.
            return Projection {
                cursor: Cursor::default(),
                frame: CatalogFrame {
                    visible: true,
                    ..CatalogFrame::default()
                },
                offers: Vec::new(),
            };
        }
        let hooks = self.guide.hooks();
        let scope = Scope {
            destination: crate::mixed::destination_open(self.surface),
            guide: (hooks.guide_data)(),
            library: (hooks.library_version)(),
            settings: crate::root::shared::settings_version(self.ui),
            access: crate::wiring::runtime_owner::runtime().parental_access_revision(),
        };
        let catalog = (hooks.catalog)();
        let schedule = &*catalog;
        let entries = (hooks.visible_entries)();
        let privacy = crate::root::sports_watch::score_privacy(self.ui);
        let mut cursor = self.cursor.get();
        let permitted = |group: usize| {
            group < schedule.group_count()
                && entries.position(FIRST_GROUP + group).is_some()
                && !schedule.group_is_playlist(group)
                && !schedule.group_is_collapsed(group)
                && !schedule.group_blocked(group)
                && !schedule.group_preferences(group).favorites_only
        };
        let channels = |group| {
            schedule
                .group_channels(group)
                .into_iter()
                .filter(move |&channel| self.allowed(schedule, channel))
        };
        let label = |group| {
            public(listing_labels::list_channel_label(
                &listing_labels::group(schedule.group_label(group)),
                None,
                true,
                privacy,
            ))
        };
        if cursor.scope != scope
            || cursor.group.as_ref().is_some_and(|(i, key)| {
                !permitted(*i)
                    || schedule.group_key(*i) != *key
                    || label(*i).is_empty()
                    || channels(*i).next().is_none()
            })
        {
            cursor = Cursor {
                scope,
                ..Cursor::default()
            };
        }
        let mut p = Projection {
            cursor: cursor.clone(),
            frame: CatalogFrame {
                visible: true,
                ..CatalogFrame::default()
            },
            offers: Vec::new(),
        };
        if let Some((group, _)) = cursor.group {
            (hooks.guide_pages)();
            let now = self.now.get();
            p.frame.group = label(group);
            p.frame.back = p.offer(Offer::Browse(Cursor {
                scope,
                ..Cursor::default()
            }));
            let mut items = channels(group).skip(cursor.offset).peekable();
            for channel in items.by_ref().take(PAGE) {
                let (mut item, start) = row(schedule, channel, now, privacy);
                if let Some(key) = schedule.channel_key(channel).filter(|k| !k.is_empty()) {
                    let mut offer = |op| p.offer(Offer::Play(op, channel, key.clone()));
                    if playback_service::can_tune(self.ui, channel) {
                        item.tune = offer(Operation::Tune);
                    }
                    if playback_service::can_preview(self.ui, channel) {
                        item.preview = offer(Operation::Preview);
                    }
                    if let Some(start) = start
                        && playback_service::can_record(self.ui, channel, start)
                    {
                        item.record = offer(Operation::Record(start));
                    }
                }
                p.frame.rows.push(item);
            }
            p.page(items.peek().is_some());
        } else {
            let mut groups = (0..schedule.group_count())
                .filter(|&i| permitted(i) && !label(i).is_empty() && channels(i).next().is_some())
                .skip(cursor.offset)
                .peekable();
            for group in groups.by_ref().take(PAGE) {
                let action = p.offer(Offer::Browse(Cursor {
                    scope,
                    group: Some((group, schedule.group_key(group))),
                    offset: 0,
                }));
                p.frame.groups.push(CatalogGroup {
                    label: label(group),
                    action,
                });
            }
            p.page(groups.peek().is_some());
        }
        p
    }

    fn frame(p: &Projection, s: Stamp) -> CatalogFrame {
        CatalogFrame {
            surface: s.surface,
            mount: s.mount,
            version: s.version,
            ..p.frame.clone()
        }
    }
}

pub(in crate::shell) fn dispatch(command: CatalogCommand) {
    let CatalogCommand {
        surface,
        mount,
        version,
        action,
    } = command;
    let stamp = Stamp {
        surface,
        mount,
        version,
    };
    Sessions::<Catalog>::send(stamp, |p| {
        let offer = p.resolve(action)?.clone();
        let issued = p.clone();
        Some(move |model: Catalog| {
            // Check the owner and stamp before reading model signals, also after a wait.
            let current = move || {
                untracked(|| {
                    Sessions::<Catalog>::frame(surface)
                        .with_untracked(|f| f.visible && f.mount == mount && f.version == version)
                        && model.visible()
                        && model.project() == issued
                })
            };
            if !current() {
                return;
            }
            match offer {
                Offer::Browse(cursor) => model.cursor.set(cursor),
                Offer::Play(op, channel, _) => match op {
                    Operation::Tune => {
                        playback_service::tune(model.ui, channel);
                    }
                    Operation::Preview => {
                        playback_service::preview(model.ui, channel);
                    }
                    Operation::Record(start) => {
                        playback_service::record(model.ui, channel, start, current);
                    }
                },
            }
        })
    });
}

pub(in crate::shell) fn frame(surface: u32) -> Memo<CatalogFrame> {
    Sessions::<Catalog>::frame(surface)
}

pub(crate) fn bind(surface: usize, ui: Owner, guide: GuideStore, enabled: Memo<bool>) {
    let catalog = Catalog {
        surface,
        ui,
        owner: Owner::current(),
        guide,
        enabled,
        now: computed(move || guide.focus_now()),
        cursor: signal(Cursor::default()),
        access: signal((0, 0, 0)),
        checked: signal(None),
        checking: signal(false),
    };
    catalog.start();
    Sessions::bind(surface, catalog, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_strings_are_bounded_and_exclude_addresses() {
        assert_eq!(public("  Headlines  ".into()), "Headlines");
        assert_eq!(public("中".repeat(300)).chars().count(), 256);
        for value in [
            "http://example.test/stream",
            "TOKEN=synthetic",
            "one\ntwo",
            "name@example.test",
        ] {
            assert!(public(value.into()).is_empty());
        }
    }

    #[test]
    fn duplicate_labels_do_not_authorize_the_wrong_group() {
        let mut page = Projection {
            cursor: Cursor::default(),
            frame: CatalogFrame::default(),
            offers: vec![],
        };
        let group = |i| {
            Offer::Browse(Cursor {
                group: Some((i, "same".into())),
                ..Cursor::default()
            })
        };
        let first = page.offer(group(0));
        let second = page.offer(group(1));
        assert!(page.resolve(0).is_none());
        assert!(page.resolve(u32::MAX).is_none());
        assert!(page.resolve(first) == Some(&group(0)));
        assert!(page.resolve(second) == Some(&group(1)));
        assert!(page.resolve(first) != page.resolve(second));
    }
}
