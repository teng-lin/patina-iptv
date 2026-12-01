//! The user's channel lists that outlive a catalog: favorites (in the
//! order they were added) and recently watched channels (newest first).
//! Both hold channel keys (content identity, stable across refreshes);
//! [`KeyIndex`] turns them into the catalog channels on screen. The shell
//! persists them per source.

use std::borrow::Borrow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use crate::guide::Schedule;

/// How many recently watched channels are kept.
pub const RECENT_LIMIT: usize = 30;

/// Catalog channels by key, built once per catalog (a schedule's own
/// lookup may be linear).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyIndex {
    rows: HashMap<String, usize>,
}

impl KeyIndex {
    pub fn build(catalog: &dyn Schedule) -> Self {
        let rows = (0..catalog.channel_count())
            .filter_map(|c| Some((catalog.channel_key(c)?, c)))
            .collect();
        KeyIndex { rows }
    }

    /// An index of a catalog whose channel `n` has the `n`th key.
    pub fn from_keys(keys: impl IntoIterator<Item = String>) -> Self {
        KeyIndex {
            rows: keys.into_iter().enumerate().map(|(c, k)| (k, c)).collect(),
        }
    }

    pub fn get(&self, key: &str) -> Option<usize> {
        self.rows.get(key).copied()
    }

    /// The channels of `keys` present in the catalog, in `keys`' order.
    pub fn channels(&self, keys: &[String]) -> Vec<usize> {
        keys.iter().filter_map(|k| self.get(k)).collect()
    }
}

/// Favorite channels by key, in one order: new favorites go last, and a
/// reorder trades places among the favorites it names ([`Favorites::place`]).
///
/// The key is a channel key (`String`) on one list, or any identity a
/// caller needs, such as a playlist and channel pair for one list kept
/// across playlists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Favorites<K: Clone + Eq + Hash = String> {
    keys: Vec<K>,
    members: HashSet<K>,
}

impl<K: Clone + Eq + Hash> Default for Favorites<K> {
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            members: HashSet::new(),
        }
    }
}

impl<K: Clone + Eq + Hash> Favorites<K> {
    /// From stored keys (duplicates dropped, first kept).
    pub fn from_keys(keys: impl IntoIterator<Item = K>) -> Self {
        let mut f = Favorites::default();
        for k in keys {
            if f.members.insert(k.clone()) {
                f.keys.push(k);
            }
        }
        f
    }

    pub fn keys(&self) -> &[K] {
        &self.keys
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn contains<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.members.contains(key)
    }

    /// Adds (at the end) or removes `key`; whether anything changed.
    pub fn set<Q>(&mut self, key: &Q, on: bool) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ToOwned<Owned = K> + ?Sized,
    {
        match (self.contains(key), on) {
            (false, true) => {
                let key = key.to_owned();
                self.members.insert(key.clone());
                self.keys.push(key);
                true
            }
            (true, false) => {
                self.members.remove(key);
                self.keys.retain(|k| k.borrow() != key);
                true
            }
            _ => false,
        }
    }

    /// Removes every key `drop` names; whether anything changed.
    pub fn remove_where(&mut self, mut drop: impl FnMut(&K) -> bool) -> bool {
        let before = self.keys.len();
        self.keys.retain(|key| !drop(key));
        if self.keys.len() == before {
            return false;
        }
        self.members = self.keys.iter().cloned().collect();
        true
    }

