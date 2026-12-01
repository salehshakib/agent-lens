use std::collections::{BTreeMap, BTreeSet};

use agent_lens_runtime::observation::session::{EvidenceState, Lane, LaneId, Snapshot};
use agent_lens_runtime::observation::{Kind, Lifecycle};
use agent_lens_ui::components::{
    AgentState, Notice, agent_row, badge, caption, card, heading, list_row, notice, tool_row,
};
use agent_lens_ui::tokens::Tokens;
use rune::{El, col, row};

use super::super::projects::lane_parents;
use super::super::projects::shared::{
    Action, DETAIL_PAGE, provider, stable_key, transcript_source,
};
use super::super::transcript::{Workspace, tool_outcome, tool_target};
use super::{accounts, action, disabled, page_range, pager};

#[derive(Clone, Copy)]
enum Status {
    Running,
    Done,
    Stopped,
    Failed,
    Scheduled,
    Unknown,
}

impl Status {
    fn from_event(event: &Lifecycle) -> Option<Self> {
        if event.failed == Some(true) || event.error.is_some() {
            return Some(Self::Failed);
        }
        if event.stopped == Some(true) {
            return Some(Self::Stopped);
        }
        match event.status.as_deref() {
            Some("running" | "pending") => Some(Self::Running),
            Some("completed" | "end_turn" | "stop_sequence" | "tool_ends_turn") => Some(Self::Done),
            Some("interrupted" | "aborted" | "stopped") => Some(Self::Stopped),
            Some("failed" | "api_error") => Some(Self::Failed),
            Some("scheduled") => Some(Self::Scheduled),
            _ if event.finished == Some(true) => Some(Self::Done),
            _ => None,
        }
    }

    fn for_lane(snapshot: &Snapshot, lane: &Lane) -> Self {
        for id in lane.rows.iter().rev() {
            let Some(event) = snapshot.rows.get(id) else {
                continue;
            };
            if let Kind::Lifecycle(event) = &event.record.kind
                && event.task_id.is_none()
                && let Some(status) = Self::from_event(event)
            {
                return status;
            }
        }
        lane.current_turn
            .as_ref()
            .and_then(|id| snapshot.turns.get(id))
            .filter(|turn| turn.ended.is_some())
            .map_or(Self::Unknown, |_| Self::Done)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Running => "Last observed running",
            Self::Done => "Done",
            Self::Stopped => "Stopped",
            Self::Failed => "Failed",
            Self::Scheduled => "Scheduled",
            Self::Unknown => "Status unknown",
        }
    }

    fn chip(self, t: Tokens) -> El {
        let color = match self {
            Self::Running => t.working,
            Self::Done => t.success,
            Self::Stopped | Self::Unknown => t.muted,
            Self::Failed => t.error,
            Self::Scheduled => t.warning,
        };
        badge(t, self.label(), color)
    }
}

pub(crate) fn lane_status(snapshot: &Snapshot, id: &LaneId) -> (&'static str, Option<AgentState>) {
    let status = snapshot
        .lanes
        .get(id)
        .map_or(Status::Unknown, |lane| Status::for_lane(snapshot, lane));
    let chip = match status {
        Status::Done => Some(AgentState::Done),
        Status::Stopped => Some(AgentState::Stopped),
        Status::Scheduled => Some(AgentState::Waiting),
        Status::Running | Status::Failed | Status::Unknown => None,
    };
    (status.label(), chip)
}

fn linked_lanes<'a>(
    root: &'a LaneId,
    parents: &BTreeMap<LaneId, LaneId>,
    snapshot: &'a Snapshot,
) -> Vec<(&'a LaneId, usize)> {
    let mut children = BTreeMap::<_, Vec<_>>::new();
    for (child, parent) in parents {
        children.entry(parent).or_default().push(child);
    }
    let mut visited = BTreeSet::new();
    let mut stack = vec![(root, 0)];
    let mut lanes = Vec::new();
    while let Some((lane, depth)) = stack.pop() {
        if visited.insert(lane) {
            lanes.push((lane, depth));
            if let Some(children) = children.get(lane) {
                stack.extend(children.iter().rev().filter_map(|child| {
                    snapshot
                        .lanes
                        .get_key_value(*child)
                        .map(|(id, _)| (id, depth + 1))
                }));
            }
        }
    }
    lanes
}

