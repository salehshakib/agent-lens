use std::fs;
use std::path::{Component, Path};
use std::time::{SystemTime, UNIX_EPOCH};

use agent_lens_runtime::observation::session::{LaneId, ProjectId};
use agent_lens_runtime::observation::{Provider, RootKind};
use agent_lens_runtime::profiles::{
    R1E_PROBE_GATED_REASON, account_state_label, format_last_checked,
    open_official_status_terminal, provider_id_str,
};
use agent_lens_runtime::signals::{
    ChecksOutcome, ParentTarget, SignalSettings, project_settings_key, resolve_parent,
};
use agent_lens_runtime::usage::ledger::{ContextLevel, MetadataProvenance};
use agent_lens_runtime::usage::refresh::now_unix_seconds;
use agent_lens_storage::AccountState;
use agent_lens_ui::components::{
    Notice, agent_badge, badge, button, caption, card, heading, label, list_row, notice, ui_label,
};
use agent_lens_ui::tokens::Tokens;
use rune::{El, TextEdit, col, row, text_input};

use super::super::projects::{
    SOURCES_HEADING,
    shared::{Action, Page, brand, provider, stable_key},
    source_coverage,
};
use super::super::transcript::Workspace;
use super::{action, disabled};

pub(crate) fn accounts_view(state: &Workspace, t: Tokens) -> El {
    let now = now_unix_seconds();
    let mut body = col().w_full().gap(t.gap);

    body = body.child(notice(
        t,
        Notice::Unavailable,
        "Account status is read-only",
        R1E_PROBE_GATED_REASON,
    ));

    if let Some(status) = &state.profile_feedback {
        body = body.child(notice(
            t,
            Notice::Empty,
            "Profile update",
            state.display.content(status),
        ));
    }

    for prov in [Provider::Claude, Provider::Codex] {
        let profiles = state.profiles.list_by_provider(prov);
        let active_id = state.profiles.active_profiles.get(&prov);
        let active_label = active_id
            .and_then(|id| state.profiles.profiles.get(id))
            .map_or("None selected", |p| {
                if state.display.private {
                    "Hidden in Private display"
                } else {
                    p.label.as_str()
                }
            });

        let mut group = col()
            .w_full()
            .gap(t.gap)
            .child(caption(t, format!("Active profile: {active_label}")));

        if profiles.is_empty() {
            group = group.child(notice(
                t,
                Notice::Empty,
                "No saved profiles",
                "Add a local profile home below or inspect unassigned observation sessions.",
            ));
        } else {
            for profile in profiles {
                let is_active = profile.active;
                let state_color = match profile.account_state {
                    AccountState::SignedIn => t.success,
                    AccountState::SignedOut => t.warning,
                    AccountState::ExternalConfiguration => t.working,
                    AccountState::Unknown => t.muted,
                };
                let state_text = account_state_label(profile.account_state);
                let checked_text = format_last_checked(profile.last_checked_at, now);
                let full_home = profile.home_path.to_string_lossy();
                let full_home = full_home.strip_prefix(r"\\?\").unwrap_or(&full_home);
                let home_text = if state.display.private {
                    "Hidden in Private display".to_owned()
                } else {
                    let short_home = compact_home_path(full_home);
                    if profile.is_default_home {
                        format!("{short_home} · Default home")
                    } else {
                        short_home
                    }
                };
                let title_text = if state.display.private {
                    format!("{} profile", provider(prov))
                } else {
                    profile.label.clone()
                };
                let mut detail_parts = vec![home_text, format!("Last check: {checked_text}")];
                if let Some(mode) = &profile.auth_mode
                    && !state.display.private
                {
                    detail_parts.push(format!("Mode: {mode}"));
                }
                if let Some(reason) = &profile.unknown_reason {
                    detail_parts.push(if state.display.private {
                        "Official status is unverified".to_owned()
                    } else {
                        reason.clone()
                    });
                }

                let row_key = stable_key("r1e-profile-row", &profile.id);
                let switch_key = stable_key("r1e-profile-active", &profile.id);
                let term_key = stable_key("r1e-profile-terminal", &profile.id);
                let profile_id_switch = profile.id.clone();
                let profile_id_term = profile.id.clone();

                let mut badges = row()
                    .w_full()
                    .gap(t.compact)
                    .flex_wrap()
                    .center_y()
                    .child(badge(t, state_text, state_color));
                if is_active {
                    badges = badges.child(badge(t, "Active", t.accent));
                }

                let switch_btn = (!is_active).then(|| {
                    action(
                        t,
                        &switch_key,
                        "Set active",
                        Action::SetActiveProfile(prov, profile_id_switch),
                    )
                });

                let terminal_btn = button(t, &term_key, "Official status in terminal")
                    .description(
                        "Launch the official CLI status command in a user-visible scoped terminal.",
                    )
                    .on_press_tx(move |state: &mut Workspace, tx| {
                        state.act(
                            Action::OpenOfficialStatusTerminal(profile_id_term.clone()),
                            tx,
                        );
                    });

                let mut actions = row().w_full().gap(t.compact).flex_wrap();
                if let Some(switch_btn) = switch_btn {
                    actions = actions.child(switch_btn);
                }

                let mut detail = caption(t, detail_parts.join(" · "));
                if !state.display.private {
                    detail = detail.description(format!("Saved home {full_home}"));
                }
                let item_row = col()
                    .key(row_key)
                    .role("group")
                    .w_full()
                    .gap(t.compact)
                    .padding(t.compact)
                    .child(
                        row()
                            .w_full()
                            .gap(t.gap)
                            .center_y()
                            .flex_wrap()
                            .child(label(t, title_text).grow(1.0))
                            .child(badges),
                    )
                    .child(detail)
                    .child(actions.child(terminal_btn));
                group = group.child(item_row);
            }
        }

        body = body.child(card(
            t,
            &format!("r1e-accounts-{}", provider_id_str(prov)),
            provider(prov),
            "",
            group,
        ));
    }

    // Unassigned observation scope summary.
    let unassigned_count = state
        .projection
        .catalog
        .iter()
        .filter(|entry| matches!(entry.key.scope, RootKind::Observation(_)))
        .count();
    body = body.child(card(
        t,
        "r1e-accounts-unassigned",
        "Unassigned observation scope",
        "",
        col()
            .w_full()
            .gap(t.compact)
            .child(caption(
                t,
                if unassigned_count == 1 {
                    "1 observed session has Unassigned scope".to_owned()
                } else {
                    format!("{unassigned_count} observed sessions have Unassigned scope")
                },
            ))
            .child(
                action(
                    t,
                    "r1e-filter-unassigned",
                    "Filter sidebar to Unassigned",
                    Action::FilterUnassigned,
                )
                .self_start(),
            ),
    ));

    // Add local profile form.
    body = body.child(add_profile_card(state, t));

    col()
        .key("r1e-accounts")
        .role("region")
        .label("Accounts")
        .w_full()
        .gap(t.padding)
        .child(heading(t, "Accounts"))
        .child(body)
}

pub(crate) fn compact_home_path(full: &str) -> String {
    if full.chars().count() <= 48 {
        return full.to_owned();
    }
    let path = Path::new(full);
    match (path.parent().and_then(Path::file_name), path.file_name()) {
        (Some(parent), Some(home)) => Path::new("…").join(parent).join(home).display().to_string(),
        _ => full.to_owned(),
    }
}

fn add_profile_card(state: &Workspace, t: Tokens) -> El {
    let prov_label = provider(state.new_profile_provider);
    let form = col()
        .w_full()
        .gap(t.gap)
        .child(
            row()
                .w_full()
                .gap(t.compact)
                .center_y()
                .child(caption(t, "Provider"))
                .child(
                    button(t, "r1e-new-profile-provider", prov_label).on_press_tx(
                        |state: &mut Workspace, _tx| {
                            state.new_profile_provider = match state.new_profile_provider {
                                Provider::Claude => Provider::Codex,
                                Provider::Codex => Provider::Claude,
                            };
                        },
                    ),
                ),
        )
        .child(
            text_input(&state.new_profile_label, t.ui_font(t.body, 400.0))
                .key("r1e-new-profile-label")
                .label("Profile label")
                .placeholder("Profile label", t.muted)
                .single_line()
                .color(t.text)
                .caret(t.focus, t.selected)
                .padding(t.gap)
                .fill(t.panel)
                .radius(t.radius)
                .focus_ring(t.focus_width, -t.focus_width, t.focus)
                .on_edit(|state: &mut Workspace| &mut state.new_profile_label),
        )
        .child(
            text_input(&state.new_profile_path, t.ui_font(t.body, 400.0))
                .key("r1e-new-profile-path")
                .label("Canonical profile home directory")
                .placeholder("Absolute profile home directory", t.muted)
                .single_line()
                .color(t.text)
                .caret(t.focus, t.selected)
                .padding(t.gap)
                .fill(t.panel)
                .radius(t.radius)
                .focus_ring(t.focus_width, -t.focus_width, t.focus)
                .on_edit(|state: &mut Workspace| &mut state.new_profile_path),
        )
        .child(
            action(
                t,
                "r1e-save-profile",
                "Save local profile",
                Action::SaveNewProfile,
            )
            .self_start(),
        );
    card(
        t,
        "r1e-add-profile",
        "Add local profile",
        "Approve an existing local provider home. Its sessions begin observing immediately.",
        form,
    )
}

fn approved_folders_card(state: &Workspace, t: Tokens) -> El {
    let mut body = col().w_full().gap(t.gap);
    if let Some(feedback) = &state.profile_feedback {
        body = body.child(caption(t, state.display.content(feedback)).role("status"));
    }
    if state.profiles.profiles.is_empty() {
        body = body
            .child(notice(
                t,
                Notice::Empty,
                "No approved folders",
                "Approve a Claude Code or Codex history folder to observe local sessions.",
            ))
            .child(
                action(
                    t,
                    "r1f-settings-find-folders",
                    "Set up session folders",
                    Action::ReopenFirstRun,
                )
                .self_start(),
            );
    } else {
        for profile in state.profiles.profiles.values() {
            let full_home = profile.home_path.to_string_lossy();
            let full_home = full_home.strip_prefix(r"\\?\").unwrap_or(&full_home);
            let path_text = if state.display.private {
                "Hidden in Private display".to_owned()
            } else {
                compact_home_path(full_home)
            };
            let title_text = if state.display.private {
                format!("{} folder", provider(profile.provider))
            } else {
                profile.label.clone()
            };
            let remove_key = stable_key("r1f-remove-folder", &profile.id);
            let remove_id = profile.id.clone();
            let row_key = stable_key("r1f-approved-folder", &profile.id);

            body = body.child(
                row()
                    .key(&row_key)
                    .role("group")
                    .label(&title_text)
                    .description(if state.display.private { "" } else { full_home })
                    .w_full()
                    .padding(t.gap)
                    .gap(t.gap)
                    .center_y()
                    .radius(t.radius)
                    .fill(t.panel)
                    .child(agent_badge(t, brand(profile.provider)))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                row()
                                    .gap(t.compact)
                                    .center_y()
                                    .child(ui_label(t, title_text, 600.0, t.text))
                                    .children(
                                        profile
                                            .is_default_home
                                            .then(|| badge(t, "Default", t.muted)),
                                    ),
                            )
                            .child(caption(t, path_text).truncate()),
                    )
                    .child(
                        action(t, &remove_key, "Remove", Action::RemoveProfile(remove_id))
                            .description(
                                "Stop observing this folder and remove it from retained storage.",
                            ),
                    ),
            );
        }
        body = body.child(
            action(
                t,
                "r1f-settings-find-folders",
                "Manage in Accounts or add another folder",
                Action::OpenView(Page::Accounts),
            )
            .self_start(),
        );
    }

    card(
        t,
        "r1f-settings-approved-folders",
        "Approved folders",
        "History folders approved for local observation. Credentials and tokens are never read.",
        body,
    )
}

