use std::collections::{BTreeMap, BTreeSet};

use super::super::super::{Kind, Provider, RootKind, SessionKey, SourceClass, StartupEvidence};
use super::super::{EvidenceState, LaneId, Row, RowId, Snapshot, TurnId, TurnKey};
use super::command::{Invocation, invocation};
use super::{AncestryIssue as Issue, CodexThread, Launch, LaunchEvidence, LaunchRole, Parentage};
use super::{path_key, recorded_path, result_details, same_cwd, time};

type Time = (i64, u32);
type Links = BTreeMap<RowId, Launch>;

#[derive(Default)]
struct ClaudeEvidence<'a> {
    starts: BTreeMap<(&'a SessionKey, &'a str), Vec<&'a Row>>,
    calls_by_task: BTreeMap<(&'a SessionKey, &'a str), BTreeSet<&'a RowId>>,
    tasks_by_call: BTreeMap<(&'a LaneId, &'a str), BTreeSet<&'a str>>,
    tasks: BTreeMap<(&'a SessionKey, &'a str), Vec<&'a Row>>,
}

impl<'a> ClaudeEvidence<'a> {
    fn index(snapshot: &'a Snapshot) -> Self {
        let mut index = Self::default();
        for row in snapshot.rows.values() {
            let lane = &row.id.lane;
            if lane.session.provider != Provider::Claude || row.duplicate_of.is_some() {
                continue;
            }
            match &row.record.kind {
                Kind::Startup { .. } | Kind::StartupConflict => {
                    if let Some(call) = row.record.parent_id.as_deref() {
                        index
                            .starts
                            .entry((&lane.session, call))
                            .or_default()
                            .push(row);
                    }
                }
                Kind::Lifecycle(lifecycle)
                    if lifecycle.task_id.is_some()
                        && matches!(
                            row.position.source.class,
                            SourceClass::ClaudeMain | SourceClass::ClaudeChild
                        ) =>
                {
                    let task = lifecycle.task_id.as_deref().expect("task status has an ID");
                    if let Some(call) = lifecycle.tool_use_id.as_deref() {
                        index
                            .tasks_by_call
                            .entry((lane, call))
                            .or_default()
                            .insert(task);
                    }
                    index
                        .tasks
                        .entry((&lane.session, task))
                        .or_default()
                        .push(row);
                }
                _ => {}
            }
        }
        for (call, run) in &snapshot.tools {
            if call.lane.session.provider != Provider::Claude {
                continue;
            }
            for result in run.results.iter().filter_map(|id| snapshot.rows.get(id)) {
                if let Some(task) =
                    result_details(result).and_then(|details| details.task_id.as_deref())
                {
                    index
                        .calls_by_task
                        .entry((&call.lane.session, task))
                        .or_default()
                        .insert(call);
                }
            }
        }
        index
    }
}

struct Rollout<'a> {
    header: &'a Row,
}

struct Resolver<'a> {
    snapshot: &'a Snapshot,
    claude: ClaudeEvidence<'a>,
    rollouts: BTreeMap<&'a str, Vec<Rollout<'a>>>,
    parents: &'a BTreeMap<LaneId, Parentage>,
}

pub(super) fn resolve(
    snapshot: &Snapshot,
    codex: &BTreeMap<SessionKey, CodexThread<'_>>,
    parents: &BTreeMap<LaneId, Parentage>,
) -> Links {
    let claude = ClaudeEvidence::index(snapshot);
    let mut rollouts = BTreeMap::<&str, Vec<Rollout<'_>>>::new();
    for (session, thread) in codex {
        if matches!(session.scope, RootKind::Observation(_)) {
            continue;
        }
        for header in &thread.headers {
            if header.position.source.class == SourceClass::CodexRollout {
                rollouts
                    .entry(&session.id)
                    .or_default()
                    .push(Rollout { header });
            }
        }
    }
    let resolver = Resolver {
        snapshot,
        claude,
        rollouts,
        parents,
    };
    let mut links = BTreeMap::new();
    for row in snapshot.rows.values() {
        if !matches!(
            row.position.source.class,
            SourceClass::ClaudeMain | SourceClass::ClaudeChild
        ) || row.duplicate_of.is_some()
        {
            continue;
        }
        let Kind::ToolCall {
            call_id: Some(call),
            name,
            details,
        } = &row.record.kind
        else {
            continue;
        };
        if name != "Bash" {
            continue;
        }
        let Some(invocation) = details.command.as_deref().and_then(invocation) else {
            continue;
        };
        let mut launch = Launch {
            state: EvidenceState::Unmatched,
            target: None,
            task_id: None,
            evidence: None,
            startup_rows: Vec::new(),
            role: invocation.role,
            started: time(row),
            reason: None,
        };
        let outcome = resolver.launch(row, call, &invocation, &mut launch);
        match outcome {
            Ok(turn) => {
                launch.state = EvidenceState::Resolved;
                launch.target = Some(turn);
            }
            Err(issue) => invalidate(&mut launch, issue),
        }
        links.insert(row.id.clone(), launch);
    }
    reject_competing_links(&mut links);
    links
}

