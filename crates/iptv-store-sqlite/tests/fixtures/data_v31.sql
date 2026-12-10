-- Synthetic canonical Sports identities and an evidence-scoped correction.
INSERT INTO sports_follows (kind, follow_key) VALUES ('league', 'nba'), ('team', 'nba:northport');
INSERT INTO sports_dismissals (source_id, source_incarnation, event_key, channel_id, airing_revision)
    VALUES (1, 'generated-incarnation', 'generated-game', 'xt:live:101', 'generated-airing');