pub(crate) fn settings_view(state: &Workspace, t: Tokens) -> El {
    let mut toggled_alerts = state.signal_settings.clone();
    toggled_alerts.context_alerts_enabled = !toggled_alerts.context_alerts_enabled;
    let alert_label = if state.signal_settings.context_alerts_enabled {
        "Context alerts: On"
    } else {
        "Context alerts: Off (default)"
    };

    let thresholds = row()
        .w_full()
        .gap(t.gap)
        .flex_wrap()
        .child(
            setting_input(
                t,
                "r1e-loop-threshold",
                "Possible loop threshold",
                &state.signal_loop_threshold,
                |state| &mut state.signal_loop_threshold,
                false,
            )
            .w(176.0),
        )
        .child(
            setting_input(
                t,
                "r1e-context-high",
                "Context High (%)",
                &state.signal_context_high,
                |state| &mut state.signal_context_high,
                false,
            )
            .w(145.0),
        )
        .child(
            setting_input(
                t,
                "r1e-context-crit",
                "Context Critical (%)",
                &state.signal_context_critical,
                |state| &mut state.signal_context_critical,
                false,
            )
            .w(145.0),
        );
    let mut rules = col()
        .w_full()
        .gap(t.gap)
        .child(thresholds)
        .child(
            action(
                t,
                "r1e-context-alerts-toggle",
                alert_label,
                Action::SaveSignalSettings(toggled_alerts),
            )
            .self_start(),
        )
        .child(setting_input(
            t,
            "r1e-ignore-globs",
            "Ignore globs",
            &state.signal_ignore_globs,
            |state| &mut state.signal_ignore_globs,
            true,
        ))
        .child(setting_input(
            t,
            "r1e-check-patterns",
            "Global check patterns",
            &state.signal_check_patterns,
            |state| &mut state.signal_check_patterns,
            true,
        ))
        .child(caption(
            t,
            "Leave global check patterns empty to use the built-in checks.",
        ));

    if !state.display.private {
        rules = rules.child(project_rules(state, t));
    }

    rules = rules.child(
        action(
            t,
            "r1e-save-signal-rules",
            "Save signal settings",
            Action::SaveSignalRules,
        )
        .self_start(),
    );
    if let Some(feedback) = &state.signal_feedback {
        rules = rules.child(caption(t, feedback).role("status"));
    }

    col()
        .key("r1e-settings")
        .role("region")
        .label("Settings")
        .w_full()
        .gap(t.padding)
        .child(heading(t, "Settings"))
        .child(approved_folders_card(state, t))
        .child(
            col()
                .key("r1f-settings-sources")
                .role("region")
                .label("Sources")
                .w_full()
                .gap(t.gap)
                .padding(t.padding)
                .radius(t.radius)
                .fill(t.surface)
                .child(heading(t, "Sources").key(SOURCES_HEADING).focusable(true))
                .child(source_coverage(state, t)),
        )
        .child(card(t, "r1e-settings-signals", "Signals", "", rules))
        .child(stats_card(state, t))
}

