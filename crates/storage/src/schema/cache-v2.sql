CREATE TABLE usage_daily_aggregates (
    source_id TEXT NOT NULL REFERENCES source_positions(source_id) ON DELETE CASCADE,
    day_key TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    profile_id TEXT NOT NULL,
    project_key TEXT NOT NULL,
    session_id TEXT NOT NULL,
    lane_id TEXT NOT NULL,
    model TEXT NOT NULL,
    effort TEXT NOT NULL,
    fresh_input INTEGER NOT NULL CHECK (fresh_input >= 0),
    cache_read INTEGER NOT NULL CHECK (cache_read >= 0),
    cache_write INTEGER NOT NULL CHECK (cache_write >= 0),
    output INTEGER NOT NULL CHECK (output >= 0),
    reasoning INTEGER NOT NULL CHECK (reasoning >= 0),
    total INTEGER NOT NULL CHECK (total >= 0),
    partial INTEGER NOT NULL CHECK (partial IN (0, 1)),
    PRIMARY KEY (source_id, day_key, provider_id, profile_id, project_key, session_id, lane_id, model, effort)
) STRICT;

CREATE TABLE usage_quota_snapshots (
    scope_key TEXT PRIMARY KEY,
    provider_id TEXT NOT NULL,
    profile_id TEXT NOT NULL,
    account_generation TEXT NOT NULL,
    bucket TEXT NOT NULL,
    window_minutes INTEGER NOT NULL CHECK (window_minutes > 0),
    used_percent REAL NOT NULL CHECK (used_percent >= 0.0 AND used_percent <= 100.0),
    resets_at INTEGER NOT NULL,
    observed_at INTEGER NOT NULL,
    provenance TEXT NOT NULL
) STRICT;
