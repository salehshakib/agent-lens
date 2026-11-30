use std::collections::{BTreeMap, BTreeSet};

use super::super::codex::timestamp_order_key;
use super::super::{
    CatalogEntry, Change, Envelope, Kind, Page, Provider, Record, Role, SourceClass,
};
use super::{
    ApprovedProjects, EvidenceState, Lane, LaneId, OutputRef, ProjectId, Row, RowId, Session,
    SessionKey, Snapshot, SourceKey, ToolRun, Turn, TurnId, TurnKey,
};

const OUTPUT_LIMIT: usize = 256 * 1024;
const UNIX_EPOCH: i64 = 62_135_596_800;

#[derive(Default)]
struct Source {
    generation: u64,
    active: bool,
    records: BTreeMap<(u64, usize), Envelope>,
}

/// Materialize only sources the caller has requested from its observer. Use a
/// new model when replacing the observer, whose source keys are local to it.
#[derive(Default)]
pub struct SessionModel {
    sources: BTreeMap<SourceKey, Source>,
    catalog: BTreeMap<SessionKey, CatalogEntry>,
}

impl SessionModel {
    pub fn replace_catalog(&mut self, catalog: &[CatalogEntry]) {
        self.catalog = catalog
            .iter()
            .map(|entry| (entry.key.clone(), entry.clone()))
            .collect();
    }

    pub fn apply_change(&mut self, change: Change) {
        let (key, generation, active) = match change {
            Change::Added { source, generation } | Change::Updated { source, generation } => {
                (source, generation, true)
            }
            Change::Invalidated { source, generation } => (source, generation, false),
        };
        let source = self.sources.entry(key).or_default();
        if generation > source.generation || (generation == source.generation && !active) {
            *source = Source {
                generation,
                active,
                ..Source::default()
            };
        }
        if matches!(change, Change::Updated { .. })
            && key.class == SourceClass::ClaudeTask
            && generation == source.generation
        {
            source.records.clear();
        }
    }

    /// Ingest a page as an atomic batch. A reread of the same byte range is
    /// idempotent. A newer page can arrive before its observer Added event.
    /// Read Claude task updates from cursor zero to replace their startup evidence.
    pub fn ingest_page(&mut self, key: SourceKey, page: Page) -> bool {
        let mut incoming = BTreeMap::new();
        for envelope in page.records {
            let at = &envelope.position;
            if at.source != key
                || at.generation != page.generation
                || at.start >= at.end
                || at.end > page.next
                || incoming.insert((at.start, at.ordinal), envelope).is_some()
            {
                return false;
            }
        }
        let source = self.sources.entry(key).or_default();
        if page.generation < source.generation
            || (page.generation == source.generation && !source.active)
        {
            return false;
        }
        if page.generation > source.generation {
            *source = Source {
                generation: page.generation,
                active: true,
                records: incoming,
            };
        } else if key.class == SourceClass::ClaudeTask {
            source.records = incoming;
        } else {
            if incoming
                .iter()
                .any(|(position, row)| source.records.get(position).is_some_and(|old| old != row))
            {
                return false;
            }
            source.records.append(&mut incoming);
        }
        true
    }

    fn envelope(&self, id: &RowId) -> Option<&Envelope> {
        let source = self.sources.get(&id.source)?;
        if !source.active || source.generation != id.generation {
            return None;
        }
        let envelope = source.records.get(&(id.start, id.ordinal))?;
        (envelope.session == id.lane.session && envelope.lane == id.lane.agent).then_some(envelope)
    }

    pub fn has_row(&self, id: &RowId) -> bool {
        self.envelope(id).is_some()
    }

    pub fn output(&self, reference: &OutputRef) -> Option<&str> {
        let envelope = self.envelope(&reference.row)?;
        let Kind::ToolResult {
            text: Some(text), ..
        } = &envelope.record.kind
        else {
            return None;
        };
        (envelope.position.end == reference.end)
            .then(|| &text[..text.floor_char_boundary(OUTPUT_LIMIT.min(text.len()))])
    }

