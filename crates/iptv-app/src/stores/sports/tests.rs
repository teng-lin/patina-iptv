use super::{
    AgendaAction, Choice, DetailsAction, FixtureCoverage, FollowState, GroupKey, GuideCoverage,
    Hooks, OpenEventFrom, OptionAction, Pane, PlaybackIntent, ReminderEdit, Scores, Snapshot,
    SportsControl, SportsFollow, SportsFollows, SportsStore,
};
use crate::stores::ports::BoxFuture;
use iptv_core::{
    live::Identity,
    sports::{
        BrowsePreferences, Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey,
        WatchOption, WatchStatus,
        reminders::{Delivery, Reminder, ReminderKey},
    },
};
use iptv_nav::Action;
use nsh_core::element::{Runtime, create_root};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    task::{Context, Poll, Waker},
};

const NOW: i64 = 1_800_000_000;

fn interval(start: i64, end: i64) -> Interval {
    Interval::new(NOW + start, NOW + end).expect("generated fixture interval")
}

fn event(id: &str, start: i64, status: EventStatus) -> Event {
    Event {
        key: EventKey(id.into()),
        league: LeagueKey("generated-league".into()),
        participants: vec![Team {
            key: TeamKey("juniper".into()),
            name: "Juniper".into(),
            initials: "JU".into(),
        }],
        interval: Some(interval(start, start + 3_600)),
        status,
        scores: None,
    }
}

fn choice(event: &Event, channel: &str) -> Choice {
    Choice {
        option: WatchOption {
            event: event.key.clone(),
            channel: Identity {
                source: 1,
                incarnation: "generated-lineup".into(),
                channel: channel.into(),
            },
            airing: event.interval.expect("generated airing"),
            revision: "revision-1".into(),
            name: channel.into(),
            status: WatchStatus::Confirmed,
        },
        source: "Generated lineup".into(),
        in_schedule: true,
        start_over: false,
        dismissible: true,
    }
}

fn with_store(hooks: Hooks, exercise: impl FnOnce(SportsStore)) {
    let runtime = Runtime::default();
    let _entered = runtime.enter();
    let (owner, ()) = create_root(|| {
        let store = SportsStore::new(hooks, NOW, interval(-600, 7_200), interval(-600, 21_600));
        store.show();
        exercise(store);
    });
    owner.dispose();
}

#[test]
fn manage_hidden_items_excludes_paused_leagues_and_teams() {
    let nba = LeagueKey("nba".into());
    let nhl = LeagueKey("nhl".into());
    let nba_team = TeamKey("nba:northport".into());
    let nhl_team = TeamKey("fixture:espn:hockey:nhl:generated".into());
    let organization = BrowsePreferences {
        hidden_leagues: [nba.clone(), nhl].into(),
        hidden_teams: [
            (nba_team.clone(), "Northport".into()),
            (nhl_team, "Generated Ice".into()),
            (
                TeamKey("nhl/generated-away".into()),
                "Generated Away".into(),
            ),
        ]
        .into(),
        ..BrowsePreferences::default()
    };
    let hooks = Hooks {
        organization: Some(organization),
        ..Hooks::default()
    };
    with_store(hooks, |store| {
        store.open_group_options(GroupKey::Following);
        let choices = store.menu_choices();
        assert_eq!(choices[0].action, OptionAction::ManageHidden);
        store.apply_option(choices[0].clone());
        let actions = store
            .menu_choices()
            .into_iter()
            .map(|choice| choice.action)
            .collect::<Vec<_>>();
        assert_eq!(
            actions,
            [
                OptionAction::ShowLeague(nba),
                OptionAction::ShowTeam(nba_team)
            ]
        );
    });
}

#[derive(Default)]
struct Tasks(RefCell<Vec<BoxFuture<()>>>);

impl Tasks {
    fn spawn(self: &Rc<Self>) -> Rc<dyn Fn(BoxFuture<()>)> {
        let tasks = Rc::clone(self);
        Rc::new(move |task| tasks.0.borrow_mut().push(task))
    }

    fn take_one(&self) -> BoxFuture<()> {
        let mut tasks = self.0.borrow_mut();
        assert_eq!(
            tasks.len(),
            1,
            "exactly one effect should have been admitted"
        );
        tasks.pop().expect("admitted effect")
    }
}