    /// Move an existing key without changing membership.
    pub fn move_key<Q>(&mut self, key: &Q, index: usize) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        let Some(at) = self.keys.iter().position(|k| k.borrow() == key) else {
            return false;
        };
        let key = self.keys.remove(at);
        self.keys.insert(index.min(self.keys.len()), key);
        true
    }

    /// Moves a favorite to `index` in the view of the favorites `present`
    /// accepts, by [`Favorites::place`]: the view's favorites trade
    /// places, and every other favorite keeps its own.
    pub fn move_key_among<Q>(&mut self, key: &Q, index: usize, present: impl Fn(&K) -> bool) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        let mut view: Vec<K> = self.keys.iter().filter(|k| present(k)).cloned().collect();
        let Some(from) = view.iter().position(|k| k.borrow() == key) else {
            return false;
        };
        let moved = view.remove(from);
        view.insert(index.min(view.len()), moved);
        self.place(&view);
        true
    }

    /// Place assignment: the favorites `view_order` names are assigned, in
    /// that order, to the places those favorites hold now. Every other
    /// favorite keeps its place (another playlist's, a hidden one's, a
    /// channel a provider has removed). Keys that are not favorites, and
    /// repeats, are ignored.
    pub fn place(&mut self, view_order: &[K]) {
        let mut seen = HashSet::with_capacity(view_order.len());
        let named: Vec<&K> = view_order
            .iter()
            .filter(|key| self.members.contains(*key) && seen.insert(*key))
            .collect();
        let mut next = named.into_iter();
        for slot in &mut self.keys {
            if seen.contains(slot) {
                *slot = next.next().expect("one place per named favorite").clone();
            }
        }
    }
}

impl Favorites<String> {
    /// The favorites as catalog channels: the Favorites list, in order.
    pub fn channels(&self, index: &KeyIndex) -> Vec<usize> {
        index.channels(&self.keys)
    }

    /// The favorite catalog channels as a set (stars, search ranking).
    pub fn set_of(&self, index: &KeyIndex) -> BTreeSet<usize> {
        self.channels(index).into_iter().collect()
    }
}

/// Recently watched channels by key, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recent {
    keys: Vec<String>,
}

impl Recent {
    /// From stored keys, newest first.
    pub fn from_keys(keys: impl IntoIterator<Item = String>) -> Self {
        let mut r = Recent::default();
        let mut keys: Vec<String> = keys.into_iter().collect();
        keys.reverse();
        for k in keys {
            r.played(&k);
        }
        r
    }

    /// `key` started playing: first in the list, once.
    pub fn played(&mut self, key: &str) {
        if self.keys.first().is_some_and(|current| current == key) {
            return;
        }
        self.keys.retain(|k| k != key);
        self.keys.insert(0, key.to_owned());
        self.keys.truncate(RECENT_LIMIT);
    }

    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    pub fn channels(&self, index: &KeyIndex) -> Vec<usize> {
        index.channels(&self.keys)
    }
}

