-- Widen the provider kind constraint while preserving ids, credentials and
-- the source lifecycle triggers. The migration driver suspends FK actions
-- for this transaction and checks all references before committing.
CREATE TABLE sources_emby (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('m3u', 'xtream', 'stalker', 'emby')),
    name TEXT NOT NULL,
    config TEXT NOT NULL,
    position INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    uid TEXT
);

INSERT INTO sources_emby (id, kind, name, config, position, created_at, updated_at, uid)
SELECT id, kind, name, config, position, created_at, updated_at, uid FROM sources;

DROP TABLE sources;
ALTER TABLE sources_emby RENAME TO sources;

CREATE UNIQUE INDEX sources_by_uid ON sources (uid);

CREATE TRIGGER source_uid_created AFTER INSERT ON sources WHEN NEW.uid IS NULL BEGIN
    UPDATE sources SET uid = lower(hex(randomblob(16))) WHERE id = NEW.id;
END;

CREATE TRIGGER guide_source_created AFTER INSERT ON sources BEGIN
    INSERT INTO guide_revisions (source_id, incarnation)
    VALUES (NEW.id, lower(hex(randomblob(16))));
END;