fn poll(task: &mut BoxFuture<()>) -> Poll<()> {
    task.as_mut().poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn failed_refresh_keeps_the_schedule_but_retires_its_play_and_reminder_actions() {
    with_store(
        Hooks {
            reminder_delivery: Rc::new(|| Delivery::Foreground),
            play: Rc::new(|_, _| panic!("retired airing reached playback")),
            ..Hooks::default()
        },
        |store| {
            let live = event("live", -120, EventStatus::Live);
            let next = event("next", 4_000, EventStatus::Scheduled);
            let mut airing = choice(&live, "Arena A");
            airing.start_over = true;
            let watch = DetailsAction::Watch(airing.option.clone());
            let remind = DetailsAction::Reminder(ReminderEdit::Add(
                next.key.clone(),
                next.interval.expect("scheduled kickoff"),
            ));
            let snapshot = Snapshot {
                events: vec![live.clone(), next.clone()],
                options: vec![airing],
                guide: GuideCoverage::Complete,
                fixture_status: FixtureCoverage::Complete,
                complete_fixture_leagues: BTreeSet::from([live.league.clone()]),
                fixture_events: BTreeSet::from([live.key.clone(), next.key.clone()]),
                reminder_events: BTreeSet::from([next.key.clone()]),
                ..Snapshot::default()
            };
            store.publish(Some(snapshot.clone()));
            assert!(store.details_actions(&live.key).contains(&watch));
            assert!(store.details_actions(&next.key).contains(&remind));
            store.querying();
            assert_eq!(store.load_state(), (true, false));
            store.publish(None);
            assert_eq!(store.load_state(), (false, true));
            assert_eq!(store.event(&live.key), Some(live.clone()));
            assert_eq!(store.event(&next.key), Some(next.clone()));
            assert!(store.schedule_only(&live.key));
            assert_eq!(store.snapshot().guide, GuideCoverage::Stale);
            assert_eq!(store.snapshot().fixture_status, FixtureCoverage::Stale);
            assert!(store.snapshot().complete_fixture_leagues.is_empty());
            assert_eq!(
                store.choices(&live.key)[0].option.status,
                WatchStatus::Stale
            );
            assert!(
                !store
                    .details_actions(&live.key)
                    .iter()
                    .any(|action| matches!(action, DetailsAction::Watch(_))),
                "no stale option should offer Watch, including catch-up"
            );
            assert!(!store.details_actions(&next.key).contains(&remind));
            store.details_action(watch.clone());

            store.publish(Some(snapshot));
            assert_eq!(store.load_state(), (false, false));
            assert!(store.details_actions(&live.key).contains(&watch));
            assert!(store.details_actions(&next.key).contains(&remind));
        },
    );
}

#[test]
fn a_follow_write_wins_over_an_older_restore_and_ignores_duplicate_activation() {
    let tasks = Rc::new(Tasks::default());
    let (finish, pending) = futures_channel::oneshot::channel();
    let pending = RefCell::new(Some(pending));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    with_store(
        Hooks {
            spawn: tasks.spawn(),
            follow: Rc::new(move |target, state| {
                recorded.borrow_mut().push((target, state));
                let pending = pending.borrow_mut().take().expect("one follow request");
                Box::pin(async move { pending.await.expect("follow response") })
            }),
            ..Hooks::default()
        },
        |store| {
            let next = event("next", 600, EventStatus::Scheduled);
            let team = next.participants[0].key.clone();
            let follow = SportsFollow::Team(team.clone());
            store.publish(Some(Snapshot {
                events: vec![next.clone()],
                ..Snapshot::default()
            }));
            let action = DetailsAction::Follow(follow.clone(), FollowState::Following);
            let revision = store.follow_revision();
            store.select_group(GroupKey::Following);
            assert!(store.group_events(&GroupKey::Following).is_empty());

            store.details_action(action.clone());
            let mut task = tasks.take_one();
            assert_eq!(poll(&mut task), Poll::Pending);
            store.details_action(action);
            assert!(tasks.0.borrow().is_empty());
            assert_eq!(*calls.borrow(), [(follow.clone(), FollowState::Following)]);

            finish
                .send(Some(SportsFollows {
                    teams: BTreeSet::from([team]),
                    ..SportsFollows::default()
                }))
                .expect("follow task is pending");
            assert_eq!(poll(&mut task), Poll::Ready(()));
            store.restore_follows(revision, SportsFollows::default());
            assert_eq!(store.focus().event, Some(next.key.clone()));
            assert_eq!(
                store.group_events(&GroupKey::Following),
                std::slice::from_ref(&next)
            );
            assert!(
                store
                    .details_actions(&next.key)
                    .contains(&DetailsAction::Follow(follow, FollowState::Unfollowed,)),
                "the completed write should survive a late restore"
            );
        },
    );
}

#[test]
fn dismissal_failure_stays_with_its_game_when_the_viewer_moves_on() {
    let tasks = Rc::new(Tasks::default());
    let (finish, pending) = futures_channel::oneshot::channel();
    let pending = RefCell::new(Some(pending));
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&requests);
    with_store(
        Hooks {
            spawn: tasks.spawn(),
            dismiss: Rc::new(move |option| {
                recorded.borrow_mut().push(option);
                let pending = pending.borrow_mut().take();
                Box::pin(async move {
                    if let Some(pending) = pending {
                        pending.await.expect("dismiss response")
                    } else {
                        false
                    }
                })
            }),
            ..Hooks::default()
        },
        |store| {
            let first = event("first", -120, EventStatus::Live);
            let second = event("second", 4_000, EventStatus::Scheduled);
            let option = choice(&first, "Arena B");
            store.publish(Some(Snapshot {
                events: vec![first.clone(), second.clone()],
                options: vec![option.clone()],
                ..Snapshot::default()
            }));
            assert!(store.open_event(&first.key, OpenEventFrom::Agenda(AgendaAction::Details)));
            let dismiss = DetailsAction::Dismiss(option.option.clone());
            store.details_action(dismiss.clone());
            let mut task = tasks.take_one();
            assert_eq!(poll(&mut task), Poll::Pending);
            assert!(store.open_event(&second.key, OpenEventFrom::Agenda(AgendaAction::Details)));
            let before = store.refresh_id();
            finish.send(false).expect("dismiss task is pending");
            assert_eq!(poll(&mut task), Poll::Ready(()));
            assert_eq!(store.pane(), Pane::Details(second.key, None, false));
            assert_eq!(store.refresh_id(), before + 1);

            assert!(store.open_event(&first.key, OpenEventFrom::Agenda(AgendaAction::Details)));
            store.details_action(dismiss);
            assert_eq!(poll(&mut tasks.take_one()), Poll::Ready(()));
            assert_eq!(store.pane(), Pane::Details(first.key, None, true));
            assert_eq!(*requests.borrow(), [option.option.clone(), option.option]);
        },
    );
}

