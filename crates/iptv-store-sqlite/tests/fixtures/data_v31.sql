-- A generated reminder and its first acknowledged kickoff.
INSERT INTO sports_reminders (id, event_key, lead_seconds, revision)
    VALUES ('0123456789abcdef0123456789abcdef', 'generated-fixture', 300, 1);
INSERT INTO sports_reminder_deliveries (reminder_id, revision, kickoff)
    VALUES ('0123456789abcdef0123456789abcdef', 1, 1800000600);