    pub fn snapshot(&self, approved: &ApprovedProjects) -> Snapshot {
        let mut snapshot = Snapshot::default();
        let mut lanes = BTreeMap::<LaneId, Vec<RowId>>::new();
        for id in self.catalog.keys() {
            lanes.entry(LaneId::root(id.clone())).or_default();
        }
        for source in self.sources.values() {
            for envelope in source.records.values() {
                let lane = LaneId {
                    session: envelope.session.clone(),
                    agent: envelope.lane.clone(),
                };
                let id = RowId::at(lane.clone(), &envelope.position);
                lanes.entry(LaneId::root(lane.session.clone())).or_default();
                lanes.entry(lane).or_default().push(id.clone());
                snapshot.rows.insert(
                    id.clone(),
                    Row {
                        id,
                        position: envelope.position.clone(),
                        record: without_output(&envelope.record),
                        cwd: None,
                        turn: None,
                        turn_state: EvidenceState::Unmatched,
                        current_branch: None,
                        duplicate_of: None,
                    },
                );
            }
        }

        let mut projects = BTreeMap::new();
        for (id, mut rows) in lanes {
            rows.sort_unstable();
            let entry = self.catalog.get(&id.session);
            let initial_cwd = lane_cwd(&snapshot, &id, &rows)
                .or_else(|| snapshot.sessions.get(&id.session)?.cwd.clone())
                .or_else(|| entry?.cwd.clone());
            if id.agent.is_none() {
                let project = match initial_cwd.as_deref() {
                    Some(cwd) => projects
                        .entry(cwd.to_owned())
                        .or_insert_with(|| match approved.project(&id.session, Some(cwd)) {
                            ProjectId::Unresolved(_) => None,
                            project => Some(project),
                        })
                        .clone()
                        .unwrap_or_else(|| ProjectId::Unresolved(id.session.clone())),
                    None => approved.project(&id.session, None),
                };
                let title = session_title(&snapshot, &id.session, &rows, entry);
                snapshot.sessions.insert(
                    id.session.clone(),
                    Session {
                        id: id.session.clone(),
                        project,
                        cwd: initial_cwd.clone(),
                        title,
                        lanes: Vec::new(),
                    },
                );
            }
            let mut lane = Lane {
                id: id.clone(),
                cwd: initial_cwd,
                rows,
                turns: Vec::new(),
                current_turn: None,
            };
            match id.session.provider {
                Provider::Claude => claude_turns(&mut snapshot, &mut lane),
                Provider::Codex => codex_turns(&mut snapshot, &mut lane),
            }
            snapshot
                .sessions
                .get_mut(&id.session)
                .expect("root lane")
                .lanes
                .push(id.clone());
            snapshot.lanes.insert(id, lane);
        }

        deduplicate_native(&mut snapshot, self);
        pair_tools(&mut snapshot, self);
        reconcile_codex_items(&mut snapshot);
        for lane in snapshot.lanes.values() {
            for id in &lane.rows {
                if let Some(turn) = &snapshot.rows[id].turn {
                    snapshot
                        .turns
                        .get_mut(turn)
                        .expect("known turn")
                        .rows
                        .push(id.clone());
                }
            }
        }
        snapshot
    }
}

fn without_output(record: &Record) -> Record {
    let Kind::ToolResult {
        call_id,
        failed,
        details,
        ..
    } = &record.kind
    else {
        return record.clone();
    };
    Record {
        timestamp: record.timestamp.clone(),
        id: record.id.clone(),
        parent_id: record.parent_id.clone(),
        turn_id: record.turn_id.clone(),
        root_turn_id: record.root_turn_id.clone(),
        response_id: record.response_id.clone(),
        block_index: record.block_index,
        kind: Kind::ToolResult {
            call_id: call_id.clone(),
            text: None,
            failed: *failed,
            details: details.clone(),
        },
    }
}

fn lane_cwd(snapshot: &Snapshot, lane: &LaneId, rows: &[RowId]) -> Option<String> {
    let cwd = |id: &RowId| match &snapshot.rows[id].record.kind {
        Kind::Session(meta) => meta.cwd.clone(),
        _ => None,
    };
    if lane.session.provider == Provider::Codex {
        return rows
            .iter()
            .filter(|id| snapshot.rows[*id].record.id.as_ref() == Some(&lane.session.id))
            .find_map(cwd);
    }
    rows.iter().find_map(cwd)
}

fn session_title(
    snapshot: &Snapshot,
    session: &SessionKey,
    rows: &[RowId],
    entry: Option<&CatalogEntry>,
) -> Option<String> {
    if session.provider == Provider::Codex
        && let Some(title) = entry.and_then(|entry| entry.title.as_ref())
    {
        // The observer has already applied the scoped advisory-index precedence.
        return Some(title.clone());
    }
    let title = rows
        .iter()
        .rev()
        .find_map(|id| match &snapshot.rows[id].record.kind {
            Kind::Session(meta) => meta.title.clone(),
            Kind::Index { title } => title.clone(),
            _ => None,
        });
    title
        .or_else(|| entry?.title.clone())
        .or_else(|| {
            rows.iter()
                .find_map(|id| match &snapshot.rows[id].record.kind {
                    Kind::Message {
                        role: Role::User,
                        text,
                        ..
                    } => text
                        .lines()
                        .map(str::trim)
                        .find(|line| !line.is_empty())
                        .map(|line| line.chars().take(160).collect()),
                    _ => None,
                })
        })
        .or_else(|| {
            rows.iter()
                .rev()
                .find_map(|id| match &snapshot.rows[id].record.kind {
                    Kind::Session(meta) => meta.fallback_title.clone(),
                    _ => None,
                })
        })
}