fn invalidate(launch: &mut Launch, issue: Issue) {
    launch.state = match issue {
        Issue::ConflictingSpawn
        | Issue::ConflictingStartup
        | Issue::ConflictingTask
        | Issue::WorkdirMismatch
        | Issue::StaleCandidate
        | Issue::AmbiguousRollout
        | Issue::AmbiguousTurn
        | Issue::ClaimedTurn => EvidenceState::Conflicting,
        _ => EvidenceState::Unmatched,
    };
    launch.target = None;
    launch.reason = Some(issue);
}

fn reject_competing_links(links: &mut Links) {
    let mut turns = BTreeMap::<TurnId, usize>::new();
    let mut tasks = BTreeMap::<(SessionKey, String), usize>::new();
    for (row, launch) in links.iter() {
        if let Some(turn) = &launch.target {
            *turns.entry(turn.clone()).or_default() += 1;
        }
        if let Some(task) = &launch.task_id {
            *tasks
                .entry((row.lane.session.clone(), task.clone()))
                .or_default() += 1;
        }
    }
    for (row, launch) in links {
        if launch
            .task_id
            .as_ref()
            .is_some_and(|task| tasks[&(row.lane.session.clone(), task.clone())] > 1)
        {
            invalidate(launch, Issue::ConflictingTask);
        } else if launch.target.as_ref().is_some_and(|turn| turns[turn] > 1) {
            invalidate(launch, Issue::ClaimedTurn);
        }
    }
}

