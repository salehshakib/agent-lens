use std::collections::{BTreeMap, BTreeSet};

use crate::observation::session::{LaneId, ProjectId, Snapshot};
use crate::observation::{
    Change, Envelope, Kind, Page, Provider, RateLimitSnapshot, RootKind, SessionKey, SourceClass,
    SourceKey, Usage, timestamp_order_key,
};

const UNIX_EPOCH_SECONDS: i64 = 62_135_596_800;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum DayKey {
    Date { year: i32, month: u8, day: u8 },
    Unknown,
}

impl DayKey {
    pub fn as_str(&self) -> String {
        match self {
            Self::Date { year, month, day } => format!("{year:04}-{month:02}-{day:02}"),
            Self::Unknown => "unknown".to_owned(),
        }
    }

    pub fn from_unix_seconds(unix_seconds: i64, local_offset_seconds: i64) -> Self {
        let local = unix_seconds.saturating_add(local_offset_seconds);
        let days = local.div_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        if (1970..=9999).contains(&year) {
            Self::Date { year, month, day }
        } else {
            Self::Unknown
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TokenCounts {
    pub fresh_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
    pub output: u64,
    pub reasoning: u64,
    pub total: u64,
    pub partial: bool,
    pub skipped_unknown: u64,
}

impl TokenCounts {
    pub fn add_assign(&mut self, other: &Self) {
        self.fresh_input = self.fresh_input.saturating_add(other.fresh_input);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.cache_write_5m = self.cache_write_5m.saturating_add(other.cache_write_5m);
        self.cache_write_1h = self.cache_write_1h.saturating_add(other.cache_write_1h);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
        self.total = self.total.saturating_add(other.total);
        self.partial |= other.partial;
        self.skipped_unknown = self.skipped_unknown.saturating_add(other.skipped_unknown);
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum MetadataProvenance {
    Recorded,
    TurnContext,
    ChildMetadata,
    SessionDefault,
    Missing,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelEffortProvenance {
    pub model: Option<String>,
    pub model_provenance: MetadataProvenance,
    pub effort: Option<String>,
    pub effort_provenance: MetadataProvenance,
}

impl Default for ModelEffortProvenance {
    fn default() -> Self {
        Self {
            model: None,
            model_provenance: MetadataProvenance::Missing,
            effort: None,
            effort_provenance: MetadataProvenance::Missing,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextProvenance {
    ClaudeRelay,
    ClaudeRecordedRequest,
    CodexLastRequest,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextFill {
    pub lane: LaneId,
    pub input_tokens: Option<u64>,
    pub capacity: Option<u64>,
    pub used_percent: Option<f64>,
    pub approximate: bool,
    pub provenance: ContextProvenance,
    pub observed_at: Option<i64>,
    pub unavailable_reason: Option<&'static str>,
}

impl ContextFill {
    pub fn level(&self, high_percent: u8, critical_percent: u8) -> Option<ContextLevel> {
        let percent = self.used_percent?;
        if percent >= f64::from(critical_percent) {
            Some(ContextLevel::Critical)
        } else if percent >= f64::from(high_percent) {
            Some(ContextLevel::High)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextLevel {
    High,
    Critical,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SessionTokenBreakdown {
    pub main_only: TokenCounts,
    pub children: TokenCounts,
    pub combined: TokenCounts,
    pub latest_turn_snapshot: Option<u64>,
    pub latest_thread_snapshot: Option<u64>,
    pub latest_reported_snapshot: Option<u64>,
    pub provenance: ModelEffortProvenance,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LedgerEntry {
    pub source: SourceKey,
    pub generation: u64,
    pub session: SessionKey,
    pub lane: LaneId,
    pub is_child: bool,
    pub project: String,
    pub day: DayKey,
    pub timestamp_unix: Option<i64>,
    pub model: String,
    pub model_provenance: MetadataProvenance,
    pub effort: String,
    pub effort_provenance: MetadataProvenance,
    pub counts: TokenCounts,
}

#[derive(Clone, Debug)]
pub struct ObservedRateLimit {
    pub session: SessionKey,
    pub observed_at: i64,
    pub snapshot: RateLimitSnapshot,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BackfillProgress {
    pub discovered_sources: usize,
    pub scanned_sources: usize,
    pub complete: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LedgerFilter {
    pub day: Option<DayKey>,
    pub days_window: Option<BTreeSet<DayKey>>,
    pub project: Option<String>,
    pub session: Option<SessionKey>,
    pub profile: Option<RootKind>,
    pub provider: Option<Provider>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UsageQuerySummary {
    pub by_provider: BTreeMap<Provider, TokenCounts>,
    pub combined: TokenCounts,
    pub daily: BTreeMap<DayKey, BTreeMap<Provider, TokenCounts>>,
    pub by_model: BTreeMap<(Provider, String, String, MetadataProvenance), TokenCounts>,
    pub sessions: BTreeMap<SessionKey, SessionTokenBreakdown>,
    pub skipped_unknown: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ClaudeResponseData {
    source: SourceKey,
    generation: u64,
    response_id: String,
    lane: LaneId,
    is_child: bool,
    project: String,
    day: DayKey,
    timestamp_unix: Option<i64>,
    model: String,
    model_provenance: MetadataProvenance,
    effort: String,
    effort_provenance: MetadataProvenance,
    record_id: Option<String>,
    counts: TokenCounts,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct CodexResponseKey {
    session: SessionKey,
    turn_id: Option<String>,
    response_id: String,
}

pub type SessionSnapshots = BTreeMap<SessionKey, (Option<u64>, Option<u64>, Option<u64>)>;

#[derive(Clone, Debug, Default)]
struct CodexSessionAccumulator {
    exact_responses: BTreeMap<CodexResponseKey, LedgerEntry>,
    turn_snapshot: Option<u64>,
    thread_snapshot: Option<u64>,
    reported_snapshot: Option<u64>,
    last_reported_total: Option<u64>,
    exact_since_reported: u64,
    fallback_entries: Vec<LedgerEntry>,
    last_request_input: Option<u64>,
    context_window: Option<u64>,
    last_context_at: Option<i64>,
}

#[derive(Clone, Debug)]
struct SourceRecords {
    generation: u64,
    project: String,
    envelopes: Vec<Envelope>,
}

/// Deterministic, generation-safe ledger for provider token categories, context fill, and
/// rate-limit observations.
#[derive(Debug)]
pub struct UsageLedger {
    local_offset_seconds: i64,
    sources: BTreeMap<SourceKey, SourceRecords>,
    session_projects: BTreeMap<SessionKey, String>,
    entries: Vec<LedgerEntry>,
    session_snapshots: SessionSnapshots,
    session_provenance: BTreeMap<SessionKey, ModelEffortProvenance>,
    context_by_lane: BTreeMap<LaneId, ContextFill>,
    rate_limits: Vec<ObservedRateLimit>,
    skipped_unknown: u64,
    backfill: BackfillProgress,
}

impl Default for UsageLedger {
    fn default() -> Self {
        Self::new(0)
    }
}

impl UsageLedger {
    pub fn new(local_offset_seconds: i64) -> Self {
        Self {
            local_offset_seconds,
            sources: BTreeMap::new(),
            session_projects: BTreeMap::new(),
            entries: Vec::new(),
            session_snapshots: BTreeMap::new(),
            session_provenance: BTreeMap::new(),
            context_by_lane: BTreeMap::new(),
            rate_limits: Vec::new(),
            skipped_unknown: 0,
            backfill: BackfillProgress::default(),
        }
    }

    pub fn set_local_offset_seconds(&mut self, offset: i64) {
        if self.local_offset_seconds != offset {
            self.local_offset_seconds = offset;
            self.recompute();
        }
    }

    pub fn set_backfill_progress(&mut self, discovered_sources: usize, scanned_sources: usize) {
        let scanned = scanned_sources.min(discovered_sources);
        self.backfill = BackfillProgress {
            discovered_sources,
            scanned_sources: scanned,
            complete: discovered_sources == 0 || scanned >= discovered_sources,
        };
    }

    pub fn backfill_progress(&self) -> BackfillProgress {
        self.backfill
    }

    pub fn apply_change(&mut self, change: Change) {
        match change {
            Change::Invalidated { source, generation } => {
                if self
                    .sources
                    .get(&source)
                    .is_some_and(|existing| existing.generation == generation)
                {
                    self.sources.remove(&source);
                    self.recompute();
                }
            }
            Change::Added { source, generation } => {
                if self
                    .sources
                    .get(&source)
                    .is_some_and(|existing| existing.generation != generation)
                {
                    self.sources.remove(&source);
                    self.recompute();
                }
            }
            Change::Updated { .. } => {}
        }
    }

    pub fn ingest_page(&mut self, key: SourceKey, page: &Page, project: Option<&str>) -> bool {
        if !matches!(
            key.class,
            SourceClass::ClaudeMain
                | SourceClass::ClaudeChild
                | SourceClass::ClaudeChildMetadata
                | SourceClass::CodexRollout
                | SourceClass::CodexArchive
        ) {
            return true;
        }
        let project_label = project.unwrap_or("unassigned").to_owned();
        let entry = self.sources.entry(key).or_insert_with(|| SourceRecords {
            generation: page.generation,
            project: project_label.clone(),
            envelopes: Vec::new(),
        });
        if page.generation < entry.generation {
            return false;
        }
        if page.generation > entry.generation {
            entry.generation = page.generation;
            entry.envelopes.clear();
        }
        if project.is_some() {
            entry.project = project_label;
        }
        // Idempotent merge by (start, ordinal) within the same source generation.
        let mut seen: BTreeSet<(u64, usize)> = entry
            .envelopes
            .iter()
            .map(|env| (env.position.start, env.position.ordinal))
            .collect();
        for env in &page.records {
            if let Some(proj) = project {
                self.session_projects
                    .entry(env.session.clone())
                    .or_insert_with(|| proj.to_owned());
            }
            if seen.insert((env.position.start, env.position.ordinal)) {
                entry.envelopes.push(env.clone());
            }
        }
        self.recompute();
        true
    }

    /// Materialize directly from an R1B `Snapshot` (e.g., for preview/fixture views).
    pub fn ingest_snapshot(&mut self, snapshot: &Snapshot) {
        self.sources.clear();
        self.session_projects.clear();
        for (session_key, session) in &snapshot.sessions {
            let proj = match &session.project {
                ProjectId::Local(p) | ProjectId::Recorded(p) => p.to_string_lossy().into_owned(),
                ProjectId::Unresolved(_) => "unassigned".to_owned(),
            };
            self.session_projects.insert(session_key.clone(), proj);
        }
        for row in snapshot.rows.values() {
            let key = row.id.source;
            if !matches!(
                key.class,
                SourceClass::ClaudeMain
                    | SourceClass::ClaudeChild
                    | SourceClass::ClaudeChildMetadata
                    | SourceClass::CodexRollout
                    | SourceClass::CodexArchive
            ) {
                continue;
            }
            let project = self
                .session_projects
                .get(&row.id.lane.session)
                .cloned()
                .unwrap_or_else(|| "unassigned".to_owned());
            let source = self.sources.entry(key).or_insert_with(|| SourceRecords {
                generation: row.position.generation,
                project,
                envelopes: Vec::new(),
            });
            source.envelopes.push(Envelope {
                session: row.id.lane.session.clone(),
                lane: row.id.lane.agent.clone(),
                position: row.position.clone(),
                record: row.record.clone(),
            });
        }
        self.recompute();
    }

    /// Directly ingest standalone usage envelopes (used by unit tests and fixture replays).
    pub fn ingest_envelopes(&mut self, envelopes: Vec<Envelope>, project: &str) {
        for env in envelopes {
            let key = env.position.source;
            self.session_projects
                .entry(env.session.clone())
                .or_insert_with(|| project.to_owned());
            let source = self.sources.entry(key).or_insert_with(|| SourceRecords {
                generation: env.position.generation,
                project: project.to_owned(),
                envelopes: Vec::new(),
            });
            if env.position.generation > source.generation {
                source.generation = env.position.generation;
                source.envelopes.clear();
            } else if env.position.generation < source.generation {
                continue;
            }
            source.envelopes.push(env);
        }
        self.recompute();
    }

    pub fn entries(&self) -> &[LedgerEntry] {
        &self.entries
    }

    pub fn rate_limits(&self) -> &[ObservedRateLimit] {
        &self.rate_limits
    }

    pub fn context_for_lane(&self, lane: &LaneId) -> Option<&ContextFill> {
        self.context_by_lane.get(lane)
    }

    pub fn provenance_for_session(&self, session: &SessionKey) -> Option<&ModelEffortProvenance> {
        self.session_provenance.get(session)
    }

    pub fn session_snapshots(&self) -> &SessionSnapshots {
        &self.session_snapshots
    }

    pub fn session_provenance(&self) -> &BTreeMap<SessionKey, ModelEffortProvenance> {
        &self.session_provenance
    }

    pub fn query(&self, filter: &LedgerFilter) -> UsageQuerySummary {
        summarize_entries(
            &self.entries,
            filter,
            &self.session_snapshots,
            &self.session_provenance,
            self.skipped_unknown,
        )
    }
}

pub fn summarize_entries(
    entries: &[LedgerEntry],
    filter: &LedgerFilter,
    session_snapshots: &SessionSnapshots,
    session_provenance: &BTreeMap<SessionKey, ModelEffortProvenance>,
    skipped_unknown: u64,
) -> UsageQuerySummary {
    let mut summary = UsageQuerySummary {
        skipped_unknown,
        ..UsageQuerySummary::default()
    };
    for entry in entries {
        if !matches_filter(entry, filter) {
            continue;
        }
        summary
            .by_provider
            .entry(entry.session.provider)
            .or_default()
            .add_assign(&entry.counts);
        summary.combined.add_assign(&entry.counts);
        summary
            .daily
            .entry(entry.day.clone())
            .or_default()
            .entry(entry.session.provider)
            .or_default()
            .add_assign(&entry.counts);
        let model_key = (
            entry.session.provider,
            entry.model.clone(),
            entry.effort.clone(),
            entry.model_provenance,
        );
        summary
            .by_model
            .entry(model_key)
            .or_default()
            .add_assign(&entry.counts);

        let session_entry = summary
            .sessions
            .entry(entry.session.clone())
            .or_insert_with(|| {
                let (turn_s, thread_s, rep_s) = session_snapshots
                    .get(&entry.session)
                    .copied()
                    .unwrap_or((None, None, None));
                let provenance = session_provenance
                    .get(&entry.session)
                    .cloned()
                    .unwrap_or_default();
                SessionTokenBreakdown {
                    main_only: TokenCounts::default(),
                    children: TokenCounts::default(),
                    combined: TokenCounts::default(),
                    latest_turn_snapshot: turn_s,
                    latest_thread_snapshot: thread_s,
                    latest_reported_snapshot: rep_s,
                    provenance,
                }
            });
        if entry.is_child {
            session_entry.children.add_assign(&entry.counts);
        } else {
            session_entry.main_only.add_assign(&entry.counts);
        }
        session_entry.combined.add_assign(&entry.counts);
    }
    summary
}

impl UsageLedger {
    fn recompute(&mut self) {
        self.entries.clear();
        self.session_snapshots.clear();
        self.session_provenance.clear();
        self.context_by_lane.clear();
        self.rate_limits.clear();
        self.skipped_unknown = 0;

        let mut all_envelopes: Vec<(&str, &Envelope)> = Vec::new();
        for source in self.sources.values() {
            for env in &source.envelopes {
                all_envelopes.push((source.project.as_str(), env));
            }
        }
        all_envelopes.sort_by_key(|(_, env)| {
            (
                env.position.source,
                env.position.generation,
                env.position.start,
                env.position.ordinal,
            )
        });

        let mut claude_responses: Vec<ClaudeResponseData> = Vec::new();
        let mut codex_sessions: BTreeMap<SessionKey, CodexSessionAccumulator> = BTreeMap::new();
        let mut lane_meta: BTreeMap<LaneId, ModelEffortProvenance> = BTreeMap::new();
        let mut claude_last_request: BTreeMap<LaneId, (u64, Option<i64>)> = BTreeMap::new();

        for (source_project, env) in all_envelopes {
            let lane = LaneId {
                session: env.session.clone(),
                agent: env.lane.clone(),
            };
            let project = self
                .session_projects
                .get(&env.session)
                .map_or(source_project, String::as_str)
                .to_owned();
            let (ts_unix, day) =
                parse_timestamp(env.record.timestamp.as_deref(), self.local_offset_seconds);

            match &env.record.kind {
                Kind::Session(meta) => {
                    let entry = lane_meta.entry(lane.clone()).or_default();
                    let prov = if env.position.source.class == SourceClass::ClaudeChildMetadata {
                        MetadataProvenance::ChildMetadata
                    } else if env.session.provider == Provider::Codex
                        && env.record.turn_id.is_none()
                    {
                        MetadataProvenance::SessionDefault
                    } else if env.session.provider == Provider::Codex {
                        MetadataProvenance::TurnContext
                    } else {
                        MetadataProvenance::Recorded
                    };
                    if let Some(model) = &meta.model {
                        entry.model = Some(model.clone());
                        entry.model_provenance = prov;
                    }
                    if let Some(effort) = &meta.effort {
                        entry.effort = Some(effort.clone());
                        entry.effort_provenance = prov;
                    }
                    if env.lane.is_none() {
                        self.session_provenance
                            .insert(env.session.clone(), entry.clone());
                    }
                }
                Kind::Lifecycle(life) => {
                    if env.session.provider == Provider::Codex
                        && let Some(window) = life.context_window.filter(|w| *w > 0)
                    {
                        let acc = codex_sessions.entry(env.session.clone()).or_default();
                        acc.context_window = Some(window);
                        if ts_unix.is_some() {
                            acc.last_context_at = ts_unix;
                        }
                    }
                }
                Kind::Usage(usage) => match env.session.provider {
                    Provider::Claude => {
                        if usage.scope.as_deref() != Some("response") {
                            self.skipped_unknown = self.skipped_unknown.saturating_add(1);
                            continue;
                        }
                        let Some(counts) = claude_counts(usage) else {
                            self.skipped_unknown = self.skipped_unknown.saturating_add(1);
                            continue;
                        };
                        let meta = lane_meta.get(&lane).cloned().unwrap_or_default();
                        let model = meta.model.unwrap_or_else(|| "Model unrecorded".to_owned());
                        let effort = meta.effort.unwrap_or_else(|| "Effort unknown".to_owned());
                        let request_input = counts
                            .fresh_input
                            .saturating_add(counts.cache_read)
                            .saturating_add(counts.cache_write);
                        claude_last_request.insert(lane.clone(), (request_input, ts_unix));
                        let response_id = env
                            .record
                            .response_id
                            .clone()
                            .or_else(|| usage.response_id.clone())
                            .unwrap_or_else(|| {
                                format!(
                                    "anon:{:?}:{}:{}",
                                    env.position.source, env.position.start, env.position.ordinal
                                )
                            });
                        let candidate = ClaudeResponseData {
                            source: env.position.source,
                            generation: env.position.generation,
                            response_id: response_id.clone(),
                            lane: lane.clone(),
                            is_child: env.lane.is_some(),
                            project,
                            day,
                            timestamp_unix: ts_unix,
                            model,
                            model_provenance: meta.model_provenance,
                            effort,
                            effort_provenance: meta.effort_provenance,
                            record_id: env.record.id.clone(),
                            counts,
                        };
                        merge_claude_response(
                            &mut claude_responses,
                            &env.session,
                            &response_id,
                            candidate,
                        );
                    }
                    Provider::Codex => {
                        if let Some(limits) = &usage.rate_limits {
                            if let Some(observed_at) = ts_unix {
                                self.rate_limits.push(ObservedRateLimit {
                                    session: env.session.clone(),
                                    observed_at,
                                    snapshot: limits.clone(),
                                });
                            }
                            continue;
                        }
                        let acc = codex_sessions.entry(env.session.clone()).or_default();
                        let meta = lane_meta.get(&lane).cloned().unwrap_or_default();
                        let model_missing = meta.model.is_none();
                        let model = meta.model.unwrap_or_else(|| "Model unrecorded".to_owned());
                        let effort = meta.effort.unwrap_or_else(|| "Effort unknown".to_owned());
                        match usage.scope.as_deref() {
                            Some("response") => {
                                let Some(mut counts) = codex_counts(usage) else {
                                    self.skipped_unknown = self.skipped_unknown.saturating_add(1);
                                    continue;
                                };
                                if model_missing {
                                    counts.partial = true;
                                }
                                let resp_id = usage
                                    .response_id
                                    .clone()
                                    .or_else(|| env.record.response_id.clone())
                                    .unwrap_or_else(|| {
                                        format!(
                                            "anon:{}:{}",
                                            env.position.start, env.position.ordinal
                                        )
                                    });
                                let key = CodexResponseKey {
                                    session: env.session.clone(),
                                    turn_id: env.record.turn_id.clone(),
                                    response_id: resp_id,
                                };
                                let entry = LedgerEntry {
                                    source: env.position.source,
                                    generation: env.position.generation,
                                    session: env.session.clone(),
                                    lane: lane.clone(),
                                    is_child: env.lane.is_some(),
                                    project,
                                    day,
                                    timestamp_unix: ts_unix,
                                    model,
                                    model_provenance: meta.model_provenance,
                                    effort,
                                    effort_provenance: meta.effort_provenance,
                                    counts,
                                };
                                let replaced = acc.exact_responses.get(&key).is_some_and(|prev| {
                                    !should_replace_codex(&prev.counts, &entry.counts)
                                });
                                if !replaced {
                                    let prev_total = acc
                                        .exact_responses
                                        .get(&key)
                                        .map_or(0, |prev| prev.counts.total);
                                    acc.exact_since_reported = acc
                                        .exact_since_reported
                                        .saturating_sub(prev_total)
                                        .saturating_add(entry.counts.total);
                                    acc.exact_responses.insert(key, entry);
                                }
                            }
                            Some("turn") => {
                                acc.turn_snapshot = usage.total.or(acc.turn_snapshot);
                            }
                            Some("thread") => {
                                acc.thread_snapshot = usage.total.or(acc.thread_snapshot);
                            }
                            Some("last-response") => {
                                if let Some(input) = usage.input {
                                    acc.last_request_input = Some(input);
                                    if ts_unix.is_some() {
                                        acc.last_context_at = ts_unix;
                                    }
                                }
                            }
                            Some("reported") => {
                                let Some(total) = usage.total.or_else(|| {
                                    usage
                                        .input
                                        .map(|i| i.saturating_add(usage.output.unwrap_or(0)))
                                }) else {
                                    self.skipped_unknown = self.skipped_unknown.saturating_add(1);
                                    continue;
                                };
                                acc.reported_snapshot = Some(total);
                                // Fallback deltas only when comparable and monotonic within scope.
                                let (delta_total, partial) = match acc.last_reported_total {
                                    None => {
                                        let uncovered =
                                            total.saturating_sub(acc.exact_since_reported);
                                        (uncovered, false)
                                    }
                                    Some(prev) if total >= prev => {
                                        let raw_delta = total - prev;
                                        let uncovered =
                                            raw_delta.saturating_sub(acc.exact_since_reported);
                                        (uncovered, acc.exact_since_reported > 0)
                                    }
                                    Some(_) => {
                                        // Counter reset within scope -> partial total from new baseline.
                                        (total, true)
                                    }
                                };
                                acc.last_reported_total = Some(total);
                                acc.exact_since_reported = 0;
                                if delta_total > 0 {
                                    acc.fallback_entries.push(LedgerEntry {
                                        source: env.position.source,
                                        generation: env.position.generation,
                                        session: env.session.clone(),
                                        lane: lane.clone(),
                                        is_child: env.lane.is_some(),
                                        project,
                                        day,
                                        timestamp_unix: ts_unix,
                                        model,
                                        model_provenance: meta.model_provenance,
                                        effort,
                                        effort_provenance: meta.effort_provenance,
                                        counts: TokenCounts {
                                            fresh_input: 0,
                                            cache_read: 0,
                                            cache_write: 0,
                                            cache_write_5m: 0,
                                            cache_write_1h: 0,
                                            output: 0,
                                            reasoning: 0,
                                            total: delta_total,
                                            partial: partial || model_missing,
                                            skipped_unknown: 0,
                                        },
                                    });
                                }
                            }
                            _ => {
                                self.skipped_unknown = self.skipped_unknown.saturating_add(1);
                            }
                        }
                    }
                },
                _ => {}
            }
        }

        for item in claude_responses {
            self.entries.push(LedgerEntry {
                source: item.source,
                generation: item.generation,
                session: item.lane.session.clone(),
                lane: item.lane,
                is_child: item.is_child,
                project: item.project,
                day: item.day,
                timestamp_unix: item.timestamp_unix,
                model: item.model,
                model_provenance: item.model_provenance,
                effort: item.effort,
                effort_provenance: item.effort_provenance,
                counts: item.counts,
            });
        }

        for (lane, (input, observed_at)) in claude_last_request {
            self.context_by_lane.insert(
                lane.clone(),
                ContextFill {
                    lane,
                    input_tokens: Some(input),
                    capacity: None,
                    used_percent: None,
                    approximate: false,
                    provenance: ContextProvenance::ClaudeRecordedRequest,
                    observed_at,
                    unavailable_reason: Some(
                        "Capacity unknown without an active Claude status-line relay sample.",
                    ),
                },
            );
        }

        for (session, acc) in codex_sessions {
            self.session_snapshots.insert(
                session.clone(),
                (
                    acc.turn_snapshot,
                    acc.thread_snapshot,
                    acc.reported_snapshot,
                ),
            );
            let has_exact = !acc.exact_responses.is_empty();
            for entry in acc.exact_responses.into_values() {
                self.entries.push(entry);
            }
            if !has_exact {
                self.entries.extend(acc.fallback_entries);
            } else {
                // Only include fallback deltas that occurred after exact responses when
                // no exact response covers them (e.g. legacy reported-only tail).
                for entry in acc.fallback_entries {
                    if entry.counts.total > 0 {
                        self.entries.push(entry);
                    }
                }
            }
            let lane = LaneId::root(session);
            let fill = match (acc.last_request_input, acc.context_window) {
                (Some(input), Some(cap)) if cap > 0 => ContextFill {
                    lane: lane.clone(),
                    input_tokens: Some(input),
                    capacity: Some(cap),
                    used_percent: Some(((input as f64 / cap as f64) * 100.0).min(100.0)),
                    approximate: true,
                    provenance: ContextProvenance::CodexLastRequest,
                    observed_at: acc.last_context_at,
                    unavailable_reason: None,
                },
                (Some(input), None) => ContextFill {
                    lane: lane.clone(),
                    input_tokens: Some(input),
                    capacity: None,
                    used_percent: None,
                    approximate: true,
                    provenance: ContextProvenance::Unavailable,
                    observed_at: acc.last_context_at,
                    unavailable_reason: Some("Model context window size is unavailable."),
                },
                _ => ContextFill {
                    lane: lane.clone(),
                    input_tokens: None,
                    capacity: acc.context_window,
                    used_percent: None,
                    approximate: true,
                    provenance: ContextProvenance::Unavailable,
                    observed_at: acc.last_context_at,
                    unavailable_reason: Some("Last request input tokens are unavailable."),
                },
            };
            self.context_by_lane.insert(lane, fill);
        }
    }
}

fn matches_filter(entry: &LedgerEntry, filter: &LedgerFilter) -> bool {
    if let Some(day) = &filter.day
        && &entry.day != day
    {
        return false;
    }
    if let Some(days) = &filter.days_window
        && !days.contains(&entry.day)
    {
        return false;
    }
    if let Some(project) = &filter.project
        && &entry.project != project
    {
        return false;
    }
    if let Some(session) = &filter.session
        && &entry.session != session
    {
        return false;
    }
    if let Some(profile) = &filter.profile
        && &entry.session.scope != profile
    {
        return false;
    }
    if let Some(provider) = filter.provider
        && entry.session.provider != provider
    {
        return false;
    }
    true
}

fn merge_claude_response(
    responses: &mut Vec<ClaudeResponseData>,
    session: &SessionKey,
    response_id: &str,
    incoming: ClaudeResponseData,
) {
    // 1) Same lane and same response_id -> merge block duplicates, keeping most complete counts.
    // 2) Cross-lane copy -> collapse only with affirmative response_id + matching metadata & base counts.
    let existing = responses.iter_mut().find(|prev| {
        if &prev.lane.session != session || prev.response_id != response_id {
            return false;
        }
        if prev.lane == incoming.lane {
            return true;
        }
        // Cross-lane collapse requires affirmative response identity and matching metadata/counts.
        prev.model == incoming.model
            && prev.counts.fresh_input == incoming.counts.fresh_input
            && prev.counts.output == incoming.counts.output
            && prev.counts.cache_read == incoming.counts.cache_read
            && prev.counts.cache_write == incoming.counts.cache_write
    });

    if let Some(prev) = existing {
        // Merge: preserve existing breakdown fields if the newer block omitted them,
        // and prefer higher/newer base counts.
        let merged = TokenCounts {
            fresh_input: prev.counts.fresh_input.max(incoming.counts.fresh_input),
            cache_read: prev.counts.cache_read.max(incoming.counts.cache_read),
            cache_write: prev.counts.cache_write.max(incoming.counts.cache_write),
            cache_write_5m: prev
                .counts
                .cache_write_5m
                .max(incoming.counts.cache_write_5m),
            cache_write_1h: prev
                .counts
                .cache_write_1h
                .max(incoming.counts.cache_write_1h),
            output: prev.counts.output.max(incoming.counts.output),
            reasoning: prev.counts.reasoning.max(incoming.counts.reasoning),
            total: 0,
            partial: prev.counts.partial && incoming.counts.partial,
            skipped_unknown: 0,
        };
        prev.counts = TokenCounts {
            total: merged
                .fresh_input
                .saturating_add(merged.cache_read)
                .saturating_add(merged.cache_write)
                .saturating_add(merged.output),
            ..merged
        };
        if !incoming.is_child && prev.is_child {
            prev.lane = incoming.lane;
            prev.is_child = false;
        }
        if prev.model == "Model unrecorded" && incoming.model != "Model unrecorded" {
            prev.model = incoming.model;
            prev.model_provenance = incoming.model_provenance;
        }
        if prev.effort == "Effort unknown" && incoming.effort != "Effort unknown" {
            prev.effort = incoming.effort;
            prev.effort_provenance = incoming.effort_provenance;
        }
        if prev.timestamp_unix.is_none() {
            prev.timestamp_unix = incoming.timestamp_unix;
            prev.day = incoming.day;
        }
    } else {
        responses.push(incoming);
    }
}

fn claude_counts(usage: &Usage) -> Option<TokenCounts> {
    if usage.input.is_none()
        && usage.cached_input.is_none()
        && usage.cache_write_input.is_none()
        && usage.output.is_none()
    {
        return None;
    }
    let fresh_input = usage.input.unwrap_or(0);
    let cache_read = usage.cached_input.unwrap_or(0);
    let cache_write = usage.cache_write_input.unwrap_or(0);
    let cache_write_5m = usage.cache_write_5m_input.unwrap_or(0);
    let cache_write_1h = usage.cache_write_1h_input.unwrap_or(0);
    let output = usage.output.unwrap_or(0);
    // Thinking is a breakdown of output, never added on top of output.
    let reasoning = usage.reasoning_output.unwrap_or(0);
    let total = fresh_input
        .saturating_add(cache_read)
        .saturating_add(cache_write)
        .saturating_add(output);
    Some(TokenCounts {
        fresh_input,
        cache_read,
        cache_write,
        cache_write_5m,
        cache_write_1h,
        output,
        reasoning,
        total,
        partial: false,
        skipped_unknown: 0,
    })
}

fn codex_counts(usage: &Usage) -> Option<TokenCounts> {
    if usage.input.is_none() && usage.output.is_none() && usage.total.is_none() {
        return None;
    }
    let raw_input = usage.input.unwrap_or(0);
    let cached = usage.cached_input.unwrap_or(0);
    let cache_write = usage.cache_write_input.unwrap_or(0);
    let output = usage.output.unwrap_or(0);
    let reasoning = usage.reasoning_output.unwrap_or(0);
    let mut partial = false;
    let fresh_input = if cached <= raw_input {
        raw_input - cached
    } else if raw_input == 0 {
        0
    } else {
        partial = true;
        raw_input
    };
    if reasoning > output && output > 0 {
        partial = true;
    }
    let total = usage
        .total
        .unwrap_or_else(|| raw_input.saturating_add(output));
    Some(TokenCounts {
        fresh_input,
        cache_read: cached,
        cache_write,
        cache_write_5m: 0,
        cache_write_1h: 0,
        output,
        reasoning,
        total,
        partial,
        skipped_unknown: 0,
    })
}

fn should_replace_codex(prev: &TokenCounts, next: &TokenCounts) -> bool {
    let score = |c: &TokenCounts| -> u8 {
        u8::from(c.fresh_input > 0)
            + u8::from(c.cache_read > 0)
            + u8::from(c.cache_write > 0)
            + u8::from(c.output > 0)
            + u8::from(c.reasoning > 0)
    };
    score(next) > score(prev) || (score(next) == score(prev) && next.total >= prev.total)
}

fn parse_timestamp(stamp: Option<&str>, local_offset_seconds: i64) -> (Option<i64>, DayKey) {
    let Some((seconds, _)) = stamp.and_then(timestamp_order_key) else {
        return (None, DayKey::Unknown);
    };
    let unix = seconds.saturating_sub(UNIX_EPOCH_SECONDS);
    (
        Some(unix),
        DayKey::from_unix_seconds(unix, local_offset_seconds),
    )
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i32, u8, u8) {
    // Howard Hinnant's civil-from-days algorithm (public domain).
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, m as u8, d as u8)
}

pub fn format_tokens(count: u64) -> String {
    let s = count.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
