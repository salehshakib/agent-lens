use std::collections::{BTreeMap, BTreeSet};

use agent_lens_storage::QuotaAlertWatermark;

use crate::observation::{Provider, RateLimitSnapshot};

pub const DEFAULT_STALE_SECONDS: i64 = 15 * 60;
pub const FIVE_HOUR_MINUTES: u64 = 300;
pub const WEEKLY_MINUTES: u64 = 10_080;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum QuotaWindowKind {
    FiveHour,
    Weekly,
    Other(u64),
}

impl QuotaWindowKind {
    pub fn from_minutes(minutes: u64) -> Self {
        match minutes {
            FIVE_HOUR_MINUTES => Self::FiveHour,
            WEEKLY_MINUTES => Self::Weekly,
            other => Self::Other(other),
        }
    }

    pub fn minutes(self) -> u64 {
        match self {
            Self::FiveHour => FIVE_HOUR_MINUTES,
            Self::Weekly => WEEKLY_MINUTES,
            Self::Other(m) => m,
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::FiveHour => "5h".to_owned(),
            Self::Weekly => "7d".to_owned(),
            Self::Other(m) if m.is_multiple_of(1440) => format!("{}d", m / 1440),
            Self::Other(m) if m.is_multiple_of(60) => format!("{}h", m / 60),
            Self::Other(m) => format!("{m}m"),
        }
    }

