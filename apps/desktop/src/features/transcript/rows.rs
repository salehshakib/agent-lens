use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use agent_lens_runtime::observation::session::{
    DiffCompleteness, EvidenceState, LaneId, ProjectId, Row, RowId, Snapshot, TurnId,
};
use agent_lens_runtime::observation::{Kind, Lifecycle, Role, SourceKey, ToolDetails};
use agent_lens_runtime::signals::{ChecksOutcome, ChecksSignal, LoopSignal, LoopState};
use agent_lens_ui::chrome::{SessionItemProps, sidebar_session_item};
use agent_lens_ui::components::{
    AgentState, SessionActivity, agent_row, assistant_row, badge, button, caption, disclosure_row,
    label, list_row, tool_row, user_row,
};
use agent_lens_ui::tokens::Tokens;
use rune::{El, Tx, col, el, row};

use super::super::inspection::{self, accounts};
use super::super::projects::{
    lane_title,
    shared::{Action, Detail, Page, Projection, brand, stable_key},
};
use super::{Workspace, row_key};

const MESSAGE_BYTES: usize = 8192;
const MESSAGE_LINES: usize = 60;

#[derive(Default)]
struct ScopedLanes<'a> {
    full: BTreeSet<&'a LaneId>,
    turns: BTreeMap<&'a LaneId, BTreeSet<&'a TurnId>>,
}

impl ScopedLanes<'_> {
    fn includes(&self, row: &Row) -> bool {
        self.full.contains(&row.id.lane)
            || row.turn.as_ref().is_some_and(|turn| {
                self.turns
                    .get(&row.id.lane)
                    .is_some_and(|allowed| allowed.contains(turn))
            })
    }
}

fn timeline_scope<'a>(projection: &'a Projection, selected: &'a LaneId) -> ScopedLanes<'a> {
    let mut scope = ScopedLanes::default();
    scope.full.insert(selected);
    loop {
        let mut changed = false;
        for (child, edge) in &projection.ancestry.parents {
            if edge.state == EvidenceState::Resolved
                && (edge
                    .parent
                    .as_ref()
                    .is_some_and(|parent| scope.full.contains(parent))
                    || edge
                        .spawn
                        .as_ref()
                        .and_then(|id| projection.snapshot.rows.get(id))
                        .is_some_and(|row| scope.includes(row)))
            {
                changed |= scope.full.insert(child);
            }
        }
        for (spawn, launch) in &projection.ancestry.launches {
            if launch.state == EvidenceState::Resolved
                && let Some(target) = &launch.target
                && !scope.full.contains(&target.lane)
                && projection
                    .snapshot
                    .rows
                    .get(spawn)
                    .is_some_and(|row| scope.includes(row))
            {
                changed |= scope.turns.entry(&target.lane).or_default().insert(target);
            }
        }
        if !changed {
            return scope;
        }
    }
}

pub(crate) fn build_rows(projection: &Projection, selected: &LaneId, page: Page) -> Vec<RowId> {
    build_rows_with_filter(projection, selected, page, false)
}