pub(super) fn scope<'a>(state: &'a Workspace, root: &'a LaneId) -> BTreeSet<&'a LaneId> {
    linked_lanes(
        root,
        &lane_parents(&state.projection),
        &state.projection.snapshot,
    )
    .into_iter()
    .map(|(lane, _)| lane)
    .collect()
}

pub(super) fn view(state: &Workspace, t: Tokens) -> El {
    let Some(lane) = state.selected.as_ref() else {
        return notice(
            t,
            Notice::Empty,
            "No session selected",
            "Open a session to inspect its agents.",
        );
    };
    let parents = lane_parents(&state.projection);
    let mut lanes = linked_lanes(lane, &parents, &state.projection.snapshot);
    if lane.agent.is_none() {
        lanes.extend(
            state
                .projection
                .snapshot
                .lanes
                .keys()
                .filter(|child| {
                    child.session == lane.session
                        && child.agent.is_some()
                        && !parents.contains_key(child)
                })
                .map(|child| (child, 0)),
        );
    }
    let scope = session_name(state, lane);
    let mut rows = col().w_full().gap(t.compact);
    let range = page_range(lanes.len(), state.view_page, DETAIL_PAGE);
    for &(id, depth) in &lanes[range.clone()] {
        let parent = parents.get(id);
        let parent = parent.map_or_else(
            || {
                if id != lane {
                    "Parent unavailable".to_owned()
                } else {
                    "Selected lane".to_owned()
                }
            },
            |id| format!("Child of {}", lane_name(state, id)),
        );
        let status = state
            .projection
            .snapshot
            .lanes
            .get(id)
            .map_or(Status::Unknown, |lane| {
                Status::for_lane(&state.projection.snapshot, lane)
            });
        let key = stable_key("r1c-agent", id);
        let label = lane_name(state, id);
        let context = lane_summary(state, id);
        let mut signal_notes = Vec::new();
        for lp in state.projection.signals.live_loops_for_lane(id) {
            signal_notes.push(format!(
                "! Possible loop · {} ×{}",
                state.display.content(&lp.tool_name),
                lp.rows.len()
            ));
        }
        if id.agent.is_none()
            && let Some(chk) = state
                .projection
                .signals
                .session_latest_checks
                .get(&id.session)
        {
            signal_notes.push(accounts::checks_outcome_text(state, &chk.outcome));
        }
        if let Some(ctx) = state.projection.signals.contexts.get(id)
            && let Some(lvl) = ctx.level
        {
            let pct = ctx.fill.used_percent.unwrap_or(0.0).round() as u64;
            signal_notes.push(format!(
                "Context {}{pct}% ({})",
                if ctx.fill.approximate { "~" } else { "" },
                accounts::context_level_label(lvl)
            ));
        }
        let full_detail = if signal_notes.is_empty() {
            format!("{parent} · {context}")
        } else {
            format!("{parent} · {context} · {}", signal_notes.join(" · "))
        };
        let item = match status {
            Status::Done => agent_row(t, &key, &label, &full_detail, AgentState::Done),
            Status::Stopped => agent_row(t, &key, &label, &full_detail, AgentState::Stopped),
            _ => list_row(
                t,
                &key,
                &label,
                &format!("{full_detail} · {}", status.label()),
                false,
            ),
        };
        let target = id.clone();
        rows = rows.child(
            col()
                .pl(depth.min(3) as f32 * t.padding)
                .child(item.on_press_tx(move |state: &mut Workspace, tx| {
                    state.act(Action::OpenAgent(target.clone(), key.clone()), tx);
                })),
        );
    }
    let unresolved = state
        .projection
        .ancestry
        .pending
        .iter()
        .filter(|pending| {
            pending.child.is_none() && lanes.iter().any(|(lane, _)| **lane == pending.spawn.lane)
        })
        .count();
    if unresolved > 0 {
        rows = rows.child(caption(
            t,
            format!("{unresolved} observed child links have no available transcript."),
        ));
    }
    if lanes.len() > DETAIL_PAGE {
        rows = rows.child(pager(t, range, lanes.len(), false));
    }
    card(
        t,
        "r1c-agent-map",
        "Agent map",
        &scope,
        col()
            .w_full()
            .gap(t.gap)
            .child(caption(
                t,
                format!("{} agents · Select an agent for details", lanes.len()),
            ))
            .child(rows),
    )
}

