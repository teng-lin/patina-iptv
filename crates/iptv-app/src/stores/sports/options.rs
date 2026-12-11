use iptv_core::sports::{BrowsePreferences, LeagueKey, TeamKey};
use iptv_runtime::sports::{league_enabled, team_enabled};

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OptionsTarget {
    Group(GroupKey),
    Team {
        key: TeamKey,
        details: Option<EventKey>,
    },
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OptionAction {
    Favorite(SportsFollow, FollowState),
    Hide,
    Earlier,
    Later,
    ManageHidden,
    ShowLeague(LeagueKey),
    ShowTeam(TeamKey),
    GameDetails(EventKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MenuChoice {
    target: OptionsTarget,
    pub action: OptionAction,
}

impl SportsStore {
    pub(crate) fn restore_organization(self, preferences: BrowsePreferences) {
        if self.organization.with_untracked(Option::is_none) {
            self.organization.set(Some(Rc::new(preferences)));
            self.reconcile();
        }
    }

    pub(crate) fn rows<'a>(self, events: &'a [Event]) -> Vec<sports::Row<'a>> {
        let mut rows = sports::rows(events);
        self.organization.with(|preferences| {
            if let Some(preferences) = preferences {
                rows.retain(|row| {
                    !matches!(&row.key, RowKey::Team(team) if preferences.hidden_teams.contains_key(team))
                });
                rows.sort_by_cached_key(|row| {
                    if let RowKey::Team(team) = &row.key {
                        position(&preferences.team_order, team)
                    } else {
                        usize::MAX
                    }
                });
            }
        });
        rows
    }

    pub(crate) fn team_name(self, key: &TeamKey) -> String {
        self.snapshot.with(|snapshot| {
            snapshot
                .events
                .iter()
                .flat_map(|event| &event.participants)
                .find(|team| &team.key == key)
                .map_or_else(
                    || {
                        self.organization.with(|preferences| {
                            preferences
                                .as_ref()
                                .and_then(|preferences| preferences.hidden_teams.get(key).cloned())
                                .unwrap_or_else(|| {
                                    key.0.rsplit([':', '/']).next().unwrap_or(&key.0).to_owned()
                                })
                        })
                    },
                    |team| team.name.clone(),
                )
        })
    }

    pub(crate) fn activate_team(self, team: &TeamKey) {
        if self.focus_team(team).is_some() {
            self.activate_focused();
        }
    }

    fn focus_team(self, team: &TeamKey) -> Option<EventKey> {
        let mut focus = self.focus.get_untracked();
        let events = self.group_events(&focus.group);
        let key = RowKey::Team(team.clone());
        let row = self.rows(&events).into_iter().find(|row| row.key == key)?;
        let now = self.now.get_untracked();
        let snapshot = self.snapshot();
        let live = row.events.iter().find(|event| {
            snapshot
                .options
                .iter()
                .any(|choice| choice.in_schedule && choice.option.confirms_live(&event.key, now))
        });
        if let Some(event) = live {
            focus.select(&row, event);
        } else {
            focus.now(std::slice::from_ref(&row), now);
        }
        let event = focus.event.clone()?;
        let start = row
            .events
            .iter()
            .find(|candidate| candidate.key == event)
            .and_then(|candidate| candidate.interval.map(Interval::start));
        batch(|| {
            self.focus.set(focus);
            self.request_pan(start);
        });
        Some(event)
    }

    pub(crate) fn open_group_options(self, group: GroupKey) {
        if self.groups().contains(&group) {
            self.open_options(OptionsTarget::Group(group));
        }
    }

    fn open_options(self, target: OptionsTarget) {
        if let Some(choice) = self.choices_for(&target).into_iter().next() {
            batch(|| {
                self.hooks.with(|hooks| (hooks.cancel_play)());
                if let OptionsTarget::Group(group) = &target
                    && &self.focus.get_untracked().group != group
                {
                    self.select_group(group.clone());
                }
                self.panel.set(Pane::Options(target, Some(choice.action)));
            });
        }
    }

    fn options(self, target: &OptionsTarget) -> Vec<OptionAction> {
        use OptionAction::*;
        let mut actions = Vec::new();
        let follows = &self.snapshot().follows;
        let preferences = self.organization.get();
        let editable = preferences.is_some() && !self.organization_pending.get();
        let mut hidden_leagues = preferences
            .iter()
            .flat_map(|preferences| &preferences.hidden_leagues)
            .filter(|league| league_enabled(&league.0));
        let mut hidden_teams = preferences
            .iter()
            .flat_map(|preferences| preferences.hidden_teams.keys())
            .filter(|team| team_enabled(team));
        match target {
            OptionsTarget::Group(GroupKey::League(league)) => {
                if league.0 != "other" {
                    actions.push(Favorite(
                        SportsFollow::League(league.clone()),
                        toggle_follow(follows.leagues.contains(league)),
                    ));
                }
                if editable {
                    let leagues = self.league_keys();
                    if let Some(at) = leagues.iter().position(|other| other == league) {
                        actions.push(Hide);
                        if at > 0 {
                            actions.push(Earlier);
                        }
                        if at + 1 < leagues.len() {
                            actions.push(Later);
                        }
                    }
                }
            }
            OptionsTarget::Team { key, .. } => {
                actions.push(Favorite(
                    SportsFollow::Team(key.clone()),
                    toggle_follow(follows.teams.contains(key)),
                ));
                if editable {
                    if self.agenda.get() {
                        let focused = self.focus();
                        if self
                            .group_events(&focused.group)
                            .iter()
                            .any(|event| event.participants.iter().any(|team| &team.key == key))
                        {
                            actions.push(Hide);
                        }
                    } else {
                        let teams = self.team_keys();
                        if let Some(at) = teams.iter().position(|other| other == key) {
                            actions.push(Hide);
                            if at > 0 {
                                actions.push(Earlier);
                            }
                            if at + 1 < teams.len() {
                                actions.push(Later);
                            }
                        }
                    }
                }
            }
            OptionsTarget::Hidden => {
                if editable {
                    actions.extend(hidden_leagues.cloned().map(ShowLeague));
                    actions.extend(hidden_teams.cloned().map(ShowTeam));
                }
            }
            OptionsTarget::Group(_) => {
                if hidden_leagues.next().is_some() || hidden_teams.next().is_some() {
                    actions.push(ManageHidden);
                }
            }
        }
        actions
    }

    pub(crate) fn open_team_options(self, key: TeamKey) {
        let details = match self.pane() {
            Pane::Details(event, _, _) => Some(event),
            _ => {
                self.focus_team(&key);
                None
            }
        };
        self.open_options(OptionsTarget::Team { key, details });
    }

    pub(crate) fn menu_choices(self) -> Vec<MenuChoice> {
        let Pane::Options(target, _) = self.panel.get_untracked() else {
            return Vec::new();
        };
        self.choices_for(&target)
    }

    fn choices_for(self, target: &OptionsTarget) -> Vec<MenuChoice> {
        let mut actions = self.options(target);
        if let OptionsTarget::Team { key, details: None } = target {
            let focus = self.focus();
            if focus.row == Some(RowKey::Team(key.clone()))
                && let Some(event) = focus.event
            {
                actions.insert(0, OptionAction::GameDetails(event));
            }
        }
        actions
            .into_iter()
            .map(|action| MenuChoice {
                target: target.clone(),
                action,
            })
            .collect()
    }

    pub(crate) fn apply_option(self, choice: MenuChoice) {
        use OptionAction::*;
        if !self.menu_choices().contains(&choice) {
            return;
        }
        let MenuChoice { target, action } = choice;
        match action {
            Favorite(follow, state) => self.details_action(DetailsAction::Follow(follow, state)),
            GameDetails(event) => self.show_details(event, false),
            ManageHidden => self.open_options(OptionsTarget::Hidden),
            _ => self.edit_organization(target, action),
        }
    }

    fn edit_organization(self, target: OptionsTarget, action: OptionAction) {
        use OptionAction::*;
        let Some(current) = self.organization.get_untracked() else {
            return;
        };
        let mut preferences = (*current).clone();
        match (target, action) {
            (OptionsTarget::Group(GroupKey::League(league)), Hide) => {
                preferences.hidden_leagues.insert(league);
            }
            (OptionsTarget::Team { key: team, .. }, Hide) => {
                let name = self.team_name(&team);
                preferences.hidden_teams.insert(team, name);
            }
            (OptionsTarget::Group(GroupKey::League(league)), action @ (Earlier | Later)) => {
                reorder(
                    &mut preferences.league_order,
                    self.league_keys(),
                    &league,
                    action == Later,
                );
            }
            (OptionsTarget::Team { key: team, .. }, action @ (Earlier | Later)) => {
                reorder(
                    &mut preferences.team_order,
                    self.team_keys(),
                    &team,
                    action == Later,
                );
            }
            (_, ShowLeague(league)) => {
                preferences.hidden_leagues.remove(&league);
            }
            (_, ShowTeam(team)) => {
                preferences.hidden_teams.remove(&team);
            }
            _ => return,
        }
        self.organization_pending.set(true);
        let panel = self.pane();
        let (run, save) = self
            .hooks
            .with(|hooks| (Rc::clone(&hooks.spawn), Rc::clone(&hooks.save_organization)));
        run(Box::pin(async move {
            let saved = save(preferences.clone()).await;
            batch(|| {
                if self.organization_pending.try_set(false) && saved {
                    self.organization.set(Some(Rc::new(preferences)));
                    self.reconcile();
                    if self.pane() == panel {
                        self.panel.set(
                            if matches!(panel, Pane::Options(OptionsTarget::Group(_), _)) {
                                Pane::Groups
                            } else {
                                Pane::Grid
                            },
                        );
                    }
                }
            });
        }));
    }

    fn team_keys(self) -> Vec<TeamKey> {
        let events = self.group_events(&self.focus().group);
        self.rows(&events)
            .into_iter()
            .filter_map(|row| match row.key {
                RowKey::Team(team) => Some(team),
                _ => None,
            })
            .collect()
    }
}

pub(super) fn position<T: PartialEq>(order: &[T], key: &T) -> usize {
    order
        .iter()
        .position(|item| item == key)
        .unwrap_or(usize::MAX)
}

fn reorder<T: Clone + Ord>(order: &mut Vec<T>, mut visible: Vec<T>, key: &T, later: bool) {
    let Some(at) = visible.iter().position(|item| item == key) else {
        return;
    };
    let next = neighbor(at, visible.len(), later);
    visible.swap(at, next);
    let present: BTreeSet<_> = visible.iter().cloned().collect();
    let mut new_order = visible.into_iter();
    for item in order.iter_mut().filter(|item| present.contains(*item)) {
        if let Some(replacement) = new_order.next() {
            *item = replacement;
        }
    }
    order.extend(new_order);
}
