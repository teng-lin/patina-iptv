-- Reminder preferences refer to a fixture identity, never a stream or channel.
CREATE TABLE sports_reminders (
    id TEXT PRIMARY KEY NOT NULL,
    event_key TEXT NOT NULL UNIQUE,
    lead_seconds INTEGER NOT NULL CHECK (lead_seconds BETWEEN 0 AND 86400),
    revision INTEGER NOT NULL CHECK (revision > 0),
    kickoff INTEGER NOT NULL,
    ends_at INTEGER NOT NULL CHECK (ends_at > kickoff)
) WITHOUT ROWID;

-- The same fixture can be postponed more than once. Keep a small receipt
-- history so returning to a previously announced kickoff cannot repeat it.
CREATE TABLE sports_reminder_deliveries (
    reminder_id TEXT NOT NULL REFERENCES sports_reminders (id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    kickoff INTEGER NOT NULL,
    PRIMARY KEY (reminder_id, revision, kickoff)
) WITHOUT ROWID;
