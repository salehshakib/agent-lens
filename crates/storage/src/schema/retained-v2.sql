CREATE TABLE profiles (
    id TEXT PRIMARY KEY,
    provider_id TEXT NOT NULL,
    root_id TEXT NOT NULL REFERENCES approved_roots(id)
) STRICT;

CREATE TABLE navigation_anchors (
    view_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    row_key TEXT NOT NULL
) STRICT;
