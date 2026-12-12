//! Panels for games, empty schedule rows, and team and group options, as rows of
//! the shared context menu (`stores/menu.rs`, `shell/menu_view.rs`).

use std::hash::{DefaultHasher, Hash, Hasher};

use iptv_presentation::menu::{Heading, Row, SportsItem};
use iptv_presentation::sports::Follow;
use iptv_presentation::sports::{Absence, AbsenceReason};
use nsh_core::notifications::NotificationPermission;

use super::*;
use crate::kit::i18n::{tr, trf};
use crate::kit::sports_words::{
    StartWording, event_time, league_name, score_safe_channel, sport_title,
};
use iptv_presentation::sports::{PanelLine, PanelOutcome, PanelRows, PanelTag, looks_scored};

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
    match follow {
        SportsFollow::Team(team) => id(&Follow::Team(team.clone())),
        SportsFollow::League(league) => id(&Follow::League(league.clone())),
    }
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
            Panel::Game { event, .. } => self.game_rows(event),
            Panel::Absence(absence) => self.absence_rows(absence),
            Panel::Unfollow(follow) => Some(self.unfollow_rows(follow)),
            Panel::Group(_) | Panel::Team { .. } | Panel::Hidden => self.option_rows(panel),
        }
    }

    /// Acts on a Sports panel's row.
    pub(crate) fn panel_choose(self, panel: &Panel, item: SportsItem) -> PanelOutcome {
        match panel {
            Panel::Game { event, .. } => self.game_choose(event, item),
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

    fn game_rows(self, key: &EventKey) -> Option<PanelRows> {
        let event = self.event(key)?;
        let key = event.key.clone();
        let now = self.now();
        let scores = self.scores_for(&key);
        let mut rows = Rows::default();
        for team in event.matchup(&[]).teams() {
            rows.info(PanelLine {
                title: team.name.clone(),
                well: Some(team.initials.clone()),
                ..PanelLine::default()
            });
        }
        rows.info(PanelLine {
            title: event_time(&event, scores),
            ..PanelLine::default()
        });
        if self.failed_game.get().as_ref() == Some(&key) {
            rows.note(tr("This airing changed or is unavailable"));
        }
        let actions = self.details_actions(&key);
        let channels = self.panel_channels(&key);
        let finished = event.status == EventStatus::Final;
        let upcoming = is_upcoming(&event, now);
        let mut rest = actions;
        // The reminder, or a finished game's replays, come first.
        while let Some(action) = rest.first().filter(|action| {
            matches!(action, DetailsAction::Reminder(_))
                || finished && matches!(action, DetailsAction::FromKickoff(_))
        }) {
            self.push_action(&mut rows, &event, action);
            rest.remove(0);
        }
        if !finished {
            let verified = channels
                .iter()
                .any(|choice| choice.option.status == WatchStatus::Confirmed);
            rows.heading(if verified || channels.is_empty() {
                Heading::WhereToWatch
            } else {
                Heading::NotSure
            });
            if channels.is_empty() {
                rows.note(tr(
                    "None of your channels lists this game. Your provider may not carry it.",
                ));
            }
            for choice in &channels {
                let line = self.channel_line(choice, upcoming);
                if self.watchable(choice) {
                    rows.action(SportsItem::Watch(channel_id(&choice.option)), line);
                } else if !choice.in_schedule && choice.option.confirms_live(&key, now) {
                    let mut subtitle = line.subtitle;
                    // An off-playlist channel can lack a guide number. Keep
                    // its destination identifiable when the title is masked.
                    if scores == Scores::Hidden
                        && choice.number.is_none()
                        && looks_scored(&choice.option.name)
                        && !choice.source.trim().is_empty()
                        && !looks_scored(&choice.source)
                    {
                        subtitle = if subtitle.is_empty() {
                            choice.source.clone()
                        } else {
                            format!("{} · {subtitle}", choice.source)
                        };
                    }
                    rows.action(
                        SportsItem::Switch(channel_id(&choice.option)),
                        PanelLine {
                            title: trf(
                                "Switch playlist for {channel}",
                                &[("channel", line.title.as_str().into())],
                            ),
                            subtitle,
                            well: line.well,
                            tag: line.tag,
                            ..PanelLine::default()
                        },
                    );
                } else {
                    rows.info(line);
                }
                // A live game's catch-up follows its channel.
                if let Some(at) = rest.iter().position(|action| {
                    matches!(action, DetailsAction::FromKickoff(option) if option == &choice.option)
                }) {
                    let action = rest.remove(at);
                    self.push_action(&mut rows, &event, &action);
                }
            }
        }
        let rest: Vec<_> = rest
            .into_iter()
            .filter(|action| !matches!(action, DetailsAction::Watch(_) | DetailsAction::Switch(_)))
            .collect();
        if !rest.is_empty() {
            rows.heading(Heading::More);
        }
        for action in rest {
            self.push_action(&mut rows, &event, &action);
        }
        Some(PanelRows {
            kicker: league_name(&event.league).to_owned(),
            title: self.display_title(&event),
            rows: rows.rows,
        })
    }

    /// The channel's own name. A lineup's free-form name can carry a score:
    /// while this game's score is hidden, such a name shows its number.
    fn channel_label(self, option: &WatchOption) -> String {
        if self.scores_for(&option.event) == Scores::Visible {
            return option.name.clone();
        }
        score_safe_channel(&option.name, || {
            self.choices(&option.event)
                .into_iter()
                .find(|choice| &choice.option == option)
                .and_then(|choice| choice.number)
        })
    }

    fn channel_line(self, choice: &Choice, upcoming: bool) -> PanelLine {
        let verified = choice.option.status == WatchStatus::Confirmed;
        let hidden = self.scores_for(&choice.option.event) == Scores::Hidden;
        let subtitle = choice
            .listing
            .as_ref()
            .filter(|listing| !hidden || !looks_scored(listing))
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
            tag: Some(if verified {
                PanelTag::Verified
            } else if self.hooks.with(|hooks| (hooks.confirmed)(&choice.option)) {
                PanelTag::Confirmed
            } else {
                PanelTag::NotVerified
            }),
            hint: Some(
                if upcoming {
                    tr("OK to watch this channel now")
                } else {
                    tr("OK to watch full screen")
                }
                .to_owned(),
            ),
            wraps: true,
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
            DetailsAction::FromKickoff(option) => PanelLine {
                title: start.replay().to_owned(),
                subtitle: trf(
                    "Replay on {channel}",
                    &[("channel", channel(option).as_str().into())],
                ),
                hint: Some(tr("OK to watch full screen").to_owned()),
                ..PanelLine::default()
            },
            DetailsAction::Multiview(option) => PanelLine {
                title: trf(
                    "Add {channel} live to multiview",
                    &[("channel", channel(option).as_str().into())],
                ),
                ..PanelLine::default()
            },
            DetailsAction::Record(option) => PanelLine {
                title: trf(
                    "Record now on {channel}",
                    &[("channel", channel(option).as_str().into())],
                ),
                ..PanelLine::default()
            },
            DetailsAction::Dismiss(option) => PanelLine {
                title: trf(
                    "Not this game on {channel}",
                    &[("channel", channel(option).as_str().into())],
                ),
                wraps: true,
                ..PanelLine::default()
            },
            DetailsAction::Follow(follow, state) => PanelLine {
                title: self.favorite_label(follow, *state),
                wraps: true,
                ..PanelLine::default()
            },
            DetailsAction::TeamOptions(team) => PanelLine {
                title: trf(
                    "More options for {name}",
                    &[("name", self.team_name(team).as_str().into())],
                ),
                wraps: true,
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
            DetailsAction::Guide => PanelLine {
                title: tr("Open Live TV guide").to_owned(),
                ..PanelLine::default()
            },
            DetailsAction::AddPlaylist => PanelLine {
                title: tr("Add a playlist").to_owned(),
                ..PanelLine::default()
            },
            DetailsAction::Watch(_) | DetailsAction::Switch(_) => return,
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

    fn game_choose(self, key: &EventKey, item: SportsItem) -> PanelOutcome {
        if item == SportsItem::EnableReminderNotifications {
            self.hooks
                .with(|hooks| (hooks.enable_reminder_notifications)());
            return PanelOutcome::Stay;
        }
        let Some(action) = self
            .details_actions(key)
            .into_iter()
            .find(|action| details_item(action) == Some(item))
        else {
            return PanelOutcome::Stay;
        };
        match action {
            DetailsAction::Follow(follow, FollowState::Unfollowed) => {
                PanelOutcome::Open(Panel::Unfollow(match follow {
                    SportsFollow::Team(team) => Follow::Team(team),
                    SportsFollow::League(league) => Follow::League(league),
                }))
            }
            DetailsAction::TeamOptions(team) => PanelOutcome::Open(Panel::Team {
                team,
                game: Some(key.clone()),
            }),
            action @ (DetailsAction::Follow(..)
            | DetailsAction::Score(_)
            | DetailsAction::Reminder(_)
            | DetailsAction::Dismiss(_)) => {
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
        let next = self.next_game(absence);
        rows.info(PanelLine {
            title: next.as_ref().map_or_else(
                || tr("No games scheduled in this window").to_owned(),
                |event| self.next_game_text(team, event),
            ),
            wraps: true,
            ..PanelLine::default()
        });
        if let Some(event) = &next {
            for action in self.details_actions(&event.key) {
                if matches!(action, DetailsAction::Reminder(_)) {
                    self.push_action(&mut rows, event, &action);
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
            kicker: format!(
                "{} · {}",
                league_name(&absence.league),
                absence_label(absence)
            ),
            title: name,
            rows: rows.rows,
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
                    return self.game_choose(&event.key, item);
                }
                PanelOutcome::Stay
            }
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
        })
    }

    /// The channel a game's preview names first, with its availability.
    pub(crate) fn first_channel(self, key: &EventKey) -> Option<(String, WatchStatus)> {
        let live = self
            .event(key)
            .is_some_and(|event| event.status == EventStatus::Live);
        let now = self.now();
        let choice = self
            .panel_channels(key)
            .into_iter()
            .find(|choice| !live || choice.option.airing.contains(now))?;
        Some((self.channel_label(&choice.option), choice.option.status))
    }

    /// The covered empty-window label and the next game, when known.
    pub(crate) fn absence_text(self, absence: &Absence) -> String {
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

    fn next_game(self, absence: &Absence) -> Option<Event> {
        let now = self.now();
        let schedule = iptv_core::sports::leagues::Schedule::for_league(&absence.league.0);
        let (_, look_ahead) = crate::kit::clock::sports_windows(now, schedule)?;
        let end = look_ahead.end().min(self.window.get().end());
        self.snapshot.with(|snapshot| {
            snapshot
                .guide_events()
                .filter(|event| {
                    event.league == absence.league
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
            .panel_channels(&event.key)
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
        DetailsAction::Dismiss(option) => SportsItem::NotThisGame(channel_id(option)),
        DetailsAction::Follow(follow, _) => SportsItem::Favorite(follow_id(follow)),
        DetailsAction::TeamOptions(team) => SportsItem::TeamOptions(id(team)),
        DetailsAction::Reminder(ReminderEdit::Add(..)) => SportsItem::Remind,
        DetailsAction::Reminder(ReminderEdit::Cancel(_)) => SportsItem::CancelReminder,
        DetailsAction::Score(_) => SportsItem::Score,
        DetailsAction::Guide => SportsItem::Guide,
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
