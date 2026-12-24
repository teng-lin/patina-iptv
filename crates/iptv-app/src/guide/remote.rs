//! A television's remote in a full guide that moves its own focus. The app hands
//! it the keys, except among its programmes, and only reads here where it is.

use iptv_core::guide::Airing;
use iptv_presentation::guide::Pane;

use crate::stores::guide::GuideStore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) pane: Pane,
    /// The page without programmes, where every key is the guide's.
    pub(crate) home: bool,
    /// Beside the programmes of the other page.
    pub(crate) active: bool,
    /// At the outermost place, by the guide's own word.
    pub(crate) root: bool,
    /// The focused programme is on now.
    pub(crate) live: bool,
    /// Left goes no further back in time.
    pub(crate) edge: bool,
}

impl Place {
    /// The guide moves the focus, and not the app.
    pub(crate) fn own(self) -> bool {
        self.pane == Pane::Guide && (self.home || self.active)
    }
}

/// `None` for any other guide, and in a game's guide, whose keys the app keeps.
pub(crate) fn place(store: GuideStore) -> Option<Place> {
    if !crate::wiring::navigation::guide_controls() {
        return None;
    }
    let facts = store.facts();
    if facts.game_guide.is_some() {
        return None;
    }
    let focus = store.focus();
    let (live, edge) = if store.list_len() == 0 {
        (true, true)
    } else {
        let view = (store.hooks().list_view)();
        let program = focus.program(&view);
        let days = store
            .list_channel(focus.channel)
            .map_or(0, |channel| view.catalog().catchup_days(channel));
        // Past what can be replayed there is nothing to choose.
        let replayable = focus.now - i32::from(days) * 24 * 60;
        (
            program.airing(focus.now) == Airing::Live,
            program.start <= focus.now
                && (days == 0 || program.start <= focus.floor(&view).max(replayable)),
        )
    };
    Some(Place {
        pane: focus.pane,
        home: !facts.timeline_page,
        active: facts.controls.active,
        root: facts.controls.root,
        live,
        edge,
    })
}

/// Where such a guide shows the picture: x, y, width and height, on both of its
/// pages.
pub(crate) fn corner(store: GuideStore) -> Option<(f32, f32, f32, f32)> {
    place(store)?;
    let width = crate::kit::viewport::size().width.0;
    Some((width - 240.0, 27.0, 192.0, 108.0))
}

/// Whether such a guide's ruler, which starts at the cursor's half hour, has left
/// now behind. It is shorter than the app's own ruler.
pub(crate) fn before_now(store: GuideStore) -> bool {
    let focus = store.focus();
    place(store).is_some() && earlier_half_hour(focus.cursor, focus.now)
}

fn earlier_half_hour(cursor: i32, now: i32) -> bool {
    cursor.div_euclid(30) < now.div_euclid(30)
}

/// The group a full guide shows, once it shows one, and whether it has channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) group: Option<usize>,
    pub(crate) listed: bool,
}

impl Entry {
    /// Whether the guide opens on its channels now, with the groups closed.
    ///
    /// A remote moves through the groups while they are open and previews each. An
    /// empty one, such as Favorites, must not make the next look like an opening.
    pub(crate) fn follows(self, last: Self, remote: bool) -> bool {
        let open = |entry: Self| entry.group.is_some() && entry.listed;
        let browsing = remote && last.group.is_some() && last.group != self.group;
        open(self) && !open(last) && !browsing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_passes_an_empty_group_with_the_groups_open() {
        let entry = |group, listed| Entry { group, listed };
        let (away, empty, next) = (
            Entry::default(),
            entry(Some(1), false),
            entry(Some(0), true),
        );
        // Past the empty group. Any other guide closes the groups, as ever.
        assert!(!next.follows(empty, true));
        assert!(next.follows(empty, false));
        // The guide comes up, or its channels do.
        for remote in [true, false] {
            assert!(next.follows(away, remote));
            assert!(next.follows(entry(Some(0), false), remote));
            assert!(!empty.follows(away, remote));
            assert!(!next.follows(entry(Some(2), true), remote));
        }
    }

    #[test]
    fn a_televisions_ruler_leaves_now_behind_from_the_half_hour_before() {
        // 17:18, with the cursor at 15:38, 16:59, 17:00, 17:18 and 18:38.
        let now = 17 * 60 + 18;
        let left = [15 * 60 + 38, 16 * 60 + 59, 17 * 60, now, 18 * 60 + 38]
            .map(|cursor| earlier_half_hour(cursor, now));
        assert_eq!(left, [true, true, false, false, false]);
    }
}
