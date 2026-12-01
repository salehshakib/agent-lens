pub(crate) mod observer;
pub(crate) mod shared;
mod sidebar_catalog;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::SystemTime;

use agent_lens_runtime::observation::session::{AncestryIssue, LaneId};
use agent_lens_runtime::observation::{Coverage, RootKind, SessionKey, SourceClass, SourceState};
use agent_lens_ui::chrome::{SessionItemProps, session_item, sidebar_nav, sidebar_section_heading};
use agent_lens_ui::components::{
    AgentBrand, AgentState, Notice, SessionActivity, button, caption, heading, notice,
};
use agent_lens_ui::icons::{FIND, HOME, NEW};
use agent_lens_ui::tokens::Tokens;
use rune::{Color, Cx, El, ScrollSpec, col, row, text, text_input};

use self::shared::{
    Action, Display, Page, Projection, brand, provider, stable_key, transcript_source,
};
use super::inspection::{accounts, lane_status};
use super::transcript::Workspace;
use sidebar_catalog::{
    LaneTree, Period, directly_live, matches_scope, matches_search, period, project, title,
    transcript_missing, with_live_descendants,
};

pub(crate) const EARLIER_PAGE: usize = 25;
pub(crate) const SCROLL: &str = "r1c-project-scroll";
pub(crate) const LOAD_OLDER: &str = "r1c-project-load-older";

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

pub(crate) struct TabEntry {
    pub lane: LaneId,
    pub title: String,
    pub description: String,
    pub brand: AgentBrand,
    pub activity: SessionActivity,
}

pub(crate) fn session_tabs(state: &Workspace) -> Vec<TabEntry> {
    let projection = &state.projection;
    let tree = LaneTree::new(projection);
    let directly = directly_live(projection, SystemTime::now());
    let live_roots = with_live_descendants(&directly, &tree);

    let mut roots: Vec<_> = projection
        .catalog
        .iter()
        .filter(|entry| matches_scope(&entry.key, state.profile.as_ref(), state.provider))
        .map(|entry| (entry, LaneId::root(entry.key.clone())))
        .collect();
    roots.sort_by_key(|(entry, lane)| {
        (
            period(entry, lane, &live_roots, state.day_start),
            Reverse(entry.updated),
            &entry.key,
        )
    });

    let mut tabs = Vec::new();
    for (entry, lane) in roots.into_iter().take(5) {
        tabs.push(tab_entry_for_lane(state, &directly, &lane, Some(entry)));
    }
    if let Some(selected) = &state.selected
        && !tabs.iter().any(|item| &item.lane == selected)
    {
        let entry = tree.entries.get(&selected.session).copied();
        tabs.push(tab_entry_for_lane(state, &directly, selected, entry));
    }
    tabs
}

fn tab_entry_for_lane(
    state: &Workspace,
    directly_live: &BTreeSet<LaneId>,
    lane: &LaneId,
    entry: Option<&agent_lens_runtime::observation::CatalogEntry>,
) -> TabEntry {
    let session_title = lane_display_title(state, lane, entry);
    let proj_name = entry
        .and_then(|e| project(&state.projection, e))
        .map(|p| project_title(state.display, Some(p)))
        .unwrap_or("Local");
    let activity = lane_activity(&state.projection, directly_live, lane);
    let description = format!(
        "{proj_name} / {} / {}",
        provider(lane.session.provider),
        activity.label()
    );
    TabEntry {
        lane: lane.clone(),
        title: session_title,
        description,
        brand: brand(lane.session.provider),
        activity,
    }
}

