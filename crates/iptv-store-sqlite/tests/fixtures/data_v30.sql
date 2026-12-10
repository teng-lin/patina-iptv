-- A generated Emby source with a stored access token.
INSERT INTO sources (id, kind, name, config, position, created_at, updated_at) VALUES
    (3, 'emby', 'Generated Cinema',
        '{"server_url":"http://127.0.0.1:8096/emby/","user_id":"generated-user-id","server_id":"generated-server","device_id":"generated-device"}',
        2, 1700000700, 1700000700);

INSERT INTO source_credentials (source_id, name, value) VALUES
    (3, 'username', 'generated-viewer'),
    (3, 'token', 'synthetic-secret-emby-token');
