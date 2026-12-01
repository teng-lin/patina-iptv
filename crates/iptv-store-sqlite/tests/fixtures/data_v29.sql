-- Synthetic data in the schema v29 shape: one favorites order across
-- playlists, ranked after the favorites of earlier versions.
INSERT INTO favorites (source_id, channel_id, position, added_at) VALUES
    (2, 'generated-m3u-favorite', 3, 1700000600);
