//! Panels for games, empty schedule rows, and team and group options, as rows of
//! the shared context menu (`stores/menu.rs`, `shell/menu_view.rs`).

use std::hash::{DefaultHasher, Hash, Hasher};

use iptv_presentation::menu::{Heading, Row, SportsItem};
use iptv_presentation::sports::{Absence, AbsenceReason};
use nsh_core::notifications::NotificationPermission;

use super::*;
use crate::kit::i18n::{tr, trf};
use crate::kit::sports_words::{
    StartWording, league_name, look_for_game, panel_state, score_safe_channel, sport_title,
};
use iptv_presentation::sports::{PanelLine, PanelOutcome, PanelRows, PanelTag, looks_scored};

const CHANNEL_LIMIT: usize = 3;

fn channel_offset(page: usize, count: usize) -> usize {
    page.min(count.saturating_sub(1) / CHANNEL_LIMIT) * CHANNEL_LIMIT
}

/// A stable number for a row's channel, team or league.
fn id(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn channel_id(option: &WatchOption) -> u64 {
    id(&(
        option.channel.source,
        &option.channel.incarnation,
        &option.channel.channel,
        option.airing.start(),
        option.airing.end(),
    ))
}

fn follow_id(follow: &SportsFollow) -> u64 {
    id(&panel_follow(follow.clone()))
}

fn to_follow(follow: &Follow) -> SportsFollow {
    match follow {
        Follow::Team(team) => SportsFollow::Team(team.clone()),
        Follow::League(league) => SportsFollow::League(league.clone()),
    }
}

/// Builds a panel's rows with the text each one shows.
#[derive(Default)]
struct Rows {
    rows: Vec<(Row, PanelLine)>,
    info: u16,
}

impl Rows {
    fn info(&mut self, line: PanelLine) {
        self.rows.push((Row::Info(self.info), line));
        self.info += 1;
    }

    fn note(&mut self, text: &str) {
        self.info(PanelLine {
            title: text.to_owned(),
            wraps: true,
            ..PanelLine::default()
        });
    }

    fn heading(&mut self, heading: Heading) {
        self.rows
            .push((Row::Heading(heading), PanelLine::default()));
    }

    fn action(&mut self, item: SportsItem, line: PanelLine) {
        self.rows.push((
            Row::Action {
                item: iptv_presentation::menu::MenuItem::Sports(item),
                enabled: true,
            },
            line,
        ));
    }

    fn titled(&mut self, item: SportsItem, title: String) {
        self.action(
            item,
            PanelLine {
                title,
                ..PanelLine::default()
            },
        );
    }
}

impl SportsStore {
    /// The rows of a Sports panel, or none once its subject is gone.
    pub(crate) fn panel_rows(self, panel: &Panel) -> Option<PanelRows> {
        match panel {
            Panel::Game {
                event,
                team,
                channel_page,
            } => self.game_rows(event, team.as_ref(), *channel_page),
            Panel::ChannelAnswer { event, channel } => self.answer_rows(event, *channel),
            Panel::Absence(absence) => self.absence_rows(absence),
            Panel::Unfollow(follow) => Some(self.unfollow_rows(follow)),
            Panel::Group(_) | Panel::Team { .. } | Panel::Hidden => self.option_rows(panel),
        }
    }

    /// Acts on a Sports panel's row.
    pub(crate) fn panel_choose(self, panel: &Panel, item: SportsItem) -> PanelOutcome {
        match panel {
            Panel::Game {
                event,
                team,
                channel_page,
            } => self.game_choose(event, team.as_ref(), *channel_page, item),
            Panel::ChannelAnswer { event, channel } => {
                if item == SportsItem::ForgetAnswer
                    && let Some(choice) = self.answered_choice(event, *channel)
                {
                    let forget = self.hooks.with(|hooks| Rc::clone(&hooks.forget_answer));
                    forget(&choice.option);
                }
                PanelOutcome::Back
            }
            Panel::Absence(absence) => self.absence_choose(absence, item),
            Panel::Unfollow(follow) => match item {
                SportsItem::RemoveFavorite => {
                    self.follow(to_follow(follow), FollowState::Unfollowed);
                    PanelOutcome::Back
                }
                _ => PanelOutcome::Back,
            },
            Panel::Group(_) | Panel::Team { .. } | Panel::Hidden => {
                let Some(action) = self
                    .option_actions(panel)
                    .into_iter()
                    .find(|action| option_item(action) == item)
                else {
                    return PanelOutcome::Stay;
                };
                match self.apply_option(panel, action.clone()) {
                    Some(next) => PanelOutcome::Open(next),
                    None if matches!(action, OptionAction::Favorite(..)) => PanelOutcome::Stay,
                    None => PanelOutcome::Close,
                }
            }
        }
    }

    fn game_rows(
        self,
        key: &EventKey,
        team: Option<&TeamKey>,
        channel_page: usize,
    ) -> Option<PanelRows> {
        let event = self.event(key)?;
        let key = &event.key;
        let now = self.now();
        let scores = self.scores_for(key);
        let mut rows = Rows::default();
        if self.failed_game.get().as_ref() == Some(key) {
            rows.note(tr("This airing changed or is unavailable"));
        }

        let mut actions = self.details_actions(key, team);
        let channels = self.channel_rows(key);
        let upcoming = is_upcoming(&event, now);
        let finished = event.status == EventStatus::Final;
        actions.retain(|action| {
            if matches!(action, DetailsAction::Reminder(_)) {
                self.push_action(&mut rows, &event, action);
                false
            } else {
                true
            }
        });
        rows.heading(Heading::WhereToWatch);
        let initial = if channels.is_empty() {
            rows.note(tr(
                "None of your channels lists this game. Your provider may not carry it.",
            ));
            rows.action(
                SportsItem::Guide,
                PanelLine {
                    title: look_for_game(&event, now),
                    wraps: true,
                    ..PanelLine::default()
                },
            );
            Some(SportsItem::Guide)
        } else if finished {
            actions
                .iter()
                .find(|action| matches!(action, DetailsAction::FromKickoff(_)))
                .and_then(details_item)
        } else {
            None
        };
        let first = channel_offset(channel_page, channels.len());
        for choice in channels.iter().skip(first).take(CHANNEL_LIMIT) {
            let mut line = self.channel_line(choice, upcoming);
            match self.channel_item(choice, finished) {
                item @ SportsItem::Switch(_) => {
                    // An off-playlist channel can lack a guide number. Keep
                    // its destination identifiable when its title is masked.
                    if scores == Scores::Hidden
                        && choice.number.is_none()
                        && looks_scored(&choice.option.name)
                        && !choice.source.trim().is_empty()
                        && !looks_scored(&choice.source)
                    {
                        line.subtitle = choice.source.clone();
                    }
                    line.title = trf(
                        "Switch playlist for {channel}",
                        &[("channel", line.title.as_str().into())],
                    );
                    rows.action(item, line);
                }
                item @ SportsItem::ChannelInfo(_) => {
                    line.hint = Some(tr("Back to close").to_owned());
                    rows.action(item, line);
                }
                item => rows.action(item, line),
            }
        }
        let remaining = channels.len().saturating_sub(first + CHANNEL_LIMIT);
        if remaining > 0 {
            rows.titled(
                SportsItem::ShowMoreChannels,
                trf(
                    "{count, plural, one {Show # more channel} other {Show # more channels}}",
                    &[("count", remaining.into())],
                ),
            );
        }
        if first > 0 {
            rows.titled(
                SportsItem::PreviousChannels,
                tr("Previous channels").to_owned(),
            );
        }
        actions.retain(|action| match action {
            DetailsAction::Watch(_) | DetailsAction::Switch(_) | DetailsAction::Guide(_) => false,
            DetailsAction::FromKickoff(option) => {
                let wording = StartWording::for_league(&event.league);
                let title = if channels
                    .first()
                    .is_some_and(|choice| choice.option.channel == option.channel)
                {
                    wording.replay().to_owned()
                } else {
                    wording.replay_on(&self.channel_label(option))
                };
                rows.action(
                    details_item(action).unwrap(),
                    PanelLine {
                        title,
                        hint: Some(tr("OK to watch full screen").to_owned()),
                        ..PanelLine::default()
                    },
                );
                false
            }
            _ => true,
        });
        if !actions.is_empty() {
            rows.heading(Heading::More);
        }
        for action in actions {
            self.push_action(&mut rows, &event, &action);
        }
        Some(PanelRows {
            kicker: league_name(&event.league).to_owned(),
            title: self.display_title(&event),
            state: Some(panel_state(&event, now)),
            score: scores
                .for_event(&event)
                .map(|[first, second]| format!("{first}–{second}")),
            initial,
            rows: rows.rows,
        })
    }

    fn channel_rows(self, key: &EventKey) -> Vec<Choice> {
        let mut positions = BTreeMap::new();
        let mut channels: Vec<Choice> = Vec::new();
        for choice in self.choices(key, ChoiceOrder::PANEL) {
            let channel = &choice.option.channel;
            let identity = (
                channel.source,
                channel.incarnation.clone(),
                channel.channel.clone(),
            );
            match positions.entry(identity) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(channels.len());
                    channels.push(choice);
                }
                std::collections::btree_map::Entry::Occupied(entry) => {
                    let previous = &mut channels[*entry.get()];
                    if self.watchable(&choice)
                        && !self.watchable(previous)
                        && (choice.option.status == previous.option.status
                            || self.hooks.with(|hooks| (hooks.confirmed)(&choice.option)))
                    {
                        *previous = choice;
                    }
                }
            }
        }
        channels
    }

    fn channel_item(self, choice: &Choice, finished: bool) -> SportsItem {
        let channel = channel_id(&choice.option);
        if !finished && self.watchable(choice) {
            SportsItem::Watch(channel)
        } else if !finished
            && !choice.in_schedule
            && choice
                .option
                .confirms_live(&choice.option.event, self.now())
        {
            SportsItem::Switch(channel)
        } else {
            SportsItem::ChannelInfo(channel)
        }
    }

    fn answered_choice(self, key: &EventKey, channel: u64) -> Option<Choice> {
        self.choices(key, ChoiceOrder::PANEL)
            .into_iter()
            .find(|choice| {
                channel_id(&choice.option) == channel
                    && self.hooks.with(|hooks| (hooks.confirmed)(&choice.option))
            })
    }

    fn answer_rows(self, key: &EventKey, channel: u64) -> Option<PanelRows> {
        let choice = self.answered_choice(key, channel)?;
        let mut rows = Rows::default();
        rows.titled(SportsItem::ForgetAnswer, tr("Forget my answer").to_owned());
        Some(PanelRows {
            title: self.channel_label(&choice.option),
            rows: rows.rows,
            ..PanelRows::default()
        })
    }

    /// The channel's own name. A lineup's free-form name can carry a score:
    /// while this game's score is hidden, such a name shows its number.
    fn channel_label(self, option: &WatchOption) -> String {
        if self.scores_for(&option.event) == Scores::Visible {
            return option.name.clone();
        }
        score_safe_channel(&option.name, || {
            self.choices(&option.event, ChoiceOrder::SNAPSHOT)
                .into_iter()
                .find(|choice| &choice.option == option)
                .and_then(|choice| choice.number)
        })
    }

    fn channel_line(self, choice: &Choice, upcoming: bool) -> PanelLine {
        let tag = if self.hooks.with(|hooks| (hooks.confirmed)(&choice.option)) {
            PanelTag::Confirmed
        } else if choice.option.status == WatchStatus::Confirmed {
            PanelTag::Verified
        } else {
            PanelTag::NotVerified
        };
        let hidden = self.scores_for(&choice.option.event) == Scores::Hidden;
        let subtitle = choice
            .listing
            .as_ref()
            .filter(|listing| tag == PanelTag::NotVerified && (!hidden || !looks_scored(listing)))
            .map_or_else(String::new, |listing| {
                trf(
                    "Guide says “{title}”",
                    &[("title", listing.as_str().into())],
                )
            });
        PanelLine {
            title: self.channel_label(&choice.option),
            subtitle,
            well: choice.number.map(|number| number.to_string()),
            tag: Some(tag),
            hint: Some(
                if upcoming {
                    tr("OK to watch this channel now")
                } else {
                    tr("OK to watch full screen")
                }
                .to_owned(),
            ),
            wraps: false,
        }
    }

    fn push_action(self, rows: &mut Rows, event: &Event, action: &DetailsAction) {
        let Some(item) = details_item(action) else {
            return;
        };
        let channel = |option: &WatchOption| self.channel_label(option);
        let start = StartWording::for_league(&event.league);
        let line = match action {
            DetailsAction::Reminder(ReminderEdit::Add(..)) => PanelLine {
                title: start.remind_me(REMINDER_LEAD_MINUTES),
                wraps: true,
                ..PanelLine::default()
            },
            DetailsAction::Reminder(ReminderEdit::Cancel(key)) => {
                let permission = self.hooks.with(|hooks| (hooks.reminder_permission)());
                let text = match permission {
                    Some(NotificationPermission::Granted) => self.hooks.with(|hooks| {
                        let lead = (hooks.reminders)()
                            .into_iter()
                            .find(|reminder| &reminder.key == key)?
                            .lead_seconds;
                        let time = event.interval?.start() - i64::from(lead);
                        Some(crate::kit::sports_words::reminder_set_for(time))
                    }),
                    Some(_) => Some(tr("Notifications are off").to_owned()),
                    None => None,
                };
                if let Some(text) = text {
                    rows.note(&text);
                }
                if matches!(
                    permission,
                    Some(NotificationPermission::Default | NotificationPermission::Denied)
                ) {
                    rows.titled(
                        SportsItem::EnableReminderNotifications,
                        tr("Enable notifications").to_owned(),
                    );
                }
                PanelLine {
                    title: tr("Cancel reminder").to_owned(),
                    ..PanelLine::default()
                }
            }
            DetailsAction::Multiview(option) => PanelLine {
                title: trf(
                    "Add {channel} live to multiview",
                    &[("channel", channel(option).as_str().into())],
                ),
                ..PanelLine::default()
            },
            DetailsAction::Record(_) => PanelLine {
                title: tr("Record now").to_owned(),
                ..PanelLine::default()
            },
            DetailsAction::Follow(_, state) => PanelLine {
                title: match state {
                    FollowState::Following => tr("Add to Favorites"),
                    FollowState::Unfollowed => tr("Remove from Favorites"),
                }
                .to_owned(),
                ..PanelLine::default()
            },
            DetailsAction::TeamOptions(_) => PanelLine {
                title: tr("Team options").to_owned(),
                ..PanelLine::default()
            },
            DetailsAction::Score(_) => PanelLine {
                title: if self.scores_for(&event.key) == Scores::Visible {
                    tr("Hide the score")
                } else {
                    tr("Show the score")
                }
                .to_owned(),
                subtitle: tr("Only this game").to_owned(),
                ..PanelLine::default()
            },
            DetailsAction::AddPlaylist => PanelLine {
                title: tr("Add a playlist").to_owned(),
                ..PanelLine::default()
            },
            DetailsAction::Watch(_)
            | DetailsAction::Switch(_)
            | DetailsAction::FromKickoff(_)
            | DetailsAction::Guide(_) => return,
        };
        rows.action(item, line);
    }

    fn favorite_label(self, target: &SportsFollow, state: FollowState) -> String {
        let name = match target {
            SportsFollow::League(league) => league_name(league).to_owned(),
            SportsFollow::Team(team) => self.team_name(team),
        };
        let args = &[("name", name.as_str().into())];
        match state {
            FollowState::Following => trf("Add {name} to Favorites", args),
            FollowState::Unfollowed => trf("Remove {name} from Favorites", args),
        }
    }

    fn game_choose(
        self,
        key: &EventKey,
        team: Option<&TeamKey>,
        channel_page: usize,
        item: SportsItem,
    ) -> PanelOutcome {
        if matches!(
            item,
            SportsItem::ShowMoreChannels | SportsItem::PreviousChannels
        ) {
            let channels = self.channel_rows(key);
            let page = channel_offset(channel_page, channels.len()) / CHANNEL_LIMIT;
            let new_page = if item == SportsItem::ShowMoreChannels {
                page + 1
            } else {
                page.saturating_sub(1)
            };
            let finished = self
                .event(key)
                .is_some_and(|event| event.status == EventStatus::Final);
            let first = channels
                .get(new_page * CHANNEL_LIMIT)
                .map(|choice| self.channel_item(choice, finished));
            return PanelOutcome::ChangeChannelPage(
                Panel::Game {
                    event: key.clone(),
                    team: team.cloned(),
                    channel_page: new_page,
                },
                first,
            );
        }
        if item == SportsItem::EnableReminderNotifications {
            self.hooks
                .with(|hooks| (hooks.enable_reminder_notifications)());
            return PanelOutcome::Stay;
        }
        let Some(action) = self
            .details_actions(key, team)
            .into_iter()
            .find(|action| details_item(action) == Some(item))
        else {
            return PanelOutcome::Stay;
        };
        match action {
            DetailsAction::Follow(follow, FollowState::Unfollowed) => {
                PanelOutcome::Open(Panel::Unfollow(panel_follow(follow)))
            }
            DetailsAction::TeamOptions(team) => PanelOutcome::Open(Panel::Team {
                team,
                game: Some(key.clone()),
            }),
            action @ (DetailsAction::Follow(..)
            | DetailsAction::Score(_)
            | DetailsAction::Reminder(_)) => {
                self.details_action(action);
                PanelOutcome::Stay
            }
            action => {
                self.details_action(action);
                PanelOutcome::Close
            }
        }
    }

    fn absence_rows(self, absence: &Absence) -> Option<PanelRows> {
        if !self.absence_is_current(absence) {
            return None;
        }
        let team = &absence.team.key;
        let name = absence.team.name.clone();
        let mut rows = Rows::default();
        let initials = self.team_initials(team);
        rows.info(PanelLine {
            title: name.clone(),
            well: initials,
            ..PanelLine::default()
        });
        let club_schedule = matchday_absence(absence);
        let next = self.next_game(absence);
        let title = if club_schedule {
            self.absence_text(absence)
        } else {
            next.as_ref().map_or_else(
                || tr("No games scheduled in this window").to_owned(),
                |event| self.next_game_text(team, event),
            )
        };
        rows.info(PanelLine {
            title,
            wraps: true,
            ..PanelLine::default()
        });
        if club_schedule && next.is_none() {
            rows.note(tr("Patina looks two weeks ahead."));
        }
        if let Some(event) = &next {
            for action in self.details_actions(&event.key, Some(team)) {
                match &action {
                    DetailsAction::Reminder(ReminderEdit::Add(..)) if club_schedule => {
                        rows.action(
                            SportsItem::Remind,
                            PanelLine {
                                title: StartWording::for_league(&event.league)
                                    .remind_me(REMINDER_LEAD_MINUTES),
                                subtitle: tr("Shows while Patina is open").to_owned(),
                                wraps: true,
                                ..PanelLine::default()
                            },
                        );
                    }
                    DetailsAction::Reminder(ReminderEdit::Cancel(_)) => {
                        if let Some(label) = self.club_reminder_text(absence) {
                            rows.titled(SportsItem::KeepReminder, label);
                        }
                        rows.titled(SportsItem::CancelReminder, tr("Cancel reminder").to_owned());
                    }
                    DetailsAction::Reminder(_) => self.push_action(&mut rows, event, &action),
                    _ => {}
                }
            }
        }
        rows.heading(Heading::More);
        let follow = SportsFollow::Team(team.clone());
        let state = toggle_follow(self.snapshot().follows.teams.contains(team));
        rows.action(
            SportsItem::Favorite(follow_id(&follow)),
            PanelLine {
                title: self.favorite_label(&follow, state),
                wraps: true,
                ..PanelLine::default()
            },
        );
        rows.action(
            SportsItem::TeamOptions(id(team)),
            PanelLine {
                title: trf("More options for {name}", &[("name", name.as_str().into())]),
                wraps: true,
                ..PanelLine::default()
            },
        );
        Some(PanelRows {
            kicker: if club_schedule {
                league_name(&absence.league).to_owned()
            } else {
                format!(
                    "{} · {}",
                    league_name(&absence.league),
                    absence_label(absence)
                )
            },
            title: name,
            rows: rows.rows,
            ..PanelRows::default()
        })
    }

    fn absence_choose(self, absence: &Absence, item: SportsItem) -> PanelOutcome {
        if !self.absence_is_current(absence) {
            return PanelOutcome::Close;
        }
        let team = &absence.team.key;
        match item {
            SportsItem::Remind
            | SportsItem::CancelReminder
            | SportsItem::EnableReminderNotifications => {
                if let Some(event) = self.next_game(absence) {
                    if let Some(action) = self
                        .details_actions(&event.key, Some(team))
                        .into_iter()
                        .find(|action| {
                            details_item(action) == Some(item)
                                && matches!(action, DetailsAction::Reminder(_))
                        })
                    {
                        self.details_action(action);
                        return if matchday_absence(absence) {
                            PanelOutcome::Close
                        } else {
                            PanelOutcome::Stay
                        };
                    }
                    if item == SportsItem::EnableReminderNotifications {
                        return self.game_choose(&event.key, Some(team), 0, item);
                    }
                }
                PanelOutcome::Stay
            }
            SportsItem::KeepReminder => PanelOutcome::Stay,
            SportsItem::Favorite(_) => {
                if self.snapshot().follows.teams.contains(team) {
                    PanelOutcome::Open(Panel::Unfollow(Follow::Team(team.clone())))
                } else {
                    self.follow(SportsFollow::Team(team.clone()), FollowState::Following);
                    PanelOutcome::Stay
                }
            }
            SportsItem::TeamOptions(_) => PanelOutcome::Open(Panel::Team {
                team: team.clone(),
                game: None,
            }),
            _ => PanelOutcome::Stay,
        }
    }

    fn unfollow_rows(self, follow: &Follow) -> PanelRows {
        let name = match follow {
            Follow::Team(team) => self.team_name(team),
            Follow::League(league) => league_name(league).to_owned(),
        };
        let mut rows = Rows::default();
        rows.note(tr(
            "The hub order and reminders change for everyone who uses this TV.",
        ));
        rows.titled(
            SportsItem::KeepFavorite,
            trf("Keep {name}", &[("name", name.as_str().into())]),
        );
        rows.titled(SportsItem::RemoveFavorite, tr("Remove").to_owned());
        PanelRows {
            kicker: String::new(),
            title: trf(
                "Remove {name} from Favorites?",
                &[("name", name.as_str().into())],
            ),
            rows: rows.rows,
            ..PanelRows::default()
        }
    }

    fn option_rows(self, panel: &Panel) -> Option<PanelRows> {
        let actions = self.option_actions(panel);
        if actions.is_empty() && !matches!(panel, Panel::Hidden) {
            return None;
        }
        let title = match panel {
            Panel::Group(group) => crate::kit::sports_words::group_label(group),
            Panel::Team { team, .. } => self.team_name(team),
            _ => tr("Manage hidden items").to_owned(),
        };
        let mut rows = Rows::default();
        for action in &actions {
            let title = match action {
                OptionAction::Favorite(follow, state) => self.favorite_label(follow, *state),
                OptionAction::Hide => match panel {
                    Panel::Team { .. } => tr("Hide team"),
                    _ => tr("Hide group"),
                }
                .to_owned(),
                OptionAction::Earlier => tr("Move up").to_owned(),
                OptionAction::Later => tr("Move down").to_owned(),
                OptionAction::ManageHidden => tr("Manage hidden items").to_owned(),
                OptionAction::ShowLeague(league) => {
                    trf("Show {name}", &[("name", league_name(league).into())])
                }
                OptionAction::ShowTeam(team) => trf(
                    "Show {name}",
                    &[("name", self.team_name(team).as_str().into())],
                ),
                OptionAction::GameDetails(_) => tr("Game details").to_owned(),
            };
            rows.titled(option_item(action), title);
        }
        Some(PanelRows {
            kicker: String::new(),
            title,
            rows: rows.rows,
            ..PanelRows::default()
        })
    }

    /// The channel a game's preview names first (verified first), with its
    /// status: what the panel's Where to watch lists first.
    pub(crate) fn first_channel(self, key: &EventKey) -> Option<(String, WatchStatus)> {
        let choice = self.choices(key, ChoiceOrder::PANEL).into_iter().next()?;
        Some((self.channel_label(&choice.option), choice.option.status))
    }

    pub(crate) fn reminder_unscheduled(self, reminder: Reminder) {
        self.unscheduled_reminders.update(|removed| {
            removed.insert(reminder.key, reminder.event);
        });
    }

    pub(in crate::stores::sports) fn reminder_for(self, key: &EventKey) -> Option<Reminder> {
        let snapshot = self.snapshot();
        self.hooks
            .with(|hooks| (hooks.reminders)())
            .into_iter()
            .find(|reminder| {
                snapshot.canonical(&reminder.event) == key
                    && !self
                        .unscheduled_reminders
                        .with(|removed| removed.contains_key(&reminder.key))
            })
    }

    /// The covered empty-window label and the next game, when known.
    pub(crate) fn absence_text(self, absence: &Absence) -> String {
        if self.fixture_row_loading(absence) {
            return tr("Loading sports fixtures…").to_owned();
        }
        if matchday_absence(absence) {
            let next = self
                .next_game(absence)
                .map(|event| self.club_next_game_text(absence, &event));
            let has_cup = self.cup_airing(absence).is_some();
            let certified = self.certified_club_week(absence);
            return match (next, has_cup, certified) {
                (Some(next), _, true) => format!("{} · {next}", tr("No league game this week")),
                (Some(next), _, false) => next,
                (None, true, true) => tr("No league game this week").to_owned(),
                (None, true, false) => String::new(),
                (None, false, _) => tr("No game in the next two weeks").to_owned(),
            };
        }
        let label = absence_label(absence);
        self.next_game(absence).map_or_else(
            || label.to_owned(),
            |event| {
                let next = if absence.league.0 == "nba" {
                    nba_next_game_text(&absence.team.key, &event)
                } else {
                    self.next_game_text(&absence.team.key, &event)
                };
                format!("{label} · {next}")
            },
        )
    }

    pub(crate) fn club_reminder_text(self, absence: &Absence) -> Option<String> {
        let snapshot = self.snapshot();
        if let Some(event) = self.next_game(absence)
            && let Some(reminder) = self.reminder_for(&event.key)
        {
            let when = club_datetime(
                event
                    .interval?
                    .start()
                    .saturating_sub(i64::from(reminder.lead_seconds)),
            );
            return Some(trf(
                "Reminder set · {when}",
                &[("when", when.as_str().into())],
            ));
        }
        self.unscheduled_reminders.with(|removed| {
            snapshot
                .events
                .iter()
                .any(|event| {
                    event.league == absence.league
                        && removed
                            .values()
                            .any(|key| snapshot.canonical(key) == &event.key)
                        && event
                            .participants
                            .iter()
                            .any(|team| schedule_team_key(&event.league, team) == absence.team.key)
                })
                .then(|| tr("Reminder cancelled · Time to be announced").to_owned())
        })
    }

    pub(crate) fn finished_row_text(self, event: &Event) -> Option<String> {
        if event.status != EventStatus::Final || !self.retained_final(&event.key) {
            return None;
        }
        let replay = self.replay_until(&event.key).map_or_else(
            || tr("No replay kept").to_owned(),
            |end| {
                let when = club_datetime(end);
                trf("Replay until {when}", &[("when", when.as_str().into())])
            },
        );
        Some(format!("{} · {replay}", tr("Final")))
    }

    pub(crate) fn play_cup(self, absence: &Absence) {
        if self.absence_is_current(absence)
            && let Some(cup) = self.cup_airing(absence)
            && cup.airing.contains(self.now())
        {
            let group = self.focus.get_untracked().group;
            let events = self.group_events(&group);
            let absences = self.absences(&group);
            if let Some(row) = self
                .rows(&events, &absences)
                .into_iter()
                .find(|row| row.absence == Some(absence))
            {
                self.focus.update(|focus| focus.select_row(&row));
                self.panel.set(Pane::ClubGuide);
                let watch = self.hooks.with(|hooks| Rc::clone(&hooks.watch_cup));
                watch(cup);
            }
        }
    }

    pub(crate) fn club_cup_line(self, absence: &Absence) -> Option<(String, bool)> {
        let cup = self.cup_airing(absence)?;
        let title = cup
            .title
            .split_once(':')
            .filter(|(prefix, _)| prefix.eq_ignore_ascii_case(cup.competition))
            .map_or(cup.title.as_str(), |(_, title)| title.trim());
        let time = crate::kit::clock::time_only(cup.airing.start());
        let channel = score_safe_channel(&cup.channel_name, || None);
        let lock = self.hooks.with(|hooks| (hooks.cup_locked)(&cup));
        let channel = if lock {
            format!("🔒 {channel}")
        } else {
            channel
        };
        let label = trf(
            "From the guide: {competition} · {title} · {channel}, {time} · Not verified",
            &[
                ("competition", cup.competition.into()),
                ("title", title.into()),
                ("channel", channel.as_str().into()),
                ("time", time.as_str().into()),
            ],
        );
        Some((label, cup.airing.contains(self.now())))
    }

    fn next_game(self, absence: &Absence) -> Option<Event> {
        let now = self.now();
        let schedule = Schedule::for_league(&absence.league.0);
        let (_, look_ahead) = crate::kit::clock::sports_windows(now, schedule)?;
        let end = look_ahead.end().min(self.window.get().end());
        self.snapshot.with(|snapshot| {
            snapshot
                .guide_events()
                .filter(|event| {
                    event.league == absence.league
                        && (!schedule.followed_matchday
                            || snapshot.fresh_fixture_events.contains(&event.key))
                        && is_upcoming(event, now)
                        && event.interval.is_some_and(|game| game.start() < end)
                        && event.participants.iter().any(|entry| {
                            schedule_team_key(&event.league, entry) == absence.team.key
                        })
                })
                .min_by_key(|event| event.interval.map(Interval::start))
                .cloned()
        })
    }

    fn club_next_game_text(self, absence: &Absence, event: &Event) -> String {
        let Some(game) = event.interval else {
            return tr("Time to be announced").to_owned();
        };
        let when = club_datetime(game.start());
        let opponent = next_opponent(&absence.team.key, event);
        let venue = self.snapshot.with(|snapshot| {
            let roles = snapshot
                .venue_roles
                .get(&event.key)
                .map_or(&[][..], |roles| &roles[..]);
            event
                .participants
                .iter()
                .zip(roles)
                .find(|(team, _)| schedule_team_key(&event.league, team) == absence.team.key)
                .map_or(VenueRole::Unspecified, |(_, role)| *role)
        });
        let args = &[
            ("when", when.as_str().into()),
            ("team", opponent.as_str().into()),
        ];
        match venue {
            VenueRole::Home => trf("Next game {when} · at home to {team}", args),
            VenueRole::Away => trf("Next game {when} · away at {team}", args),
            _ => trf("Next game {when} vs {team}", args),
        }
    }

    /// "Next game Sun 20 Dec, 1:00 PM vs Harbor City", with the channel
    /// when one is verified.
    fn next_game_text(self, team: &TeamKey, event: &Event) -> String {
        let opponent = next_opponent(team, event);
        let when = event.interval.map_or_else(
            || tr("Time to be announced").to_owned(),
            |interval| {
                format!(
                    "{}, {}",
                    crate::kit::clock::date_only(interval.start()),
                    crate::kit::clock::time_only(interval.start())
                )
            },
        );
        let channel = self
            .choices(&event.key, ChoiceOrder::PANEL)
            .into_iter()
            .find(|choice| choice.option.status == WatchStatus::Confirmed)
            .map(|choice| self.channel_label(&choice.option));
        match channel {
            Some(channel) => trf(
                "Next game {when} vs {team} on {channel}",
                &[
                    ("when", when.as_str().into()),
                    ("team", opponent.as_str().into()),
                    ("channel", channel.as_str().into()),
                ],
            ),
            None => trf(
                "Next game {when} vs {team}",
                &[
                    ("when", when.as_str().into()),
                    ("team", opponent.as_str().into()),
                ],
            ),
        }
    }
}

