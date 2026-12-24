// Movie and show title search results, visibility filtering, ranking, and
// focus state for universal search.
//
// Pure, self-contained logic (depending only on `std` and `iptv_core::vod`)
// so `SearchStore` can layer movie/show title results alongside channel,
// program, and sports tabs without modifying `iptv-presentation::search` or
// global catalog authorization.

use iptv_core::vod::{Key, Kind};

/// One visible movie or show title returned by universal search.
///
/// Intentionally carries no poster URL, plot synopsis, or playback URL so
/// protected or restricted metadata cannot leak through search frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VodTitleHit {
    pub(crate) key: Key,
    pub(crate) name: String,
    pub(crate) source_name: String,
    pub(crate) year: Option<u16>,
    pub(crate) rating_x10: Option<u16>,
    pub(crate) duration_secs: Option<u32>,
}

impl VodTitleHit {
    /// Row kind tag for mixed-screen `SearchRowFrame`.
    #[cfg(test)]
    fn row_kind(&self) -> &'static str {
        match self.key.kind {
            Kind::Series => "series",
            Kind::Movie | Kind::Episode => "movie",
        }
    }

    /// Secondary metadata line: `"{kind_label} · {year} · {source_name}"`,
    /// omitting absent or blank fields.
    #[cfg(test)]
    fn detail_line(&self, kind_label: &str) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(3);
        let kind_label = kind_label.trim();
        if !kind_label.is_empty() {
            parts.push(kind_label.to_owned());
        }
        if let Some(year) = self.year.filter(|&y| y > 0) {
            parts.push(year.to_string());
        }
        let source = self.source_name.trim();
        if !source.is_empty() {
            parts.push(source.to_owned());
        }
        parts.join(" · ")
    }

    /// Optional rating marker (e.g. `"★ 8.4"`), empty when unrated.
    #[cfg(test)]
    fn rating_badge(&self) -> String {
        match self.rating_x10.filter(|&rating| rating > 0) {
            Some(rating) => format!("★ {}.{}", rating / 10, rating % 10),
            None => String::new(),
        }
    }
}

/// Lifecycle of the current query's async movie/show title search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum VodSearchStatus {
    #[default]
    Idle,
    Searching,
    Ready,
    Unavailable,
}

/// Outcome of stepping Up/Down inside the Movies & Shows result list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VodStepOutcome {
    /// Focus moved to another movie/show row (or stayed at the bottom edge).
    Handled,
    /// User pressed Up on the first movie/show row; return focus to the tab bar.
    FocusTabs,
}

/// Filters, deduplicates, ranks, and caps movie/show search hits under the
/// caller's current visibility predicate.
fn prepare_vod_hits(
    hits: Vec<VodTitleHit>,
    query: &str,
    limit: usize,
    mut is_visible: impl FnMut(&Key) -> bool,
) -> Vec<VodTitleHit> {
    if limit == 0 {
        return Vec::new();
    }
    let normalized_query = query.trim().to_lowercase();
    if normalized_query.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<&str> = normalized_query.split_whitespace().collect();
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut seen = std::collections::BTreeSet::new();
    let mut ranked: Vec<(u8, String, VodTitleHit)> = Vec::new();

    for hit in hits {
        if !matches!(hit.key.kind, Kind::Movie | Kind::Series) {
            continue;
        }
        let trimmed_name = hit.name.trim();
        if trimmed_name.is_empty() {
            continue;
        }
        if !is_visible(&hit.key) {
            continue;
        }
        let name_lower = trimmed_name.to_lowercase();
        if !tokens.iter().all(|token| name_lower.contains(token)) {
            continue;
        }
        if !seen.insert(hit.key.clone()) {
            continue;
        }
        let rank = match_rank(&name_lower, &normalized_query);
        ranked.push((rank, name_lower, hit));
    }

    ranked.sort_by(|(rank_a, name_a, hit_a), (rank_b, name_b, hit_b)| {
        rank_a
            .cmp(rank_b)
            .then_with(|| name_a.cmp(name_b))
            .then_with(|| hit_a.key.source.cmp(&hit_b.key.source))
            .then_with(|| hit_a.key.kind.cmp(&hit_b.key.kind))
            .then_with(|| hit_a.key.id.cmp(&hit_b.key.id))
    });
    ranked.truncate(limit);
    ranked.into_iter().map(|(_, _, hit)| hit).collect()
}