pub(super) fn detail(state: &Workspace, t: Tokens, id: &LaneId) -> (String, El) {
    let snapshot = &state.projection.snapshot;
    let title = lane_name(state, id);
    let lane = snapshot.lanes.get(id);
    let status = lane.map_or(Status::Unknown, |lane| Status::for_lane(snapshot, lane));
    let mut body = col()
        .w_full()
        .gap(t.gap)
        .child(caption(t, lane_summary(state, id)))
        .child(status.chip(t).self_start());
    if let Some(parent_btn) = accounts::open_parent_button(state, t, id, "r1e-agent-open-parent") {
        body = body.child(parent_btn.self_start());
    }
    if let Some(parent) = lane_parents(&state.projection).get(id) {
        body = body.child(caption(t, format!("Child of {}", lane_name(state, parent))));
    } else if id.agent.is_some() {
        body = body.child(caption(t, "Parent evidence is unavailable."));
    }
    if let Some(context) = state.projection.signals.contexts.get(id)
        && let Some(indicator) = super::super::projects::shared::context_indicator(t, context)
    {
        body = body.child(
            row()
                .gap(t.compact)
                .center_y()
                .flex_wrap()
                .child(indicator)
                .child(action(
                    t,
                    "r1e-agent-signal-settings",
                    "Signal settings",
                    Action::OpenView(super::super::projects::shared::Page::Settings),
                )),
        );
    }
    let live_loops = state.projection.signals.live_loops_for_lane(id);
    for lp in live_loops {
        let lp_key = stable_key("r1e-agent-loop", &lp.anchor);
        let anchor = lp.anchor.clone();
        body = body.child(
            row()
                .gap(t.compact)
                .flex_wrap()
                .center_y()
                .child(badge(
                    t,
                    &format!(
                        "! Possible loop · {} ×{}",
                        state.display.content(&lp.target_summary),
                        lp.rows.len()
                    ),
                    t.warning,
                ))
                .children(
                    (!state.display.private)
                        .then(|| action(t, &lp_key, "Jump to loop", Action::OpenEvidence(anchor))),
                ),
        );
    }
    if id.agent.is_none()
        && let Some(chk) = state
            .projection
            .signals
            .session_latest_checks
            .get(&id.session)
    {
        body = body
            .child(badge(
                t,
                &accounts::checks_outcome_text(state, &chk.outcome),
                t.warning,
            ))
            .child(accounts::checks_evidence_links(
                &chk.outcome,
                t,
                "r1e-agent-chk",
                state.display.private,
            ));
    }
    let calls = lane
        .into_iter()
        .flat_map(|lane| &lane.rows)
        .filter_map(|id| {
            let event = snapshot.rows.get(id)?;
            match &event.record.kind {
                Kind::ToolCall { name, details, .. } if event.duplicate_of.is_none() => {
                    Some((id, name, details))
                }
                _ => None,
            }
        })
        .collect::<Vec<_>>();
    let range = page_range(calls.len(), state.detail_page, DETAIL_PAGE);
    body = body.child(heading(t, "Tool calls"));
    for &(id, name, details) in &calls[range.clone()] {
        let key = stable_key("r1c-agent-tool", id);
        let target = id.clone();
        let detail = state.display.content(tool_target(details));
        body = body.child(
            tool_row(
                t,
                &key,
                state.display.content(name),
                detail,
                &tool_outcome(snapshot, id),
                false,
            )
            .on_press_tx(move |state: &mut Workspace, tx| {
                state.act(Action::OpenTool(target.clone(), key.clone()), tx);
            }),
        );
    }
    if calls.is_empty() {
        body = body.child(caption(t, "No recorded tool calls for this agent."));
    } else if calls.len() > DETAIL_PAGE {
        body = body.child(pager(t, range, calls.len(), true));
    }
    let can_open = lane.is_some_and(|lane| {
        lane.rows
            .iter()
            .any(|row| transcript_source(row.source.class))
    });
    let open = match (can_open, state.display.private) {
        (_, true) => disabled(
            t,
            "r1c-agent-open",
            "Open transcript",
            "Private display hides transcript links.",
        ),
        (false, _) => disabled(
            t,
            "r1c-agent-open",
            "Open transcript",
            "The selected lane has no available transcript source.",
        ),
        (true, false) => action(
            t,
            "r1c-agent-open",
            "Open transcript",
            Action::OpenLane(id.clone()),
        ),
    };
    body = body.child(
        row()
            .w_full()
            .gap(t.gap)
            .flex_wrap()
            .child(open)
            .child(disabled(
                t,
                "r1c-agent-stop",
                "Stop agent",
                "This observed lane has no verified control route.",
            )),
    );
    (title, body)
}