pub(crate) fn build_rows_with_filter(
    projection: &Projection,
    selected: &LaneId,
    page: Page,
    signals_only: bool,
) -> Vec<RowId> {
    let snapshot = &projection.snapshot;
    if page == Page::Chat {
        return snapshot
            .lanes
            .get(selected)
            .into_iter()
            .flat_map(|lane| &lane.rows)
            .filter(|id| {
                let row = &snapshot.rows[*id];
                row.current_branch != Some(false) && can_display(snapshot, row, page)
            })
            .cloned()
            .collect();
    }
    if page != Page::Timeline {
        return Vec::new();
    }

    let scope = timeline_scope(projection, selected);
    let mut sources: BTreeMap<(&LaneId, SourceKey), Vec<&RowId>> = BTreeMap::new();
    for lane in scope.full.iter().chain(
        scope
            .turns
            .keys()
            .filter(|lane| !scope.full.contains(*lane)),
    ) {
        for id in snapshot
            .lanes
            .get(*lane)
            .into_iter()
            .flat_map(|lane| &lane.rows)
        {
            let row = &snapshot.rows[id];
            if scope.includes(row) && can_display(snapshot, row, page) {
                sources.entry((lane, id.source)).or_default().push(id);
            }
        }
    }
    let merged = merge_sources(snapshot, sources.into_values());
    if !signals_only {
        return merged;
    }

    let mut signal_rows = BTreeSet::new();
    for sig in projection.signals.checks_by_turn.values() {
        match &sig.outcome {
            ChecksOutcome::NoChecksAfterEdits { last_edit, .. } => {
                signal_rows.insert(last_edit);
            }
            ChecksOutcome::LastCheckFailed {
                last_edit,
                last_check,
                ..
            }
            | ChecksOutcome::CheckResultUnknown {
                last_edit,
                last_check,
                ..
            } => {
                signal_rows.insert(last_edit);
                signal_rows.insert(last_check);
            }
        }
        if let Some(last_row) = turn_marker_row(snapshot, &sig.root_turn, page) {
            signal_rows.insert(last_row);
        }
    }
    merged
        .into_iter()
        .filter(|id| signal_rows.contains(id) || projection.signals.row_to_loop.contains_key(id))
        .collect()
}

fn can_display(snapshot: &Snapshot, row: &Row, page: Page) -> bool {
    row.duplicate_of.is_none()
        && match row.record.kind {
            Kind::Message { .. }
            | Kind::Reasoning { .. }
            | Kind::ToolCall { .. }
            | Kind::Agent { .. }
            | Kind::Attachment { .. }
            | Kind::Compacted => true,
            Kind::Lifecycle(_) | Kind::File(_) | Kind::Startup { .. } | Kind::StartupConflict => {
                page == Page::Timeline
            }
            Kind::ToolResult { .. } => {
                page == Page::Timeline
                    || snapshot.result_states.get(&row.id) != Some(&EvidenceState::Resolved)
            }
            Kind::Metadata | Kind::Session(_) | Kind::Index { .. } | Kind::Usage(_) => false,
        }
}

pub(super) fn turn_marker_row<'a>(
    snapshot: &'a Snapshot,
    turn: &TurnId,
    page: Page,
) -> Option<&'a RowId> {
    snapshot.turns.get(turn)?.rows.iter().rev().find(|id| {
        snapshot.rows.get(*id).is_some_and(|row| {
            (page != Page::Chat || row.current_branch != Some(false))
                && can_display(snapshot, row, page)
        })
    })
}

type Time = (i64, u32);

fn merge_sources<'a>(
    snapshot: &Snapshot,
    sources: impl Iterator<Item = Vec<&'a RowId>>,
) -> Vec<RowId> {
    // Comparing stream heads preserves source order even if a writer's clock moves backward.
    let mut cursors = sources.map(Vec::into_iter).collect::<Vec<_>>();
    let mut oldest = BinaryHeap::new();
    for (index, cursor) in cursors.iter_mut().enumerate() {
        let Some(id) = cursor.next() else { continue };
        let stamp = event_time(&snapshot.rows[id]).or_else(|| {
            cursor
                .as_slice()
                .iter()
                .find_map(|id| event_time(&snapshot.rows[*id]))
        });
        oldest.push(Reverse((stamp, id, index)));
    }
    let mut rows = Vec::new();
    while let Some(Reverse((stamp, id, index))) = oldest.pop() {
        rows.push(id.clone());
        if let Some(next) = cursors[index].next() {
            let stamp = event_time(&snapshot.rows[next]).or(stamp);
            oldest.push(Reverse((stamp, next, index)));
        }
    }
    rows
}

fn event_time(row: &Row) -> Option<Time> {
    let timestamp = row.record.timestamp.as_deref().and_then(timestamp_key);
    let Kind::Lifecycle(lifecycle) = &row.record.kind else {
        return timestamp;
    };
    timestamp.or_else(|| {
        let seconds = lifecycle
            .status_updated_at
            .or(lifecycle.updated_at)
            .or(lifecycle.started_at)?;
        // Offset from year 1, the epoch used by the normalized civil timestamp.
        i64::try_from(seconds)
            .ok()?
            .checked_add(62_135_596_800)
            .map(|value| (value, 0))
    })
}

