-- Keep a fallback order for groups across refreshes, independent of provider
-- positions and the viewer's explicit positions in group_overlays.
CREATE TABLE catalog_group_order (
    source_id INTEGER NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    group_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (source_id, group_id),
    UNIQUE (source_id, position)
) WITHOUT ROWID;

CREATE INDEX groups_by_source_position ON groups (source_id, position, id);

INSERT INTO catalog_group_order (source_id, group_id, position)
SELECT source_id, id, ROW_NUMBER() OVER (PARTITION BY source_id ORDER BY position, id)
FROM groups;