#[test]
fn reminder_deep_link_reaches_a_game_outside_today_and_uses_the_saved_key() {
    let edits = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&edits);
    let saved = Rc::new(RefCell::new(Vec::new()));
    let preferences = Rc::clone(&saved);
    with_store(
        Hooks {
            reminders: Rc::new(move || preferences.borrow().clone()),
            reminder_delivery: Rc::new(|| Delivery::Foreground),
            edit_reminder: Rc::new(move |edit| recorded.borrow_mut().push(edit)),
            ..Hooks::default()
        },
        |store| {
            let event = event("tomorrow", 12_000, EventStatus::Scheduled);
            store.publish(Some(Snapshot {
                events: vec![event.clone()],
                reminder_events: BTreeSet::from([event.key.clone()]),
                ..Snapshot::default()
            }));
            assert_eq!(store.focus().event, None);
            assert!(!store.open_event(&EventKey("missing".into()), OpenEventFrom::Reminder));
            assert!(store.open_event(&event.key, OpenEventFrom::Reminder));
            assert_eq!(store.focus().group, GroupKey::League(event.league));
            assert_eq!(store.focus().event, Some(event.key.clone()));
            let add = ReminderEdit::Add(
                event.key.clone(),
                event.interval.expect("scheduled kickoff"),
            );
            assert!(
                store
                    .details_actions(&event.key)
                    .contains(&DetailsAction::Reminder(add.clone()))
            );
            store.details_action(DetailsAction::Reminder(add.clone()));

            let key = ReminderKey("generated-reminder".into());
            saved.borrow_mut().push(Reminder {
                key: key.clone(),
                event: event.key.clone(),
                lead_seconds: 600,
                revision: 1,
            });
            let actions = store.details_actions(&event.key);
            let cancel = ReminderEdit::Cancel(key);
            assert!(!actions.contains(&DetailsAction::Reminder(add.clone())));
            assert!(actions.contains(&DetailsAction::Reminder(cancel.clone())));
            store.details_action(DetailsAction::Reminder(cancel.clone()));
            assert_eq!(*edits.borrow(), [add, cancel]);
        },
    );
}