fn timestamp_key(value: &str) -> Option<Time> {
    let bytes = value.as_bytes();
    if !(20..=35).contains(&bytes.len())
        || &bytes[4..5] != b"-"
        || &bytes[7..8] != b"-"
        || &bytes[10..11] != b"T"
        || &bytes[13..14] != b":"
        || &bytes[16..17] != b":"
    {
        return None;
    }
    let decimal = |bytes: &[u8]| -> Option<i64> {
        if !bytes.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(bytes).ok()?.parse().ok()
    };
    let year = decimal(&bytes[..4])?;
    let month = usize::try_from(decimal(&bytes[5..7])?).ok()?;
    let day = decimal(&bytes[8..10])?;
    let hour = decimal(&bytes[11..13])?;
    let minute = decimal(&bytes[14..16])?;
    let second = decimal(&bytes[17..19])?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [
        31,
        28 + i64::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if year < 1
        || !(1..=12).contains(&month)
        || !(1..=months[month - 1]).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let zone = bytes[19..]
        .iter()
        .position(|byte| matches!(byte, b'Z' | b'+' | b'-'))?
        + 19;
    let fraction = match &bytes[19..zone] {
        [] => 0,
        [b'.', digits @ ..] if (1..=9).contains(&digits.len()) => {
            u32::try_from(decimal(digits)?).ok()? * 10_u32.pow(9 - digits.len() as u32)
        }
        _ => return None,
    };
    let offset = match &bytes[zone..] {
        [b'Z'] => 0,
        [sign @ (b'+' | b'-'), a, b, b':', c, d] => {
            let hours = decimal(&[*a, *b])?;
            let minutes = decimal(&[*c, *d])?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            (hours * 3600 + minutes * 60) * if *sign == b'+' { 1 } else { -1 }
        }
        _ => return None,
    };
    let prior = year - 1;
    let days = prior * 365 + prior / 4 - prior / 100
        + prior / 400
        + months[..month - 1].iter().sum::<i64>()
        + day
        - 1;
    Some((
        days * 86_400 + hour * 3600 + minute * 60 + second - offset,
        fraction,
    ))
}

#[derive(Default)]
pub(super) struct AgentLinks<'a> {
    verified: BTreeMap<&'a RowId, BTreeSet<&'a LaneId>>,
    pending: BTreeSet<&'a RowId>,
}

impl AgentLinks<'_> {
    pub(super) fn at_spawn(&self, id: &RowId) -> bool {
        self.verified.contains_key(id) || self.pending.contains(id)
    }
}

pub(super) fn agent_links<'a>(projection: &'a Projection, visible: &[RowId]) -> AgentLinks<'a> {
    let mut links = AgentLinks::default();
    let visible = visible.iter().collect::<BTreeSet<_>>();
    for (child, edge) in &projection.ancestry.parents {
        if let Some(spawn) = edge.spawn.as_ref().filter(|spawn| visible.contains(spawn))
            && edge.state == EvidenceState::Resolved
        {
            links.verified.entry(spawn).or_default().insert(child);
        }
    }
    for (spawn, launch) in &projection.ancestry.launches {
        if !visible.contains(spawn) {
            continue;
        }
        if launch.state == EvidenceState::Resolved
            && let Some(target) = &launch.target
        {
            links
                .verified
                .entry(spawn)
                .or_default()
                .insert(&target.lane);
        } else {
            links.pending.insert(spawn);
        }
    }
    for pending in &projection.ancestry.pending {
        if visible.contains(&pending.spawn) {
            links.pending.insert(&pending.spawn);
        }
    }
    links
}

pub(crate) fn tool_target(details: &ToolDetails) -> &str {
    details
        .command
        .as_deref()
        .or_else(|| details.file.as_ref().map(|file| file.path.as_str()))
        .or(details.label.as_deref())
        .unwrap_or("")
}

