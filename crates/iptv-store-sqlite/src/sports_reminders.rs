//! Durable event-scoped reminder preferences and duplicate delivery receipts.
use crate::{Result, Store, StoreError};
use iptv_core::sports::{
    EventKey, Interval,
    reminders::{Alarm, Reminder, ReminderKey},
};
use rusqlite::{OptionalExtension, Row, Transaction, params};

const MAX_REMINDERS: u32 = 128;
const MAX_LEAD_SECONDS: u32 = 86_400;
const TAP_GRACE_SECONDS: i64 = 86_400;
const COLUMNS: &str = "id,event_key,lead_seconds,revision";
const DELIVERED: &str = "EXISTS (
    SELECT 1 FROM sports_reminder_deliveries d
    WHERE d.reminder_id=r.id AND d.revision=r.revision AND d.kickoff=r.kickoff
)";

fn reminder(row: &Row<'_>) -> rusqlite::Result<Reminder> {
    let number = row.get::<_, i64>(3)?;
    let revision =
        u64::try_from(number).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(3, number))?;
    Ok(Reminder {
        key: ReminderKey(row.get(0)?),
        event: EventKey(row.get(1)?),
        lead_seconds: row.get(2)?,
        revision,
    })
}

impl Store {
    /// Reads durable reminder preferences in deterministic order.
    pub fn sports_reminders(&self) -> Result<Vec<Reminder>> {
        let mut statement = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM sports_reminders ORDER BY id"
        ))?;
        let rows = statement.query_map([], reminder)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Looks up the exact current preference for a notification tap.
    pub fn sports_reminder(&self, key: &ReminderKey) -> Result<Option<Reminder>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM sports_reminders WHERE id=?1"),
                [&key.0],
                reminder,
            )
            .optional()?)
    }

    /// Looks up a preference only while its persisted kickoff still matches the alarm.
    pub fn sports_reminder_at_kickoff(
        &self,
        key: &ReminderKey,
        kickoff: i64,
    ) -> Result<Option<Reminder>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM sports_reminders WHERE id=?1 AND kickoff=?2"),
                params![&key.0, kickoff],
                reminder,
            )
            .optional()?)
    }

    /// Creates a fixture reminder or updates the same preference without changing its ID.
    pub fn upsert_sports_reminder(
        &mut self,
        key: &ReminderKey,
        event: &EventKey,
        lead_seconds: u32,
        game: Interval,
        now: i64,
    ) -> Result<Reminder> {
        if key.0.len() != 32
            || !key.0.bytes().all(|byte| byte.is_ascii_hexdigit())
            || event.0.is_empty()
            || event.0.len() > 160
            || event.0.chars().any(char::is_control)
            || lead_seconds > MAX_LEAD_SECONDS
            || game.end() <= now
        {
            return Err(StoreError::InvalidData(
                "invalid sports reminder preference".into(),
            ));
        }
        let tx = self.conn.transaction()?;
        let existing: Option<Reminder> = tx
            .query_row(
                &format!("SELECT {COLUMNS} FROM sports_reminders WHERE event_key=?1"),
                [&event.0],
                reminder,
            )
            .optional()?;
        if let Some(mut existing) = existing {
            let before = active_count(&tx, now)?;
            if existing.lead_seconds != lead_seconds {
                existing.revision = existing.revision.checked_add(1).ok_or_else(|| {
                    StoreError::InvalidData("sports reminder revision exhausted".into())
                })?;
                existing.lead_seconds = lead_seconds;
            }
            tx.execute(
                "UPDATE sports_reminders SET lead_seconds=?2,revision=?3,kickoff=?4,ends_at=?5
                 WHERE id=?1",
                params![
                    existing.key.0,
                    existing.lead_seconds,
                    store_revision(existing.revision)?,
                    game.start(),
                    game.end()
                ],
            )?;
            sweep(&tx, now)?;
            if active_count(&tx, now)? > MAX_REMINDERS.max(before) {
                return Err(StoreError::SportsReminderLimit);
            }
            tx.commit()?;
            return Ok(existing);
        }
        sweep(&tx, now)?;
        if active_count(&tx, now)? >= MAX_REMINDERS {
            tx.commit()?;
            return Err(StoreError::SportsReminderLimit);
        }
        tx.execute(
            "INSERT INTO sports_reminders (id,event_key,lead_seconds,revision,kickoff,ends_at)
             VALUES (?1,?2,?3,1,?4,?5)",
            params![key.0, event.0, lead_seconds, game.start(), game.end()],
        )?;
        tx.commit()?;
        Ok(Reminder {
            key: key.clone(),
            event: event.clone(),
            lead_seconds,
            revision: 1,
        })
    }

    /// Refreshes known game times before retiring reminders outside the tap window.
    pub fn reconcile_sports_reminders(
        &mut self,
        now: i64,
        game_for: impl Fn(&EventKey) -> Option<Interval>,
    ) -> Result<Vec<Reminder>> {
        let saved = self.sports_reminders()?;
        let tx = self.conn.transaction()?;
        for record in saved {
            if let Some(game) = game_for(&record.event) {
                tx.execute(
                    "UPDATE sports_reminders SET kickoff=?2, ends_at=?3 WHERE id=?1",
                    params![record.key.0, game.start(), game.end()],
                )?;
            }
        }
        sweep(&tx, now)?;
        tx.commit()?;
        self.sports_reminders()
    }

    /// Removes a reminder and makes any queued notification tap obsolete.
    pub fn cancel_sports_reminder(&mut self, key: &ReminderKey) -> Result<()> {
        self.conn
            .execute("DELETE FROM sports_reminders WHERE id=?1", [&key.0])?;
        Ok(())
    }

    /// Claims one current kickoff and preference revision exactly once.
    pub fn claim_sports_alarm(&mut self, alarm: &Alarm) -> Result<bool> {
        let revision = store_revision(alarm.revision)?;
        let tx = self.conn.transaction()?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO sports_reminder_deliveries (reminder_id,revision,kickoff)
             SELECT id,revision,?4 FROM sports_reminders
              WHERE id=?1 AND event_key=?2 AND revision=?3 AND kickoff=?4",
            params![alarm.key.0, alarm.event.0, revision, alarm.kickoff],
        )? == 1;
        if inserted {
            tx.execute(
                "DELETE FROM sports_reminder_deliveries WHERE reminder_id=?1
                  AND (revision,kickoff) IN (
                    SELECT revision,kickoff FROM sports_reminder_deliveries
                     WHERE reminder_id=?1 ORDER BY revision DESC,kickoff DESC LIMIT -1 OFFSET 16
                  )",
                [&alarm.key.0],
            )?;
        }
        tx.commit()?;
        Ok(inserted)
    }
}