impl Resolver<'_> {
    fn launch(
        &self,
        row: &Row,
        call: &str,
        invocation: &Invocation,
        launch: &mut Launch,
    ) -> Result<TurnId, Issue> {
        if invocation.override_home {
            return Err(Issue::UnverifiedHome);
        }
        let start = launch.started.ok_or(Issue::MissingInterval)?;
        let Kind::ToolCall { details, .. } = &row.record.kind else {
            unreachable!("Bash call")
        };
        let results: Vec<_> = match self.snapshot.tools.get(&row.id) {
            Some(run) if run.state == EvidenceState::Conflicting => {
                return Err(Issue::ConflictingSpawn);
            }
            Some(run) => run
                .results
                .iter()
                .filter_map(|id| self.snapshot.rows.get(id))
                .collect(),
            None => Vec::new(),
        };
        let association = self.claude.bind(row, call, &results, start, launch)?;
        let (thread, startup) = association.thread(invocation)?;
        launch.evidence = Some(startup);
        let ends_at = association.finished.ok_or(Issue::MissingInterval)?;
        if ends_at < start {
            return Err(Issue::StaleCandidate);
        }
        let cwd = details.cwd.as_deref().or(row.cwd.as_deref());
        let background: Vec<_> = results
            .iter()
            .filter_map(|result| result_details(result)?.cwd.as_deref())
            .map(|value| recorded_path(value, None).ok_or(Issue::MissingWorkdir))
            .collect::<Result<_, _>>()?;
        if let Some(first) = background.first()
            && background
                .iter()
                .skip(1)
                .any(|path| path_key(path) != path_key(first))
        {
            return Err(Issue::WorkdirMismatch);
        }
        let base = cwd
            .and_then(|cwd| recorded_path(cwd, None))
            .or_else(|| background.first().cloned());
        let command_cwd = match &invocation.cd {
            Some(directory) => {
                Some(recorded_path(directory, base.as_deref()).ok_or(Issue::MissingWorkdir)?)
            }
            None => base.clone(),
        };
        let workdir = match &invocation.workdir {
            Some(directory) => recorded_path(directory, command_cwd.as_deref()),
            None => command_cwd.clone(),
        }
        .ok_or(Issue::MissingWorkdir)?;
        if !background.iter().all(|observed| {
            [
                base.as_deref(),
                command_cwd.as_deref(),
                Some(workdir.as_path()),
            ]
            .into_iter()
            .flatten()
            .any(|expected| path_key(expected) == path_key(observed))
        }) || association
            .cwd
            .iter()
            .any(|cwd| !same_cwd(&workdir, Some(cwd)))
        {
            return Err(Issue::WorkdirMismatch);
        }

        let rollout = match self.rollouts.get(thread).map(Vec::as_slice) {
            Some([rollout]) => rollout,
            Some(_) => return Err(Issue::AmbiguousRollout),
            None => return Err(Issue::MissingRollout),
        };
        let lane = &rollout.header.id.lane;
        let Kind::Session(metadata) = &rollout.header.record.kind else {
            unreachable!("rollout header")
        };
        if self.parents.contains_key(lane)
            || metadata.parent_thread.is_some()
            || metadata.parent_conflict
            || metadata.source.as_deref() == Some("subagent")
        {
            return Err(Issue::ConflictingSpawn);
        }
        let created = time(rollout.header).ok_or(Issue::MissingInterval)?;
        match invocation.role {
            LaunchRole::Fresh => {
                if created < start || created > ends_at {
                    return Err(Issue::StaleCandidate);
                }
                if !metadata.source.as_deref().is_some_and(|source| {
                    ["cli", "exec", "codex_exec"]
                        .iter()
                        .any(|kind| source.eq_ignore_ascii_case(kind))
                }) {
                    return Err(Issue::MissingRollout);
                }
                if !same_cwd(&workdir, metadata.cwd.as_deref()) {
                    return Err(Issue::WorkdirMismatch);
                }
            }
            LaunchRole::Resume if created > start => return Err(Issue::StaleCandidate),
            LaunchRole::Resume => {}
        }
        let lower = start.max(created);
        let mut starts = BTreeMap::<&TurnId, BTreeMap<Time, Option<&str>>>::new();
        let scope = self.snapshot.lanes.get(lane).ok_or(Issue::MissingRollout)?;
        for row in scope
            .rows
            .iter()
            .filter_map(|id| self.snapshot.rows.get(id))
        {
            if row.id.source != rollout.header.id.source
                || row.id.generation != rollout.header.id.generation
                || row.id.start <= rollout.header.id.start
                || row.duplicate_of.is_some()
            {
                continue;
            }
            let (Some(turn), Kind::Lifecycle(lifecycle)) = (&row.turn, &row.record.kind) else {
                continue;
            };
            let TurnKey::Native(native) = &turn.key else {
                continue;
            };
            if lifecycle.status.as_deref() != Some("running")
                || row.record.turn_id.as_ref() != Some(native)
            {
                continue;
            }
            let Some(started) = lifecycle_start(row, lifecycle.started_at) else {
                continue;
            };
            let cwd = self
                .snapshot
                .turns
                .get(turn)
                .and_then(|turn| turn.cwd.as_deref())
                .or(row.cwd.as_deref())
                .or(metadata.cwd.as_deref());
            starts.entry(turn).or_default().insert(started, cwd);
        }
        let mut target = None;
        let mut different_cwd = false;
        for (turn, starts) in starts {
            let Some((_, cwd)) = starts.range(lower..=ends_at).next() else {
                continue;
            };
            if same_cwd(&workdir, *cwd) {
                if starts.len() != 1 || target.replace(turn).is_some() {
                    return Err(Issue::AmbiguousTurn);
                }
            } else {
                different_cwd = true;
            }
        }
        target.cloned().ok_or(if different_cwd {
            Issue::WorkdirMismatch
        } else {
            Issue::StaleCandidate
        })
    }
}

fn lifecycle_start(row: &Row, unix: Option<u64>) -> Option<Time> {
    // R1A compares RFC3339 dates from year 1. A provider start is epoch seconds.
    let envelope = time(row);
    match unix {
        Some(unix) => {
            let seconds = i64::try_from(unix).ok()?.checked_add(62_135_596_800)?;
            // Use the event's fractional precision when its second corroborates the start.
            Some(
                envelope
                    .filter(|observed| observed.0 == seconds)
                    .unwrap_or((seconds, 0)),
            )
        }
        None => envelope,
    }
}

#[derive(Default)]
struct Association<'a> {
    thread: Option<&'a str>,
    startup: Option<StartupEvidence>,
    cwd: BTreeSet<&'a str>,
    finished: Option<Time>,
}