pub(crate) fn tool_outcome(snapshot: &Snapshot, call: &RowId) -> String {
    let Some(run) = snapshot.tools.get(call) else {
        return "Result unavailable".into();
    };
    let summary = match run.state {
        EvidenceState::Conflicting => return "Conflicting result evidence".into(),
        EvidenceState::Unmatched => return "Result unavailable".into(),
        EvidenceState::Resolved => run.results.iter().rev().find_map(|id| {
            let Kind::ToolResult {
                failed, details, ..
            } = &snapshot.rows.get(id)?.record.kind
            else {
                return None;
            };
            Some((failed, details))
        }),
    };
    let Some((failed, details)) = summary else {
        return "Result recorded".into();
    };
    let mut outcome = if let Some(code) = details.exit_code {
        format!("Exit {code}")
    } else {
        match (failed, details.status.as_deref()) {
            (Some(true), _) | (_, Some("failed" | "error")) => "Failed",
            (_, Some("scheduled")) => "Scheduled",
            (_, Some("running" | "in_progress")) => "Running",
            (_, Some("stopped" | "interrupted" | "cancelled")) => "Stopped",
            (Some(false), _) | (_, Some("completed" | "applied")) => "Completed",
            _ => "Result recorded",
        }
        .to_owned()
    };
    if let Some(elapsed) = details.duration_ms {
        outcome.push_str(&format!(" · {elapsed} ms"));
    }
    outcome
}

pub(super) fn view_row(state: &Workspace, t: Tokens, row: &Row, links: &AgentLinks<'_>) -> El {
    let key = row_key(&row.id);
    let mut item = col()
        .key(&key)
        .w_full()
        .focusable(true)
        .tab_index(-1)
        .role("group")
        .label(kind_label(&row.record.kind))
        .gap(t.compact)
        .focus_ring(t.focus_width, -t.focus_width, t.focus);
    if state.highlighted.as_ref() == Some(&row.id) {
        item = item.fill(t.selected).border(1.5, t.focus).radius(t.radius);
    }
    if state.page == Page::Timeline {
        let stamp = row
            .record
            .timestamp
            .as_deref()
            .filter(|value| timestamp_key(value).is_some())
            .unwrap_or("Time unrecorded");
        let lane = state.display.lane(&row.id.lane);
        item = item.child(caption(
            t,
            format!("{stamp} · {lane} · {}", kind_label(&row.record.kind)),
        ));
        if row.current_branch == Some(false) {
            item = item.child(caption(t, "Earlier branch"));
        }
    }
    item = item.child(row_content(state, t, row, &key));
    if links.pending.contains(&row.id) {
        item = item.child(caption(
            t,
            "Agent transcript unavailable · launch evidence is unresolved",
        ));
    }
    if let Some(children) = links.verified.get(&row.id) {
        for &child in children {
            let id = child.clone();
            let display = state.display.lane(child);
            let expanded =
                matches!(state.detail.as_ref(), Some(Detail::Agent(lane)) if lane == child);
            let trigger = stable_key("r1c-linked-agent", &(&row.id, child));
            let (label, chip) = inspection::lane_status(&state.projection.snapshot, child);
            let chat = state.page == Page::Chat;
            let link = if chat {
                let title = lane_title(state, child);
                sidebar_session_item(
                    t,
                    SessionItemProps {
                        key: &trigger,
                        title: &title,
                        description: label,
                        brand: brand(child.session.provider),
                        activity: match chip {
                            Some(AgentState::Working) => SessionActivity::Running,
                            Some(AgentState::Waiting) => SessionActivity::Waiting,
                            _ if label == "Failed" => SessionActivity::Waiting,
                            Some(AgentState::Done | AgentState::Stopped) => {
                                SessionActivity::Finished
                            }
                            _ => SessionActivity::Idle,
                        },
                        selected: false,
                        tab: false,
                    },
                    true,
                )
                .has_popup(rune::HasPopup::Dialog)
                .help(format!("Open {title} transcript"))
            } else {
                match chip {
                    Some(status) => agent_row(t, &trigger, &display, "Verified launch", status),
                    None => list_row(
                        t,
                        &trigger,
                        &display,
                        &format!("Verified launch · {label}"),
                        false,
                    ),
                }
                .expanded(expanded)
            };
            item = item.child(if state.display.private {
                link.disabled(true)
                    .description("Private display hides transcript links.")
            } else {
                link.on_press_tx(move |state: &mut Workspace, tx| {
                    let action = if chat {
                        Action::OpenChildTranscript(id.clone(), trigger.clone())
                    } else {
                        Action::OpenAgent(id.clone(), trigger.clone())
                    };
                    state.act(action, tx);
                })
            });
        }
    }
    item
}

