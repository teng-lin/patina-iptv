//! Durable event-scoped reminder preferences and duplicate delivery receipts.
use crate::{Result, Store, StoreError};
use iptv_core::sports::{
    EventKey,
    reminders::{Alarm, Reminder, ReminderKey},
};
use rusqlite::{OptionalExtension, Row, params};

const MAX_REMINDERS: u32 = 128;
const MAX_LEAD_SECONDS: u32 = 86_400;
const COLUMNS: &str = "id,event_key,lead_seconds,revision";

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
            "SELECT {COLUMNS} FROM sports_reminders ORDER BY id LIMIT ?1"
        ))?;
        let rows = statement.query_map([MAX_REMINDERS], reminder)?;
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

    /// Creates a fixture reminder or updates the same preference without changing its ID.
    pub fn upsert_sports_reminder(
        &mut self,
        key: &ReminderKey,
        event: &EventKey,
        lead_seconds: u32,
    ) -> Result<Reminder> {
        if key.0.len() != 32
            || !key.0.bytes().all(|byte| byte.is_ascii_hexdigit())
            || event.0.is_empty()
            || event.0.len() > 160
            || event.0.chars().any(char::is_control)
            || lead_seconds > MAX_LEAD_SECONDS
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
            if existing.lead_seconds != lead_seconds {
                existing.revision = existing.revision.checked_add(1).ok_or_else(|| {
                    StoreError::InvalidData("sports reminder revision exhausted".into())
                })?;
                existing.lead_seconds = lead_seconds;
                tx.execute(
                    "UPDATE sports_reminders SET lead_seconds=?2,revision=?3 WHERE id=?1",
                    params![
                        existing.key.0,
                        existing.lead_seconds,
                        store_revision(existing.revision)?
                    ],
                )?;
            }
            tx.commit()?;
            return Ok(existing);
        }
        let count: u32 = tx.query_row("SELECT count(*) FROM sports_reminders", [], |row| {
            row.get(0)
        })?;
        if count >= MAX_REMINDERS {
            return Err(StoreError::InvalidData("too many sports reminders".into()));
        }
        tx.execute(
            "INSERT INTO sports_reminders (id,event_key,lead_seconds,revision) VALUES (?1,?2,?3,1)",
            params![key.0, event.0, lead_seconds],
        )?;
        tx.commit()?;
        Ok(Reminder {
            key: key.clone(),
            event: event.clone(),
            lead_seconds,
            revision: 1,
        })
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
              WHERE id=?1 AND event_key=?2 AND revision=?3",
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

fn store_revision(value: u64) -> Result<i64> {
    i64::try_from(value)
        .map_err(|_| StoreError::InvalidData("sports reminder revision exhausted".into()))
}