fn project_rules(state: &Workspace, t: Tokens) -> El {
    let mut rules = col()
        .w_full()
        .gap(t.compact)
        .child(setting_input(
            t,
            "r1e-check-project",
            "Project root",
            &state.signal_project_root,
            |state| &mut state.signal_project_root,
            false,
        ))
        .child(setting_input(
            t,
            "r1e-check-project-patterns",
            "Project check patterns",
            &state.signal_project_patterns,
            |state| &mut state.signal_project_patterns,
            true,
        ))
        .child(caption(
            t,
            "Enter the recorded project root. Clear its check patterns to use the global settings.",
        ));
    for (root, patterns) in &state.signal_settings.project_check_patterns {
        let key = stable_key("r1e-project-checks", &root);
        let root = root.clone();
        let patterns = patterns.join("\n");
        rules = rules.child(
            list_row(t, &key, &root, "Edit project check patterns", false).on_press_tx(
                move |state: &mut Workspace, tx| {
                    state.signal_project_root = TextEdit::default();
                    state.signal_project_root.text.clone_from(&root);
                    state.signal_project_patterns = TextEdit::default();
                    state.signal_project_patterns.text.clone_from(&patterns);
                    tx.focus_when_shown("r1e-check-project-patterns", true);
                },
            ),
        );
    }
    rules
}

