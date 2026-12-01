//! Run signals, generation-safe run statistics, context alerts, observed model/effort
//! provenance, and exact parent navigation derived from normalized session evidence.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agent_lens_storage::{ContextAlertLevel, ContextAlertWatermark, SignalSettingsRecord};
use serde::{Deserialize, Serialize};

use crate::observation::session::{
    Ancestry, AncestryIssue, EvidenceState, FileIndex, FileOperation, FileStatus, LaneId,
    LaunchRole, OutputRef, ProjectId, Row, RowId, Snapshot, TurnId,
};
use crate::observation::{
    Kind, Provider, RootKind, SessionKey, SourceClass, SourceKey, timestamp_order_key,
};
use crate::usage::ledger::{ContextFill, ContextLevel, ContextProvenance, MetadataProvenance};

const MAX_POLL_HASH_BYTES: usize = 64 * 1024;
const UNIX_EPOCH_SECONDS: i64 = 62_135_596_800;

pub const DEFAULT_IGNORE_GLOBS: [&str; 3] = ["**/*.md", "**/*.mdx", "**/*.txt"];

pub const DEFAULT_CHECK_PATTERNS: [&str; 44] = [
    "npm test",
    "npm run test",
    "npm run lint",
    "npm run typecheck",
    "npm run check",
    "npm run build",
    "pnpm test",
    "pnpm run test",
    "pnpm lint",
    "pnpm run lint",
    "pnpm typecheck",
    "pnpm run typecheck",
    "pnpm check",
    "pnpm run check",
    "pnpm build",
    "pnpm run build",
    "yarn test",
    "yarn run test",
    "yarn lint",
    "yarn run lint",
    "yarn typecheck",
    "yarn run typecheck",
    "yarn check",
    "yarn run check",
    "yarn build",
    "yarn run build",
    "bun test",
    "bun run test",
    "bun run lint",
    "bun run typecheck",
    "bun run check",
    "bun run build",
    "tsc",
    "npx tsc",
    "vitest",
    "jest",
    "eslint",
    "pytest",
    "cargo test",
    "cargo check",
    "cargo clippy",
    "cargo build",
    "go test",
    "go vet",
];

