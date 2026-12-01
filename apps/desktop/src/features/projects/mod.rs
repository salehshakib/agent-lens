pub(crate) mod observer;
pub(crate) mod shared;
mod sidebar_catalog;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::SystemTime;

use agent_lens_runtime::observation::session::{AncestryIssue, LaneId};
use agent_lens_runtime::observation::{Coverage, RootKind, SourceClass, SourceState};
use agent_lens_ui::components::{Notice, badge, button, caption, heading, list_row, notice};
use agent_lens_ui::tokens::Tokens;
use rune::{Color, Cx, El, ScrollSpec, col, row, text_input};

use self::shared::{Action, Display, Page, Projection, provider, stable_key, transcript_source};
use super::inspection::accounts;
use super::transcript::Workspace;
use sidebar_catalog::{
    LaneTree, Period, directly_live, matches_scope, matches_search, period, project, title,
    transcript_missing, with_live_descendants,
};

pub(crate) const EARLIER_PAGE: usize = 25;
pub(crate) const SCROLL: &str = "r1c-project-scroll";
pub(crate) const LOAD_OLDER: &str = "r1c-project-load-older";

type ProjectPeriods = BTreeMap<Period, Vec<LaneId>>;

pub(crate) fn lane_parents(projection: &Projection) -> BTreeMap<LaneId, LaneId> {
    LaneTree::new(projection).parents
}

pub(crate) fn live_count(projection: &Projection) -> usize {
    directly_live(projection, SystemTime::now())
        .into_iter()
        .map(|lane| lane.session)
        .collect::<BTreeSet<_>>()
        .len()
}

pub(crate) fn session_key(lane: &LaneId) -> String {
    stable_key("r1c-project-session", lane)
}

pub(crate) fn sidebar(state: &Workspace, _cx: &mut Cx<Workspace>, t: Tokens, narrow: bool) -> El {
    let projection = &state.projection;
    let tree = LaneTree::new(projection);
    let live = directly_live(projection, SystemTime::now());
    let live_roots = with_live_descendants(&live, &tree);
    let query = if state.display.private {
        String::new()
    } else {
        state.search.text.trim().to_lowercase()
    };
    let visible = projection
        .catalog
        .iter()
        .filter(|entry| {
            matches_scope(&entry.key, state.profile.as_ref(), state.provider)
                && (matches_search(projection, entry, state.display, &query)
                    || state
                        .profile_label(&entry.key.scope)
                        .to_lowercase()
                        .contains(&query))
                && (!state.sidebar_has_warnings
                    || projection.signals.session_has_warning(&entry.key))
        })
        .map(|entry| &entry.key)
        .collect::<BTreeSet<_>>();
    let mut earlier = 0;
    let mut projects = Vec::<(Option<&Path>, ProjectPeriods)>::new();
    let mut locations = BTreeMap::new();
    let mut roots = projection
        .catalog
        .iter()
        .filter_map(|entry| {
            let lane = LaneId::root(entry.key.clone());
            (visible.contains(&entry.key) && !tree.root_is_nested(&lane, &visible))
                .then_some((entry, lane))
        })
        .collect::<Vec<_>>();
    roots.sort_by_key(|(entry, lane)| {
        (
            period(entry, lane, &live_roots, state.day_start),
            Reverse(entry.updated),
            &entry.key,
        )
    });
    for (entry, lane) in roots {
        let period = period(entry, &lane, &live_roots, state.day_start);
        if period == Period::Earlier {
            earlier += 1;
            if earlier > state.earlier_limit {
                continue;
            }
        }
        let path = project(projection, entry);
        let index = *locations.entry(path).or_insert_with(|| {
            let index = projects.len();
            projects.push((path, BTreeMap::new()));
            index
        });
        projects[index].1.entry(period).or_default().push(lane);
    }
    let has_more = earlier > state.earlier_limit;
    let mut scroll = col()
        .key(SCROLL)
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .scroll_anchor()
        .gap(t.padding);
    if projects.is_empty() {
        let (status, title, reason) = if projection.loading {
            (
                Notice::Loading,
                "Looking for sessions",
                "Scanning the configured observation sources.",
            )
        } else {
            (
                Notice::Empty,
                "No sessions found",
                "Change the filters or check source coverage.",
            )
        };
        scroll = scroll.child(notice(t, status, title, reason));
    }
    let rows = SessionRows {
        state,
        tokens: t,
        tree: &tree,
        directly_live: &live,
        visible: &visible,
    };
    for (path, groups) in projects {
        let title = project_title(state.display, path);
        let key = stable_key("r1c-project", &path);
        let mut block = col().w_full().gap(t.gap);
        for period in Period::ALL {
            let Some(lanes) = groups.get(&period) else {
                continue;
            };
            block = block.child(
                col()
                    .key(period.label())
                    .role("list")
                    .label(period.label())
                    .gap(t.compact)
                    .w_full()
                    .child(
                        caption(t, period.label())
                            .role("heading")
                            .level(4)
                            .px(t.gap),
                    )
                    .children(lanes.iter().map(|lane| rows.subtree(lane))),
            );
        }
        scroll = scroll.child(
            col()
                .key(key)
                .w_full()
                .gap(t.compact)
                .child(caption(t, title).role("heading").level(3).px(t.gap))
                .child(block),
        );
    }
    if has_more {
        scroll = scroll
            .child(
                button(t, LOAD_OLDER, "Load older")
                    .description(format!(
                        "{} earlier sessions remaining",
                        earlier - state.earlier_limit
                    ))
                    .on_press_tx(|state: &mut Workspace, tx| {
                        state.act(Action::LoadOlderSessions, tx)
                    }),
            )
            .on_at_bottom_if(move |state: &mut Workspace, bottom| {
                if bottom && state.earlier_limit < earlier {
                    state.earlier_limit = state.earlier_limit.saturating_add(EARLIER_PAGE);
                    return true;
                }
                false
            });
    } else if earlier > EARLIER_PAGE {
        scroll = scroll.child(
            button(t, LOAD_OLDER, "Load older")
                .aria_disabled(true)
                .description("All earlier sessions are shown"),
        );
    }
    scroll = scroll.child(coverage(state, t));
    let width = if narrow {
        col().w_full()
    } else {
        col().w(t.sidebar_width).shrink()
    };
    width
        .key("r1c-project-sidebar")
        .role("navigation")
        .label("All projects")
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .gap(t.gap)
        .padding(t.gap)
        .child(heading(t, "All projects"))
        .child(filters(state, t))
        .child(scroll)
}

