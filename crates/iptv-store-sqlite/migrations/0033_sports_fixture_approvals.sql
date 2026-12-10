-- A reviewed fixture-to-airing association. Restore can retain the review,
-- but it only becomes active with a fresh exact airing and fixture record.
CREATE TABLE sports_fixture_approvals (
    provider TEXT NOT NULL,
    sport TEXT NOT NULL,
    league TEXT NOT NULL,
    fixture_id TEXT NOT NULL,
    source_id INTEGER NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    source_incarnation TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    event_key TEXT NOT NULL,
    airing_revision TEXT NOT NULL,
    fixture_team_a TEXT NOT NULL,
    fixture_team_b TEXT NOT NULL,
    review_revision TEXT NOT NULL,
    approved_at INTEGER NOT NULL,
    PRIMARY KEY (provider, sport, league, fixture_id, source_id, source_incarnation, channel_id, event_key)
) WITHOUT ROWID;