fn kind_label(kind: &Kind) -> &'static str {
    match kind {
        Kind::Message {
            role: Role::User, ..
        } => "Prompt",
        Kind::Message {
            role: Role::Agent, ..
        } => "Agent message",
        Kind::Message { phase, .. } if phase.as_deref() == Some("final_answer") => "Final",
        Kind::Message { phase, .. } if phase.as_deref() == Some("commentary") => "Commentary",
        Kind::Message { .. } => "Assistant response",
        Kind::Reasoning { .. } => "Reasoning summary",
        Kind::ToolCall { .. } => "Tool call",
        Kind::ToolResult { .. } => "Tool result",
        Kind::Lifecycle(_) => "Lifecycle",
        Kind::File(_) => "File activity",
        Kind::Agent { .. } => "Agent update",
        Kind::Attachment { .. } => "Attachment",
        Kind::Compacted => "Context compacted",
        Kind::Startup { .. } | Kind::StartupConflict => "Startup",
        Kind::Metadata | Kind::Session(_) | Kind::Index { .. } | Kind::Usage(_) => "Session event",
    }
}

fn row_content(state: &Workspace, t: Tokens, row: &Row, key: &str) -> El {
    let detail_key = format!("{key}-detail");
    let trigger = detail_key.clone();
    let expanded = matches!(state.detail.as_ref(), Some(Detail::Tool(id)) if id == &row.id);
    let id = row.id.clone();
    let open = move |state: &mut Workspace, tx: &mut Tx| {
        state.act(Action::OpenTool(id.clone(), trigger.clone()), tx);
    };
    match &row.record.kind {
        Kind::Message { role, text, .. } => {
            let text = state.display.content(text);
            let bytes = text.floor_char_boundary(text.len().min(MESSAGE_BYTES));
            let lines = text[..bytes]
                .match_indices('\n')
                .nth(MESSAGE_LINES - 1)
                .map_or(bytes, |(index, _)| index);
            let preview = &text[..lines];
            let message = match role {
                Role::User => user_row(t, preview),
                Role::Assistant | Role::Agent => assistant_row(t, preview),
            };
            if preview.len() == text.len() {
                message
            } else {
                col().gap(t.compact).child(message).child(
                    button(t, &detail_key, "Read full message")
                        .self_start()
                        .on_press_tx(open),
                )
            }
        }
        Kind::ToolCall { name, details, .. } => {
            let name = if state.display.private {
                "Tool call"
            } else {
                name
            };
            let raw = tool_target(details);
            let target = if raw.is_empty() {
                raw
            } else {
                state.display.content(raw)
            };
            let target = &target[..target.floor_char_boundary(target.len().min(512))];
            tool_row(
                t,
                &detail_key,
                name,
                target,
                &tool_outcome(&state.projection.snapshot, &row.id),
                expanded,
            )
            .on_press_tx(open)
        }
        Kind::ToolResult { .. } => {
            let status = match state.projection.snapshot.result_states.get(&row.id) {
                Some(EvidenceState::Resolved) => "Paired result",
                Some(EvidenceState::Conflicting) => "Conflicting evidence",
                _ => "Unmatched result",
            };
            tool_row(t, &detail_key, "Tool result", "", status, expanded).on_press_tx(open)
        }
        Kind::Reasoning {
            summary,
            duration_ms,
        } => {
            if state.page == Page::Chat {
                let title = duration_ms.map_or_else(
                    || "Thought".to_owned(),
                    |ms| {
                        let secs = ms / 1000;
                        if secs == 0 {
                            "Thought for <1s".to_owned()
                        } else {
                            format!("Thought for {secs}s")
                        }
                    },
                );
                let is_open = state.expanded_reasonings.contains(&row.id);
                let row_id = row.id.clone();
                let body = is_open.then(|| {
                    if state.display.private {
                        return caption(t, "Hidden in Private display");
                    }
                    let Some(summary) = summary else {
                        return caption(t, "Summary unavailable");
                    };
                    let end = summary.floor_char_boundary(summary.len().min(MESSAGE_BYTES));
                    let preview = caption(t, &summary[..end]);
                    if end == summary.len() {
                        preview
                    } else {
                        let summary_key = format!("{detail_key}-summary");
                        let id = row.id.clone();
                        col().gap(t.compact).child(preview).child(
                            button(t, &summary_key, "Read full summary")
                                .self_start()
                                .on_press_tx(move |state: &mut Workspace, tx| {
                                    state
                                        .act(Action::OpenTool(id.clone(), summary_key.clone()), tx);
                                }),
                        )
                    }
                });
                col()
                    .w_full()
                    .gap(t.compact)
                    .child(disclosure_row(t, &detail_key, &title, is_open).on_press_tx(
                        move |state: &mut Workspace, tx| {
                            state.act(Action::ToggleReasoning(row_id.clone()), tx);
                        },
                    ))
                    .children(body)
            } else {
                let recorded = if summary.is_some() {
                    "Recorded summary"
                } else {
                    "Summary unavailable"
                };
                let description = duration_ms.map_or_else(
                    || recorded.to_owned(),
                    |elapsed| format!("{recorded} · {elapsed} ms"),
                );
                tool_row(
                    t,
                    &detail_key,
                    "Reasoning summary",
                    "",
                    &description,
                    expanded,
                )
                .on_press_tx(open)
            }
        }
        Kind::Lifecycle(lifecycle) => label(t, lifecycle_label(lifecycle, state)),
        Kind::Agent { status, .. } => caption(
            t,
            status
                .as_deref()
                .map_or("Agent status unrecorded", |status| {
                    state.display.content(status)
                }),
        ),
        Kind::File(evidence) => label(t, state.display.content(&evidence.path)),
        Kind::Attachment { label: name } => label(
            t,
            name.as_deref()
                .map_or("Attachment", |name| state.display.content(name)),
        ),
        Kind::Compacted => caption(t, "Context compacted"),
        Kind::Startup { .. } => caption(t, "Startup recorded"),
        Kind::StartupConflict => caption(t, "Conflicting startup evidence"),
        Kind::Metadata | Kind::Session(_) | Kind::Index { .. } | Kind::Usage(_) => {
            unreachable!("non-displayable row in transcript")
        }
    }
}