fn blank_turn(id: &TurnId, cwd: Option<String>) -> Turn {
    Turn {
        id: id.clone(),
        parent: None,
        parent_state: EvidenceState::Unmatched,
        rows: Vec::new(),
        cwd,
        started: None,
        ended: None,
    }
}

fn remember_turn(snapshot: &mut Snapshot, lane: &mut Lane, id: &TurnId) {
    snapshot.turns.entry(id.clone()).or_insert_with(|| {
        lane.turns.push(id.clone());
        blank_turn(id, lane.cwd.clone())
    });
}

fn recorded_time(record: &Record) -> Option<(i64, u32)> {
    record.timestamp.as_deref().and_then(timestamp_order_key)
}

fn unix_time(value: Option<u64>) -> Option<(i64, u32)> {
    let seconds = i64::try_from(value?).ok()?.checked_add(UNIX_EPOCH)?;
    Some((seconds, 0))
}

fn local_row_cwd(row: &Row) -> Option<&str> {
    match &row.record.kind {
        Kind::Session(meta) => meta.cwd.as_deref(),
        Kind::ToolCall { details, .. } | Kind::ToolResult { details, .. } => details.cwd.as_deref(),
        _ => None,
    }
}

#[derive(Clone, Default)]
struct ClaudeNode {
    parent: Option<String>,
    prompt: Option<TurnId>,
    conflict: bool,
}

#[derive(Clone)]
enum Resolution {
    Turn(Box<TurnId>),
    Missing,
    Conflict,
}

impl Resolution {
    fn parts(self) -> (Option<TurnId>, EvidenceState) {
        match self {
            Self::Turn(id) => (Some(*id), EvidenceState::Resolved),
            Self::Missing => (None, EvidenceState::Unmatched),
            Self::Conflict => (None, EvidenceState::Conflicting),
        }
    }
}

fn claude_transcript(id: &RowId) -> bool {
    matches!(
        id.source.class,
        SourceClass::ClaudeMain | SourceClass::ClaudeChild
    )
}

fn claude_parent_row(row: &Row) -> bool {
    claude_transcript(&row.id)
        && !matches!(
            row.record.kind,
            Kind::File(_) | Kind::Startup { .. } | Kind::StartupConflict
        )
}

