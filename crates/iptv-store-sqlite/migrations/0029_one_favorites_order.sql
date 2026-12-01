-- Schema v29: one favorites order across playlists.
--
-- `favorites.position` was an order per playlist. It becomes one rank in
-- one list, in the order the combined list showed on a cold load: by
-- playlist position and id, then each playlist's own order. Hidden
-- playlists and channels missing from the catalog keep their rows.
-- Ranks are computed once, before any row changes: a correlated subquery
-- in the UPDATE would be evaluated per row against rows already renumbered.
CREATE TEMP TABLE favorite_ranks AS
SELECT f.source_id, f.channel_id,
    ROW_NUMBER() OVER (
        ORDER BY s.position, f.source_id, f.position, f.added_at, f.channel_id
    ) - 1 AS rank
FROM favorites f LEFT JOIN sources s ON s.id = f.source_id;
UPDATE favorites SET position = (
    SELECT r.rank FROM favorite_ranks r
    WHERE r.source_id = favorites.source_id AND r.channel_id = favorites.channel_id
);
DROP TABLE favorite_ranks;
CREATE INDEX favorites_by_rank ON favorites (position);

-- A playlist's identity for the lifetime of its row: playlist ids are
-- reused after a delete, and the source incarnation changes with its
-- address or credentials. Set once, never edited.
ALTER TABLE sources ADD COLUMN uid TEXT;
UPDATE sources SET uid = lower(hex(randomblob(16)));
CREATE UNIQUE INDEX sources_by_uid ON sources (uid);
CREATE TRIGGER source_uid_created AFTER INSERT ON sources WHEN NEW.uid IS NULL BEGIN
    UPDATE sources SET uid = lower(hex(randomblob(16))) WHERE id = NEW.id;
END;