pub(crate) fn sidebar(state: &Workspace, _cx: &mut Cx<Workspace>, t: Tokens, narrow: bool) -> El {
    let projection = &state.projection;
    let tree = LaneTree::new(projection);
    let live = directly_live(projection, SystemTime::now());
    let live_roots = with_live_descendants(&live, &tree);
    let visible = matching_sessions(state);

    let mut earlier = 0;
    let mut periods = BTreeMap::<Period, Vec<LaneId>>::new();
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
        let p = period(entry, &lane, &live_roots, state.day_start);
        if p == Period::Earlier {
            earlier += 1;
            if earlier > state.earlier_limit {
                continue;
            }
        }
        periods.entry(p).or_default().push(lane);
    }
    let has_more = earlier > state.earlier_limit;

    let mut scroll = col()
        .key(SCROLL)
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .scroll_anchor()
        .gap(t.gap)
        .child(sidebar_section_heading(t, "SESSIONS"));

    if periods.is_empty() {
        let (status, title, reason) = if projection.loading {
            (
                Notice::Loading,
                "Looking for sessions",
                "Scanning the configured observation sources.",
            )
        } else if state.profiles.profiles.is_empty() {
            (
                Notice::Empty,
                "No approved sources",
                "Approve Claude Code or Codex history folders to view sessions.",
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

    for period in Period::ALL {
        let Some(lanes) = periods.get(&period) else {
            continue;
        };
        scroll = scroll.child(
            col()
                .key(period.label())
                .role("list")
                .label(period.label())
                .gap(3.0)
                .w_full()
                .child(
                    text(period.label())
                        .font(t.ui_font(11.0, 500.0))
                        .color(t.muted)
                        .role("heading")
                        .level(3)
                        .px(t.padding),
                )
                .children(lanes.iter().map(|lane| rows.subtree(lane))),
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

    let nav_links = col()
        .w_full()
        .gap(2.0)
        .child(sidebar_nav(t, "r1f-nav-home", "Home", &HOME).on_press_tx(
            |state: &mut Workspace, tx| {
                state.act(Action::OpenView(Page::Projects), tx);
            },
        ))
        .child(
            sidebar_nav(t, "r1f-nav-search", "Search sessions", &FIND).on_press_tx(
                |state: &mut Workspace, tx| {
                    if !state.display.private {
                        tx.focus("r1c-project-search", true);
                    }
                },
            ),
        )
        .child(
            sidebar_nav(t, "r1f-nav-new", "New session", &NEW).on_press_tx(
                |state: &mut Workspace, tx| {
                    state.act(Action::OpenNewSession, tx);
                },
            ),
        );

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
        .pt(t.compact)
        .child(nav_links)
        .child(filters(state, t))
        .child(scroll)
        .child(footer_nav(state, t))
}

pub(crate) fn all_projects_page(state: &Workspace, t: Tokens) -> El {
    let projection = &state.projection;
    let tree = LaneTree::new(projection);
    let live = directly_live(projection, SystemTime::now());
    let live_roots = with_live_descendants(&live, &tree);

    let visible = matching_sessions(state);
    let mut projects = Vec::<(Option<&Path>, Vec<LaneId>)>::new();
    let mut locations = BTreeMap::new();

    let mut roots = projection
        .catalog
        .iter()
        .filter(|entry| visible.contains(&entry.key))
        .map(|entry| (entry, LaneId::root(entry.key.clone())))
        .collect::<Vec<_>>();
    roots.retain(|(_, lane)| !tree.root_is_nested(lane, &visible));
    roots.sort_by_key(|(entry, lane)| {
        (
            period(entry, lane, &live_roots, state.day_start),
            Reverse(entry.updated),
            &entry.key,
        )
    });

    let mut earlier = 0;
    for (entry, lane) in roots {
        if period(entry, &lane, &live_roots, state.day_start) == Period::Earlier {
            earlier += 1;
            if earlier > state.earlier_limit {
                continue;
            }
        }
        let path = project(projection, entry);
        let index = *locations.entry(path).or_insert_with(|| {
            let index = projects.len();
            projects.push((path, Vec::new()));
            index
        });
        projects[index].1.push(lane);
    }

    let mut page = col().key("r1f-all-projects").w_full().gap(t.section).child(
        text("All projects")
            .font(t.ui_font(t.title, 600.0))
            .color(t.text)
            .role("heading")
            .level(1),
    );

    if projects.is_empty() {
        let (kind, title, detail) = if projection.loading {
            (
                Notice::Loading,
                "Looking for sessions",
                "Scanning the approved history folders.",
            )
        } else if projection.catalog.is_empty() {
            (
                Notice::Empty,
                "No projects yet",
                "Sessions from approved Claude Code and Codex folders will appear here.",
            )
        } else {
            (
                Notice::Empty,
                "No matching projects",
                "Change the session filters to find projects.",
            )
        };
        return page.child(notice(t, kind, title, detail));
    }

    let rows = SessionRows {
        state,
        tokens: t,
        tree: &tree,
        directly_live: &live,
        visible: &visible,
    };
    for (path, lanes) in projects {
        let title = project_title(state.display, path);
        let key = stable_key("r1f-projects-group", &path);
        page = page.child(
            col()
                .key(key)
                .w_full()
                .gap(t.compact)
                .padding(t.padding)
                .radius(t.pane_radius)
                .fill(t.surface)
                .child(heading(t, title))
                .children(
                    lanes
                        .iter()
                        .map(|lane| rows.one_line_row(lane, lane, 0, "r1f-projects-row")),
                ),
        );
    }
    if earlier > EARLIER_PAGE {
        page = page.child(
            button(t, "r1f-projects-load-older", "Load older")
                .aria_disabled(earlier <= state.earlier_limit)
                .description(if earlier > state.earlier_limit {
                    format!(
                        "{} earlier sessions remaining",
                        earlier - state.earlier_limit
                    )
                } else {
                    "All earlier sessions are shown".to_owned()
                })
                .self_start()
                .on_press_tx(move |state: &mut Workspace, tx| {
                    if state.earlier_limit < earlier {
                        state.act(Action::LoadOlderSessions, tx);
                    }
                }),
        );
    }
    page
}

fn matching_sessions(state: &Workspace) -> BTreeSet<&SessionKey> {
    let projection = &state.projection;
    let query = if state.display.private {
        String::new()
    } else {
        state.search.text.trim().to_lowercase()
    };
    projection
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
        .collect()
}

pub(crate) fn search_popover_body(state: &Workspace, t: Tokens) -> El {
    let projection = &state.projection;
    let tree = LaneTree::new(projection);
    let live = directly_live(projection, SystemTime::now());
    let visible = matching_sessions(state);
    let rows = SessionRows {
        state,
        tokens: t,
        tree: &tree,
        directly_live: &live,
        visible: &visible,
    };

    let mut matches: Vec<_> = projection
        .catalog
        .iter()
        .filter(|entry| visible.contains(&entry.key))
        .collect();
    matches.sort_by_key(|entry| (Reverse(entry.updated), &entry.key));

    let input = if state.display.private {
        caption(t, "Search is disabled in Private display.")
    } else {
        text_input(&state.search, t.ui_font(t.body, 400.0))
            .key("r1f-search-input")
            .label("Search sessions")
            .placeholder("Search by title, project or agent", t.muted)
            .single_line()
            .color(t.text)
            .caret(t.focus, t.selected)
            .padding(t.gap)
            .fill(t.panel)
            .radius(t.radius)
            .on_edit(|state: &mut Workspace| &mut state.search)
    };

    let mut list = col().w_full().gap(t.compact).child(input);
    if matches.is_empty() {
        list = list.child(caption(t, "No matching sessions."));
    } else {
        for entry in matches.into_iter().take(8) {
            let lane = LaneId::root(entry.key.clone());
            list = list.child(rows.one_line_row(&lane, &lane, 0, "r1f-search-row"));
        }
    }
    list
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
    let mut controls = col().gap(t.compact).w_full().px(t.compact);
    if !state.display.private {
        controls = controls.child(
            row()
                .h(28.0)
                .px(t.gap)
                .gap(t.compact)
                .center_y()
                .radius(t.radius)
                .fill(t.surface)
                .child(
                    text_input(&state.search, t.ui_font(13.0, 400.0))
                        .key("r1c-project-search")
                        .label("Search sessions")
                        .placeholder("Filter sessions…", t.muted)
                        .single_line()
                        .color(t.text)
                        .caret(t.focus, t.selected)
                        .grow(1.0)
                        .min_w(0.0)
                        .focus_ring(t.focus_width, -t.focus_width, t.focus)
                        .on_edit(|state: &mut Workspace| &mut state.search)
                        .on_input_change(|state: &mut Workspace, tx| {
                            state.earlier_limit = EARLIER_PAGE;
                            tx.scroll_to_instant(SCROLL, 0.0, 0.0);
                        }),
                ),
        );
    }
    controls.child(
        row()
            .w_full()
            .gap(2.0)
            .flex_wrap()
            .child(
                rail_action(
                    t,
                    "r1c-next-profile",
                    &profile,
                    state.profile.is_some(),
                    Action::NextProfile,
                )
                .description("Cycle profile filter")
                .shrink()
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
                .shrink()
                .min_w(0.0),
            )
            .child(
                rail_action(
                    t,
                    "r1e-filter-warnings",
                    if state.sidebar_has_warnings {
                        "Has warnings: On"
                    } else {
                        "Warnings"
                    },
                    state.sidebar_has_warnings,
                    Action::ToggleSidebarWarnings,
                )
                .description("Show only sessions with active run signals"),
            ),
    )
}

fn footer_nav(state: &Workspace, t: Tokens) -> El {
    col()
        .w_full()
        .gap(2.0)
        .px(t.compact)
        .pb(t.compact)
        .child(
            row()
                .w_full()
                .gap(2.0)
                .child(
                    rail_action(
                        t,
                        "r1c-project-usage",
                        "Usage",
                        state.page == Page::Usage,
                        Action::OpenView(Page::Usage),
                    )
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(
                    rail_action(
                        t,
                        "r1c-project-tasks",
                        "Tasks",
                        state.page == Page::Background,
                        Action::OpenView(Page::Background),
                    )
                    .description("Background tasks")
                    .grow(1.0)
                    .min_w(0.0),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(2.0)
                .child(
                    rail_action(
                        t,
                        "r1e-project-accounts",
                        "Accounts",
                        state.page == Page::Accounts,
                        Action::OpenView(Page::Accounts),
                    )
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(
                    rail_action(
                        t,
                        "r1e-project-settings",
                        "Settings",
                        state.page == Page::Settings,
                        Action::OpenView(Page::Settings),
                    )
                    .grow(1.0)
                    .min_w(0.0),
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

fn lane_display_title(
    state: &Workspace,
    lane: &LaneId,
    entry: Option<&agent_lens_runtime::observation::CatalogEntry>,
) -> String {
    if lane.agent.is_some() {
        state.display.lane(lane)
    } else {
        let raw = entry.and_then(|entry| title(&state.projection, entry));
        match raw {
            Some(title) => state.display.content(title).to_owned(),
            None => format!("{} session", provider(lane.session.provider)),
        }
    }
}

fn lane_activity(
    projection: &Projection,
    directly_live: &BTreeSet<LaneId>,
    lane: &LaneId,
) -> SessionActivity {
    if directly_live.contains(lane) {
        return SessionActivity::Running;
    }
    let has_loop = !projection.signals.live_loops_for_lane(lane).is_empty();
    let has_check_warning = lane.agent.is_none()
        && projection
            .signals
            .session_latest_checks
            .contains_key(&lane.session);
    let has_context_warning = projection
        .signals
        .contexts
        .get(lane)
        .is_some_and(|ctx| ctx.level.is_some());
    let (status, chip) = lane_status(&projection.snapshot, lane);
    if has_loop || has_check_warning || has_context_warning || status == "Failed" {
        return SessionActivity::Waiting;
    }
    if matches!(chip, Some(AgentState::Done)) {
        return SessionActivity::Finished;
    }
    SessionActivity::Idle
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
        let mut block = col().w_full().gap(2.0);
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

    fn describe(
        &self,
        lane: &LaneId,
        root: &LaneId,
        depth: usize,
    ) -> (String, String, SessionActivity) {
        let projection = &self.state.projection;
        let display = self.state.display;
        let entry = self.tree.entries.get(&lane.session).copied();
        let title = lane_display_title(self.state, lane, entry);
        let proj = entry
            .and_then(|entry| project(projection, entry))
            .map(|p| project_title(display, Some(p)))
            .unwrap_or("Project unrecorded");

        let mut parts = vec![
            proj.to_owned(),
            provider(lane.session.provider).to_owned(),
            self.state.profile_label(&lane.session.scope),
        ];
        if depth != 0 && (lane.session != root.session || self.tree.parents.contains_key(lane)) {
            parts.push("Child lane".to_owned());
        }
        if let Some(entry) = entry {
            if self.directly_live.contains(lane) {
                parts.push("Observed live".to_owned());
            } else if depth == 0 && entry.writer_marker {
                parts.push("Writer present".to_owned());
            }
        }
        if let Some(relation) = projection.ancestry.parents.get(lane)
            && let Some(reason) = relation.reason
        {
            parts.push(ancestry_reason(reason).to_owned());
        }
        if let Some(reason) = projection.unavailable.get(&lane.session) {
            parts.push(format!("Transcript unavailable · {reason}"));
        } else if entry.is_some_and(|entry| transcript_missing(entry, lane)) {
            parts.push("Transcript unavailable · Source not found".to_owned());
        } else if lane.agent.is_some()
            && projection.snapshot.lanes.get(lane).is_some_and(|lane| {
                !lane
                    .rows
                    .iter()
                    .any(|row| transcript_source(row.source.class))
            })
        {
            parts.push("Transcript unavailable · Only agent metadata was recorded".to_owned());
        }
        if !projection.signals.live_loops_for_lane(lane).is_empty() {
            parts.push("Possible loop".to_owned());
        }
        if lane.agent.is_none()
            && let Some(check) = projection.signals.session_latest_checks.get(&lane.session)
        {
            parts.push(accounts::checks_outcome_text(self.state, &check.outcome));
        }
        if let Some(ctx) = projection.signals.contexts.get(lane)
            && let Some(level) = ctx.level
        {
            parts.push(format!("Context {}", accounts::context_level_label(level)));
        }
        let activity = lane_activity(projection, self.directly_live, lane);
        parts.push(activity.label().to_owned());
        (title, parts.join(" · "), activity)
    }

    fn one_line_row(&self, lane: &LaneId, root: &LaneId, depth: usize, key_prefix: &str) -> El {
        let t = self.tokens;
        let display = self.state.display;
        let (title, mut description, activity) = self.describe(lane, root, depth);
        let selected = self.state.selected.as_ref() == Some(lane);
        let key = if key_prefix == "r1c-project-session" {
            session_key(lane)
        } else {
            stable_key(key_prefix, lane)
        };
        if display.private {
            description.push_str(" · Transcript links are hidden in Private display");
        }
        let row_item = session_item(
            t,
            SessionItemProps {
                key: &key,
                title: &title,
                description: &description,
                brand: brand(lane.session.provider),
                activity,
                selected,
                tab: false,
            },
        );
        if display.private {
            row_item.disabled(true)
        } else {
            let lane = lane.clone();
            row_item.on_press_tx(move |state: &mut Workspace, tx| {
                state.act(Action::OpenLane(lane.clone()), tx);
            })
        }
    }

    fn item(&self, lane: &LaneId, root: &LaneId, depth: usize) -> El {
        let t = self.tokens;
        let row_item = self.one_line_row(lane, root, depth, "r1c-project-session");
        let parent_key = stable_key("r1e-sidebar-open-parent", lane);
        let parent_action = (!self.state.display.private)
            .then(|| accounts::open_parent_button(self.state, t, lane, &parent_key))
            .flatten()
            .map(|control| control.fill(Color::TRANSPARENT));
        let Some(parent_btn) = parent_action else {
            return row_item;
        };
        col()
            .w_full()
            .gap(2.0)
            .child(row_item)
            .child(row().w_full().pl(t.padding).child(parent_btn))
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
        .px(t.gap)
        .gap(2.0)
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