fn setting_input(
    t: Tokens,
    key: &str,
    title: &str,
    value: &TextEdit,
    edit: fn(&mut Workspace) -> &mut TextEdit,
    multiline: bool,
) -> El {
    let input = text_input(value, t.ui_font(t.body, 400.0))
        .key(key)
        .label(title)
        .color(t.text)
        .caret(t.focus, t.selected)
        .padding(t.gap)
        .fill(t.panel)
        .radius(t.radius)
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .w_full()
        .on_edit(edit);
    let input = if multiline {
        input
            .description("One value per line. Press Enter for a new line.")
            .min_h(t.control_height * 1.5)
            .wrap_anywhere()
            .on_submit(move |state: &mut Workspace, _| edit(state).insert("\n"))
    } else {
        input.single_line()
    };
    col()
        .w_full()
        .gap(t.compact)
        .child(caption(t, title))
        .child(input)
}

pub(crate) fn edited_signal_settings(state: &Workspace) -> Result<SignalSettings, &'static str> {
    let mut settings = state.signal_settings.clone();
    settings.loop_threshold = state
        .signal_loop_threshold
        .text
        .trim()
        .parse()
        .map_err(|_| "Enter a whole number of at least 2 for the loop threshold.")?;
    settings.context_high_percent = state
        .signal_context_high
        .text
        .trim()
        .parse()
        .map_err(|_| "Enter a whole-number percentage for the High threshold.")?;
    settings.context_critical_percent = state
        .signal_context_critical
        .text
        .trim()
        .parse()
        .map_err(|_| "Enter a whole-number percentage for the Critical threshold.")?;
    settings.ignore_globs = setting_lines(&state.signal_ignore_globs.text);
    let global = setting_lines(&state.signal_check_patterns.text);
    settings.custom_check_patterns = (!global.is_empty()).then_some(global);

    if !state.display.private {
        let root = state.signal_project_root.text.trim();
        let patterns = setting_lines(&state.signal_project_patterns.text);
        if !root.is_empty() {
            if !Path::new(root).is_absolute() {
                return Err("Enter an absolute project root.");
            }
            let root = Path::new(root);
            if root.components().any(|part| part == Component::ParentDir) {
                return Err("Use the project root without parent directory segments.");
            }
            let key = project_settings_key(&ProjectId::Recorded(root.components().collect()));
            // Match the recorded project identity without touching the directory.
            #[cfg(windows)]
            let key = key
                .strip_prefix(r"\\?\")
                .unwrap_or(&key)
                .replace('/', "\\")
                .to_lowercase();
            if patterns.is_empty() {
                settings.project_check_patterns.remove(&key);
            } else {
                settings.project_check_patterns.insert(key, patterns);
            }
        } else if !patterns.is_empty() {
            return Err("Enter the project root for these check patterns.");
        }
    }
    settings.validated().ok_or("Set the loop threshold to at least 2 and use context percentages with High below Critical.")
}

