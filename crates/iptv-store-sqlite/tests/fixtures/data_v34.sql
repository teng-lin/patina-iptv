-- Some fixture harnesses have already backfilled these rows by migrating.
INSERT OR IGNORE INTO catalog_group_order (source_id, group_id, position)
SELECT source_id, id, ROW_NUMBER() OVER (PARTITION BY source_id ORDER BY position, id)
FROM groups;