fn claude_turns(snapshot: &mut Snapshot, lane: &mut Lane) {
    let rows = lane.rows.clone();
    let mut nodes = BTreeMap::<String, ClaudeNode>::new();
    let mut prompts = BTreeMap::new();
    let mut leaf = None;
    for id in &rows {
        let row = &snapshot.rows[id];
        if !claude_parent_row(row) {
            continue;
        }
        if let Kind::Session(meta) = &row.record.kind
            && meta.leaf_id.is_some()
        {
            leaf.clone_from(&meta.leaf_id);
        }
        let prompt = matches!(
            row.record.kind,
            Kind::Message {
                role: Role::User,
                ..
            }
        );
        let key = row.record.id.clone().or_else(|| row.record.turn_id.clone());
        let turn = prompt.then(|| {
            prompts
                .entry((id.source, id.start))
                .or_insert_with(|| TurnId {
                    lane: lane.id.clone(),
                    key: key.map_or_else(|| TurnKey::Prompt(id.clone()), TurnKey::Native),
                })
                .clone()
        });
        if let Some(native) = &row.record.id {
            let node = nodes.entry(native.clone()).or_insert_with(|| ClaudeNode {
                parent: row.record.parent_id.clone(),
                ..ClaudeNode::default()
            });
            node.conflict |= node.parent != row.record.parent_id;
            if turn.is_some() {
                node.prompt.clone_from(&turn);
            }
        }
        if let Some(turn) = turn {
            remember_turn(snapshot, lane, &turn);
        }
    }

    let branch = claude_branch(leaf.as_deref(), &nodes);
    let mut resolved = BTreeMap::new();
    let mut current = BTreeMap::<SourceKey, TurnId>::new();
    let mut cwd = BTreeMap::<SourceKey, String>::new();
    for id in &rows {
        let row = snapshot.rows.get_mut(id).expect("lane row");
        if !claude_transcript(id)
            || matches!(
                row.record.kind,
                Kind::Startup { .. } | Kind::StartupConflict
            )
        {
            row.cwd.clone_from(&lane.cwd);
            continue;
        }
        let prompt = prompts.get(&(id.source, id.start));
        let ancestry = if claude_parent_row(row) {
            row.record.id.as_deref().or(row.record.parent_id.as_deref())
        } else {
            row.record.parent_id.as_deref()
        };
        let mut resolution = claude_ancestor(ancestry, &nodes, &mut resolved);
        if let Some(prompt) = prompt {
            current.insert(id.source, prompt.clone());
            if !matches!(resolution, Resolution::Conflict) {
                resolution = Resolution::Turn(Box::new(prompt.clone()));
            }
        } else if matches!(resolution, Resolution::Missing)
            && row.record.parent_id.is_none()
            && let Some(turn) = current.get(&id.source)
        {
            resolution = Resolution::Turn(Box::new(turn.clone()));
        }
        (row.turn, row.turn_state) = resolution.parts();
        row.current_branch = ancestry.and_then(|id| branch.as_ref()?.classify(id));

        let direct = local_row_cwd(row).map(str::to_owned);
        if let Kind::Session(_) = row.record.kind
            && let Some(direct) = &direct
        {
            cwd.insert(id.source, direct.clone());
        }
        let turn = row
            .turn
            .as_ref()
            .and_then(|key| snapshot.turns.get_mut(key));
        if let Some(turn) = turn {
            if let Kind::Session(_) = row.record.kind
                && let Some(direct) = &direct
            {
                turn.cwd.clone_from(&Some(direct.clone()));
            }
            if prompt.is_some() {
                turn.started = turn.started.or_else(|| recorded_time(&row.record));
                if turn.cwd.is_none() {
                    turn.cwd = cwd.get(&id.source).cloned();
                }
                let parent =
                    claude_ancestor(row.record.parent_id.as_deref(), &nodes, &mut resolved);
                (turn.parent, turn.parent_state) = parent.parts();
                if row.record.parent_id.is_none() {
                    turn.parent_state = EvidenceState::Resolved;
                }
            }
            if matches!(&row.record.kind, Kind::Lifecycle(event)
                if matches!(event.status.as_deref(), Some("end_turn" | "stop_sequence" | "aborted" | "interrupted" | "tool_ends_turn")))
            {
                turn.ended = turn.ended.max(recorded_time(&row.record));
            }
            row.cwd = direct.or_else(|| turn.cwd.clone());
        } else {
            row.cwd = direct;
        }
        if row.cwd.is_none() {
            row.cwd = cwd.get(&id.source).cloned().or_else(|| lane.cwd.clone());
        }
    }
    reject_turn_cycles(snapshot, &lane.turns);
    lane.current_turn = match leaf {
        Some(leaf) if branch.is_some() => {
            claude_ancestor(Some(&leaf), &nodes, &mut resolved)
                .parts()
                .0
        }
        Some(_) => None,
        None => claude_unique_tip(snapshot, lane),
    };
}

fn claude_ancestor(
    start: Option<&str>,
    nodes: &BTreeMap<String, ClaudeNode>,
    resolved: &mut BTreeMap<String, Resolution>,
) -> Resolution {
    let mut visited = BTreeSet::new();
    let mut cursor = start;
    let resolution = loop {
        let Some(id) = cursor else {
            break Resolution::Missing;
        };
        if let Some(cached) = resolved.get(id) {
            break cached.clone();
        }
        let Some(node) = nodes.get(id) else {
            break Resolution::Missing;
        };
        if node.conflict || !visited.insert(id) {
            break Resolution::Conflict;
        }
        if let Some(turn) = &node.prompt {
            break Resolution::Turn(Box::new(turn.clone()));
        }
        cursor = node.parent.as_deref();
    };
    for id in visited {
        resolved.insert(id.to_owned(), resolution.clone());
    }
    resolution
}

struct Branch<'a> {
    nodes: BTreeSet<&'a str>,
    complete: bool,
}

impl Branch<'_> {
    fn classify(&self, id: &str) -> Option<bool> {
        if self.nodes.contains(id) {
            Some(true)
        } else {
            self.complete.then_some(false)
        }
    }
}

fn claude_branch<'a>(
    leaf: Option<&'a str>,
    nodes: &'a BTreeMap<String, ClaudeNode>,
) -> Option<Branch<'a>> {
    let mut cursor = Some(leaf?);
    let mut visited = BTreeSet::new();
    while let Some(id) = cursor {
        let Some(node) = nodes.get(id) else { break };
        if node.conflict || !visited.insert(id) {
            return None;
        }
        cursor = node.parent.as_deref();
    }
    (!visited.is_empty()).then_some(Branch {
        nodes: visited,
        complete: cursor.is_none(),
    })
}