#[test]
fn remote_moves_between_groups_controls_and_both_live_viewing_choices() {
    let plays = Rc::new(RefCell::new(Vec::new()));
    let played = Rc::clone(&plays);
    let searches = Rc::new(Cell::new(0));
    let opened = Rc::clone(&searches);
    with_store(
        Hooks {
            play: Rc::new(move |option, intent| played.borrow_mut().push((option, intent))),
            open_search: Rc::new(move || opened.set(opened.get() + 1)),
            ..Hooks::default()
        },
        |store| {
            let live = event("live", -120, EventStatus::Live);
            let mut airing = choice(&live, "Arena C");
            airing.start_over = true;
            store.publish(Some(Snapshot {
                events: vec![live.clone()],
                options: vec![airing.clone()],
                ..Snapshot::default()
            }));

            store.key(Action::ShowGroups);
            store.key(Action::MoveDown);
            assert_eq!(store.pane(), Pane::Groups);
            assert_eq!(store.focus().group, GroupKey::Following);
            store.key(Action::MoveUp);
            store.key(Action::MoveRight);
            assert_eq!(store.focus().event, Some(live.key.clone()));
            store.key(Action::PageUp);
            assert_eq!(store.pane(), Pane::Controls(SportsControl::Now));
            store.key(Action::MoveRight);
            assert_eq!(store.pane(), Pane::Controls(SportsControl::Search));
            store.key(Action::Select);
            assert_eq!(searches.get(), 1);
            store.key(Action::MoveDown);
            store.key(Action::ShowMenu);
            store.key(Action::MoveDown);
            assert!(matches!(
                store.pane(),
                Pane::Details(_, Some(DetailsAction::Follow(..)), false)
            ));
            store.key(Action::MoveUp);
            store.key(Action::Select);
            assert_eq!(
                store.pane(),
                Pane::StartOver(airing.option.clone(), 0, true)
            );
            store.key(Action::MoveRight);
            store.key(Action::Select);
            assert_eq!(store.pane(), Pane::Grid);

            store.key(Action::Select);
            store.key(Action::Select);
            assert_eq!(
                *plays.borrow(),
                [
                    (airing.option.clone(), PlaybackIntent::Live),
                    (airing.option, PlaybackIntent::StartOver)
                ]
            );
            store.control(SportsControl::Scores);
            assert_eq!(store.scores(), Scores::Visible);
        },
    );
}

#[test]
fn fixture_consent_uses_the_saved_result_and_disabling_hides_fixture_data() {
    let can_save = Rc::new(Cell::new(false));
    let allowed = Rc::clone(&can_save);
    with_store(
        Hooks {
            fixture_consent: Rc::new(move || allowed.get()),
            ..Hooks::default()
        },
        |store| {
            store.explore();
            assert!(
                !store.exploring(),
                "an unsupported host cannot enter fixture browsing"
            );
            store.configure_fixtures(true, false);
            store.explore();
            store.key(Action::MoveRight);
            store.key(Action::Select);
            assert_eq!(store.pane(), Pane::FixtureConsent(1));
            assert!(!store.fixture_enabled());

            can_save.set(true);
            store.key(Action::Select);
            assert_eq!(store.pane(), Pane::Grid);
            assert!(store.fixture_enabled());
            let next = event("next", 600, EventStatus::Scheduled);
            store.publish(Some(Snapshot {
                events: vec![next.clone()],
                fixture_events: BTreeSet::from([next.key.clone()]),
                follows: SportsFollows {
                    leagues: BTreeSet::from([next.league.clone()]),
                    ..SportsFollows::default()
                },
                ..Snapshot::default()
            }));
            assert!(store.schedule_only(&next.key));
            store.configure_fixtures(true, false);
            assert!(!store.fixture_enabled());
            assert_eq!(store.event(&next.key), None);
            assert!(store.groups().contains(&GroupKey::League(next.league)));
        },
    );
}

