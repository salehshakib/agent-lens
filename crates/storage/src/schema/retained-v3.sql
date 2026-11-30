CREATE TABLE usage_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    quota_notifications_enabled INTEGER NOT NULL DEFAULT 0 CHECK (quota_notifications_enabled IN (0, 1)),
    quota_warning_percent INTEGER NOT NULL DEFAULT 80 CHECK (quota_warning_percent BETWEEN 1 AND 99),
    quota_critical_percent INTEGER NOT NULL DEFAULT 95 CHECK (
        quota_critical_percent BETWEEN 2 AND 100
        AND quota_warning_percent < quota_critical_percent
    )
) STRICT;
INSERT INTO usage_settings VALUES (1, 0, 80, 95);

CREATE TABLE claude_relay_profiles (
    profile_id TEXT PRIMARY KEY,
    consent TEXT NOT NULL CHECK (consent IN ('unset', 'declined', 'enabled')),
    prior_status_line_json TEXT,
    managed_command TEXT,
    updated_at INTEGER NOT NULL CHECK (updated_at >= 0)
) STRICT;

CREATE TABLE quota_alert_watermarks (
    alert_scope_key TEXT PRIMARY KEY,
    resets_at INTEGER NOT NULL,
    highest_threshold INTEGER NOT NULL CHECK (highest_threshold >= 0)
) STRICT;