fn match_rank(name_lower: &str, query_lower: &str) -> u8 {
    if name_lower == query_lower {
        0
    } else if name_lower.starts_with(query_lower) {
        1
    } else if name_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(query_lower))
    {
        2
    } else if name_lower.contains(query_lower) {
        3
    } else {
        4
    }
}

/// Movie/show search results and focus state kept inside `SearchScreen`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct VodResultsState {
    pub(crate) status: VodSearchStatus,
    pub(crate) hits: Vec<VodTitleHit>,
    /// True when the Movies & Shows tab is currently selected.
    pub(crate) active: bool,
    /// Focused result key while `active` is true and focus is in the list.
    pub(crate) focused: Option<Key>,
    /// Last focused result key on the Movies & Shows tab (survives tab switches
    /// and refreshes while the title remains visible).
    pub(crate) remembered: Option<Key>,
    /// True when focus is on the tab bar while Movies & Shows is the active tab
    /// (needed when other tabs are empty and `SearchState` is in `NoResults`).
    pub(crate) tabs_focused: bool,
    /// User pressed OK on the input while waiting for first results.
    pub(crate) enter_on_results: bool,
}

impl VodResultsState {
    fn clear(&mut self) {
        self.status = VodSearchStatus::Idle;
        self.hits.clear();
        self.active = false;
        self.focused = None;
        self.remembered = None;
        self.tabs_focused = false;
        self.enter_on_results = false;
    }

    fn begin_search(&mut self, offered: bool) {
        self.status = if offered {
            VodSearchStatus::Searching
        } else {
            VodSearchStatus::Idle
        };
        self.hits.clear();
        self.active = false;
        self.focused = None;
        self.remembered = None;
        self.tabs_focused = false;
        self.enter_on_results = false;
    }

    /// Applies prepared visible hits for the current query.
    ///
    /// Returns `true` when the store should dismiss the on-screen keyboard
    /// because focus just entered the newly arrived Movies & Shows results.
    fn finish_search(&mut self, hits: Vec<VodTitleHit>, other_tabs_empty: bool) -> bool {
        self.hits = hits;
        self.status = VodSearchStatus::Ready;
        let mut entered = false;
        if self.hits.is_empty() {
            self.active = false;
            self.focused = None;
            self.tabs_focused = false;
            self.enter_on_results = false;
            return false;
        }
        if other_tabs_empty {
            self.active = true;
        }
        if self.active && self.enter_on_results {
            self.enter_on_results = false;
            if let Some(target) = self.landing() {
                self.set_focus(target);
                entered = true;
            }
        } else if self.active && self.focused.is_some() {
            self.focused = self.landing();
            if let Some(key) = self.focused.clone() {
                self.remembered = Some(key);
            }
        }
        entered
    }

    fn fail_search(&mut self) {
        self.status = VodSearchStatus::Unavailable;
        self.hits.clear();
        self.active = false;
        self.focused = None;
        self.tabs_focused = false;
        self.enter_on_results = false;
    }

    fn has_results(&self) -> bool {
        !self.hits.is_empty()
    }

    fn is_searching(&self) -> bool {
        self.status == VodSearchStatus::Searching
    }

    fn position(&self, key: &Key) -> Option<usize> {
        self.hits.iter().position(|hit| &hit.key == key)
    }

    fn focus_index(&self) -> Option<usize> {
        let key = self.focused.as_ref()?;
        self.position(key)
    }

    fn landing(&self) -> Option<Key> {
        if let Some(remembered) = self.remembered.as_ref()
            && self.position(remembered).is_some()
        {
            return Some(remembered.clone());
        }
        self.hits.first().map(|hit| hit.key.clone())
    }

    fn set_focus(&mut self, key: Key) {
        self.remembered = Some(key.clone());
        self.focused = Some(key);
        self.tabs_focused = false;
    }

    /// Activates the Movies & Shows tab when it has results.
    fn activate_tab(&mut self, enter_results: bool) -> bool {
        if self.hits.is_empty() {
            return false;
        }
        self.active = true;
        self.enter_on_results = false;
        if enter_results {
            if let Some(target) = self.landing() {
                self.set_focus(target);
            }
        } else {
            self.focused = None;
            self.tabs_focused = true;
        }
        true
    }

    fn deactivate_tab(&mut self) {
        self.active = false;
        self.focused = None;
        self.tabs_focused = false;
    }