fn claude_unique_tip(snapshot: &Snapshot, lane: &Lane) -> Option<TurnId> {
    let parents: BTreeSet<_> = lane
        .turns
        .iter()
        .filter_map(|id| snapshot.turns[id].parent.as_ref())
        .collect();
    let mut tips = lane.turns.iter().filter(|id| !parents.contains(id));
    let tip = tips.next()?;
    tips.next().is_none().then(|| tip.clone())
}

fn codex_turns(snapshot: &mut Snapshot, lane: &mut Lane) {
    let mut parents = BTreeMap::<TurnId, BTreeSet<TurnId>>::new();
    let mut open = BTreeSet::new();
    let mut terminal = BTreeSet::new();
    let mut previous_source = None;
    let mut cwd = lane.cwd.clone();
    for id in lane.rows.clone() {
        if previous_source != Some(id.source) {
            previous_source = Some(id.source);
            open.clear();
            terminal.clear();
            cwd.clone_from(&lane.cwd);
        }
        let row = &snapshot.rows[&id];
        let event = match &row.record.kind {
            Kind::Lifecycle(event) => Some(event.clone()),
            _ => None,
        };
        let running = event
            .as_ref()
            .is_some_and(|event| event.status.as_deref() == Some("running"));
        let direct = local_row_cwd(row).map(str::to_owned);
        let metadata = matches!(row.record.kind, Kind::Session(_));
        let thread_metadata = metadata && row.record.turn_id.is_none();
        if thread_metadata && direct.is_some() {
            cwd.clone_from(&direct);
        }
        let own_turn = |key| TurnId {
            lane: lane.id.clone(),
            key,
        };
        let turn = if let Some(native) = &row.record.turn_id {
            Some(own_turn(TurnKey::Native(native.clone())))
        } else if running {
            Some(own_turn(TurnKey::Prompt(id.clone())))
        } else if !thread_metadata && open.len() == 1 {
            open.first().cloned()
        } else {
            None
        };
        let at = recorded_time(&row.record);
        let parent = row
            .record
            .parent_id
            .clone()
            .map(|native| own_turn(TurnKey::Native(native)));
        if let Some(key) = &turn {
            remember_turn(snapshot, lane, key);
            let model = snapshot.turns.get_mut(key).expect("known turn");
            if metadata && direct.is_some() || model.cwd.is_none() {
                model.cwd = direct.clone().or_else(|| cwd.clone());
            }
            if let Some(event) = event {
                let start = unix_time(event.started_at).or(if running { at } else { None });
                model.started = model.started.or(start);
                if running {
                    if !terminal.contains(key) {
                        open.insert(key.clone());
                    }
                    lane.current_turn = Some(key.clone());
                    if let Some(parent) = parent {
                        parents.entry(key.clone()).or_default().insert(parent);
                    }
                } else if event.finished == Some(true) {
                    model.ended = model.ended.max(unix_time(event.updated_at).or(at));
                    open.remove(key);
                    terminal.insert(key.clone());
                }
            }
        }
        let row = snapshot.rows.get_mut(&id).expect("lane row");
        row.turn_state = if turn.is_some() {
            EvidenceState::Resolved
        } else if open.len() > 1 && !thread_metadata {
            EvidenceState::Conflicting
        } else {
            EvidenceState::Unmatched
        };
        row.cwd = direct
            .or_else(|| snapshot.turns.get(turn.as_ref()?)?.cwd.clone())
            .or_else(|| cwd.clone());
        row.turn = turn;
    }
    for (child, choices) in parents {
        let parent = choices
            .first()
            .filter(|parent| snapshot.turns.contains_key(*parent));
        let turn = snapshot.turns.get_mut(&child).expect("known turn");
        if choices.len() > 1 {
            turn.parent_state = EvidenceState::Conflicting;
        } else if parent.is_some() {
            turn.parent = parent.cloned();
            turn.parent_state = EvidenceState::Resolved;
        }
    }
    reject_turn_cycles(snapshot, &lane.turns);
    if lane.current_turn.is_none() && lane.turns.len() == 1 {
        lane.current_turn = lane.turns.first().cloned();
    }
}

fn reject_turn_cycles(snapshot: &mut Snapshot, turns: &[TurnId]) {
    let mut checked = BTreeSet::new();
    let mut conflicting = BTreeSet::new();
    for start in turns {
        let mut visited = BTreeSet::new();
        let mut cursor = Some(start);
        while let Some(id) = cursor {
            if conflicting.contains(id) || !visited.insert(id) {
                conflicting.extend(visited.iter().copied());
                break;
            }
            if checked.contains(id) {
                break;
            }
            cursor = snapshot.turns.get(id).and_then(|turn| turn.parent.as_ref());
        }
        checked.extend(visited);
    }
    let conflicting: Vec<_> = conflicting.into_iter().cloned().collect();
    for id in conflicting {
        let turn = snapshot.turns.get_mut(&id).expect("known turn");
        turn.parent = None;
        turn.parent_state = EvidenceState::Conflicting;
    }
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct NativeFacet<'a> {
    lane: &'a LaneId,
    turn: Option<&'a TurnId>,
    native: &'a str,
    block: Option<u64>,
    ordinal: usize,
}