fn active_count(tx: &Transaction<'_>, now: i64) -> Result<u32> {
    Ok(tx.query_row(
        &format!("SELECT count(*) FROM sports_reminders r WHERE r.ends_at>?1 AND NOT {DELIVERED}"),
        [now],
        |row| row.get(0),
    )?)
}

fn sweep(tx: &Transaction<'_>, now: i64) -> Result<()> {
    tx.execute(
        &format!(
            "DELETE FROM sports_reminders AS r
                  WHERE r.ends_at<=?1 OR (r.kickoff<=?1 AND {DELIVERED})"
        ),
        [now.saturating_sub(TAP_GRACE_SECONDS)],
    )?;
    Ok(())
}

fn store_revision(value: u64) -> Result<i64> {
    i64::try_from(value)
        .map_err(|_| StoreError::InvalidData("sports reminder revision exhausted".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::sports::reminders::Delivery;

    fn add(store: &mut Store, key: u32, game: Interval, now: i64) -> Result<Reminder> {
        store.upsert_sports_reminder(
            &ReminderKey(format!("{key:032x}")),
            &EventKey(format!("generated-game-{key}")),
            300,
            game,
            now,
        )
    }

    fn deliver(store: &mut Store, reminder: &Reminder, game: Interval) -> bool {
        store
            .claim_sports_alarm(&Alarm {
                key: reminder.key.clone(),
                event: reminder.event.clone(),
                revision: reminder.revision,
                kickoff: game.start(),
                due_at: game.start() - 300,
                delivery: Delivery::Foreground,
            })
            .unwrap()
    }

    #[test]
    fn a_pile_up_of_delivered_reminders_does_not_consume_active_slots() {
        let mut store = Store::open_in_memory().unwrap();
        let game = Interval::new(1_000, 2_000).unwrap();
        for key in 0..MAX_REMINDERS {
            let reminder = add(&mut store, key, game, 900).unwrap();
            assert!(deliver(&mut store, &reminder, game));
            assert!(!deliver(&mut store, &reminder, game));
            assert_eq!(
                store.sports_reminder(&reminder.key).unwrap(),
                Some(reminder)
            );
        }
        for key in MAX_REMINDERS..MAX_REMINDERS * 2 {
            add(&mut store, key, game, 900).unwrap();
        }
        assert!(matches!(
            add(&mut store, MAX_REMINDERS * 2, game, 900),
            Err(StoreError::SportsReminderLimit)
        ));
        let revised_game = Interval::new(3_000, 4_000).unwrap();
        assert!(matches!(
            add(&mut store, 0, revised_game, 900),
            Err(StoreError::SportsReminderLimit)
        ));
        assert_eq!(
            store.sports_reminders().unwrap().len(),
            (MAX_REMINDERS * 2) as usize
        );

        let swept = store
            .reconcile_sports_reminders(game.start() + TAP_GRACE_SECONDS, |_| None)
            .unwrap();
        assert_eq!(swept.len(), MAX_REMINDERS as usize);
        assert_eq!(
            swept[0].event,
            EventKey(format!("generated-game-{MAX_REMINDERS}"))
        );
        assert!(
            store
                .reconcile_sports_reminders(game.end() + TAP_GRACE_SECONDS, |_| None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn an_ended_game_opens_a_slot_and_a_verified_reschedule_keeps_its_reminder() {
        let mut store = Store::open_in_memory().unwrap();
        let game = Interval::new(1_000, 2_000).unwrap();
        for key in 0..MAX_REMINDERS {
            add(&mut store, key, game, 900).unwrap();
        }
        let rescheduled = Interval::new(3_000, 4_000).unwrap();
        let saved = add(&mut store, 0, game, 900).unwrap();
        store
            .reconcile_sports_reminders(2_000, |event| {
                (event == &saved.event).then_some(rescheduled)
            })
            .unwrap();
        assert!(add(&mut store, MAX_REMINDERS, rescheduled, 2_000).is_ok());
        assert!(!deliver(&mut store, &saved, game));
        assert!(deliver(&mut store, &saved, rescheduled));
    }
}