pub const EXTRA_DEFAULT_CHECK_PATTERNS: [&str; 2] = ["dotnet test", "dotnet build"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalSettings {
    pub loop_threshold: u32,
    pub ignore_globs: Vec<String>,
    pub custom_check_patterns: Option<Vec<String>>,
    pub project_check_patterns: BTreeMap<String, Vec<String>>,
    pub context_high_percent: u8,
    pub context_critical_percent: u8,
    pub context_alerts_enabled: bool,
}

impl Default for SignalSettings {
    fn default() -> Self {
        Self {
            loop_threshold: 3,
            ignore_globs: DEFAULT_IGNORE_GLOBS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            custom_check_patterns: None,
            project_check_patterns: BTreeMap::new(),
            context_high_percent: 70,
            context_critical_percent: 90,
            context_alerts_enabled: false,
        }
    }
}

impl SignalSettings {
    pub fn validated(mut self) -> Option<Self> {
        if self.loop_threshold < 2 {
            return None;
        }
        if !(1..=99).contains(&self.context_high_percent)
            || !(2..=100).contains(&self.context_critical_percent)
            || self.context_high_percent >= self.context_critical_percent
        {
            return None;
        }
        self.ignore_globs.retain(|g| !g.trim().is_empty());
        Some(self)
    }

    pub fn effective_check_patterns(&self, project: Option<&ProjectId>) -> Vec<String> {
        if let Some(proj) = project {
            let key = project_settings_key(proj);
            if let Some(patterns) = self.project_check_patterns.get(&key) {
                return patterns.clone();
            }
        }
        if let Some(custom) = &self.custom_check_patterns {
            return custom.clone();
        }
        DEFAULT_CHECK_PATTERNS
            .iter()
            .chain(EXTRA_DEFAULT_CHECK_PATTERNS.iter())
            .map(|s| (*s).to_owned())
            .collect()
    }

    pub fn to_storage_record(&self) -> SignalSettingsRecord {
        SignalSettingsRecord {
            loop_threshold: self.loop_threshold.max(2),
            ignore_globs_json: serde_json::to_string(&self.ignore_globs)
                .unwrap_or_else(|_| r#"["**/*.md","**/*.mdx","**/*.txt"]"#.to_owned()),
            check_patterns_json: self
                .custom_check_patterns
                .as_ref()
                .and_then(|p| serde_json::to_string(p).ok()),
            project_check_patterns_json: serde_json::to_string(&self.project_check_patterns)
                .unwrap_or_else(|_| "{}".to_owned()),
            context_high_percent: self.context_high_percent,
            context_critical_percent: self.context_critical_percent,
            context_alerts_enabled: self.context_alerts_enabled,
        }
    }

    pub fn from_storage_record(record: &SignalSettingsRecord) -> Self {
        let ignore_globs = serde_json::from_str::<Vec<String>>(&record.ignore_globs_json)
            .unwrap_or_else(|_| {
                DEFAULT_IGNORE_GLOBS
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect()
            });
        let custom_check_patterns = record
            .check_patterns_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok());
        let project_check_patterns = serde_json::from_str::<BTreeMap<String, Vec<String>>>(
            &record.project_check_patterns_json,
        )
        .unwrap_or_default();
        Self {
            loop_threshold: record.loop_threshold.max(2),
            ignore_globs,
            custom_check_patterns,
            project_check_patterns,
            context_high_percent: record.context_high_percent,
            context_critical_percent: record.context_critical_percent,
            context_alerts_enabled: record.context_alerts_enabled,
        }
        .validated()
        .unwrap_or_default()
    }
}

pub fn project_settings_key(project: &ProjectId) -> String {
    match project {
        ProjectId::Local(p) | ProjectId::Recorded(p) => p.to_string_lossy().into_owned(),
        ProjectId::Unresolved(session) => format!("unresolved:{}", session.id),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoopState {
    Live,
    Historical,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoopSignal {
    pub anchor: RowId,
    pub lane: LaneId,
    pub tool_name: String,
    pub target_summary: String,
    pub rows: Vec<RowId>,
    pub state: LoopState,
    pub is_polling: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChecksOutcome {
    NoChecksAfterEdits {
        changed_files: usize,
        last_edit: RowId,
    },
    LastCheckFailed {
        command: String,
        exit_code: Option<i64>,
        last_edit: RowId,
        last_check: RowId,
    },
    CheckResultUnknown {
        command: String,
        last_edit: RowId,
        last_check: RowId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecksSignal {
    pub root_turn: TurnId,
    pub session: SessionKey,
    pub outcome: ChecksOutcome,
    pub at: Option<(i64, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextSignal {
    pub lane: LaneId,
    pub fill: ContextFill,
    pub level: Option<ContextLevel>,
    pub compaction_epoch: u64,
    pub cleared_by_compaction: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextAlert {
    pub id: String,
    pub session: SessionKey,
    pub lane: LaneId,
    pub level: ContextLevel,
    pub used_percent: f64,
    pub compaction_epoch: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextAlertState {
    pub compaction_epoch: u64,
    pub highest_level: Option<ContextLevel>,
}

#[derive(Debug, Default)]
pub struct ContextAlertTracker {
    watermarks: BTreeMap<String, ContextAlertState>,
    active_alerts: Vec<ContextAlert>,
}

impl ContextAlertTracker {
    pub fn load_watermarks(&mut self, rows: &[ContextAlertWatermark]) {
        for row in rows {
            let level = match row.highest_level {
                ContextAlertLevel::High => ContextLevel::High,
                ContextAlertLevel::Critical => ContextLevel::Critical,
            };
            self.watermarks.insert(
                row.alert_scope_key.clone(),
                ContextAlertState {
                    compaction_epoch: row.compaction_epoch,
                    highest_level: Some(level),
                },
            );
        }
    }

    pub fn active_alerts(&self) -> &[ContextAlert] {
        &self.active_alerts
    }

    pub fn dismiss(&mut self, id: &str) {
        self.active_alerts.retain(|a| a.id != id);
    }

    pub fn evaluate(
        &mut self,
        contexts: &BTreeMap<LaneId, ContextSignal>,
        settings: &SignalSettings,
        suppress_historical: bool,
    ) -> Vec<ContextAlertWatermark> {
        let mut persisted = Vec::new();
        for (lane, sig) in contexts {
            let scope_key = context_scope_key(lane);
            let current_epoch = sig.compaction_epoch;
            let entry = self
                .watermarks
                .entry(scope_key.clone())
                .or_insert(ContextAlertState {
                    compaction_epoch: current_epoch,
                    highest_level: None,
                });

            if current_epoch < entry.compaction_epoch {
                continue;
            }
            if current_epoch > entry.compaction_epoch {
                entry.compaction_epoch = current_epoch;
                entry.highest_level = None;
            }

            let Some(level) = sig.level else {
                continue;
            };
            let should_advance = matches!(
                (entry.highest_level, level),
                (None, _) | (Some(ContextLevel::High), ContextLevel::Critical)
            );
            if !should_advance {
                continue;
            }

            entry.highest_level = Some(level);
            let level_storage = match level {
                ContextLevel::High => ContextAlertLevel::High,
                ContextLevel::Critical => ContextAlertLevel::Critical,
            };
            persisted.push(ContextAlertWatermark {
                alert_scope_key: scope_key.clone(),
                compaction_epoch: current_epoch,
                highest_level: level_storage,
            });

            if settings.context_alerts_enabled && !suppress_historical {
                let id = format!("{scope_key}:e{current_epoch}:{level:?}");
                if !self.active_alerts.iter().any(|a| a.id == id) {
                    self.active_alerts.push(ContextAlert {
                        id,
                        session: lane.session.clone(),
                        lane: lane.clone(),
                        level,
                        used_percent: sig.fill.used_percent.unwrap_or(0.0),
                        compaction_epoch: current_epoch,
                    });
                }
            }
        }
        persisted
    }
}

pub fn context_scope_key(lane: &LaneId) -> String {
    let provider = match lane.session.provider {
        Provider::Claude => "claude",
        Provider::Codex => "codex",
    };
    let scope = match &lane.session.scope {
        RootKind::Default => serde_json::json!(["default"]),
        RootKind::Profile(id) => serde_json::json!(["profile", id]),
        RootKind::Observation(id) => serde_json::json!(["observation", id]),
    };
    serde_json::json!([provider, scope, lane.session.id, lane.agent]).to_string()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservedModelEffort {
    pub model: Option<String>,
    pub model_provenance: MetadataProvenance,
    pub model_evidence: Option<RowId>,
    pub effort: Option<String>,
    pub effort_provenance: MetadataProvenance,
    pub effort_evidence: Option<RowId>,
}

impl Default for ObservedModelEffort {
    fn default() -> Self {
        Self {
            model: None,
            model_provenance: MetadataProvenance::Missing,
            model_evidence: None,
            effort: None,
            effort_provenance: MetadataProvenance::Missing,
            effort_evidence: None,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SourceRunStats {
    pub generation: u64,
    pub provider: Option<Provider>,
    pub profile: Option<RootKind>,
    pub tool_calls: u64,
    pub tool_resolved: u64,
    pub tool_failures: u64,
    pub tool_unknown_outcomes: u64,
    pub command_calls: u64,
    pub command_with_exit: u64,
    pub command_failures: u64,
    pub check_calls: u64,
    pub check_failures: u64,
    pub check_unknown: u64,
    pub stopped_turns: u64,
    pub failed_turns: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RunStatsProjection {
    pub tool_calls: u64,
    pub tool_resolved: u64,
    pub tool_failures: u64,
    pub tool_unknown_outcomes: u64,
    pub command_calls: u64,
    pub command_with_exit: u64,
    pub command_failures: u64,
    pub check_calls: u64,
    pub check_failures: u64,
    pub check_unknown: u64,
    pub loop_streaks: u64,
    pub max_loop_streak: usize,
    pub top_loop_tools: BTreeMap<String, u64>,
    pub completed_turns_with_edits: u64,
    pub done_without_checks_turns: u64,
    pub check_unknown_turns: u64,
    pub context_high_sessions: u64,
    pub context_critical_sessions: u64,
    pub compactions_after_crossing: u64,
    pub stopped_turns: u64,
    pub failed_turns: u64,
    pub by_provider: BTreeMap<Provider, ProviderRunStats>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProviderRunStats {
    pub tool_calls: u64,
    pub tool_failures: u64,
    pub tool_unknown_outcomes: u64,
    pub command_calls: u64,
    pub command_with_exit: u64,
    pub command_failures: u64,
    pub loop_streaks: u64,
    pub max_loop_streak: usize,
    pub completed_turns_with_edits: u64,
    pub done_without_checks_turns: u64,
    pub context_high_sessions: u64,
    pub context_critical_sessions: u64,
    pub stopped_turns: u64,
    pub failed_turns: u64,
}

#[derive(Debug, Default)]
pub struct RunStatsLedger {
    by_source: BTreeMap<SourceKey, SourceRunStats>,
}

impl RunStatsLedger {
    pub fn replace_snapshot(&mut self, snapshot: &Snapshot, settings: &SignalSettings) {
        let mut touched: BTreeMap<SourceKey, SourceRunStats> = BTreeMap::new();
        let mut check_patterns = BTreeMap::new();
        for (id, row) in &snapshot.rows {
            if row.duplicate_of.is_some() {
                continue;
            }
            let entry = touched.entry(id.source).or_insert_with(|| SourceRunStats {
                generation: id.generation,
                provider: Some(id.lane.session.provider),
                profile: Some(id.lane.session.scope.clone()),
                ..SourceRunStats::default()
            });
            if id.generation < entry.generation {
                continue;
            }
            if id.generation > entry.generation {
                *entry = SourceRunStats {
                    generation: id.generation,
                    provider: Some(id.lane.session.provider),
                    profile: Some(id.lane.session.scope.clone()),
                    ..SourceRunStats::default()
                };
            }
            if let Kind::ToolCall { name, details, .. } = &row.record.kind {
                let Some(run) = snapshot.tools.get(id) else {
                    continue;
                };
                if run.state == EvidenceState::Resolved && !run.results.is_empty() {
                    entry.tool_calls += 1;
                    let outcome = tool_result_summary(snapshot, &run.results);
                    match outcome.failed {
                        Some(true) => {
                            entry.tool_resolved += 1;
                            entry.tool_failures += 1;
                        }
                        Some(false) => {
                            entry.tool_resolved += 1;
                        }
                        None => {
                            entry.tool_unknown_outcomes += 1;
                        }
                    }
                    if is_shell_or_exec(name) {
                        entry.command_calls += 1;
                        if let Some(code) = outcome.exit_code {
                            entry.command_with_exit += 1;
                            if code != 0 {
                                entry.command_failures += 1;
                            }
                        }
                        let patterns =
                            check_patterns.entry(&id.lane.session).or_insert_with(|| {
                                let project =
                                    snapshot.sessions.get(&id.lane.session).map(|s| &s.project);
                                settings.effective_check_patterns(project)
                            });
                        if let Some(cmd) = details.command.as_deref()
                            && matches_check_pattern(cmd, patterns)
                        {
                            entry.check_calls += 1;
                            let check = outcome.for_command(cmd);
                            if check.is_fail() {
                                entry.check_failures += 1;
                            } else if !check.check_passed() {
                                entry.check_unknown += 1;
                            }
                        }
                    }
                }
            }
        }

        for turn in snapshot.turns.values() {
            let Some(anchor) = turn.rows.first() else {
                continue;
            };
            let entry = touched
                .entry(anchor.source)
                .or_insert_with(|| SourceRunStats {
                    generation: anchor.generation,
                    provider: Some(turn.id.lane.session.provider),
                    profile: Some(turn.id.lane.session.scope.clone()),
                    ..SourceRunStats::default()
                });
            if entry.generation != anchor.generation {
                continue;
            }
            match classify_turn_terminal(snapshot, turn) {
                TurnTerminal::Failed => entry.failed_turns += 1,
                TurnTerminal::Stopped => entry.stopped_turns += 1,
                TurnTerminal::Completed | TurnTerminal::Incomplete => {}
            }
        }

        self.by_source = touched;
    }

    pub fn invalidate_source(&mut self, source: SourceKey) {
        self.by_source.remove(&source);
    }

    fn project(
        &self,
        loops: &[LoopSignal],
        checks: &[ChecksSignal],
        completed_turns_with_edits: u64,
        completed_edits_by_provider: &BTreeMap<Provider, u64>,
        context_history: &BTreeMap<LaneId, ContextHistory>,
    ) -> RunStatsProjection {
        let mut out = RunStatsProjection {
            completed_turns_with_edits,
            ..RunStatsProjection::default()
        };
        for src in self.by_source.values() {
            out.tool_calls += src.tool_calls;
            out.tool_resolved += src.tool_resolved;
            out.tool_failures += src.tool_failures;
            out.tool_unknown_outcomes += src.tool_unknown_outcomes;
            out.command_calls += src.command_calls;
            out.command_with_exit += src.command_with_exit;
            out.command_failures += src.command_failures;
            out.check_calls += src.check_calls;
            out.check_failures += src.check_failures;
            out.check_unknown += src.check_unknown;
            out.stopped_turns += src.stopped_turns;
            out.failed_turns += src.failed_turns;
            if let Some(prov) = src.provider {
                let p = out.by_provider.entry(prov).or_default();
                p.tool_calls += src.tool_calls;
                p.tool_failures += src.tool_failures;
                p.tool_unknown_outcomes += src.tool_unknown_outcomes;
                p.command_calls += src.command_calls;
                p.command_with_exit += src.command_with_exit;
                p.command_failures += src.command_failures;
                p.stopped_turns += src.stopped_turns;
                p.failed_turns += src.failed_turns;
            }
        }
        for (prov, count) in completed_edits_by_provider {
            out.by_provider
                .entry(*prov)
                .or_default()
                .completed_turns_with_edits += *count;
        }
        for sig in loops {
            out.loop_streaks += 1;
            out.max_loop_streak = out.max_loop_streak.max(sig.rows.len());
            *out.top_loop_tools.entry(sig.tool_name.clone()).or_insert(0) += 1;
            let p = out
                .by_provider
                .entry(sig.lane.session.provider)
                .or_default();
            p.loop_streaks += 1;
            p.max_loop_streak = p.max_loop_streak.max(sig.rows.len());
        }
        for sig in checks {
            match &sig.outcome {
                ChecksOutcome::NoChecksAfterEdits { .. }
                | ChecksOutcome::LastCheckFailed { .. } => {
                    out.done_without_checks_turns += 1;
                    out.by_provider
                        .entry(sig.session.provider)
                        .or_default()
                        .done_without_checks_turns += 1;
                }
                ChecksOutcome::CheckResultUnknown { .. } => {
                    out.check_unknown_turns += 1;
                }
            }
        }
        let mut high_sessions = BTreeSet::new();
        let mut crit_sessions = BTreeSet::new();
        for (lane, history) in context_history {
            if history.high {
                high_sessions.insert(lane.session.clone());
            }
            if history.critical {
                crit_sessions.insert(lane.session.clone());
            }
            out.compactions_after_crossing += history.compactions_after_crossing;
        }
        out.context_high_sessions = high_sessions.len() as u64;
        out.context_critical_sessions = crit_sessions.len() as u64;
        for s in &high_sessions {
            out.by_provider
                .entry(s.provider)
                .or_default()
                .context_high_sessions += 1;
        }
        for s in &crit_sessions {
            out.by_provider
                .entry(s.provider)
                .or_default()
                .context_critical_sessions += 1;
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct SignalsProjection {
    pub loops_by_lane: BTreeMap<LaneId, Vec<LoopSignal>>,
    pub row_to_loop: BTreeMap<RowId, Arc<LoopSignal>>,
    pub checks_by_turn: BTreeMap<TurnId, ChecksSignal>,
    pub session_latest_checks: BTreeMap<SessionKey, ChecksSignal>,
    pub contexts: BTreeMap<LaneId, ContextSignal>,
    pub model_effort_by_lane: BTreeMap<LaneId, ObservedModelEffort>,
    pub stats: RunStatsProjection,
}

impl SignalsProjection {
    pub fn live_loop_count_for_session(&self, session: &SessionKey) -> usize {
        self.loops_by_lane
            .iter()
            .filter(|(lane, _)| &lane.session == session)
            .flat_map(|(_, list)| list.iter())
            .filter(|sig| sig.state == LoopState::Live)
            .count()
    }

    pub fn live_loops_for_lane(&self, lane: &LaneId) -> Vec<&LoopSignal> {
        self.loops_by_lane
            .get(lane)
            .map(|list| list.iter().filter(|s| s.state == LoopState::Live).collect())
            .unwrap_or_default()
    }

    pub fn session_has_warning(&self, session: &SessionKey) -> bool {
        if self.live_loop_count_for_session(session) > 0 {
            return true;
        }
        if self.session_latest_checks.contains_key(session) {
            return true;
        }
        self.contexts
            .iter()
            .any(|(lane, ctx)| &lane.session == session && ctx.level.is_some())
    }

    pub fn highest_context_for_session(&self, session: &SessionKey) -> Option<&ContextSignal> {
        self.contexts
            .iter()
            .filter(|(lane, _)| &lane.session == session)
            .max_by_key(|(_, ctx)| match ctx.level {
                Some(ContextLevel::Critical) => 2_u8,
                Some(ContextLevel::High) => 1_u8,
                None => 0_u8,
            })
            .map(|(_, ctx)| ctx)
    }
}

pub fn derive_signals<'a>(
    snapshot: &Snapshot,
    ancestry: &Ancestry,
    files: &FileIndex,
    usage_contexts: &BTreeMap<LaneId, ContextFill>,
    settings: &SignalSettings,
    stats_ledger: &mut RunStatsLedger,
    mut output_lookup: impl FnMut(&OutputRef) -> Option<&'a str>,
) -> SignalsProjection {
    let mut projection = SignalsProjection::default();
    let mut all_loops = Vec::new();
    for (lane_id, lane) in &snapshot.lanes {
        let loops = detect_lane_loops(
            snapshot,
            lane_id,
            &lane.rows,
            settings.loop_threshold,
            &mut output_lookup,
        );
        for sig in &loops {
            let sig = Arc::new(sig.clone());
            for row_id in &sig.rows {
                projection
                    .row_to_loop
                    .insert(row_id.clone(), Arc::clone(&sig));
                if let Some(run) = snapshot.tools.get(row_id) {
                    for result in &run.results {
                        projection
                            .row_to_loop
                            .insert(result.clone(), Arc::clone(&sig));
                    }
                }
            }
        }
        if !loops.is_empty() {
            all_loops.extend(loops.iter().cloned());
            projection.loops_by_lane.insert(lane_id.clone(), loops);
        }
        projection
            .model_effort_by_lane
            .insert(lane_id.clone(), derive_model_effort(snapshot, &lane.rows));
    }

    let derived = derive_done_without_checks(snapshot, ancestry, files, settings);
    projection.checks_by_turn = derived.by_turn;
    projection.session_latest_checks = derived.session_latest;

    let (contexts, context_history) = derive_context_signals(snapshot, usage_contexts, settings);
    projection.contexts = contexts;

    stats_ledger.replace_snapshot(snapshot, settings);
    let checks_vec: Vec<_> = projection.checks_by_turn.values().cloned().collect();
    projection.stats = stats_ledger.project(
        &all_loops,
        &checks_vec,
        derived.completed_edits_total,
        &derived.completed_edits_by_provider,
        &context_history,
    );
    projection
}

fn detect_lane_loops<'a>(
    snapshot: &Snapshot,
    lane_id: &LaneId,
    rows: &[RowId],
    threshold: u32,
    output_lookup: &mut impl FnMut(&OutputRef) -> Option<&'a str>,
) -> Vec<LoopSignal> {
    let threshold = threshold.max(2) as usize;
    let lane = snapshot.lanes.get(lane_id);
    let lane_ended = lane
        .and_then(|l| l.current_turn.as_ref())
        .and_then(|t| snapshot.turns.get(t))
        .is_some_and(|t| classify_turn_terminal(snapshot, t) != TurnTerminal::Incomplete);

    struct Pending {
        call_hash: u64,
        result_hash: Option<u64>,
        is_polling: bool,
        tool_name: String,
        target_summary: String,
        rows: Vec<RowId>,
    }

    let mut out = Vec::new();
    let mut current: Option<Pending> = None;

    let flush = |pending: Option<Pending>, state: LoopState, out: &mut Vec<LoopSignal>| {
        if let Some(p) = pending
            && p.rows.len() >= threshold
        {
            out.push(LoopSignal {
                anchor: p.rows[0].clone(),
                lane: lane_id.clone(),
                tool_name: p.tool_name,
                target_summary: p.target_summary,
                rows: p.rows,
                state,
                is_polling: p.is_polling,
            });
        }
    };

    for row_id in rows {
        let Some(row) = snapshot.rows.get(row_id) else {
            continue;
        };
        if row.duplicate_of.is_some() {
            continue;
        }
        match &row.record.kind {
            Kind::ToolCall { name, details, .. } => {
                let Some(call_hash) = normalized_call_hash(snapshot, row, name, details) else {
                    flush(current.take(), LoopState::Historical, &mut out);
                    continue;
                };
                let run = snapshot.tools.get(row_id);
                let resolved =
                    run.filter(|r| r.state == EvidenceState::Resolved && !r.results.is_empty());
                let Some(run) = resolved else {
                    if run.is_some_and(|r| r.state == EvidenceState::Conflicting)
                        || current.as_ref().is_some_and(|p| p.call_hash != call_hash)
                    {
                        flush(current.take(), LoopState::Historical, &mut out);
                    }
                    continue;
                };
                let polling = is_polling_tool(name, details);
                let result_hash = if polling {
                    let Some(hash) = bounded_result_hash(snapshot, run, output_lookup) else {
                        flush(current.take(), LoopState::Historical, &mut out);
                        continue;
                    };
                    Some(hash)
                } else {
                    None
                };

                let extends = current.as_ref().is_some_and(|prev| {
                    prev.call_hash == call_hash && (!polling || prev.result_hash == result_hash)
                });
                if extends {
                    if let Some(prev) = &mut current {
                        prev.rows.push(row_id.clone());
                    }
                } else {
                    flush(current.take(), LoopState::Historical, &mut out);
                    current = Some(Pending {
                        call_hash,
                        result_hash,
                        is_polling: polling,
                        tool_name: name.clone(),
                        target_summary: loop_target_summary(row, name, details),
                        rows: vec![row_id.clone()],
                    });
                }
            }
            Kind::ToolResult { .. } => {
                if snapshot.result_states.get(row_id) == Some(&EvidenceState::Conflicting) {
                    flush(current.take(), LoopState::Historical, &mut out);
                }
            }
            Kind::Message { .. } | Kind::Reasoning { .. } | Kind::Compacted => {
                // Text, reasoning, and compaction do not break an identical-key streak.
            }
            _ => {}
        }
    }
    flush(
        current,
        if lane_ended {
            LoopState::Historical
        } else {
            LoopState::Live
        },
        &mut out,
    );
    out
}

fn is_polling_tool(name: &str, details: &crate::observation::ToolDetails) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "taskoutput" | "bashoutput" | "agentoutput" | "write_stdin" | "wait" | "poll"
    ) || (details.task_id.is_some() && !lower.contains("stop"))
}

fn normalized_call_hash(
    snapshot: &Snapshot,
    row: &Row,
    name: &str,
    details: &crate::observation::ToolDetails,
) -> Option<u64> {
    if details.command.is_none()
        && details.file.is_none()
        && details.label.is_none()
        && details.task_id.is_none()
        && details.related_id.is_none()
    {
        return None;
    }
    // The normalized inputs for file mutation tools omit the proposed contents.
    // A matching path alone is insufficient evidence that two writes were identical.
    if matches!(name, "Edit" | "Write") {
        return None;
    }
    let cwd = details
        .cwd
        .as_deref()
        .or(row.cwd.as_deref())
        .or_else(|| {
            row.turn
                .as_ref()
                .and_then(|t| snapshot.turns.get(t))
                .and_then(|t| t.cwd.as_deref())
        })
        .or_else(|| {
            snapshot
                .lanes
                .get(&row.id.lane)
                .and_then(|l| l.cwd.as_deref())
        });

    let mut hasher = Fnv64::new();
    hasher.str(&name.to_ascii_lowercase());
    if let Some(cmd) = &details.command {
        hasher.str("cmd:");
        hasher.str(&normalize_path_for_key(cwd.unwrap_or(""), None));
        hasher.str(&normalize_command_whitespace(cmd));
    }
    if let Some(file) = &details.file {
        hasher.str("file:");
        hasher.str(&normalize_path_for_key(&file.path, cwd));
        if let Some(op) = &file.operation {
            hasher.str("op:");
            hasher.str(op);
        }
    }
    if let Some(label) = &details.label {
        hasher.str("label:");
        hasher.str(label);
    }
    if let Some(task_id) = &details.task_id {
        hasher.str("task:");
        hasher.str(task_id);
    }
    if let Some(related_id) = &details.related_id {
        hasher.str("rel:");
        hasher.str(related_id);
    }
    if let Some(bg) = details.background {
        hasher.u8(u8::from(bg));
    }
    Some(hasher.finish())
}

fn bounded_result_hash<'a>(
    snapshot: &Snapshot,
    run: &crate::observation::session::ToolRun,
    output_lookup: &mut impl FnMut(&OutputRef) -> Option<&'a str>,
) -> Option<u64> {
    if run.output.is_empty() {
        return None;
    }
    let mut hasher = Fnv64::new();
    for res_id in &run.results {
        if let Some(row) = snapshot.rows.get(res_id)
            && let Kind::ToolResult {
                failed, details, ..
            } = &row.record.kind
        {
            hasher.u8(match failed {
                Some(true) => 2,
                Some(false) => 1,
                None => 0,
            });
            if let Some(status) = &details.status {
                hasher.str(status);
            }
            if let Some(code) = details.exit_code {
                hasher.i64(code);
            }
            if let Some(task) = &details.task_id {
                hasher.str(task);
            }
        }
    }
    let mut remaining = MAX_POLL_HASH_BYTES;
    for out_ref in &run.output {
        let text = output_lookup(out_ref)?;
        let bound = text.floor_char_boundary(text.len().min(remaining));
        hasher.str(&text[..bound]);
        hasher.bytes(&text.len().to_le_bytes());
        remaining -= bound;
    }
    Some(hasher.finish())
}

fn loop_target_summary(row: &Row, name: &str, details: &crate::observation::ToolDetails) -> String {
    let target = details
        .file
        .as_ref()
        .map(|f| normalize_path_for_key(&f.path, row.cwd.as_deref()))
        .or_else(|| details.command.as_deref().map(normalize_command_whitespace))
        .or_else(|| details.task_id.clone())
        .or_else(|| details.label.clone())
        .unwrap_or_default();
    if target.is_empty() {
        name.to_owned()
    } else {
        let short = if target.len() > 64 {
            let end = target.floor_char_boundary(64);
            format!("{}...", &target[..end])
        } else {
            target
        };
        format!("{name} {short}")
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum TurnTerminal {
    Completed,
    Failed,
    Stopped,
    Incomplete,
}

fn classify_turn_terminal(
    snapshot: &Snapshot,
    turn: &crate::observation::session::Turn,
) -> TurnTerminal {
    let mut has_failed = false;
    let mut has_stopped = false;
    let mut has_completed_lifecycle = false;
    for row_id in &turn.rows {
        let Some(row) = snapshot.rows.get(row_id) else {
            continue;
        };
        if let Kind::Lifecycle(event) = &row.record.kind
            && event.task_id.is_none()
        {
            if event.failed == Some(true)
                || event.error.is_some()
                || matches!(event.status.as_deref(), Some("failed" | "api_error"))
            {
                has_failed = true;
            } else if event.stopped == Some(true)
                || matches!(
                    event.status.as_deref(),
                    Some("aborted" | "interrupted" | "stopped")
                )
            {
                has_stopped = true;
            } else if event.finished == Some(true)
                || matches!(
                    event.status.as_deref(),
                    Some("end_turn" | "stop_sequence" | "tool_ends_turn" | "completed")
                )
            {
                has_completed_lifecycle = true;
            }
        }
    }
    if has_failed {
        TurnTerminal::Failed
    } else if has_stopped {
        TurnTerminal::Stopped
    } else if turn.ended.is_some() || has_completed_lifecycle {
        TurnTerminal::Completed
    } else {
        TurnTerminal::Incomplete
    }
}

struct DerivedChecks {
    by_turn: BTreeMap<TurnId, ChecksSignal>,
    session_latest: BTreeMap<SessionKey, ChecksSignal>,
    completed_edits_total: u64,
    completed_edits_by_provider: BTreeMap<Provider, u64>,
}

fn derive_done_without_checks(
    snapshot: &Snapshot,
    ancestry: &Ancestry,
    files: &FileIndex,
    settings: &SignalSettings,
) -> DerivedChecks {
    let mut by_turn = BTreeMap::new();
    let mut session_latest = BTreeMap::new();
    let mut completed_edits_total = 0_u64;
    let mut completed_edits_by_provider = BTreeMap::new();

    let launched_turns: BTreeSet<&TurnId> = ancestry
        .launches
        .values()
        .filter(|l| l.state == EvidenceState::Resolved)
        .filter_map(|l| l.target.as_ref())
        .collect();
    let mut children_by_spawn = BTreeMap::<&RowId, Vec<&LaneId>>::new();
    for (child, edge) in &ancestry.parents {
        if edge.state == EvidenceState::Resolved
            && let Some(spawn) = &edge.spawn
        {
            children_by_spawn.entry(spawn).or_default().push(child);
        }
    }
    let mut edits_by_row = BTreeMap::<&RowId, Vec<_>>::new();
    for action in files.actions() {
        if action.status == FileStatus::Applied
            && matches!(
                action.operation,
                FileOperation::Edit
                    | FileOperation::Add
                    | FileOperation::Delete
                    | FileOperation::Move
            )
            && let Some(anchor) = action.tool.as_ref().or_else(|| action.evidence.first())
        {
            edits_by_row.entry(anchor).or_default().push(action);
        }
    }

    for (session_key, session) in &snapshot.sessions {
        let root_lane_id = LaneId::root(session_key.clone());
        let is_child_thread = ancestry
            .parents
            .get(&root_lane_id)
            .is_some_and(|p| p.state == EvidenceState::Resolved);
        if is_child_thread {
            continue;
        }
        let Some(root_lane) = snapshot.lanes.get(&root_lane_id) else {
            continue;
        };
        let patterns = settings.effective_check_patterns(Some(&session.project));

        for turn_id in &root_lane.turns {
            if launched_turns.contains(turn_id) {
                continue;
            }
            let Some(turn) = snapshot.turns.get(turn_id) else {
                continue;
            };
            if classify_turn_terminal(snapshot, turn) != TurnTerminal::Completed {
                continue;
            }
            let tree_rows =
                collect_root_turn_tree_rows(snapshot, ancestry, &children_by_spawn, turn);
            let mut changed_paths = BTreeSet::new();
            let mut last_edit: Option<(OrderKey, RowId)> = None;
            let mut last_confirmation_by_source = BTreeMap::<SourceKey, &RowId>::new();

            let mut checks_in_turn = Vec::new();
            for row_id in tree_rows {
                if let Some(actions) = edits_by_row.get(row_id) {
                    for action in actions {
                        let changes = std::iter::once(&action.path).chain(action.moved_to.as_ref());
                        let paths: Vec<_> = changes
                            .filter(|path| {
                                let path = path.to_string_lossy();
                                let relative =
                                    normalize_path_for_key(&path, session.cwd.as_deref());
                                !matches_any_glob(&settings.ignore_globs, &relative)
                                    && !matches_any_glob(&settings.ignore_globs, &path)
                            })
                            .collect();
                        if paths.is_empty() {
                            continue;
                        }
                        changed_paths.extend(paths);
                        // The tool remains the visible link. Its result (or explicit applied
                        // file record) establishes when the change was confirmed.
                        for confirmation in &action.evidence {
                            let latest = last_confirmation_by_source
                                .entry(confirmation.source)
                                .or_insert(confirmation);
                            if (confirmation.start, confirmation.ordinal)
                                > (latest.start, latest.ordinal)
                            {
                                *latest = confirmation;
                            }
                        }
                        let confirmation_time = OrderKey {
                            timestamp: action.at,
                            ..row_order_key(snapshot, row_id)
                        };
                        if last_edit
                            .as_ref()
                            .is_none_or(|(best, _)| confirmation_time > *best)
                        {
                            last_edit = Some((confirmation_time, row_id.clone()));
                        }
                    }
                }

                let Some(row) = snapshot.rows.get(row_id) else {
                    continue;
                };
                if row.duplicate_of.is_some() {
                    continue;
                }
                if let Kind::ToolCall { name, details, .. } = &row.record.kind
                    && is_shell_or_exec(name)
                    && let Some(cmd) = details.command.as_deref()
                    && matches_check_pattern(cmd, &patterns)
                    && let Some(run) = snapshot.tools.get(row_id)
                    && run.state == EvidenceState::Resolved
                    && !run.results.is_empty()
                {
                    checks_in_turn.push((
                        row_order_key(snapshot, row_id),
                        row_id.clone(),
                        normalize_command_whitespace(cmd),
                        tool_result_summary(snapshot, &run.results).for_command(cmd),
                    ));
                }
            }
            checks_in_turn.sort_by_key(|a| a.0);

            let Some((_, edit_row)) = last_edit else {
                if checks_in_turn
                    .last()
                    .is_some_and(|(_, _, _, res)| res.check_passed())
                {
                    session_latest.remove(session_key);
                }
                continue;
            };

            completed_edits_total += 1;
            *completed_edits_by_provider
                .entry(session_key.provider)
                .or_insert(0) += 1;

            let latest_check_after = checks_in_turn
                .into_iter()
                .filter(|(check_order, check_row, _, _)| {
                    last_confirmation_by_source.values().all(|edit_row| {
                        order_is_after(
                            check_order,
                            check_row,
                            &row_order_key(snapshot, edit_row),
                            edit_row,
                        )
                    })
                })
                .max_by(|a, b| a.0.cmp(&b.0));

            let outcome = match latest_check_after {
                None => Some(ChecksOutcome::NoChecksAfterEdits {
                    changed_files: changed_paths.len(),
                    last_edit: edit_row,
                }),
                Some((_, check_row, cmd, summary)) => {
                    if summary.is_fail() {
                        Some(ChecksOutcome::LastCheckFailed {
                            command: cmd,
                            exit_code: summary.exit_code,
                            last_edit: edit_row,
                            last_check: check_row,
                        })
                    } else if summary.check_passed() {
                        session_latest.remove(session_key);
                        None
                    } else {
                        Some(ChecksOutcome::CheckResultUnknown {
                            command: cmd,
                            last_edit: edit_row,
                            last_check: check_row,
                        })
                    }
                }
            };
            if let Some(outcome) = outcome {
                let signal = ChecksSignal {
                    root_turn: turn_id.clone(),
                    session: session_key.clone(),
                    outcome,
                    at: turn.ended,
                };
                by_turn.insert(turn_id.clone(), signal.clone());
                session_latest.insert(session_key.clone(), signal);
            }
        }
    }

    DerivedChecks {
        by_turn,
        session_latest,
        completed_edits_total,
        completed_edits_by_provider,
    }
}

fn collect_root_turn_tree_rows<'a>(
    snapshot: &'a Snapshot,
    ancestry: &Ancestry,
    children_by_spawn: &BTreeMap<&RowId, Vec<&LaneId>>,
    root_turn: &'a crate::observation::session::Turn,
) -> BTreeSet<&'a RowId> {
    let mut rows = BTreeSet::new();
    let mut queue: Vec<_> = root_turn.rows.iter().collect();
    while let Some(row) = queue.pop() {
        if !rows.insert(row) {
            continue;
        }
        if let Some(children) = children_by_spawn.get(row) {
            for child in children {
                if let Some(lane) = snapshot.lanes.get(*child) {
                    queue.extend(lane.rows.iter());
                }
            }
        }
        if let Some(launch) = ancestry.launches.get(row)
            && launch.state == EvidenceState::Resolved
            && let Some(target) = &launch.target
            && let Some(turn) = snapshot.turns.get(target)
        {
            queue.extend(turn.rows.iter());
        }
    }
    rows
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct OrderKey {
    timestamp: Option<(i64, u32)>,
    row_fallback: (u64, usize),
}

fn row_order_key(snapshot: &Snapshot, row_id: &RowId) -> OrderKey {
    let timestamp = snapshot.rows.get(row_id).and_then(|row| {
        row.record
            .timestamp
            .as_deref()
            .and_then(timestamp_order_key)
            .or_else(|| {
                if let Kind::Lifecycle(life) = &row.record.kind {
                    let secs = life
                        .status_updated_at
                        .or(life.updated_at)
                        .or(life.started_at)?;
                    i64::try_from(secs)
                        .ok()?
                        .checked_add(UNIX_EPOCH_SECONDS)
                        .map(|s| (s, 0))
                } else {
                    None
                }
            })
    });
    OrderKey {
        timestamp,
        row_fallback: (row_id.start, row_id.ordinal),
    }
}

fn order_is_after(
    check_order: &OrderKey,
    check_row: &RowId,
    edit_order: &OrderKey,
    edit_row: &RowId,
) -> bool {
    if check_row.source == edit_row.source && check_row.generation == edit_row.generation {
        return check_order.row_fallback > edit_order.row_fallback;
    }
    matches!((check_order.timestamp, edit_order.timestamp), (Some(c), Some(e)) if c > e)
}

struct ToolOutcomeSummary {
    exit_code: Option<i64>,
    failed: Option<bool>,
}

impl ToolOutcomeSummary {
    fn is_fail(&self) -> bool {
        self.exit_code.is_some_and(|c| c != 0) || self.failed == Some(true)
    }

    fn check_passed(&self) -> bool {
        !self.is_fail() && self.exit_code == Some(0)
    }

    fn for_command(self, command: &str) -> Self {
        // A shell's aggregate status does not identify the check in
        // a compound command, which can continue after a failure.
        if split_command_segments(command).len() > 1 {
            return Self {
                exit_code: None,
                failed: None,
            };
        }
        self
    }
}

fn tool_result_summary(snapshot: &Snapshot, results: &[RowId]) -> ToolOutcomeSummary {
    let mut exit_code = None;
    let mut failed = None;
    for res_id in results {
        if let Some(row) = snapshot.rows.get(res_id)
            && let Kind::ToolResult {
                failed: row_failed,
                details,
                ..
            } = &row.record.kind
        {
            if let Some(code) = details.exit_code
                && !exit_code.is_some_and(|previous| previous != 0)
            {
                exit_code = Some(code);
            }
            if *row_failed == Some(true) {
                failed = Some(true);
            } else if let Some(status) = details.status.as_deref() {
                match status {
                    "failed" | "error" => failed = Some(true),
                    "completed" | "applied" | "ok" | "passed" | "success" => {
                        failed = failed.or(Some(false));
                    }
                    _ => {}
                }
            } else if *row_failed == Some(false) {
                failed = failed.or(Some(false));
            }
        }
    }
    if exit_code.is_some_and(|c| c != 0) {
        failed = Some(true);
    } else if exit_code == Some(0) && failed.is_none() {
        failed = Some(false);
    }
    ToolOutcomeSummary { exit_code, failed }
}

#[derive(Default)]
struct ContextHistory {
    high: bool,
    critical: bool,
    crossed_this_epoch: bool,
    compactions_after_crossing: u64,
}

impl ContextHistory {
    fn observe(&mut self, level: Option<ContextLevel>) {
        self.high |= level == Some(ContextLevel::High);
        self.critical |= level == Some(ContextLevel::Critical);
        self.crossed_this_epoch |= level.is_some();
    }
}

fn derive_context_signals(
    snapshot: &Snapshot,
    usage_contexts: &BTreeMap<LaneId, ContextFill>,
    settings: &SignalSettings,
) -> (
    BTreeMap<LaneId, ContextSignal>,
    BTreeMap<LaneId, ContextHistory>,
) {
    let mut signals = BTreeMap::new();
    let mut histories = BTreeMap::new();
    for (lane_id, lane) in &snapshot.lanes {
        let is_codex = lane_id.session.provider == Provider::Codex;
        let mut compaction_epoch = 0_u64;
        let mut last_compaction_at = None;
        let mut input_tokens = None;
        let mut capacity = None;
        let mut observed_at = None;
        let mut history = ContextHistory::default();
        let level_of = |fill: &ContextFill| {
            fill.level(
                settings.context_high_percent,
                settings.context_critical_percent,
            )
        };

        // A normalized Codex token-count record can emit usage and the model
        // window as separate rows. Apply both before measuring pressure.
        for record_rows in lane
            .rows
            .chunk_by(|a, b| (a.source, a.generation, a.start) == (b.source, b.generation, b.start))
        {
            let mut sample_changed = false;
            for id in record_rows {
                let Some(row) = snapshot.rows.get(id).filter(|r| r.duplicate_of.is_none()) else {
                    continue;
                };
                let timestamp = || {
                    row.record
                        .timestamp
                        .as_deref()
                        .and_then(timestamp_order_key)
                        .map(|(seconds, _)| seconds - UNIX_EPOCH_SECONDS)
                };
                match &row.record.kind {
                    Kind::Compacted => {
                        compaction_epoch += 1;
                        last_compaction_at = timestamp();
                        history.compactions_after_crossing += u64::from(history.crossed_this_epoch);
                        history.crossed_this_epoch = false;
                        input_tokens = None;
                        observed_at = None;
                    }
                    Kind::Lifecycle(life) if is_codex => {
                        if let Some(window) = life.context_window.filter(|&size| size > 0) {
                            capacity = Some(window);
                            sample_changed = true;
                        }
                    }
                    Kind::Usage(usage) => {
                        let input = if is_codex {
                            matches!(usage.scope.as_deref(), Some("last-response" | "response"))
                                .then_some(usage.input)
                                .flatten()
                        } else {
                            usage.input.map(|input| {
                                input
                                    .saturating_add(usage.cached_input.unwrap_or(0))
                                    .saturating_add(usage.cache_write_input.unwrap_or(0))
                            })
                        };
                        if let Some(input) = input {
                            input_tokens = Some(input);
                            observed_at = timestamp();
                            sample_changed = true;
                        }
                    }
                    _ => {}
                }
            }
            if is_codex && sample_changed {
                let used_percent = context_percent(input_tokens, capacity);
                let level = used_percent.and_then(|percent| {
                    if percent >= f64::from(settings.context_critical_percent) {
                        Some(ContextLevel::Critical)
                    } else if percent >= f64::from(settings.context_high_percent) {
                        Some(ContextLevel::High)
                    } else {
                        None
                    }
                });
                history.observe(level);
            }
        }

        let supplemental = usage_contexts.get(lane_id).filter(|fill| {
            &fill.lane == lane_id
                && (fill.provenance != ContextProvenance::ClaudeRelay
                    || lane_id.session.provider == Provider::Claude && lane_id.agent.is_none())
                && (compaction_epoch == 0
                    || matches!((fill.observed_at, last_compaction_at), (Some(sample), Some(compact)) if sample > compact))
                && (fill.provenance == ContextProvenance::ClaudeRelay || fill.observed_at >= observed_at)
        });
        let cleared_by_compaction =
            compaction_epoch > 0 && input_tokens.is_none() && supplemental.is_none();
        if input_tokens.is_none() && supplemental.is_none() && !cleared_by_compaction {
            continue;
        }
        let fill = supplemental.cloned().unwrap_or_else(|| ContextFill {
            lane: lane_id.clone(),
            input_tokens,
            capacity,
            used_percent: context_percent(input_tokens, capacity),
            approximate: is_codex,
            provenance: match (is_codex, capacity, cleared_by_compaction) {
                (_, _, true) | (true, None, _) => ContextProvenance::Unavailable,
                (true, Some(_), _) => ContextProvenance::CodexLastRequest,
                (false, _, _) => ContextProvenance::ClaudeRecordedRequest,
            },
            observed_at,
            unavailable_reason: if cleared_by_compaction {
                Some("Context cleared after compaction; awaiting next turn sample.")
            } else if is_codex && capacity.is_none() {
                Some("Model context window size is unavailable.")
            } else if !is_codex {
                Some("Capacity unknown without an active Claude status-line relay sample.")
            } else {
                None
            },
        });
        let level = level_of(&fill);
        history.observe(level);
        histories.insert(lane_id.clone(), history);
        signals.insert(
            lane_id.clone(),
            ContextSignal {
                lane: lane_id.clone(),
                fill,
                level,
                compaction_epoch,
                cleared_by_compaction,
            },
        );
    }
    (signals, histories)
}

fn context_percent(input: Option<u64>, capacity: Option<u64>) -> Option<f64> {
    Some(((input? as f64 / capacity? as f64) * 100.0).min(100.0))
}

pub fn derive_model_effort(snapshot: &Snapshot, rows: &[RowId]) -> ObservedModelEffort {
    let mut out = ObservedModelEffort::default();
    for row_id in rows.iter().rev() {
        let Some(row) = snapshot.rows.get(row_id) else {
            continue;
        };
        if row.duplicate_of.is_some() {
            continue;
        }
        let Kind::Session(meta) = &row.record.kind else {
            continue;
        };
        let prov = match row.position.source.class {
            SourceClass::ClaudeChildMetadata => MetadataProvenance::ChildMetadata,
            SourceClass::ClaudeMain | SourceClass::ClaudeChild => MetadataProvenance::Recorded,
            SourceClass::CodexRollout | SourceClass::CodexArchive => {
                if row.turn.is_some() {
                    MetadataProvenance::TurnContext
                } else {
                    // Unscoped settings and pre-turn context share a normalized record shape.
                    MetadataProvenance::Recorded
                }
            }
            _ => MetadataProvenance::Recorded,
        };
        if out.model.is_none()
            && let Some(model) = meta.model.as_deref().filter(|m| !m.trim().is_empty())
        {
            out.model = Some(model.to_owned());
            out.model_provenance = prov;
            out.model_evidence = Some(row_id.clone());
        }
        if out.effort.is_none()
            && let Some(effort) = meta.effort.as_deref().filter(|e| !e.trim().is_empty())
        {
            out.effort = Some(effort.to_owned());
            out.effort_provenance = prov;
            out.effort_evidence = Some(row_id.clone());
        }
        if out.model.is_some() && out.effort.is_some() {
            break;
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchChoice {
    pub parent_lane: LaneId,
    pub spawn_row: RowId,
    pub role: LaunchRole,
    pub started: Option<(i64, u32)>,
    pub session_title: Option<String>,
    pub source_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParentTarget {
    Hidden,
    Unavailable {
        reason: &'static str,
    },
    Single {
        parent_lane: LaneId,
        spawn_row: Option<RowId>,
    },
    Multiple {
        choices: Vec<LaunchChoice>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AncestorSegment {
    pub lane: LaneId,
    pub label: String,
    pub via_spawn: Option<RowId>,
}

pub fn resolve_parent(
    snapshot: &Snapshot,
    ancestry: &Ancestry,
    unavailable: &BTreeMap<SessionKey, &'static str>,
    lane: &LaneId,
) -> ParentTarget {
    if let Some(edge) = ancestry.parents.get(lane) {
        return match (&edge.state, &edge.parent, &edge.spawn) {
            (EvidenceState::Resolved, Some(parent), _)
                if !snapshot.lanes.contains_key(parent)
                    || unavailable.contains_key(&parent.session) =>
            {
                ParentTarget::Unavailable {
                    reason: "Parent source is missing or disabled",
                }
            }
            (EvidenceState::Resolved, Some(parent), Some(spawn)) => {
                if &spawn.lane != parent || !snapshot.rows.contains_key(spawn) {
                    ParentTarget::Unavailable {
                        reason: "Spawning action unavailable",
                    }
                } else {
                    ParentTarget::Single {
                        parent_lane: parent.clone(),
                        spawn_row: Some(spawn.clone()),
                    }
                }
            }
            (EvidenceState::Resolved, Some(_), None) => ParentTarget::Unavailable {
                reason: "Spawning action unavailable",
            },
            _ => ParentTarget::Unavailable {
                reason: parent_issue_reason(edge.reason),
            },
        };
    }

    if lane.agent.is_some() {
        return ParentTarget::Unavailable {
            reason: "Parent session not found yet",
        };
    }

    let launches = ancestry.launches_for_session(&lane.session);
    if !launches.is_empty() {
        let mut resolved = Vec::new();
        let mut unresolved_reason = None;
        for (spawn_row, launch) in launches {
            if launch.state == EvidenceState::Resolved {
                let parent_lane = spawn_row.lane.clone();
                let source_available = snapshot.lanes.contains_key(&parent_lane)
                    && snapshot.rows.contains_key(spawn_row)
                    && !unavailable.contains_key(&parent_lane.session);
                let session_title = snapshot
                    .sessions
                    .get(&parent_lane.session)
                    .and_then(|s| s.title.clone());
                resolved.push(LaunchChoice {
                    parent_lane,
                    spawn_row: spawn_row.clone(),
                    role: launch.role,
                    started: launch.started,
                    session_title,
                    source_available,
                });
            } else {
                unresolved_reason.get_or_insert(parent_issue_reason(launch.reason));
            }
        }
        if resolved.len() == 1 {
            let only = resolved.pop().expect("single resolved launch");
            if !only.source_available {
                return ParentTarget::Unavailable {
                    reason: "Parent source is missing or disabled",
                };
            }
            return ParentTarget::Single {
                parent_lane: only.parent_lane,
                spawn_row: Some(only.spawn_row),
            };
        }
        if resolved.len() > 1 {
            return ParentTarget::Multiple { choices: resolved };
        }
        return ParentTarget::Unavailable {
            reason: unresolved_reason.unwrap_or("Launch not verified"),
        };
    }

    ParentTarget::Hidden
}

pub fn ancestor_chain(
    snapshot: &Snapshot,
    ancestry: &Ancestry,
    unavailable: &BTreeMap<SessionKey, &'static str>,
    lane: &LaneId,
) -> Vec<AncestorSegment> {
    let mut chain = Vec::new();
    let mut visited = BTreeSet::new();
    let mut cursor = lane.clone();
    for _ in 0..16 {
        if !visited.insert(cursor.clone()) {
            break;
        }
        let label = lane_display_label(snapshot, &cursor);
        let mut via_spawn = None;
        let next_parent = match resolve_parent(snapshot, ancestry, unavailable, &cursor) {
            ParentTarget::Single {
                parent_lane,
                spawn_row,
            } => {
                via_spawn = spawn_row;
                Some(parent_lane)
            }
            ParentTarget::Multiple { .. }
            | ParentTarget::Hidden
            | ParentTarget::Unavailable { .. } => None,
        };
        chain.push(AncestorSegment {
            lane: cursor,
            label,
            via_spawn,
        });
        let Some(parent) = next_parent else {
            break;
        };
        cursor = parent;
    }
    chain.reverse();
    chain
}

fn lane_display_label(snapshot: &Snapshot, lane: &LaneId) -> String {
    if let Some(l) = snapshot.lanes.get(lane) {
        for row_id in l.rows.iter().rev() {
            if let Some(row) = snapshot.rows.get(row_id)
                && let Kind::Session(meta) = &row.record.kind
                && let Some(name) = meta.title.as_deref().or(meta.agent_type.as_deref())
            {
                return name.to_owned();
            }
        }
    }
    if let Some(agent) = &lane.agent {
        return agent.clone();
    }
    snapshot
        .sessions
        .get(&lane.session)
        .and_then(|s| s.title.clone())
        .unwrap_or_else(|| match lane.session.provider {
            Provider::Claude => "Claude main".to_owned(),
            Provider::Codex => "Codex main".to_owned(),
        })
}

fn parent_issue_reason(issue: Option<AncestryIssue>) -> &'static str {
    match issue {
        Some(AncestryIssue::MissingParent) => "Parent session not found yet",
        Some(AncestryIssue::MissingSpawn) => "Spawning action unavailable",
        Some(AncestryIssue::ConflictingSpawn) => "Conflicting spawning actions",
        Some(AncestryIssue::CyclicAncestry) => "Cyclic parent relationship",
        Some(AncestryIssue::ConflictingDepth) => "Conflicting recorded agent depths",
        Some(AncestryIssue::MissingStartup) => "Launch not verified",
        Some(AncestryIssue::ConflictingStartup) => "Conflicting launch evidence",
        Some(AncestryIssue::ConflictingTask) => "Conflicting task evidence",
        Some(AncestryIssue::MissingWorkdir) => "Launch working directory unrecorded",
        Some(AncestryIssue::WorkdirMismatch) => "Recorded working directories differ",
        Some(AncestryIssue::MissingInterval) => "Launch time unrecorded",
        Some(AncestryIssue::StaleCandidate) => "Recorded source changed",
        Some(AncestryIssue::MissingRollout) => "Session rollout missing",
        Some(AncestryIssue::AmbiguousRollout) => "Several session rollouts match",
        Some(AncestryIssue::AmbiguousTurn) => "Several turns match launch",
        Some(AncestryIssue::ClaimedTurn) => "Several launches claim this turn",
        Some(AncestryIssue::UnverifiedHome) => "Provider home unverified",
        None => "Parent session not found yet",
    }
}

fn is_shell_or_exec(name: &str) -> bool {
    matches!(
        name,
        "Bash" | "Command" | "exec_command" | "shell" | "shell_command"
    )
}

pub fn matches_check_pattern(command: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    for segment in split_command_segments(command) {
        let seg_tokens = tokenize_segment(&segment);
        if seg_tokens.is_empty() {
            continue;
        }
        // Skip leading environment variable assignments like `RUST_LOG=info cargo test`.
        let mut idx = 0;
        while idx < seg_tokens.len() && is_env_assignment(&seg_tokens[idx]) {
            idx += 1;
        }
        let tokens = &seg_tokens[idx..];
        if tokens.is_empty() {
            continue;
        }
        for pattern in patterns {
            let pat_tokens = tokenize_segment(pattern);
            if pat_tokens.is_empty() {
                continue;
            }
            if tokens_match_pattern(tokens, &pat_tokens) {
                return true;
            }
        }
    }
    false
}

fn is_env_assignment(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn tokens_match_pattern(cmd: &[String], pat: &[String]) -> bool {
    if token_prefix_matches(cmd, pat) {
        return true;
    }
    // Handle `pnpm --filter pkg test`, `cargo +nightly test`, `python -m pytest`, `npx vitest`.
    if pat.len() == 1
        && cmd.len() >= 2
        && matches!(
            cmd[0].to_ascii_lowercase().as_str(),
            "npx" | "pnpx" | "bunx"
        )
        && cmd[1].eq_ignore_ascii_case(&pat[0])
    {
        return true;
    }
    if pat.len() == 1
        && cmd.len() >= 3
        && cmd[0].to_ascii_lowercase().starts_with("python")
        && cmd[1] == "-m"
        && cmd[2].eq_ignore_ascii_case(&pat[0])
    {
        return true;
    }
    if pat.len() < 2 || !cmd[0].eq_ignore_ascii_case(&pat[0]) {
        return false;
    }
    let tool = cmd[0].to_ascii_lowercase();
    let mut args = &cmd[1..];
    while let Some(flag) = args.first() {
        let skip = match tool.as_str() {
            "cargo" if flag.starts_with('+') && flag.len() > 1 => 1,
            "npm" | "pnpm"
                if matches!(
                    flag.as_str(),
                    "--filter" | "--prefix" | "--workspace" | "-F" | "-w"
                ) =>
            {
                2
            }
            "npm" | "pnpm"
                if ["--filter=", "--prefix=", "--workspace="]
                    .iter()
                    .any(|prefix| flag.starts_with(prefix)) =>
            {
                1
            }
            _ => break,
        };
        let Some(remaining) = args.get(skip..) else {
            return false;
        };
        args = remaining;
    }
    token_prefix_matches(args, &pat[1..])
}

fn token_prefix_matches(cmd: &[String], pat: &[String]) -> bool {
    cmd.get(..pat.len()).is_some_and(|prefix| {
        prefix
            .iter()
            .zip(pat)
            .all(|(actual, expected)| actual.eq_ignore_ascii_case(expected))
    })
}

fn split_command_segments(command: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == '\\' && q == '"' {
                current.push(ch);
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            } else {
                if ch == q {
                    quote = None;
                }
                current.push(ch);
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            current.push(ch);
        } else if ch == ';' || ch == '\n' {
            segments.push(std::mem::take(&mut current));
        } else if (ch == '&' || ch == '|') && chars.peek() == Some(&ch) {
            chars.next();
            segments.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    if !current.trim().is_empty() {
        segments.push(current);
    }
    segments
}

fn tokenize_segment(segment: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in segment.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else if ch.is_ascii_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

pub fn matches_any_glob(globs: &[String], path: &str) -> bool {
    let normalized = normalize_slashes(path);
    globs
        .iter()
        .any(|g| !g.trim().is_empty() && glob_match(&normalize_slashes(g.trim()), &normalized))
}

fn normalize_slashes(raw: &str) -> String {
    let s = raw.replace('\\', "/");
    s.strip_prefix("./").unwrap_or(&s).to_owned()
}

fn glob_match(pattern: &str, path: &str) -> bool {
    let pat_segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let path_segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    match_segments(&pat_segs, &path_segs)
}

fn match_segments(pat: &[&str], path: &[&str]) -> bool {
    let (m, n) = (pat.len(), path.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;
    for i in 1..=m {
        if pat[i - 1] == "**" {
            dp[i][0] = dp[i - 1][0];
        }
    }
    for i in 1..=m {
        for j in 1..=n {
            if pat[i - 1] == "**" {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if seg_match(pat[i - 1], path[j - 1]) {
                dp[i][j] = dp[i - 1][j - 1];
            }
        }
    }
    dp[m][n]
}

fn seg_match(pat: &str, seg: &str) -> bool {
    let p: Vec<u8> = pat.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let s: Vec<u8> = seg.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let (m, n) = (p.len(), s.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;
    for i in 1..=m {
        if p[i - 1] == b'*' {
            dp[i][0] = dp[i - 1][0];
        }
    }
    for i in 1..=m {
        for j in 1..=n {
            if p[i - 1] == b'*' {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if p[i - 1] == b'?' || p[i - 1] == s[j - 1] {
                dp[i][j] = dp[i - 1][j - 1];
            }
        }
    }
    dp[m][n]
}

fn normalize_command_whitespace(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut quote = None;
    let mut pending_space = false;
    let mut escaped = false;
    for ch in input.trim().chars() {
        if escaped {
            output.push(ch);
            escaped = false;
            continue;
        }
        if quote.is_none() && ch.is_whitespace() {
            if ch == '\n' {
                output.push(ch);
                pending_space = false;
            } else {
                pending_space = !output.ends_with('\n');
            }
            continue;
        }
        if pending_space {
            output.push(' ');
            pending_space = false;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
        } else if quote == Some(ch) {
            quote = None;
        } else if matches!(ch, '\'' | '"') && quote.is_none() {
            quote = Some(ch);
        }
        output.push(ch);
    }
    output
}

fn normalize_path_for_key(raw: &str, cwd: Option<&str>) -> String {
    let raw = normalize_slashes(raw);
    let cwd = cwd.map(normalize_slashes);
    let windows = |path: &str| path.as_bytes().get(1) == Some(&b':') || path.starts_with("//");
    let case_insensitive = windows(&raw) || cwd.as_deref().is_some_and(windows);
    let lexical = |path: &str| {
        let path = path.strip_prefix("//?/").unwrap_or(path);
        let rooted = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
        let prefix = if path.starts_with("//") {
            "//"
        } else if path.starts_with('/') {
            "/"
        } else {
            ""
        };
        let mut components = Vec::new();
        for part in path.split('/').filter(|part| !matches!(*part, "" | ".")) {
            if part == ".."
                && components
                    .last()
                    .is_some_and(|p: &&str| *p != ".." && !p.ends_with(':'))
            {
                components.pop();
            } else if part != ".." || !rooted {
                components.push(part);
            }
        }
        let path = format!("{prefix}{}", components.join("/"));
        if case_insensitive {
            path.to_ascii_lowercase()
        } else {
            path
        }
    };
    let Some(cwd) = cwd else { return lexical(&raw) };
    let rooted = raw.starts_with('/') || windows(&raw);
    let cwd = lexical(&cwd);
    let path = lexical(&if rooted { raw } else { format!("{cwd}/{raw}") });
    path.strip_prefix(cwd.trim_end_matches('/'))
        .and_then(|suffix| {
            if suffix.is_empty() {
                Some(".")
            } else {
                suffix.strip_prefix('/')
            }
        })
        .map_or(path.clone(), str::to_owned)
}

struct Fnv64(u64);

impl Fnv64 {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn u8(&mut self, byte: u8) {
        self.0 ^= u64::from(byte);
        self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
    }

    fn i64(&mut self, val: i64) {
        self.bytes(&val.to_le_bytes());
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.u8(byte);
        }
    }

    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
        self.u8(0xff);
    }

    fn finish(self) -> u64 {
        self.0
    }
}
