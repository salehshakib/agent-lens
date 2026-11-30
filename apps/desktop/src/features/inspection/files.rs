use std::collections::BTreeMap;
use std::path::Path;

use agent_lens_runtime::observation::session::{
    DiffCompleteness, FileAction, FileEntry, FileOperation, FileStatus, ProjectId, RowId,
};
use agent_lens_ui::components::{Notice, button, caption, card, label, notice};
use agent_lens_ui::tokens::Tokens;
use rune::{El, col, row};

use super::super::projects::shared::{Action, DETAIL_PAGE, provider, stable_key};
use super::super::transcript::Workspace;
use super::{action, agents, disabled, page_range, pager};

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum FileFilter {
    #[default]
    All,
    Read,
    Changed,
    Mentioned,
}

impl FileFilter {
    const ALL: [(Self, &'static str); 4] = [
        (Self::All, "All"),
        (Self::Read, "Read"),
        (Self::Changed, "Changed"),
        (Self::Mentioned, "Mentioned"),
    ];

    fn accepts(self, operation: FileOperation) -> bool {
        match self {
            Self::All => true,
            Self::Read => operation == FileOperation::Read,
            Self::Changed => matches!(
                operation,
                FileOperation::Edit
                    | FileOperation::Add
                    | FileOperation::Delete
                    | FileOperation::Move
            ),
            Self::Mentioned => operation == FileOperation::Mention,
        }
    }
}

pub(super) fn view(state: &Workspace, t: Tokens) -> El {
    let mut filters = row().w_full().gap(t.compact).flex_wrap();
    for (filter, name) in FileFilter::ALL {
        let selected = state.file_filter == filter;
        let control = action(
            t,
            &format!("r1c-files-{name}"),
            name,
            Action::FilterFiles(filter),
        )
        .role("radio")
        .checked(selected);
        filters = filters.child(if selected {
            control.fill(t.selected)
        } else {
            control
        });
    }
    filters = filters
        .child(
            action(
                t,
                "r1c-files-provider",
                state.file_provider.map_or("All providers", provider),
                Action::NextFileProvider,
            )
            .description("Change the provider filter"),
        )
        .child(
            action(
                t,
                "r1c-files-lane",
                if state.file_lane_only {
                    "Selected lane"
                } else {
                    "Linked lanes"
                },
                Action::ToggleFileLane,
            )
            .description("Switch between the selected lane and linked lanes"),
        );

    let body = col().w_full().gap(t.gap).child(filters);
    card(
        t,
        "r1c-files",
        "Files changed",
        "",
        body.child(entries(state, t)),
    )
}

fn entries(state: &Workspace, t: Tokens) -> El {
    let Some(selected) = &state.selected else {
        return notice(
            t,
            Notice::Empty,
            "No transcript selected",
            "Open a session from All projects.",
        );
    };
    let lanes = agents::scope(state, selected);
    let mut groups = Vec::new();
    for entry in state.projection.files.entries() {
        let mut by_lane = BTreeMap::<_, Vec<_>>::new();
        for action in entry
            .actions
            .iter()
            .filter_map(|id| state.projection.files.action(id))
        {
            let in_scope = if state.file_lane_only {
                &action.lane == selected
            } else {
                lanes.contains(&action.lane)
            };
            if in_scope
                && state
                    .file_provider
                    .is_none_or(|provider| action.lane.session.provider == provider)
                && state.file_filter.accepts(action.operation)
            {
                by_lane.entry(&action.lane).or_default().push(action);
            }
        }
        groups.extend(by_lane.into_values().map(|actions| (entry, actions)));
    }
    if groups.is_empty() {
        return notice(
            t,
            Notice::Empty,
            "No matching file activity",
            "File evidence for this scope will appear here.",
        );
    }

    let range = page_range(groups.len(), state.view_page, DETAIL_PAGE);
    let mut rows = col().w_full().gap(t.gap);
    for (entry, actions) in &groups[range.clone()] {
        rows = rows.child(entry_row(state, t, entry, actions));
    }
    if groups.len() > DETAIL_PAGE {
        rows = rows.child(pager(t, range, groups.len(), false));
    }
    rows
}

fn entry_row(state: &Workspace, t: Tokens, entry: &FileEntry, actions: &[&FileAction]) -> El {
    let latest = actions.last().expect("nonempty file activity");
    let key = stable_key("r1c-file", &(&entry.project, &entry.path, &latest.lane));
    let path = project_path(&entry.project, &entry.path).to_string_lossy();
    let path = state.display.content(&path);
    let counts = [
        (
            actions
                .iter()
                .filter(|a| a.status == FileStatus::Read)
                .count(),
            "read",
        ),
        (
            actions
                .iter()
                .filter(|a| {
                    a.status == FileStatus::Requested && FileFilter::Changed.accepts(a.operation)
                })
                .count(),
            "proposed",
        ),
        (
            actions
                .iter()
                .filter(|a| a.status == FileStatus::Applied)
                .count(),
            "applied",
        ),
        (
            actions
                .iter()
                .filter(|a| a.operation == FileOperation::Mention)
                .count(),
            "mentioned",
        ),
        (
            actions
                .iter()
                .filter(|a| a.status == FileStatus::Inferred)
                .count(),
            "inferred",
        ),
    ];
    let activity = counts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, operation)| format!("{count} {operation}"))
        .collect::<Vec<_>>()
        .join(" · ");
    let lane = state.display.lane(&latest.lane);
    let summary = format!(
        "{} · {} · {} · {lane}",
        status(latest.status),
        origin(latest),
        provider(latest.lane.session.provider)
    );

    let open_key = format!("{key}-open");
    let diff_key = format!("{key}-diff");
    let evidence_key = format!("{key}-evidence");
    let open = match (&latest.project, state.display.private) {
        (_, true) => disabled(
            t,
            &open_key,
            "Open",
            "Private display hides current file contents.",
        ),
        (ProjectId::Local(_), false) => action(
            t,
            &open_key,
            "Open",
            Action::OpenFile(latest.id.clone(), open_key.clone()),
        )
        .description(format!("Open current file {path}")),
        _ => disabled(
            t,
            &open_key,
            "Open",
            "The recorded file path has no current project approval.",
        ),
    };

    let diff_action = actions
        .iter()
        .rev()
        .copied()
        .find(|a| a.completeness != DiffCompleteness::Unavailable);
    let diff = match (diff_action, state.display.private) {
        (_, true) => disabled(
            t,
            &diff_key,
            "Diff",
            "Private display hides recorded diffs.",
        ),
        (Some(a), false) if matches!(a.project, ProjectId::Local(_)) => action(
            t,
            &diff_key,
            "Diff",
            Action::OpenDiff(a.id.clone(), diff_key.clone()),
        )
        .description(format!("Open recorded diff for {path}")),
        (Some(_), false) => disabled(
            t,
            &diff_key,
            "Diff",
            "The recorded file path has no current project approval.",
        ),
        (None, false) => disabled(
            t,
            &diff_key,
            "Diff",
            "No recorded diff is available for this file.",
        ),
    };

    let evidence = evidence_button(
        t,
        &evidence_key,
        "Jump to event",
        latest.tool.as_ref().or_else(|| latest.evidence.last()),
        state.display.private,
    );
    let mut item = col()
        .key(&key)
        .role("group")
        .label(path)
        .w_full()
        .gap(t.compact)
        .child(label(t, path))
        .child(caption(
            t,
            if activity.is_empty() {
                summary
            } else {
                format!("{activity} · {summary}")
            },
        ));
    if let Some(destination) = &latest.moved_to {
        let destination = project_path(&entry.project, destination).to_string_lossy();
        item = item.child(caption(
            t,
            format!("Moved to {}", state.display.content(&destination)),
        ));
    }
    if diff_action.is_none() {
        item = item.child(caption(t, "No recorded diff"));
    }
    item.child(
        row()
            .gap(t.compact)
            .flex_wrap()
            .child(open)
            .child(diff)
            .child(evidence),
    )
}