fn matchday_absence(absence: &Absence) -> bool {
    Schedule::for_league(&absence.league.0).followed_matchday
}

fn club_datetime(start: i64) -> String {
    format!(
        "{}, {}",
        crate::kit::clock::date_only(start),
        crate::kit::clock::time_only(start)
    )
}

fn next_opponent(team: &TeamKey, event: &Event) -> String {
    // Fixture participants arrive in display order. Resolve the followed
    // identity before taking the first opponent in that order.
    event
        .participants
        .iter()
        .find(|entry| schedule_team_key(&event.league, entry) != *team)
        .map_or_else(|| sport_title(event), |entry| entry.name.clone())
}

fn nba_next_game_text(team: &TeamKey, event: &Event) -> String {
    use crate::kit::clock::{offset_minutes, time_only};
    use iptv_presentation::clock::{day_at, weekday_at};

    let Some(interval) = event.interval else {
        return tr("Time to be announced").to_owned();
    };
    let start = interval.start();
    let day = weekday_at(
        day_at(start, offset_minutes(start)),
        crate::kit::i18n::clock_style(),
    );
    let time = time_only(start);
    let opponent = next_opponent(team, event);
    trf(
        "Next: {day} {time} vs {team}",
        &[
            ("day", day.into()),
            ("time", time.as_str().into()),
            ("team", opponent.as_str().into()),
        ],
    )
}