fn rail_action(t: Tokens, key: &str, label: &str, active: bool, action: Action) -> El {
    button(t, key, label)
        .fill(if active {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .on_press_tx(move |state: &mut Workspace, tx| state.act(action.clone(), tx))
}

fn filters(state: &Workspace, t: Tokens) -> El {
    let profile = state.profile.as_ref().map_or_else(
        || "All profiles".to_owned(),
        |profile| state.profile_label(profile),
    );
    let adapter = state.provider.map_or("All providers", provider);
    let mut controls = col().gap(t.compact).w_full();
    if !state.display.private {
        controls = controls.child(
            text_input(&state.search, t.ui_font(t.body, 400.0))
                .key("r1c-project-search")
                .label("Search sessions")
                .placeholder("Search sessions", t.muted)
                .color(t.text)
                .caret(t.focus, t.selected)
                .padding(t.gap)
                .fill(t.surface)
                .radius(t.radius)
                .on_edit(|state: &mut Workspace| &mut state.search)
                .on_input_change(|state: &mut Workspace, tx| {
                    state.earlier_limit = EARLIER_PAGE;
                    tx.scroll_to_instant(SCROLL, 0.0, 0.0);
                }),
        );
    }
    controls
        .child(
            row()
                .w_full()
                .gap(t.compact)
                .child(
                    rail_action(
                        t,
                        "r1c-next-profile",
                        &profile,
                        state.profile.is_some(),
                        Action::NextProfile,
                    )
                    .description("Cycle profile filter")
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(
                    rail_action(
                        t,
                        "r1c-next-provider",
                        adapter,
                        state.provider.is_some(),
                        Action::NextProvider,
                    )
                    .description("Cycle provider filter")
                    .grow(1.0)
                    .min_w(0.0),
                ),
        )
        .child(
            rail_action(
                t,
                "r1e-filter-warnings",
                if state.sidebar_has_warnings {
                    "Has warnings: On"
                } else {
                    "Has warnings"
                },
                state.sidebar_has_warnings,
                Action::ToggleSidebarWarnings,
            )
            .description("Show only sessions with active run signals")
            .self_start(),
        )
        .child(
            row()
                .w_full()
                .gap(t.compact)
                .child(
                    rail_action(
                        t,
                        "r1c-project-usage",
                        "Usage",
                        state.page == Page::Usage,
                        Action::OpenView(Page::Usage),
                    )
                    .grow(1.0),
                )
                .child(
                    rail_action(
                        t,
                        "r1c-project-tasks",
                        "Background tasks",
                        state.page == Page::Background,
                        Action::OpenView(Page::Background),
                    )
                    .grow(1.0),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(t.compact)
                .child(
                    rail_action(
                        t,
                        "r1e-project-accounts",
                        "Accounts",
                        state.page == Page::Accounts,
                        Action::OpenView(Page::Accounts),
                    )
                    .grow(1.0),
                )
                .child(
                    rail_action(
                        t,
                        "r1e-project-settings",
                        "Settings",
                        state.page == Page::Settings,
                        Action::OpenView(Page::Settings),
                    )
                    .grow(1.0),
                ),
        )
}

fn project_title(display: Display, project: Option<&Path>) -> &str {
    if display.private && project.is_some() {
        return "Private project";
    }
    project
        .map(|path| path.file_name().unwrap_or(path.as_os_str()))
        .and_then(|name| name.to_str())
        .unwrap_or("Project unrecorded")
}

struct SessionRows<'a> {
    state: &'a Workspace,
    tokens: Tokens,
    tree: &'a LaneTree<'a>,
    directly_live: &'a BTreeSet<LaneId>,
    visible: &'a BTreeSet<&'a agent_lens_runtime::observation::SessionKey>,
}

impl SessionRows<'_> {
    fn subtree(&self, root: &LaneId) -> El {
        let t = self.tokens;
        let mut block = col().w_full().gap(t.compact);
        let mut visited = BTreeSet::new();
        let mut stack = vec![(root, 0usize)];
        while let Some((lane, depth)) = stack.pop() {
            if !visited.insert(lane) {
                continue;
            }
            if depth != 0 && !self.visible.contains(&lane.session) {
                continue;
            }
            let indent = depth.min(3) as f32 * t.gap;
            block = block.child(
                col()
                    .w_full()
                    .pl(indent)
                    .child(self.item(lane, root, depth)),
            );
            if let Some(pending) = self.tree.pending.get(lane) {
                block = block.children(pending.iter().map(|spawn| {
                    caption(t, "Child transcript unavailable · Source not found")
                        .key(stable_key("r1c-project-pending", *spawn))
                        .pl(indent + t.gap)
                }));
            }
            if lane.agent.is_none()
                && let Some(unresolved) = self.tree.unresolved.get(&lane.session)
            {
                stack.extend(unresolved.iter().rev().map(|lane| (lane, depth + 1)));
            }
            if let Some(children) = self.tree.children.get(lane) {
                stack.extend(children.iter().rev().map(|lane| (lane, depth + 1)));
            }
        }
        block
    }

    fn item(&self, lane: &LaneId, root: &LaneId, depth: usize) -> El {
        let t = self.tokens;
        let projection = &self.state.projection;
        let display = self.state.display;
        let entry = self.tree.entries.get(&lane.session).copied();
        let title = if lane.agent.is_some() {
            display.lane(lane)
        } else {
            let title = entry.and_then(|entry| title(projection, entry));
            match title {
                Some(title) => display.content(title).to_owned(),
                None => format!("{} session", provider(lane.session.provider)),
            }
        };
        let mut description = format!(
            "{} · {}",
            provider(lane.session.provider),
            self.state.profile_label(&lane.session.scope),
        );
        if depth != 0 && (lane.session != root.session || self.tree.parents.contains_key(lane)) {
            description.push_str(" · Child lane");
        }
        if let Some(entry) = entry {
            if lane.session != root.session {
                let child_project = project(projection, entry);
                description.push_str(" · ");
                description.push_str(project_title(display, child_project));
            }
            if self.directly_live.contains(lane) {
                description.push_str(" · Observed live");
            } else if depth == 0 && entry.writer_marker {
                description.push_str(" · Writer present");
            }
        }
        if let Some(relation) = projection.ancestry.parents.get(lane)
            && let Some(reason) = relation.reason
        {
            description.push_str(" · ");
            description.push_str(ancestry_reason(reason));
        }
        if let Some(reason) = projection.unavailable.get(&lane.session) {
            description.push_str(" · Transcript unavailable · ");
            description.push_str(reason);
        } else if entry.is_some_and(|entry| transcript_missing(entry, lane)) {
            description.push_str(" · Transcript unavailable · Source not found");
        } else if lane.agent.is_some()
            && projection.snapshot.lanes.get(lane).is_some_and(|lane| {
                !lane
                    .rows
                    .iter()
                    .any(|row| transcript_source(row.source.class))
            })
        {
            description.push_str(" · Transcript unavailable · Only agent metadata was recorded");
        }
        let selected = self.state.selected.as_ref() == Some(lane);
        let key = session_key(lane);
        let parent_key = stable_key("r1e-sidebar-open-parent", lane);
        let parent_action = (!display.private)
            .then(|| accounts::open_parent_button(self.state, t, lane, &parent_key))
            .flatten()
            .map(|control| control.fill(Color::TRANSPARENT));
        let row_item = if display.private {
            description.push_str(" · Transcript links are hidden in Private display");
            list_row(t, &key, &title, &description, selected).disabled(true)
        } else {
            let lane = lane.clone();
            list_row(t, &key, &title, &description, selected).on_press_tx(
                move |state: &mut Workspace, tx| state.act(Action::OpenLane(lane.clone()), tx),
            )
        };
        let loop_warning = (!projection.signals.live_loops_for_lane(lane).is_empty())
            .then(|| badge(t, "Possible loop", t.warning));
        let checks_warning = lane
            .agent
            .is_none()
            .then(|| {
                projection
                    .signals
                    .session_latest_checks
                    .get(&lane.session)
                    .map(|check| {
                        badge(
                            t,
                            &accounts::checks_outcome_text(self.state, &check.outcome),
                            t.warning,
                        )
                    })
            })
            .flatten();
        let context_warning = projection
            .signals
            .contexts
            .get(lane)
            .filter(|ctx| ctx.level.is_some())
            .and_then(|ctx| shared::context_indicator(t, ctx));
        if parent_action.is_none()
            && loop_warning.is_none()
            && checks_warning.is_none()
            && context_warning.is_none()
        {
            return row_item;
        }
        col().w_full().gap(t.compact).child(row_item).child(
            row()
                .w_full()
                .px(t.gap)
                .gap(t.compact)
                .center_y()
                .flex_wrap()
                .children(loop_warning)
                .children(checks_warning)
                .children(context_warning)
                .children(parent_action),
        )
    }
}

fn ancestry_reason(issue: AncestryIssue) -> &'static str {
    match issue {
        AncestryIssue::MissingParent => "Parent session missing",
        AncestryIssue::MissingSpawn => "Spawning action unavailable",
        AncestryIssue::ConflictingSpawn => "Conflicting spawning actions",
        AncestryIssue::CyclicAncestry => "Cyclic relationship",
        AncestryIssue::ConflictingDepth => "Conflicting recorded agent depths",
        AncestryIssue::MissingStartup => "Startup evidence missing",
        AncestryIssue::ConflictingStartup => "Conflicting startup evidence",
        AncestryIssue::ConflictingTask => "Conflicting task evidence",
        AncestryIssue::MissingWorkdir => "Working directory unrecorded",
        AncestryIssue::WorkdirMismatch => "Recorded working directories differ",
        AncestryIssue::MissingInterval => "Launch time unrecorded",
        AncestryIssue::StaleCandidate => "Recorded source changed",
        AncestryIssue::MissingRollout => "Session rollout missing",
        AncestryIssue::AmbiguousRollout => "Several session rollouts match",
        AncestryIssue::AmbiguousTurn => "Several turns match",
        AncestryIssue::ClaimedTurn => "Several launches claim this turn",
        AncestryIssue::UnverifiedHome => "Provider home unverified",
    }
}

fn coverage(state: &Workspace, t: Tokens) -> El {
    let mut block = col()
        .key("r1c-project-coverage")
        .role("group")
        .label("Source coverage")
        .w_full()
        .gap(t.compact)
        .child(caption(t, "Source coverage").role("heading").level(3));
    let sources = state
        .projection
        .coverage
        .iter()
        .filter(|item| {
            state
                .profile
                .as_ref()
                .is_none_or(|profile| match (profile, &item.scope) {
                    (RootKind::Observation(_), RootKind::Observation(_)) => true,
                    _ => profile == &item.scope,
                })
                && state
                    .provider
                    .is_none_or(|provider| provider == item.provider)
        })
        .collect::<Vec<_>>();
    if sources.is_empty() {
        return block.child(caption(t, "No source coverage for these filters"));
    }
    let mut occurrences = BTreeMap::new();
    for item in sources {
        let scope = (item.provider, &item.scope, item.class);
        let occurrence = occurrences.entry(scope).or_insert(0u32);
        let key = stable_key("r1c-project-coverage", &(scope, *occurrence));
        *occurrence += 1;
        let text = format!(
            "{} · {} · {} · {}",
            provider(item.provider),
            state.profile_label(&item.scope),
            coverage_source(item),
            coverage_state(item.state),
        );
        block = block.child(caption(t, text).key(key));
    }
    block
}

fn coverage_source(coverage: &Coverage) -> &'static str {
    match coverage.class {
        None => "Observation root",
        Some(SourceClass::ClaudeMain) => "Main transcripts",
        Some(SourceClass::ClaudeChild) => "Child transcripts",
        Some(SourceClass::ClaudeChildMetadata) => "Child metadata",
        Some(SourceClass::ClaudePresence) => "Presence",
        Some(SourceClass::ClaudeTask) => "Tasks",
        Some(SourceClass::CodexRollout) => "Rollouts",
        Some(SourceClass::CodexArchive) => "Archives",
        Some(SourceClass::CodexIndex) => "Index",
        Some(SourceClass::CodexWriter) => "Writer markers",
    }
}

fn coverage_state(state: SourceState) -> &'static str {
    match state {
        SourceState::Ready => "Ready",
        SourceState::Missing => "Missing",
        SourceState::Denied => "Access denied",
        SourceState::Rejected => "Source rejected",
        SourceState::Unavailable => "Temporarily unavailable",
    }
}
