CREATE TABLE profile_metadata (
    profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    is_default_home INTEGER NOT NULL DEFAULT 0 CHECK (is_default_home IN (0, 1)),
    last_checked_at INTEGER,
    account_state TEXT NOT NULL DEFAULT 'unknown' CHECK (account_state IN ('signed_in', 'signed_out', 'external_configuration', 'unknown')),
    unknown_reason TEXT
) STRICT;

CREATE TABLE active_profiles (
    provider_id TEXT PRIMARY KEY,
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE signal_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    loop_threshold INTEGER NOT NULL DEFAULT 3 CHECK (loop_threshold >= 2),
    ignore_globs_json TEXT NOT NULL,
    check_patterns_json TEXT,
    project_check_patterns_json TEXT NOT NULL DEFAULT '{}',
    context_high_percent INTEGER NOT NULL DEFAULT 70 CHECK (context_high_percent BETWEEN 1 AND 99),
    context_critical_percent INTEGER NOT NULL DEFAULT 90 CHECK (
        context_critical_percent BETWEEN 2 AND 100
        AND context_high_percent < context_critical_percent
    ),
    context_alerts_enabled INTEGER NOT NULL DEFAULT 0 CHECK (context_alerts_enabled IN (0, 1))
) STRICT;
INSERT INTO signal_settings VALUES (
    1,
    3,
    '["**/*.md","**/*.mdx","**/*.txt"]',
    NULL,
    '{}',
    70,
    90,
    0
);

CREATE TABLE context_alert_watermarks (
    alert_scope_key TEXT PRIMARY KEY,
    compaction_epoch INTEGER NOT NULL CHECK (compaction_epoch >= 0),
    highest_level TEXT NOT NULL CHECK (highest_level IN ('high', 'critical'))
) STRICT;