/// What turned `before` into `after`: (added, removed) channels.
pub fn diff(before: &BTreeSet<usize>, after: &BTreeSet<usize>) -> (Vec<usize>, Vec<usize>) {
    (
        after.difference(before).copied().collect(),
        before.difference(after).copied().collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guide::SyntheticSchedule;

    fn key(c: usize) -> String {
        format!("synthetic:{c}")
    }

    #[test]
    fn favorites_keep_their_order_and_survive_a_reordered_catalog() {
        let mut f = Favorites::default();
        assert!(f.set(&key(40), true));
        assert!(f.set(&key(7), true));
        assert!(!f.set(&key(7), true), "already a favorite");
        let index = KeyIndex::build(&SyntheticSchedule);
        assert_eq!(f.channels(&index), vec![40, 7], "the order they were added");
        assert_eq!(f.set_of(&index), BTreeSet::from([7, 40]));
        // A catalog where the keys sit at other rows (a refresh).
        let moved = KeyIndex {
            rows: HashMap::from([(key(7), 0), (key(40), 1)]),
        };
        assert_eq!(f.channels(&moved), vec![1, 0]);
        // A key the catalog no longer has stays saved but is not listed.
        f.set("gone", true);
        assert_eq!(f.channels(&moved), vec![1, 0]);
        assert!(f.contains("gone"));
        assert!(f.set(&key(40), false));
        assert_eq!(f.keys(), &[key(7), "gone".to_owned()]);
    }

    #[test]
    fn place_trades_places_among_the_named_favorites_only() {
        // A1, B1, A2, Bh (hidden playlist), Am (missing channel).
        let mut f = Favorites::from_keys(["a1", "b1", "a2", "bh", "am"].map(String::from));
        // Alpha's view shows a1, a2: moving a2 first swaps their places.
        f.place(&["a2".into(), "a1".into()]);
        assert_eq!(f.keys(), ["a2", "b1", "a1", "bh", "am"]);
        // The combined view (a2, b1, a1) moved to a1, a2, b1.
        f.place(&["a1".into(), "a2".into(), "b1".into()]);
        assert_eq!(f.keys(), ["a1", "a2", "b1", "bh", "am"]);
        // Unknown keys and repeats are ignored.
        f.place(&["zz".into(), "b1".into(), "b1".into(), "a1".into()]);
        assert_eq!(f.keys(), ["b1", "a2", "a1", "bh", "am"]);
        assert!(f.contains("bh"));
    }

    #[test]
    fn a_single_move_equals_saving_the_moved_view() {
        let shown = |k: &String| k.starts_with('a');
        let keys = ["a1", "b1", "a2", "b2", "a3"].map(String::from);
        let mut moved = Favorites::from_keys(keys.clone());
        assert!(moved.move_key_among("a3", 0, shown));
        let mut saved = Favorites::from_keys(keys);
        saved.place(&["a3".into(), "a1".into(), "a2".into()]);
        assert_eq!(moved, saved);
        assert_eq!(moved.keys(), ["a3", "b1", "a1", "b2", "a2"]);
        assert!(!moved.move_key_among("b1", 0, shown), "not in the view");
    }

    #[test]
    fn favorites_of_any_key_type_and_removal_by_predicate() {
        let mut f: Favorites<(u32, String)> =
            Favorites::from_keys([(1, "a".into()), (2, "a".into()), (1, "a".into())]);
        assert_eq!(f.len(), 2);
        assert!(f.set(&(2, "b".to_owned()), true));
        assert!(f.remove_where(|(source, _)| *source == 2));
        assert_eq!(f.keys(), [(1, "a".to_owned())]);
        assert!(!f.contains(&(2, "a".to_owned())));
    }

    #[test]
    fn from_keys_is_linear_for_a_large_list() {
        let keys: Vec<String> = (0..20_000).map(|i| format!("k{i}")).collect();
        let f = Favorites::from_keys(keys.iter().cloned().chain(keys.iter().cloned()));
        assert_eq!(f.len(), 20_000);
    }

    #[test]
    fn stored_favorites_drop_duplicates() {
        let f = Favorites::from_keys([key(1), key(2), key(1)]);
        assert_eq!(f.keys(), &[key(1), key(2)]);
    }

    #[test]
    fn recent_is_newest_first_once_and_bounded() {
        let mut r = Recent::from_keys([key(3), key(2), key(1)]);
        assert_eq!(r.keys(), &[key(3), key(2), key(1)]);
        r.played(&key(1));
        assert_eq!(r.keys(), &[key(1), key(3), key(2)]);
        for c in 100..100 + RECENT_LIMIT {
            r.played(&key(c));
        }
        assert_eq!(r.keys().len(), RECENT_LIMIT);
        assert_eq!(r.keys()[0], key(100 + RECENT_LIMIT - 1));
        let index = KeyIndex::build(&SyntheticSchedule);
        assert_eq!(r.channels(&index)[0], 100 + RECENT_LIMIT - 1);
    }

    #[test]
    fn diff_names_added_and_removed() {
        let before = BTreeSet::from([1, 2, 3]);
        let after = BTreeSet::from([2, 3, 4, 5]);
        assert_eq!(diff(&before, &after), (vec![4, 5], vec![1]));
    }
}