#[test]
fn team_activation_uses_the_first_verified_feed_on_the_current_lineup() {
    let plays = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&plays);
    with_store(
        Hooks {
            play: Rc::new(move |option, intent| recorded.borrow_mut().push((option, intent))),
            ..Hooks::default()
        },
        |store| {
            let game = event("generated-game", -120, EventStatus::Live);
            let mut other_playlist = choice(&game, "Generated remote lineup");
            other_playlist.in_schedule = false;
            let mut possible = choice(&game, "Generated unverified feed");
            possible.option.status = WatchStatus::Possible;
            let first = choice(&game, "Generated first feed");
            let second = choice(&game, "Generated alternate feed");
            store.publish(Some(Snapshot {
                options: vec![other_playlist, possible, first.clone(), second.clone()],
                events: vec![game.clone()],
                ..Snapshot::default()
            }));
            store.activate_team(&game.participants[0].key);
            assert_eq!(
                *plays.borrow(),
                [(first.option, PlaybackIntent::Live)],
                "use the ranked, verified local feed without opening a chooser"
            );
            store.open_team_options(game.participants[0].key.clone());
            let details = store
                .menu_choices()
                .into_iter()
                .find(|choice| matches!(choice.action, super::OptionAction::GameDetails(_)))
                .expect("team menu opens the chosen game's details");
            store.apply_option(details);
            assert!(
                store
                    .details_actions(&game.key)
                    .contains(&DetailsAction::Watch(second.option))
            );
        },
    );
}

#[test]
fn failed_layout_write_keeps_the_group_visible_and_the_action_retryable() {
    let tasks = Rc::new(Tasks::default());
    let save_attempts = Rc::new(Cell::new(0));
    let recorded = Rc::clone(&save_attempts);
    with_store(
        Hooks {
            spawn: tasks.spawn(),
            save_organization: Rc::new(move |_| {
                let attempt = recorded.get() + 1;
                recorded.set(attempt);
                Box::pin(async move { attempt == 2 })
            }),
            ..Hooks::default()
        },
        |store| {
            let game = event("generated-live", -120, EventStatus::Live);
            let group = GroupKey::League(game.league.clone());
            store.publish(Some(Snapshot {
                events: vec![game],
                ..Snapshot::default()
            }));
            store.open_group_options(group.clone());
            let hide = |store: SportsStore| {
                store
                    .menu_choices()
                    .into_iter()
                    .find(|choice| choice.action == super::OptionAction::Hide)
                    .expect("Hide is available for the selected league")
            };
            let pending = hide(store);
            store.apply_option(pending.clone());
            store.apply_option(pending);
            let mut task = tasks.take_one();
            assert_eq!(poll(&mut task), Poll::Ready(()));
            assert!(store.groups().contains(&group));
            assert_eq!(save_attempts.get(), 1);

            store.apply_option(hide(store));
            let mut task = tasks.take_one();
            assert_eq!(poll(&mut task), Poll::Ready(()));
            assert!(!store.groups().contains(&group));
            assert_eq!(save_attempts.get(), 2);
        },
    );
}

#[test]
fn a_league_refresh_cannot_turn_a_focused_move_action_into_hide() {
    let tasks = Rc::new(Tasks::default());
    with_store(
        Hooks {
            spawn: tasks.spawn(),
            ..Hooks::default()
        },
        |store| {
            let first = event("generated-first", -120, EventStatus::Live);
            let mut second = event("generated-second", 900, EventStatus::Scheduled);
            second.league = LeagueKey("league-later".into());
            let group = GroupKey::League(first.league.clone());
            store.publish(Some(Snapshot {
                events: vec![first.clone(), second],
                ..Snapshot::default()
            }));
            store.open_group_options(group.clone());
            store.key(Action::MoveDown);
            store.key(Action::MoveDown);
            assert_eq!(
                store.pane(),
                Pane::Options(
                    super::OptionsTarget::Group(group.clone()),
                    Some(super::OptionAction::Later)
                )
            );
            store.publish(Some(Snapshot {
                events: vec![first],
                ..Snapshot::default()
            }));
            store.key(Action::Select);
            assert!(store.groups().contains(&group));
            assert!(
                tasks.0.borrow().is_empty(),
                "an obsolete action cannot write preferences"
            );
        },
    );
}