fn absence_label(absence: &Absence) -> &'static str {
    match absence.reason {
        AbsenceReason::CertifiedBye => tr("Bye week"),
        AbsenceReason::NoGame if absence.league.0 == "nba" => tr("No game tonight"),
        AbsenceReason::NoGame => tr("No games scheduled in this window"),
    }
}

fn details_item(action: &DetailsAction) -> Option<SportsItem> {
    Some(match action {
        DetailsAction::Watch(option) => SportsItem::Watch(channel_id(option)),
        DetailsAction::FromKickoff(option) => SportsItem::FromKickoff(channel_id(option)),
        DetailsAction::Switch(option) => SportsItem::Switch(channel_id(option)),
        DetailsAction::Multiview(option) => SportsItem::Multiview(channel_id(option)),
        DetailsAction::Record(option) => SportsItem::Record(channel_id(option)),
        DetailsAction::Follow(follow, _) => SportsItem::Favorite(follow_id(follow)),
        DetailsAction::TeamOptions(team) => SportsItem::TeamOptions(id(team)),
        DetailsAction::Reminder(ReminderEdit::Add(..)) => SportsItem::Remind,
        DetailsAction::Reminder(ReminderEdit::Cancel(_)) => SportsItem::CancelReminder,
        DetailsAction::Score(_) => SportsItem::Score,
        DetailsAction::Guide(_) => SportsItem::Guide,
        DetailsAction::AddPlaylist => SportsItem::AddPlaylist,
    })
}

fn option_item(action: &OptionAction) -> SportsItem {
    match action {
        OptionAction::Favorite(follow, _) => SportsItem::Favorite(follow_id(follow)),
        OptionAction::Hide => SportsItem::Hide,
        OptionAction::Earlier => SportsItem::Earlier,
        OptionAction::Later => SportsItem::Later,
        OptionAction::ManageHidden => SportsItem::ManageHidden,
        OptionAction::ShowLeague(league) => SportsItem::Show(id(league)),
        OptionAction::ShowTeam(team) => SportsItem::Show(id(team)),
        OptionAction::GameDetails(_) => SportsItem::GameDetails,
    }
}
