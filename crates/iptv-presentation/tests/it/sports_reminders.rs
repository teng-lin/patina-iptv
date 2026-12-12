use iptv_core::sports::reminders::{AlarmChange, Delivery, Reminder, ReminderKey};
use iptv_core::sports::{Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey};
use iptv_presentation::sports::reminders::notification;

#[test]
fn reminder_drafts_reconcile_lead_reschedule_and_delivery_changes() {
    let mut event = event();
    let mut reminder = reminder();
    assert!(reminder.alarm(&event, 0, Delivery::Unavailable).is_none());

    let original = reminder
        .alarm(&event, 0, Delivery::Background)
        .expect("first alarm");
    assert_eq!(original.due_at, 70);
    assert_eq!(
        AlarmChange::between(None, Some(original.clone())),
        AlarmChange::Upsert(original.clone())
    );
    assert_eq!(
        AlarmChange::between(Some(&original), Some(original.clone())),
        AlarmChange::Unchanged
    );

    reminder.lead_seconds = 20;
    reminder.revision += 1;
    let adjusted = reminder
        .alarm(&event, 0, Delivery::Background)
        .expect("new preference");
    assert_eq!(adjusted.due_at, 80);
    assert!(!original.is_due(&reminder, &event, 85, Delivery::Background));

    event.interval = Interval::new(150, 220);
    let rescheduled = reminder
        .alarm(&event, 80, Delivery::Foreground)
        .expect("rescheduled foreground alarm");
    assert_eq!(rescheduled.due_at, 130);
    assert_eq!(rescheduled.delivery, Delivery::Foreground);
    assert_eq!(
        AlarmChange::between(Some(&adjusted), Some(rescheduled.clone())),
        AlarmChange::Upsert(rescheduled)
    );
    assert!(!adjusted.is_due(&reminder, &event, 140, Delivery::Background));

    event.status = EventStatus::Postponed;
    let waiting = reminder.alarm(&event, 80, Delivery::Foreground);
    assert_eq!(
        AlarmChange::between(Some(&adjusted), waiting),
        AlarmChange::Cancel(reminder.key.clone())
    );
}

#[test]
fn old_tap_finds_current_game_details_and_cannot_transfer_to_a_recreated_reminder() {
    let mut event = event();
    let original = reminder();
    let alarm = original
        .alarm(&event, 0, Delivery::Background)
        .expect("scheduled alarm");
    event.interval = Interval::new(150, 220);
    assert_eq!(
        alarm
            .tap(&original, &event)
            .and_then(|event| event.interval)
            .map(Interval::start),
        Some(150)
    );

    let recreated = Reminder {
        key: ReminderKey("created-again".into()),
        ..original.clone()
    };
    assert_eq!(alarm.tap(&recreated, &event), None);
    let replacement = recreated
        .alarm(&event, 0, Delivery::Foreground)
        .expect("recreated reminder");
    assert_eq!(
        AlarmChange::between(Some(&alarm), Some(replacement.clone())),
        AlarmChange::Replace {
            previous: alarm.key.clone(),
            next: replacement
        },
    );

    event.status = EventStatus::Canceled;
    assert_eq!(alarm.tap(&original, &event), None);
    assert!(original.alarm(&event, 0, Delivery::Background).is_none());
}

#[test]
fn pregame_and_late_notifications_do_not_disclose_scores() {
    let mut event = event();
    let reminder = reminder();
    let alarm = reminder
        .alarm(&event, 0, Delivery::Background)
        .expect("scheduled alarm");
    assert!(notification(&alarm, &reminder, &event, 69, Delivery::Background).is_none());
    assert!(notification(&alarm, &reminder, &event, 70, Delivery::Unavailable).is_none());
    let early = notification(&alarm, &reminder, &event, 70, Delivery::Background)
        .expect("due notification");
    assert_eq!(early.title, "Northport – Lake City");

    event.status = EventStatus::Live;
    event.scores = Some([42, 15]);
    let late = notification(&alarm, &reminder, &event, 110, Delivery::Background)
        .expect("late notification");
    assert_eq!(late, early);
    assert!(
        reminder.alarm(&event, 110, Delivery::Background).is_none(),
        "existing alarms can arrive late"
    );
    assert!(
        notification(&alarm, &reminder, &event, 140, Delivery::Background).is_none(),
        "expired at event end"
    );
}

fn reminder() -> Reminder {
    Reminder {
        key: ReminderKey("created-once".into()),
        event: EventKey("game".into()),
        lead_seconds: 30,
        revision: 1,
    }
}

fn event() -> Event {
    Event {
        key: EventKey("game".into()),
        league: LeagueKey("nba".into()),
        participants: [("Northport", "NP"), ("Lake City", "LC")]
            .map(|(name, initials)| Team {
                key: TeamKey(name.into()),
                name: name.into(),
                initials: initials.into(),
                short_name: None,
            })
            .to_vec(),
        interval: Interval::new(100, 140),
        status: EventStatus::Scheduled,
        scores: None,
    }
}