fn deduplicate_native(snapshot: &mut Snapshot, model: &SessionModel) {
    let mut native = BTreeMap::<NativeFacet<'_>, Vec<&RowId>>::new();
    let mut duplicates = Vec::new();
    for (id, row) in &snapshot.rows {
        let Some(native_id) = row.record.id.as_deref() else {
            continue;
        };
        if matches!(
            row.record.kind,
            Kind::Startup { .. } | Kind::StartupConflict
        ) || id.lane.session.provider == Provider::Codex && row.turn.is_none()
        {
            continue;
        }
        let candidates = native
            .entry(NativeFacet {
                lane: &id.lane,
                turn: row.turn.as_ref(),
                native: native_id,
                block: row.record.block_index,
                ordinal: id.ordinal,
            })
            .or_default();
        let record = &model.envelope(id).expect("materialized row").record;
        let same = candidates.iter().find(|other| {
            let previous = &model.envelope(other).expect("materialized row").record;
            previous.kind == record.kind
                && previous.parent_id == record.parent_id
                && previous.turn_id == record.turn_id
                && previous.root_turn_id == record.root_turn_id
                && previous.response_id == record.response_id
                && (id.lane.session.provider == Provider::Codex
                    || previous.timestamp == record.timestamp)
        });
        if let Some(same) = same {
            duplicates.push((id.clone(), (*same).clone()));
        } else {
            candidates.push(id);
        }
    }
    for (duplicate, winner) in duplicates {
        snapshot
            .rows
            .get_mut(&duplicate)
            .expect("materialized row")
            .duplicate_of = Some(winner);
    }
}

fn same_frame(call: &RowId, result: &RowId) -> bool {
    call.source == result.source
        && call.generation == result.generation
        && call.start == result.start
}

fn compatible_call(call: &Row, result: &Row) -> bool {
    let Kind::ToolResult { details, .. } = &result.record.kind else {
        return false;
    };
    match result.id.lane.session.provider {
        Provider::Claude => details.related_id.as_ref().map_or_else(
            || call.id.lane == result.id.lane,
            |owner| call.record.id.as_ref() == Some(owner),
        ),
        Provider::Codex => {
            call.id.lane == result.id.lane
                && (match (&call.turn, &result.turn, &result.record.turn_id) {
                    (Some(call), Some(result), Some(_)) => call == result,
                    _ => call.id.source == result.id.source || same_frame(&call.id, &result.id),
                })
        }
    }
}

fn pair_tools(snapshot: &mut Snapshot, model: &SessionModel) {
    let mut index = BTreeMap::<(SessionKey, String), Vec<RowId>>::new();
    let mut results = Vec::new();
    for (id, row) in &snapshot.rows {
        if row.duplicate_of.is_some() {
            continue;
        }
        match &row.record.kind {
            Kind::ToolCall { call_id, .. } => {
                snapshot.tools.insert(
                    id.clone(),
                    ToolRun {
                        call: id.clone(),
                        results: Vec::new(),
                        output: Vec::new(),
                        state: EvidenceState::Unmatched,
                    },
                );
                if let Some(native) = call_id {
                    index
                        .entry((id.lane.session.clone(), native.clone()))
                        .or_default()
                        .push(id.clone());
                }
            }
            Kind::ToolResult { call_id, .. } => results.push((id.clone(), call_id.clone())),
            _ => {}
        }
    }

    for (id, native) in results {
        let result = &snapshot.rows[&id];
        let candidates = native.and_then(|native| index.get(&(id.lane.session.clone(), native)));
        let matches: Vec<_> = candidates
            .into_iter()
            .flatten()
            .filter(|call| compatible_call(&snapshot.rows[*call], result))
            .collect();
        let exact = matches.iter().copied().find(|call| same_frame(call, &id));
        let owner = exact.or_else(|| (matches.len() == 1).then(|| matches[0]));
        let state = match owner {
            Some(call) if contradictory_turns(&snapshot.rows[call], result) => {
                snapshot
                    .tools
                    .get_mut(call)
                    .expect("materialized tool")
                    .state = EvidenceState::Conflicting;
                EvidenceState::Conflicting
            }
            Some(call) => {
                attach_result(snapshot, model, call, &id);
                EvidenceState::Resolved
            }
            None if matches.len() > 1 => {
                for call in matches {
                    snapshot
                        .tools
                        .get_mut(call)
                        .expect("materialized tool")
                        .state = EvidenceState::Conflicting;
                }
                EvidenceState::Conflicting
            }
            None => EvidenceState::Unmatched,
        };
        snapshot.result_states.insert(id, state);
    }

    for run in snapshot.tools.values_mut() {
        if run.results.is_empty() {
            continue;
        }
        if conflicting_results(&snapshot.rows, &run.results) {
            run.state = EvidenceState::Conflicting;
        }
        if run.state == EvidenceState::Conflicting {
            run.output.clear();
            for result in &run.results {
                snapshot.result_states.insert(result.clone(), run.state);
            }
        }
    }

    for row in snapshot.rows.values() {
        if let Some(winner) = &row.duplicate_of
            && let Some(state) = snapshot.result_states.get(winner)
        {
            snapshot.result_states.insert(row.id.clone(), *state);
        }
    }
}

