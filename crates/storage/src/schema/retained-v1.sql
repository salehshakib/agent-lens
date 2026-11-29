CREATE TABLE settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    private_display INTEGER NOT NULL CHECK (private_display IN (0, 1))
) STRICT;
INSERT INTO settings VALUES (1, 0);

CREATE TABLE approved_roots (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL
) STRICT;