fn setting_lines(value: &str) -> Vec<String> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn stats_card(state: &Workspace, t: Tokens) -> El {
    let stats = &state.projection.signals.stats;
    let tool_fail_rate = if stats.tool_resolved > 0 {
        format!(
            "{:.1}%",
            (stats.tool_failures as f64 / stats.tool_resolved as f64) * 100.0
        )
    } else {
        "—".to_owned()
    };
    let cmd_fail_rate = if stats.command_with_exit > 0 {
        format!(
            "{:.1}%",
            (stats.command_failures as f64 / stats.command_with_exit as f64) * 100.0
        )
    } else {
        "—".to_owned()
    };
    let top_loops = if stats.top_loop_tools.is_empty() {
        "None".to_owned()
    } else {
        stats
            .top_loop_tools
            .iter()
            .map(|(tool, count)| format!("{tool} {count}"))
            .collect::<Vec<_>>()
            .join(" · ")
    };

    card(
        t,
        "r1e-run-stats",
        "Run statistics (generation-safe)",
        "Counts are keyed by source generation to avoid double counting across replays",
        col()
            .w_full()
            .gap(t.compact)
            .child(label(
                t,
                format!(
                    "Tool calls: {} · Failure rate: {} (unknown: {})",
                    stats.tool_calls, tool_fail_rate, stats.tool_unknown_outcomes
                ),
            ))
            .child(label(
                t,
                format!(
                    "Command calls: {} · Command failure rate: {} · Checks: {} (failed: {}, unknown: {})",
                    stats.command_calls,
                    cmd_fail_rate,
                    stats.check_calls,
                    stats.check_failures,
                    stats.check_unknown
                ),
            ))
            .child(label(
                t,
                format!(
                    "Possible loops: {} (max {}×) · Top tools: {}",
                    stats.loop_streaks, stats.max_loop_streak, top_loops
                ),
            ))
            .child(label(
                t,
                format!(
                    "Done without checks: {} of {} completed turns with edits (check unknown: {})",
                    stats.done_without_checks_turns,
                    stats.completed_turns_with_edits,
                    stats.check_unknown_turns
                ),
            ))
            .child(label(
                t,
                format!(
                    "Context pressure: {} High / {} Critical sessions · Compactions after crossing: {}",
                    stats.context_high_sessions,
                    stats.context_critical_sessions,
                    stats.compactions_after_crossing
                ),
            ))
            .child(label(
                t,
                format!(
                    "Stops & failures: {} stopped/interrupted · {} failed turns",
                    stats.stopped_turns, stats.failed_turns
                ),
            )),
    )
}