fn lane_name(state: &Workspace, lane: &LaneId) -> String {
    let name = state.projection.snapshot.lanes.get(lane).and_then(|lane| {
        lane.rows
            .iter()
            .rev()
            .filter_map(|id| state.projection.snapshot.rows.get(id))
            .find_map(|event| match &event.record.kind {
                Kind::Session(meta) => meta.title.as_deref().or(meta.agent_type.as_deref()),
                _ => None,
            })
    });
    name.map_or_else(
        || state.display.lane(lane),
        |name| state.display.content(name).to_owned(),
    )
}

fn session_name(state: &Workspace, lane: &LaneId) -> String {
    state
        .projection
        .snapshot
        .sessions
        .get(&lane.session)
        .and_then(|session| session.title.as_deref())
        .map_or_else(
            || lane_name(state, lane),
            |name| state.display.content(name).to_owned(),
        )
}

fn lane_summary(state: &Workspace, id: &LaneId) -> String {
    let snapshot = &state.projection.snapshot;
    let lane = snapshot.lanes.get(id);
    let mut stats = vec![
        provider(id.session.provider).to_owned(),
        state.profile_label(&id.session.scope),
    ];
    let obs = state
        .projection
        .signals
        .model_effort_by_lane
        .get(id)
        .cloned()
        .unwrap_or_default();
    let model_text = match obs.model {
        Some(ref m) => format!(
            "{} ({})",
            state.display.content(m),
            accounts::provenance_label(obs.model_provenance)
        ),
        None => "Model unrecorded (missing)".to_owned(),
    };
    let effort_text = match obs.effort {
        Some(ref e) => format!(
            "{} ({})",
            state.display.content(e),
            accounts::provenance_label(obs.effort_provenance)
        ),
        None => "Effort unrecorded (missing)".to_owned(),
    };
    stats.push(model_text);
    stats.push(effort_text);

    if let Some(lane) = lane {
        let mut duration = None;
        let mut usage = None;
        for event in lane
            .rows
            .iter()
            .rev()
            .filter_map(|id| snapshot.rows.get(id))
        {
            match &event.record.kind {
                Kind::Lifecycle(event) if duration.is_none() && event.task_id.is_none() => {
                    duration = event.duration_ms
                }
                Kind::Usage(record) if usage.is_none() => {
                    let scope = match record.scope.as_deref() {
                        Some("cumulative") => Some("recorded cumulative tokens"),
                        Some("turn") => Some("latest recorded turn tokens"),
                        Some("response") => Some("latest recorded response tokens"),
                        _ => None,
                    };
                    usage = record.total.zip(scope);
                }
                _ => {}
            }
            if duration.is_some() && usage.is_some() {
                break;
            }
        }
        if let Some(ms) = duration {
            let seconds = ms / 1000;
            stats.push(format!("{}:{:02} recorded", seconds / 60, seconds % 60));
        }
        if let Some((count, scope)) = usage {
            stats.push(format!("{count} {scope}"));
        }
    }
    stats.join(" · ")
}

