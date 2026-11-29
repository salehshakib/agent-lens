CREATE TABLE source_positions (
    source_id TEXT PRIMARY KEY,
    generation TEXT NOT NULL,
    cursor INTEGER NOT NULL CHECK (cursor >= 0)
) STRICT;

CREATE TABLE catalog (
    source_id TEXT NOT NULL REFERENCES source_positions(source_id) ON DELETE CASCADE,
    session_id TEXT NOT NULL,
    PRIMARY KEY (source_id, session_id)
) STRICT;

CREATE TABLE ledger (
    source_id TEXT NOT NULL REFERENCES source_positions(source_id) ON DELETE CASCADE,
    session_id TEXT NOT NULL,
    event_count INTEGER NOT NULL CHECK (event_count >= 0),
    PRIMARY KEY (source_id, session_id)
) STRICT;
