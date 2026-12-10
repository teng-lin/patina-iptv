-- The owner-local canonical keys used for Sports follows.
CREATE TABLE sports_follows (
    kind TEXT NOT NULL CHECK (kind IN ('league', 'team')),
    follow_key TEXT NOT NULL CHECK (length(follow_key) BETWEEN 1 AND 160),
    PRIMARY KEY (kind, follow_key)
) WITHOUT ROWID;

-- An explicit rejection of one airing. Source incarnation and evidence are
-- required again when applying the correction after refresh or restore.
CREATE TABLE sports_dismissals (
    source_id INTEGER NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    source_incarnation TEXT NOT NULL,
    event_key TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    airing_revision TEXT NOT NULL,
    PRIMARY KEY (source_id, source_incarnation, event_key, channel_id, airing_revision)
) WITHOUT ROWID;

-- Disposable feed progress witness. An unchanged or regressing coverage horizon
-- cannot repeatedly renew Sports playback and definite-absence evidence.
CREATE TABLE sports_guide_progress (
    source_id INTEGER NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    feed_id INTEGER NOT NULL,
    incarnation TEXT NOT NULL,
    horizon INTEGER NOT NULL,
    advanced_at INTEGER NOT NULL,
    PRIMARY KEY (source_id, feed_id)
) WITHOUT ROWID;