fn contradictory_turns(call: &Row, result: &Row) -> bool {
    call.id.lane.session.provider == Provider::Claude
        && result.record.parent_id.is_some()
        && call.id.lane == result.id.lane
        && matches!((&call.turn, &result.turn), (Some(call), Some(result)) if call != result)
}

fn attach_result(snapshot: &mut Snapshot, model: &SessionModel, call: &RowId, id: &RowId) {
    let call_row = &snapshot.rows[call];
    let call_cwd = call_row.cwd.clone();
    let turn = call_row.turn.clone();
    let result = snapshot.rows.get_mut(id).expect("materialized result");
    if turn.is_some() {
        result.turn = turn;
        result.turn_state = EvidenceState::Resolved;
    }
    if local_row_cwd(result).is_none() && call_cwd.is_some() {
        result.cwd = call_cwd;
    }
    let reference = OutputRef {
        row: id.clone(),
        end: result.position.end,
    };
    let run = snapshot.tools.get_mut(call).expect("materialized tool");
    run.results.push(id.clone());
    if run.state != EvidenceState::Conflicting {
        run.state = EvidenceState::Resolved;
    }
    if model.output(&reference).is_some() {
        run.output.push(reference);
    }
}

fn conflicting_results(rows: &BTreeMap<RowId, Row>, results: &[RowId]) -> bool {
    let mut children = BTreeSet::new();
    let mut tasks = BTreeSet::new();
    let mut outcomes = BTreeSet::new();
    let mut codes = BTreeSet::new();
    for id in results {
        if let Kind::ToolResult {
            details, failed, ..
        } = &rows[id].record.kind
        {
            children.extend(details.child_id.as_ref());
            tasks.extend(details.task_id.as_ref());
            if details.status.as_deref() != Some("scheduled") {
                outcomes.extend(*failed);
                codes.extend(details.exit_code);
            }
        }
    }
    children.len() > 1 || tasks.len() > 1 || outcomes.len() > 1 || codes.len() > 1
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Representation {
    Completed,
    Response,
    Fallback,
}

fn verified_codex_turn(row: &Row) -> Option<&TurnId> {
    let turn = row.turn.as_ref()?;
    (row.id.lane.session.provider == Provider::Codex && matches!(turn.key, TurnKey::Native(_)))
        .then_some(turn)
}

fn usable_content(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains("[redacted]") && !text.ends_with('…')
}

fn frame(id: &RowId) -> (SourceKey, u64, u64) {
    (id.source, id.generation, id.start)
}

fn reconcile_codex_items(snapshot: &mut Snapshot) {
    let mut attachments = BTreeSet::new();
    let mut files = BTreeMap::new();
    for row in snapshot.rows.values() {
        match &row.record.kind {
            Kind::Attachment { .. } => {
                attachments.insert(frame(&row.id));
            }
            Kind::File(file) => files
                .entry(frame(&row.id))
                .or_insert_with(Vec::new)
                .push(file),
            _ => {}
        }
    }

    let mut messages = BTreeMap::<_, Vec<_>>::new();
    let mut tools = BTreeMap::<_, Vec<_>>::new();
    for row in snapshot.rows.values() {
        let Some(turn) = verified_codex_turn(row) else {
            continue;
        };
        if row.duplicate_of.is_some() {
            continue;
        }
        match &row.record.kind {
            Kind::Message { role, text, phase } if usable_content(text) => {
                let (role, mut phase_key) = match role {
                    Role::User => (0, ""),
                    Role::Assistant => (1, phase.as_deref().unwrap_or("")),
                    Role::Agent => continue,
                };
                let kind = if phase.as_deref() == Some("fallback") {
                    phase_key = "";
                    Representation::Fallback
                } else if role == 0 && attachments.contains(&frame(&row.id)) {
                    Representation::Completed
                } else {
                    Representation::Response
                };
                messages
                    .entry((turn, role, text.trim()))
                    .or_default()
                    .push((kind, &row.id, phase_key));
            }
            Kind::ToolCall { name, details, .. } => {
                let run = &snapshot.tools[&row.id];
                if run.state == EvidenceState::Conflicting {
                    continue;
                }
                let completed = run.results.iter().any(|id| same_frame(&row.id, id));
                let (kind, signature) = match (name.as_str(), completed) {
                    ("Command", true) | ("exec_command" | "shell" | "shell_command", false) => {
                        let Some(command) =
                            details.command.as_deref().filter(|s| usable_content(s))
                        else {
                            continue;
                        };
                        (
                            if completed {
                                Representation::Completed
                            } else {
                                Representation::Response
                            },
                            ToolSignature::Command(command.trim()),
                        )
                    }
                    ("File change", true) | ("apply_patch", false) => {
                        let Some(signature) =
                            file_signature(files.get(&frame(&row.id)).map(Vec::as_slice))
                        else {
                            continue;
                        };
                        (
                            if completed {
                                Representation::Completed
                            } else {
                                Representation::Response
                            },
                            ToolSignature::Patch(signature),
                        )
                    }
                    _ => continue,
                };
                let cwd = row
                    .cwd
                    .as_deref()
                    .and_then(|cwd| super::paths::recorded_path(cwd, None))
                    .map(|path| super::paths::path_key(&path));
                let Some(cwd) = cwd else { continue };
                tools
                    .entry((turn, cwd, signature))
                    .or_default()
                    .push((kind, &row.id));
            }
            _ => {}
        }
    }

    let mut aliases = BTreeMap::new();
    for candidates in messages.values_mut() {
        if candidates.len() < 2 {
            continue;
        }
        candidates.sort_unstable();
        let (kind, winner, phase) = candidates[0];
        if kind == Representation::Fallback
            || candidates.windows(2).any(|pair| pair[0].0 == pair[1].0)
            || !matches!(phase, "" | "final_answer")
        {
            continue;
        }
        for (_, duplicate, _) in &candidates[1..] {
            aliases.insert((*duplicate).clone(), winner.clone());
        }
    }
    let mut tool_aliases = Vec::new();
    for candidates in tools.values_mut() {
        candidates.sort_unstable();
        let [
            (Representation::Completed, completed),
            (Representation::Response, response),
        ] = candidates.as_slice()
        else {
            continue;
        };
        let combined: Vec<_> = snapshot.tools[*completed]
            .results
            .iter()
            .chain(&snapshot.tools[*response].results)
            .cloned()
            .collect();
        if !conflicting_results(&snapshot.rows, &combined) {
            let (response, completed) = ((*response).clone(), (*completed).clone());
            aliases.insert(response.clone(), completed.clone());
            tool_aliases.push((response, completed));
        }
    }
    for row in snapshot.rows.values_mut() {
        if let Some(winner) = aliases.get(row.duplicate_of.as_ref().unwrap_or(&row.id)) {
            row.duplicate_of = Some(winner.clone());
        }
    }
    for (response, completed) in tool_aliases {
        let alias = snapshot.tools.remove(&response).expect("response tool");
        let winner = snapshot.tools.get_mut(&completed).expect("completed tool");
        winner.results.extend(alias.results);
        winner.results.sort_unstable();
        winner.output.extend(alias.output);
        winner.output.sort_unstable_by(|a, b| a.row.cmp(&b.row));
    }
}

type FileSignature<'a> = (
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    HistoricalContent<'a>,
);

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum ToolSignature<'a> {
    Command(&'a str),
    Patch(Vec<FileSignature<'a>>),
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum HistoricalContent<'a> {
    Sides(&'a str, &'a str),
    Patch(&'a str),
}

fn file_signature<'a>(
    files: Option<&[&'a super::super::FileEvidence]>,
) -> Option<Vec<FileSignature<'a>>> {
    let mut signature = files?
        .iter()
        .map(|file| {
            let content = match (
                file.before.as_deref(),
                file.after.as_deref(),
                file.patch.as_deref(),
            ) {
                (Some(before), Some(after), _) => HistoricalContent::Sides(before, after),
                (_, _, Some(patch)) if usable_content(patch) => HistoricalContent::Patch(patch),
                _ => return None,
            };
            Some((
                file.path.as_str(),
                file.operation.as_deref(),
                file.moved_to.as_deref(),
                content,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    signature.sort_unstable();
    Some(signature)
}