    fn enter_results(&mut self) -> bool {
        if !self.active {
            return false;
        }
        let Some(target) = self.landing() else {
            return false;
        };
        self.set_focus(target);
        true
    }

    /// Moves focus by `dir` (`-1` for Up, `+1` for Down) within the list.
    fn step(&mut self, dir: isize) -> VodStepOutcome {
        let Some(current) = self.focus_index() else {
            if dir > 0 && self.enter_results() {
                return VodStepOutcome::Handled;
            }
            return VodStepOutcome::FocusTabs;
        };
        match current.checked_add_signed(dir) {
            None => {
                self.focused = None;
                self.tabs_focused = true;
                VodStepOutcome::FocusTabs
            }
            Some(next) => {
                if let Some(hit) = self.hits.get(next) {
                    self.set_focus(hit.key.clone());
                }
                VodStepOutcome::Handled
            }
        }
    }

    /// Focuses and returns `key` if it is currently listed and still visible.
    fn pick(&mut self, key: &Key, is_visible: impl FnOnce(&Key) -> bool) -> Option<Key> {
        if self.position(key).is_none() || !is_visible(key) {
            return None;
        }
        self.active = true;
        self.enter_on_results = false;
        self.set_focus(key.clone());
        Some(key.clone())
    }

    /// Removes any hits that became invisible (e.g. parental lock engaged) and
    /// repairs focus/active tab state.
    fn reconcile_visibility(&mut self, mut is_visible: impl FnMut(&Key) -> bool) {
        self.hits.retain(|hit| is_visible(&hit.key));
        if self
            .remembered
            .as_ref()
            .is_some_and(|key| self.position(key).is_none())
        {
            self.remembered = None;
        }
        if self.hits.is_empty() {
            self.active = false;
            self.focused = None;
            self.remembered = None;
            self.tabs_focused = false;
            return;
        }
        if let Some(focused) = self.focused.as_ref()
            && self.position(focused).is_none()
        {
            self.focused = self.landing();
            self.remembered = self.focused.clone();
        }
    }
}

#[cfg(test)]
mod vod_tests {
    use super::*;

    fn hit(source: i64, kind: Kind, id: &str, name: &str) -> VodTitleHit {
        VodTitleHit {
            key: Key {
                source,
                kind,
                id: id.into(),
            },
            name: name.into(),
            source_name: format!("Synthetic Source {source}"),
            year: Some(2024),
            rating_x10: Some(84),
            duration_secs: Some(5400),
        }
    }

    #[test]
    fn prepares_ranks_deduplicates_and_filters_movies_and_shows() {
        let raw = vec![
            hit(1, Kind::Movie, "m-sub", "The Great Starlight Voyage"),
            hit(1, Kind::Series, "s-exact", "Starlight"),
            hit(1, Kind::Movie, "m-prefix", "Starlight Chronicles"),
            hit(1, Kind::Series, "s-word", "Neon Starlight"),
            // Duplicate key must be dropped.
            hit(1, Kind::Series, "s-exact", "Starlight"),
            // Episodes must never appear as title search entries.
            hit(1, Kind::Episode, "ep-1", "Starlight Pilot"),
            // Restricted title must be filtered out.
            hit(2, Kind::Movie, "m-restricted", "Starlight Restricted"),
            // Non-matching title must be excluded.
            hit(1, Kind::Movie, "m-other", "Ocean Horizon"),
            // Blank name must be excluded.
            hit(1, Kind::Movie, "m-blank", "   "),
        ];

        let results = prepare_vod_hits(raw, "starlight", 10, |key| key.id != "m-restricted");
        let ids: Vec<&str> = results.iter().map(|h| h.key.id.as_str()).collect();
        assert_eq!(ids, vec!["s-exact", "m-prefix", "s-word", "m-sub"]);
    }