pub(super) fn evidence_button(
    t: Tokens,
    key: &str,
    title: &str,
    id: Option<&RowId>,
    private: bool,
) -> El {
    match (id, private) {
        (_, true) => disabled(
            t,
            key,
            title,
            "Private display hides links to source events.",
        ),
        (Some(id), false) => action(t, key, title, Action::OpenEvidence(id.clone())),
        (None, false) => button(t, key, title)
            .disabled(true)
            .description("The source event is unavailable."),
    }
}

fn project_path<'a>(project: &ProjectId, path: &'a Path) -> &'a Path {
    match project {
        ProjectId::Local(root) | ProjectId::Recorded(root) => {
            path.strip_prefix(root).unwrap_or(path)
        }
        ProjectId::Unresolved(_) => path,
    }
}

fn origin(action: &FileAction) -> &'static str {
    match action.operation {
        FileOperation::Read => "Read",
        FileOperation::Edit => "Edit",
        FileOperation::Add => "Add",
        FileOperation::Delete => "Delete",
        FileOperation::Move => "Move",
        FileOperation::Mention => "Mention",
        FileOperation::Checkpoint => "Checkpoint",
    }
}

fn status(status: FileStatus) -> &'static str {
    match status {
        FileStatus::Requested => "Requested",
        FileStatus::Read => "Observed read",
        FileStatus::Applied => "Applied",
        FileStatus::Failed => "Failed",
        FileStatus::Inferred => "Inferred",
        FileStatus::Recorded => "Recorded",
        FileStatus::Conflicting => "Conflicting evidence",
    }
}