pub(crate) fn open_parent_button(
    state: &Workspace,
    t: Tokens,
    lane: &LaneId,
    key: &str,
) -> Option<El> {
    parent_control(state, t, lane, key, "Open parent")
}

pub(crate) fn parent_crumb(state: &Workspace, t: Tokens, lane: &LaneId, title: &str) -> Option<El> {
    parent_control(state, t, lane, "r1e-header-open-parent", title)
        .map(|control| control.fill(rune::Color::TRANSPARENT))
}

fn parent_control(
    state: &Workspace,
    t: Tokens,
    lane: &LaneId,
    key: &str,
    label: &str,
) -> Option<El> {
    let target = resolve_parent(
        &state.projection.snapshot,
        &state.projection.ancestry,
        &state.projection.unavailable,
        lane,
    );
    match target {
        ParentTarget::Hidden => None,
        ParentTarget::Unavailable { reason } => Some(disabled(t, key, label, reason)),
        ParentTarget::Single { .. } | ParentTarget::Multiple { .. } => {
            let lane = lane.clone();
            let trigger = key.to_owned();
            Some(
                button(t, key, label)
                    .description("Navigate to the parent session or spawning call.")
                    .on_press_tx(move |state: &mut Workspace, tx| {
                        state.act(Action::OpenParent(lane.clone(), trigger.clone()), tx);
                    }),
            )
        }
    }
}

pub(crate) fn launch_chooser_popover(state: &Workspace, t: Tokens) -> Option<El> {
    let (choices, _) = state.launch_chooser.as_ref()?;
    let mut rows = col().w_full().gap(t.compact);
    for (idx, choice) in choices.iter().enumerate() {
        let key = format!("r1e-launch-choice-{idx}");
        let session_name = choice
            .session_title
            .as_deref()
            .map_or("Claude session", |s| state.display.content(s));
        let lane_name = state.display.lane(&choice.parent_lane);
        let role = match choice.role {
            agent_lens_runtime::observation::session::LaunchRole::Fresh => "Fresh launch",
            agent_lens_runtime::observation::session::LaunchRole::Resume => "Resumed launch",
        };
        let started = state
            .projection
            .snapshot
            .rows
            .get(&choice.spawn_row)
            .and_then(|row| row.record.timestamp.as_deref())
            .unwrap_or("Time unrecorded");
        let mut detail = format!("{lane_name} · {role} · {started}");
        if !choice.source_available {
            detail.push_str(" · Source unavailable");
        }
        let parent_lane = choice.parent_lane.clone();
        let spawn_row = choice.spawn_row.clone();
        let item = list_row(t, &key, session_name, &detail, false);
        let item = if choice.source_available {
            item.on_press_tx(move |state: &mut Workspace, tx| {
                state.act(
                    Action::OpenLaunchParent(parent_lane.clone(), spawn_row.clone()),
                    tx,
                );
            })
        } else {
            item.disabled(true)
                .description("Parent source is missing or disabled.")
        };
        rows = rows.child(item);
    }
    Some(
        agent_lens_ui::components::popover(
            t,
            "r1e-launch-chooser",
            "Choose parent launch (newest first)",
            col().w_full().gap(t.gap).child(rows).child(action(
                t,
                "r1e-launch-chooser-close",
                "Cancel",
                Action::CloseLaunchChooser,
            )),
        )
        .w(t.sidebar_width * 1.4),
    )
}