pub(super) fn background(state: &Workspace, t: Tokens) -> El {
    let snapshot = &state.projection.snapshot;
    let mut tasks = Vec::new();
    let mut events = BTreeMap::new();
    for event in snapshot.rows.values() {
        if let Kind::Lifecycle(event_data) = &event.record.kind
            && let Some(task) = &event_data.task_id
            && let Some(status) = Status::from_event(event_data)
        {
            events.insert((&event.id.lane, task.as_str()), (event_data, status));
        }
    }
    for event in snapshot.rows.values() {
        let Kind::ToolCall {
            name,
            details,
            call_id,
        } = &event.record.kind
        else {
            continue;
        };
        if event.duplicate_of.is_some() {
            continue;
        }
        let run = snapshot
            .tools
            .get(&event.id)
            .filter(|run| run.state == EvidenceState::Resolved);
        let result = run.and_then(|run| {
            run.results
                .iter()
                .rev()
                .filter_map(|id| snapshot.rows.get(id))
                .find_map(|row| match &row.record.kind {
                    Kind::ToolResult {
                        details, failed, ..
                    } if details.background == Some(true) || details.task_id.is_some() => {
                        Some((details, *failed))
                    }
                    _ => None,
                })
        });
        if details.background != Some(true) && result.is_none() {
            continue;
        }
        let scoped = result
            .and_then(|(result, _)| result.task_id.as_deref())
            .or(details.task_id.as_deref())
            .and_then(|task| events.get(&(&event.id.lane, task)))
            .filter(|(event, _)| {
                event.tool_use_id.is_none() || event.tool_use_id.as_ref() == call_id.as_ref()
            });
        // A scheduled tool result is an acknowledgement. Task notifications supply completion.
        let status = scoped.map(|(_, status)| *status).unwrap_or(match result {
            Some((_, Some(true))) => Status::Failed,
            Some(_) => Status::Scheduled,
            None => Status::Unknown,
        });
        let label = scoped
            .and_then(|(event, _)| event.label.as_deref())
            .or(details.label.as_deref())
            .unwrap_or(name);
        tasks.push((event, status, label));
    }
    tasks.sort_unstable_by(|(a, _, _), (b, _, _)| {
        b.record
            .timestamp
            .cmp(&a.record.timestamp)
            .then_with(|| b.id.cmp(&a.id))
    });
    let mut body = col().w_full().gap(t.gap);
    let range = page_range(tasks.len(), state.view_page, DETAIL_PAGE);
    for &(event, status, label) in &tasks[range.clone()] {
        let name = state.display.content(label);
        let lane = &event.id.lane;
        let description = format!(
            "{} · {} · {}",
            session_name(state, lane),
            lane_summary(state, lane),
            status.label()
        );
        let key = stable_key("r1c-background", &event.id);
        let id = event.id.clone();
        let item = list_row(t, &key, name, &description, false)
            .description(format!("Open recorded task. {description}"))
            .on_press_tx(move |state: &mut Workspace, tx| {
                state.act(Action::OpenTool(id.clone(), key.clone()), tx);
            });
        body = body.child(item);
    }
    if tasks.is_empty() {
        body = body.child(notice(
            t,
            Notice::Empty,
            "No observed background tasks",
            "Tracked background calls appear when their provider sources are available.",
        ));
    } else if tasks.len() > DETAIL_PAGE {
        body = body.child(pager(t, range, tasks.len(), false));
    }
    card(t, "r1c-background-tasks", "Background tasks", "", body)
}