    #[test]
    fn multi_token_query_and_limit_are_deterministic() {
        let raw = vec![
            hit(2, Kind::Series, "b", "Northern Lights"),
            hit(1, Kind::Movie, "a", "Northern Lights"),
            hit(1, Kind::Movie, "c", "Lights of the Northern Sky"),
            hit(1, Kind::Movie, "d", "Northern Wind"),
        ];
        let results = prepare_vod_hits(raw, "northern lights", 2, |_| true);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].key.source, 1);
        assert_eq!(results[0].key.id, "a");
        assert_eq!(results[1].key.source, 2);
        assert_eq!(results[1].key.id, "b");
    }

    #[test]
    fn empty_or_whitespace_query_produces_no_hits() {
        let raw = vec![hit(1, Kind::Movie, "m1", "Aurora")];
        assert!(prepare_vod_hits(raw.clone(), "", 10, |_| true).is_empty());
        assert!(prepare_vod_hits(raw, "   \t ", 10, |_| true).is_empty());
    }

    #[test]
    fn formatting_omits_missing_metadata_and_formats_rating() {
        let mut movie = hit(1, Kind::Movie, "m1", "Aurora");
        assert_eq!(movie.row_kind(), "movie");
        assert_eq!(
            movie.detail_line("Movie"),
            "Movie · 2024 · Synthetic Source 1"
        );
        assert_eq!(movie.rating_badge(), "★ 8.4");

        movie.year = None;
        movie.rating_x10 = Some(0);
        movie.source_name = "  ".into();
        assert_eq!(movie.detail_line("Movie"), "Movie");
        assert_eq!(movie.rating_badge(), "");

        let show = hit(1, Kind::Series, "s1", "Aurora Series");
        assert_eq!(show.row_kind(), "series");
    }

    #[test]
    fn auto_activates_and_enters_results_when_other_tabs_are_empty() {
        let mut state = VodResultsState::default();
        state.begin_search(true);
        state.enter_on_results = true;
        assert!(state.is_searching());

        let first = hit(1, Kind::Movie, "m1", "Aurora");
        let second = hit(1, Kind::Series, "s1", "Aurora Chronicles");
        let entered = state.finish_search(vec![first.clone(), second.clone()], true);

        assert!(entered);
        assert!(state.active);
        assert_eq!(state.focused, Some(first.key.clone()));
        assert_eq!(state.focus_index(), Some(0));

        // Step down to second, then back up past first into Tabs.
        assert_eq!(state.step(1), VodStepOutcome::Handled);
        assert_eq!(state.focused, Some(second.key.clone()));
        assert_eq!(state.step(-1), VodStepOutcome::Handled);
        assert_eq!(state.focused, Some(first.key.clone()));
        assert_eq!(state.step(-1), VodStepOutcome::FocusTabs);
        assert_eq!(state.focused, None);
    }

    #[test]
    fn negative_controls_reject_invisible_picks_and_evict_newly_blocked_titles() {
        let mut state = VodResultsState::default();
        let allowed = hit(1, Kind::Movie, "m-ok", "Aurora");
        let blocked = hit(1, Kind::Movie, "m-blocked", "Aurora Night");
        state.finish_search(vec![allowed.clone(), blocked.clone()], true);

        // TOCTOU: title became restricted between search and click.
        assert_eq!(state.pick(&blocked.key, |_| false), None);
        // Visible pick succeeds and focuses the chosen key.
        assert_eq!(
            state.pick(&allowed.key, |_| true),
            Some(allowed.key.clone())
        );

        // Reconciling visibility removes newly blocked titles and repairs focus.
        state.set_focus(blocked.key.clone());
        state.reconcile_visibility(|key| key != &blocked.key);
        assert_eq!(state.hits.len(), 1);
        assert_eq!(state.focused, Some(allowed.key.clone()));
        assert_eq!(state.remembered, Some(allowed.key.clone()));

        // Evicting all remaining hits also clears remembered so blocked keys cannot linger.
        state.reconcile_visibility(|_| false);
        assert!(state.hits.is_empty());
        assert!(!state.active);
        assert_eq!(state.focused, None);
        assert_eq!(state.remembered, None);

        // Failure clears hits and deactivates the tab.
        state.fail_search();
        assert_eq!(state.status, VodSearchStatus::Unavailable);
        assert!(!state.active);
        assert!(!state.has_results());
        assert!(!state.activate_tab(true));
    }

    #[test]
    fn superseding_search_clears_stale_active_tab_and_remembered_key() {
        let mut state = VodResultsState::default();
        let old = hit(1, Kind::Movie, "m-old", "Starlight");
        state.finish_search(vec![old.clone()], true);
        state.set_focus(old.key.clone());
        assert!(state.active);
        assert_eq!(state.remembered, Some(old.key.clone()));

        state.begin_search(true);
        assert!(state.hits.is_empty());
        assert!(!state.active);
        assert_eq!(state.focused, None);
        assert_eq!(state.remembered, None);
    }
}