impl Association<'_> {
    fn bound(&mut self, time: Option<Time>) {
        if let Some(time) = time {
            self.finished = Some(self.finished.map_or(time, |existing| existing.min(time)));
        }
    }

    fn thread<'a>(
        &'a self,
        invocation: &'a Invocation,
    ) -> Result<(&'a str, LaunchEvidence), Issue> {
        if matches!((self.thread, invocation.thread.as_deref()), (Some(observed), Some(expected)) if observed != expected)
        {
            return Err(Issue::ConflictingStartup);
        }
        if let (Some(thread), Some(startup)) = (self.thread, self.startup)
            && (startup != StartupEvidence::JsonThreadStarted || invocation.json)
        {
            return Ok((thread, LaunchEvidence::Startup(startup)));
        }
        invocation
            .thread
            .as_deref()
            .map(|thread| (thread, LaunchEvidence::ResumeArgument))
            .ok_or(Issue::MissingStartup)
    }
}

impl<'a> ClaudeEvidence<'a> {
    fn bind(
        &self,
        row: &Row,
        call: &str,
        results: &[&Row],
        start: Time,
        launch: &mut Launch,
    ) -> Result<Association<'a>, Issue> {
        let lane = &row.id.lane;
        let result_tasks: BTreeSet<_> = results
            .iter()
            .filter_map(|row| result_details(row)?.task_id.as_deref())
            .collect();
        let notifications = self.tasks_by_call.get(&(lane, call));
        let tasks: BTreeSet<_> = result_tasks
            .iter()
            .copied()
            .chain(notifications.into_iter().flatten().copied())
            .collect();
        if tasks.len() > 1 {
            return Err(Issue::ConflictingTask);
        }
        let mut association = Association::default();
        let task = tasks.first().copied();
        if let Some(task) = task {
            launch.task_id = Some(task.to_owned());
            if self
                .calls_by_task
                .get(&(&lane.session, task))
                .is_some_and(|calls| calls.iter().any(|id| **id != row.id))
            {
                return Err(Issue::ConflictingTask);
            }
            for status in self.tasks.get(&(&lane.session, task)).into_iter().flatten() {
                let Kind::Lifecycle(lifecycle) = &status.record.kind else {
                    continue;
                };
                let owner = lifecycle.tool_use_id.as_deref();
                if owner.is_some_and(|owner| owner != call) {
                    return Err(Issue::ConflictingTask);
                }
                if (status.id.lane == *lane || owner == Some(call))
                    && matches!(
                        lifecycle.status.as_deref(),
                        Some("completed" | "failed" | "interrupted" | "aborted")
                    )
                {
                    let ended = time(status);
                    if ended.is_some_and(|ended| ended < start) {
                        return Err(Issue::StaleCandidate);
                    }
                    association.bound(ended);
                }
            }
        } else {
            for result in results {
                if result_details(result)
                    .is_some_and(|details| details.status.as_deref() != Some("scheduled"))
                {
                    association.bound(time(result));
                }
            }
        }
        let mut task_file = None;
        for &evidence in self
            .starts
            .get(&(&lane.session, call))
            .into_iter()
            .flatten()
        {
            match evidence.position.source.class {
                SourceClass::ClaudeTask
                    if evidence.id.lane == *lane && !result_tasks.is_empty() =>
                {
                    if task_file
                        .replace(evidence.id.source)
                        .is_some_and(|old| old != evidence.id.source)
                    {
                        return Err(Issue::ConflictingTask);
                    }
                }
                SourceClass::ClaudeMain | SourceClass::ClaudeChild
                    if results.iter().any(|result| {
                        result.id.source == evidence.id.source
                            && result.id.generation == evidence.id.generation
                            && result.id.start == evidence.id.start
                    }) =>
                {
                    association.bound(time(evidence))
                }
                _ => continue,
            }
            launch.startup_rows.push(evidence.id.clone());
            match &evidence.record.kind {
                Kind::StartupConflict => return Err(Issue::ConflictingStartup),
                Kind::Startup {
                    thread_id,
                    evidence,
                    cwd,
                } => {
                    if association
                        .thread
                        .replace(thread_id)
                        .is_some_and(|old| old != thread_id)
                    {
                        return Err(Issue::ConflictingStartup);
                    }
                    if association
                        .startup
                        .is_none_or(|prior| strength(*evidence) > strength(prior))
                    {
                        association.startup = Some(*evidence);
                    }
                    association.cwd.extend(cwd.as_deref());
                }
                _ => unreachable!("indexed startup evidence"),
            }
        }
        Ok(association)
    }
}

fn strength(evidence: StartupEvidence) -> u8 {
    match evidence {
        StartupEvidence::LauncherMarker => 3,
        StartupEvidence::NativeStartup => 2,
        StartupEvidence::JsonThreadStarted => 1,
    }
}