fn lifecycle_label<'a>(event: &'a Lifecycle, state: &Workspace) -> &'a str {
    if event.failed == Some(true) {
        "Failed"
    } else if event.stopped == Some(true) {
        "Stopped"
    } else if event.finished == Some(true) {
        "Finished"
    } else {
        event
            .status
            .as_deref()
            .map_or("Lifecycle update", |status| state.display.content(status))
    }
}

pub(super) fn view_loop_group(
    state: &Workspace,
    t: Tokens,
    loop_sig: &LoopSignal,
    visible_rows: &[&RowId],
    links: &AgentLinks<'_>,
) -> El {
    let key = stable_key("r1e-loop-group", &loop_sig.anchor);
    let expanded = state.expanded_loops.contains(&loop_sig.anchor);
    let count = loop_sig.rows.len();
    let summary = format!(
        "{} · repeated {count}×",
        state.display.content(&loop_sig.target_summary)
    );
    let state_label = match loop_sig.state {
        LoopState::Live => "Possible loop (live)",
        LoopState::Historical => "Possible loop",
    };
    let anchor = loop_sig.anchor.clone();
    let header_row = row()
        .w_full()
        .gap(t.compact)
        .center_y()
        .flex_wrap()
        .child(
            tool_row(
                t,
                &format!("{key}-toggle"),
                "! Possible loop",
                &summary,
                if expanded { "Hide calls" } else { "Show calls" },
                expanded,
            )
            .grow(1.0)
            .on_press_tx(move |state: &mut Workspace, tx| {
                state.act(Action::ToggleLoopGroup(anchor.clone()), tx);
            }),
        )
        .child(badge(t, state_label, t.warning))
        .child(
            button(t, &format!("{key}-settings"), "Signal settings").on_press_tx(
                |state: &mut Workspace, tx| {
                    state.act(Action::OpenView(Page::Settings), tx);
                },
            ),
        );

    let mut group = col()
        .key(&key)
        .w_full()
        .focusable(true)
        .tab_index(-1)
        .role("group")
        .label(format!("Possible loop {summary}"))
        .gap(t.compact)
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .child(header_row);
    if visible_rows
        .iter()
        .any(|id| state.highlighted.as_ref() == Some(*id))
    {
        group = group.fill(t.selected).border(1.5, t.focus).radius(t.radius);
    }

    if expanded {
        let snapshot = &state.projection.snapshot;
        let mut children = col().w_full().pl(t.padding).gap(t.compact);
        for id in visible_rows {
            if let Some(record) = snapshot.rows.get(*id) {
                children = children.child(view_row(state, t, record, links));
            }
        }
        group = group.child(children);
    }
    group
}