pub(crate) fn checks_outcome_text(state: &Workspace, outcome: &ChecksOutcome) -> String {
    match outcome {
        ChecksOutcome::NoChecksAfterEdits { changed_files, .. } => {
            let noun = if *changed_files == 1 { "file" } else { "files" };
            format!("No checks after edits · {changed_files} {noun} changed")
        }
        ChecksOutcome::LastCheckFailed {
            command, exit_code, ..
        } => {
            let cmd = state.display.content(command);
            match exit_code {
                Some(code) => format!("Last check failed · {cmd} · exit {code}"),
                None => format!("Last check failed · {cmd}"),
            }
        }
        ChecksOutcome::CheckResultUnknown { command, .. } => {
            let cmd = state.display.content(command);
            format!("Check result unknown · {cmd}")
        }
    }
}

pub(crate) fn checks_evidence_links(
    outcome: &ChecksOutcome,
    t: Tokens,
    prefix: &str,
    private: bool,
) -> El {
    let settings = action(
        t,
        &format!("{prefix}-signal-settings"),
        "Signal settings",
        Action::OpenView(Page::Settings),
    );
    if private {
        return settings.self_start();
    }

    let mut row_el = row().gap(t.compact).flex_wrap().center_y();
    let last_edit = match outcome {
        ChecksOutcome::NoChecksAfterEdits { last_edit, .. }
        | ChecksOutcome::LastCheckFailed { last_edit, .. }
        | ChecksOutcome::CheckResultUnknown { last_edit, .. } => last_edit.clone(),
    };
    row_el = row_el.child(action(
        t,
        &format!("{prefix}-last-edit"),
        "Last edit",
        Action::OpenEvidence(last_edit),
    ));
    match outcome {
        ChecksOutcome::LastCheckFailed { last_check, .. }
        | ChecksOutcome::CheckResultUnknown { last_check, .. } => {
            let check = last_check.clone();
            row_el = row_el.child(action(
                t,
                &format!("{prefix}-last-check"),
                "Last check",
                Action::OpenEvidence(check),
            ));
        }
        ChecksOutcome::NoChecksAfterEdits { .. } => {}
    }
    row_el
        .child(action(
            t,
            &format!("{prefix}-turn-files"),
            "Turn files",
            Action::OpenView(Page::Files),
        ))
        .child(settings)
}

pub(crate) fn context_level_label(level: ContextLevel) -> &'static str {
    match level {
        ContextLevel::High => "High",
        ContextLevel::Critical => "Critical",
    }
}

pub(crate) fn context_level_color(level: ContextLevel, t: Tokens) -> rune::Color {
    match level {
        ContextLevel::High => t.warning,
        ContextLevel::Critical => t.error,
    }
}

pub(crate) fn provenance_label(prov: MetadataProvenance) -> &'static str {
    match prov {
        MetadataProvenance::Recorded => "recorded",
        MetadataProvenance::TurnContext => "turn context",
        MetadataProvenance::ChildMetadata => "child metadata",
        MetadataProvenance::SessionDefault => "session default",
        MetadataProvenance::Missing => "missing",
    }
}

pub(crate) fn trigger_official_status_terminal(
    state: &Workspace,
    profile_id: &str,
) -> Result<String, String> {
    let profile = state
        .profiles
        .profiles
        .get(profile_id)
        .ok_or_else(|| format!("Profile `{profile_id}` was not found."))?;
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "A disposable status directory is unavailable.")?
        .as_nanos();
    let neutral_cwd =
        std::env::temp_dir().join(format!("agent-lens-status-{}-{unique}", std::process::id()));
    fs::create_dir(&neutral_cwd).map_err(|_| "Could not create a disposable status directory.")?;
    let launch = fs::canonicalize(&neutral_cwd)
        .map_err(|_| "The disposable status directory could not be verified.".to_owned())
        .and_then(|cwd| {
            open_official_status_terminal(profile, None, &cwd).map_err(|error| error.to_string())
        });
    if launch.is_err() {
        let _ = fs::remove_dir(&neutral_cwd);
    }
    launch.map(|_| format!("Opened official status terminal for {}.", profile.label))
}