    pub fn title(self) -> String {
        match self {
            Self::FiveHour => "5-hour limit".to_owned(),
            Self::Weekly => "Weekly limit".to_owned(),
            Self::Other(m) => format!("{}-minute limit", m),
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct QuotaScope {
    pub provider: Provider,
    pub profile_id: String,
    pub account_generation: String,
    pub bucket: String,
    pub window: QuotaWindowKind,
}

impl QuotaScope {
    pub fn alert_scope_key(&self) -> String {
        format!(
            "{:?}:{}:{}:{}:{}",
            self.provider,
            self.profile_id,
            self.account_generation,
            self.bucket,
            self.window.minutes()
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuotaProvenance {
    CodexRollout,
    ClaudeRefreshStructured,
    ClaudeRefreshText,
    ClaudeRelay,
}

impl QuotaProvenance {
    pub fn label(self) -> &'static str {
        match self {
            Self::CodexRollout => "Codex local rollout",
            Self::ClaudeRefreshStructured => "Claude /usage structured probe",
            Self::ClaudeRefreshText => "Claude /usage text fallback",
            Self::ClaudeRelay => "Claude status-line relay",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuotaSample {
    pub scope: QuotaScope,
    pub used_percent: f64,
    pub resets_at: i64,
    pub observed_at: i64,
    pub provenance: QuotaProvenance,
    pub scope_verified: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuotaWindowStatus {
    Available {
        sample: QuotaSample,
        age_seconds: u64,
        stale: bool,
        expired: bool,
    },
    Unavailable {
        reason: &'static str,
        last_observed_at: Option<i64>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlertLevel {
    Warning,
    Critical,
}

impl AlertLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Warning => "Warning",
            Self::Critical => "Critical",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuotaAlert {
    pub id: String,
    pub scope: QuotaScope,
    pub level: AlertLevel,
    pub threshold_percent: u8,
    pub used_percent: f64,
    pub resets_at: i64,
    pub observed_at: i64,
    pub provenance: QuotaProvenance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertSettings {
    pub opt_in: bool,
    pub warning_percent: u8,
    pub critical_percent: u8,
}

impl Default for AlertSettings {
    fn default() -> Self {
        Self {
            opt_in: false,
            warning_percent: 80,
            critical_percent: 95,
        }
    }
}

impl AlertSettings {
    pub fn validated(opt_in: bool, warning_percent: u8, critical_percent: u8) -> Option<Self> {
        if (1..=99).contains(&warning_percent)
            && (2..=100).contains(&critical_percent)
            && warning_percent < critical_percent
        {
            Some(Self {
                opt_in,
                warning_percent,
                critical_percent,
            })
        } else {
            None
        }
    }
}

/// Manages independent quota samples per (provider, profile, account generation, bucket, window)
/// and emits deduplicated opt-in quota alerts.
#[derive(Debug, Default)]
pub struct QuotaTracker {
    samples: BTreeMap<QuotaScope, QuotaSample>,
    active_generations: BTreeMap<(Provider, String), String>,
    active_profiles: BTreeSet<(Provider, String)>,
    settings: AlertSettings,
    watermarks: BTreeMap<String, (i64, u8)>,
    emitted_keys: BTreeSet<String>,
    alerts: Vec<QuotaAlert>,
}

impl QuotaTracker {
    pub fn new(settings: AlertSettings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    pub fn set_settings(&mut self, settings: AlertSettings) {
        self.settings = settings;
    }

    pub fn settings(&self) -> &AlertSettings {
        &self.settings
    }

    pub fn set_active_profile(
        &mut self,
        provider: Provider,
        profile_id: impl Into<String>,
        generation: impl Into<String>,
    ) {
        let profile_id = profile_id.into();
        let generation = generation.into();
        let key = (provider, profile_id.clone());
        self.active_profiles.insert(key.clone());
        let previous = self.active_generations.insert(key, generation.clone());
        if let Some(prev_gen) = previous
            && prev_gen != generation
        {
            // Account generation changed: invalidate prior generation samples for this profile.
            self.samples.retain(|scope, _| {
                !(scope.provider == provider
                    && scope.profile_id == profile_id
                    && scope.account_generation == prev_gen)
            });
        }
    }

    pub fn invalidate_profile(&mut self, provider: Provider, profile_id: &str) {
        self.active_profiles
            .remove(&(provider, profile_id.to_owned()));
        self.active_generations
            .remove(&(provider, profile_id.to_owned()));
        self.samples
            .retain(|scope, _| !(scope.provider == provider && scope.profile_id == profile_id));
    }

    pub fn load_watermarks(&mut self, watermarks: &[QuotaAlertWatermark]) {
        for wm in watermarks {
            self.watermarks.insert(
                wm.alert_scope_key.clone(),
                (wm.resets_at, wm.highest_threshold),
            );
        }
    }

    pub fn watermarks(&self) -> Vec<QuotaAlertWatermark> {
        self.watermarks
            .iter()
            .map(|(k, &(resets_at, highest_threshold))| QuotaAlertWatermark {
                alert_scope_key: k.clone(),
                resets_at,
                highest_threshold,
            })
            .collect()
    }

    pub fn alerts(&self) -> &[QuotaAlert] {
        &self.alerts
    }

    pub fn dismiss_alert(&mut self, id: &str) {
        self.alerts.retain(|alert| alert.id != id);
    }

    /// Record a new quota sample. Keeps the newest valid observation per scope and
    /// never lets a stale/older sample displace a newer valid observation.
    pub fn record_sample(
        &mut self,
        sample: QuotaSample,
        now_unix: i64,
        is_live: bool,
    ) -> Option<QuotaAlert> {
        if !sample.used_percent.is_finite()
            || !(0.0..=100.0).contains(&sample.used_percent)
            || sample.resets_at <= 0
            || sample.observed_at <= 0
        {
            return None;
        }
        if let Some(active_gen) = self
            .active_generations
            .get(&(sample.scope.provider, sample.scope.profile_id.clone()))
            && active_gen != &sample.scope.account_generation
        {
            return None;
        }
        if let Some(existing) = self.samples.get(&sample.scope)
            && existing.observed_at > sample.observed_at
        {
            return None;
        }
        self.samples.insert(sample.scope.clone(), sample.clone());
        if is_live {
            self.evaluate_alert(&sample, now_unix)
        } else {
            None
        }
    }

    /// Decode a Codex `rate_limits` observation and record each window independently.
    #[allow(clippy::too_many_arguments)]
    pub fn record_codex_snapshot(
        &mut self,
        profile_id: &str,
        account_generation: &str,
        observed_at: i64,
        now_unix: i64,
        snapshot: &RateLimitSnapshot,
        null_bucket_verified: bool,
        is_live: bool,
    ) -> Vec<QuotaAlert> {
        let (bucket, scope_verified) = match snapshot.limit_id.as_deref() {
            Some(id) if !id.is_empty() => (id.to_owned(), true),
            _ if null_bucket_verified => ("codex-default".to_owned(), true),
            _ => ("unverified".to_owned(), false),
        };
        let mut emitted = Vec::new();
        for window in [&snapshot.primary, &snapshot.secondary]
            .into_iter()
            .flatten()
        {
            let sample = QuotaSample {
                scope: QuotaScope {
                    provider: Provider::Codex,
                    profile_id: profile_id.to_owned(),
                    account_generation: account_generation.to_owned(),
                    bucket: bucket.clone(),
                    window: QuotaWindowKind::from_minutes(window.window_minutes),
                },
                used_percent: window.used_percent,
                resets_at: window.resets_at,
                observed_at,
                provenance: QuotaProvenance::CodexRollout,
                scope_verified,
            };
            if let Some(alert) = self.record_sample(sample, now_unix, is_live) {
                emitted.push(alert);
            }
        }
        emitted
    }

    pub fn window_status(
        &self,
        provider: Provider,
        profile_id: &str,
        bucket: Option<&str>,
        window: QuotaWindowKind,
        now_unix: i64,
    ) -> QuotaWindowStatus {
        let expected_gen = self
            .active_generations
            .get(&(provider, profile_id.to_owned()));
        let mut matching: Vec<&QuotaSample> = self
            .samples
            .values()
            .filter(|sample| {
                sample.scope.provider == provider
                    && sample.scope.profile_id == profile_id
                    && sample.scope.window == window
                    && bucket.is_none_or(|b| sample.scope.bucket == b)
                    && expected_gen
                        .is_none_or(|generation| &sample.scope.account_generation == generation)
            })
            .collect();
        // Prefer verified explicit bucket, then newest observation.
        matching.sort_by(|a, b| {
            b.scope_verified
                .cmp(&a.scope_verified)
                .then_with(|| b.observed_at.cmp(&a.observed_at))
        });
        let Some(sample) = matching.into_iter().next() else {
            return QuotaWindowStatus::Unavailable {
                reason: "No eligible quota observation recorded for this window.",
                last_observed_at: None,
            };
        };
        if !sample.scope_verified {
            return QuotaWindowStatus::Unavailable {
                reason: "Quota account scope is unverified (ambiguous null bucket).",
                last_observed_at: Some(sample.observed_at),
            };
        }
        let expired = now_unix >= sample.resets_at;
        let age_seconds = u64::try_from((now_unix - sample.observed_at).max(0)).unwrap_or(0);
        let stale = age_seconds > DEFAULT_STALE_SECONDS as u64;
        if expired {
            return QuotaWindowStatus::Unavailable {
                reason: "The prior limit window reset; waiting for a fresh observation.",
                last_observed_at: Some(sample.observed_at),
            };
        }
        QuotaWindowStatus::Available {
            sample: sample.clone(),
            age_seconds,
            stale,
            expired,
        }
    }

    pub fn all_samples(&self) -> impl Iterator<Item = &QuotaSample> {
        self.samples.values()
    }

    fn evaluate_alert(&mut self, sample: &QuotaSample, now_unix: i64) -> Option<QuotaAlert> {
        if !self.settings.opt_in || !sample.scope_verified {
            return None;
        }
        if !self
            .active_profiles
            .contains(&(sample.scope.provider, sample.scope.profile_id.clone()))
        {
            return None;
        }
        // Suppress historical, stale, or already-expired observations.
        if now_unix >= sample.resets_at
            || now_unix.saturating_sub(sample.observed_at) > DEFAULT_STALE_SECONDS
        {
            return None;
        }

        let (level, threshold) = if sample.used_percent >= f64::from(self.settings.critical_percent)
        {
            (AlertLevel::Critical, self.settings.critical_percent)
        } else if sample.used_percent >= f64::from(self.settings.warning_percent) {
            (AlertLevel::Warning, self.settings.warning_percent)
        } else {
            return None;
        };

        let scope_key = sample.scope.alert_scope_key();
        let prev_threshold = match self.watermarks.get(&scope_key) {
            Some(&(prev_reset, prev_thresh)) if prev_reset == sample.resets_at => prev_thresh,
            _ => 0,
        };
        if threshold <= prev_threshold {
            return None;
        }
        let dedup_key = format!("{scope_key}:{}:{threshold}", sample.resets_at);
        if !self.emitted_keys.insert(dedup_key.clone()) {
            return None;
        }
        self.watermarks
            .insert(scope_key, (sample.resets_at, threshold));
        let alert = QuotaAlert {
            id: dedup_key,
            scope: sample.scope.clone(),
            level,
            threshold_percent: threshold,
            used_percent: sample.used_percent,
            resets_at: sample.resets_at,
            observed_at: sample.observed_at,
            provenance: sample.provenance,
        };
        self.alerts.push(alert.clone());
        Some(alert)
    }
}

pub fn format_relative_reset(resets_at: i64, now_unix: i64) -> String {
    let diff = resets_at - now_unix;
    if diff <= 0 {
        return "reset elapsed".to_owned();
    }
    let minutes = diff / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    if days > 0 {
        format!("in {days}d {}h", hours % 24)
    } else if hours > 0 {
        format!("in {hours}h {}m", minutes % 60)
    } else {
        format!("in {}m", minutes.max(1))
    }
}

pub fn format_age(age_seconds: u64) -> String {
    if age_seconds < 60 {
        format!("{age_seconds}s ago")
    } else if age_seconds < 3600 {
        format!("{}m ago", age_seconds / 60)
    } else {
        format!("{}h ago", age_seconds / 3600)
    }
}