pub(super) fn view_chat_tools_group(
    state: &Workspace,
    t: Tokens,
    records: &[&Row],
    links: &AgentLinks<'_>,
) -> El {
    let first = &records[0].id;
    let key = stable_key("r1f-tools-group", first);
    let expanded = state.expanded_tool_groups.contains(first);
    let title = format!("Used {} tools", records.len());
    let anchor = first.clone();

    let mut group = col().key(&key).w_full().gap(t.compact).child(
        disclosure_row(t, &format!("{key}-toggle"), &title, expanded).on_press_tx(
            move |state: &mut Workspace, tx| {
                state.act(Action::ToggleToolGroup(anchor.clone()), tx);
            },
        ),
    );
    if expanded {
        let mut children = col().w_full().pl(t.padding).gap(t.compact);
        let mut diffs = BTreeMap::new();
        if !state.display.private {
            let calls = records.iter().map(|row| &row.id).collect::<BTreeSet<_>>();
            for action in state.projection.files.actions() {
                if action.completeness != DiffCompleteness::Unavailable
                    && let Some(call) = action.tool.as_ref().filter(|call| calls.contains(call))
                {
                    diffs.entry(call).or_insert(action);
                }
            }
        }
        for record in records {
            let mut item = view_row(state, t, record, links);
            if let Some(action) = diffs.get(&record.id) {
                let key = stable_key("r1f-inline-diff", &action.id);
                let link = button(t, &key, "View recorded diff").self_start();
                let link = if matches!(action.project, ProjectId::Local(_)) {
                    let id = action.id.clone();
                    link.on_press_tx(move |state: &mut Workspace, tx| {
                        state.act(Action::OpenDiff(id.clone(), key.clone()), tx);
                    })
                } else {
                    link.disabled(true)
                        .description("The recorded path has no current project approval.")
                };
                item = item.child(link);
            }
            children = children.child(item);
        }
        group = group.child(children);
    }
    group
}

pub(super) fn view_turn_checks_marker(state: &Workspace, t: Tokens, checks: &ChecksSignal) -> El {
    let key = stable_key("r1e-checks-marker", &checks.root_turn);
    let prefix = key.clone();
    let label_text = accounts::checks_outcome_text(state, &checks.outcome);
    let dot_color = match checks.outcome {
        ChecksOutcome::LastCheckFailed { .. } => t.error,
        ChecksOutcome::NoChecksAfterEdits { .. } | ChecksOutcome::CheckResultUnknown { .. } => {
            t.warning
        }
    };
    col()
        .key(key)
        .role("group")
        .label(label_text.clone())
        .w_full()
        .gap(t.gap)
        .padding(t.padding)
        .radius(t.pane_radius)
        .fill(t.surface)
        .child(caption(t, "Checks").role("heading").level(3))
        .child(
            row()
                .w_full()
                .gap(t.gap)
                .center_y()
                .flex_wrap()
                .child(
                    el().size(7.0, 7.0)
                        .radius(2.0)
                        .fill(dot_color)
                        .a11y_hidden(),
                )
                .child(label(t, label_text).grow(1.0)),
        )
        .child(accounts::checks_evidence_links(
            &checks.outcome,
            t,
            &prefix,
            state.display.private,
        ))
}
