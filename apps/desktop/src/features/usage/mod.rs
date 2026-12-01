use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

use agent_lens_runtime::observation::session::{LaneId, Snapshot};
use agent_lens_runtime::observation::{Provider, Root, RootKind, SessionKey};
use agent_lens_runtime::profiles::ProfileRegistry;
use agent_lens_runtime::usage::ledger::{
    ContextFill, ContextLevel, ContextProvenance, DayKey, LedgerFilter, MetadataProvenance,
    TokenCounts, UsageLedger, UsageQuerySummary, format_tokens,
    summarize_entries as ledger_summarize,
};
use agent_lens_runtime::usage::quota::{
    AlertLevel, AlertSettings, QuotaAlert, QuotaScope, QuotaTracker, QuotaWindowKind,
    QuotaWindowStatus, format_age, format_relative_reset,
};
use agent_lens_runtime::usage::refresh::now_unix_seconds;
use agent_lens_runtime::usage::{
    ConfiguredClaudeHome, UsageCommand, UsageLedgerSnapshot, UsageProjection, UsageWorker,
    local_timezone_offset_seconds, scope_label,
};
use agent_lens_storage::{RelayConsent, RelayProfileRecord, StoragePaths};
use agent_lens_ui::components::{Notice, badge, button, caption, card, heading, label, notice};
use agent_lens_ui::tokens::Tokens;
use rune::{Cx, El, col, el, row, text};

use super::super::projects::shared::{claude_homes_from_profiles, provider, roots_from_profiles};
use super::super::transcript::Workspace;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DayFilter {
    #[default]
    Last7Days,
    Last30Days,
    Today,
    AllDays,
    UnknownOnly,
}

impl DayFilter {
    fn next(self) -> Self {
        match self {
            Self::Last7Days => Self::Last30Days,
            Self::Last30Days => Self::Today,
            Self::Today => Self::AllDays,
            Self::AllDays => Self::UnknownOnly,
            Self::UnknownOnly => Self::Last7Days,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Last7Days => "Last 7 days",
            Self::Last30Days => "Last 30 days",
            Self::Today => "Today",
            Self::AllDays => "All days",
            Self::UnknownOnly => "Unknown day",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UsageUiState {
    pub day_filter: DayFilter,
    pub project_filter: Option<String>,
    pub session_filter: Option<SessionKey>,
    pub profile_filter: Option<RootKind>,
    pub provider_filter: Option<Provider>,
    pub show_table: bool,
    pub narrow: bool,
}

#[derive(Default)]
struct UsageHub {
    worker: Option<UsageWorker>,
    projection: Option<UsageProjection>,
    ui: UsageUiState,
    local_offset_seconds: i64,
    storage: Option<StoragePaths>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    approved_profiles: BTreeMap<Provider, BTreeSet<String>>,
    worker_revision: u64,
}

static HUB: OnceLock<Mutex<UsageHub>> = OnceLock::new();

fn hub() -> &'static Mutex<UsageHub> {
    HUB.get_or_init(|| Mutex::new(UsageHub::default()))
}

#[allow(dead_code)]
pub fn start_worker(
    roots: Vec<Root>,
    claude_homes: Vec<ConfiguredClaudeHome>,
    storage: StoragePaths,
    profiles: &ProfileRegistry,
    wake: impl Fn() + Send + Sync + 'static,
) {
    let offset = local_timezone_offset_seconds();
    let wake_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
    let wake_cb = Arc::clone(&wake_fn);
    let worker = UsageWorker::start(
        roots,
        claude_homes,
        Some(storage.clone()),
        offset,
        move || {
            wake_cb();
        },
    )
    .ok();
    let mut guard = hub().lock().expect("usage hub");
    guard.worker = worker;
    guard.local_offset_seconds = offset;
    guard.storage = Some(storage);
    guard.wake = Some(wake_fn);
    guard.approved_profiles = approved_profiles(profiles);
}

pub fn reload_roots(profiles: &ProfileRegistry) {
    let (old_worker, storage, wake, offset, revision) = {
        let mut guard = hub().lock().expect("usage hub");
        guard.worker_revision = guard.worker_revision.wrapping_add(1);
        guard.projection = None;
        guard.approved_profiles = approved_profiles(profiles);
        if matches!(&guard.ui.profile_filter, Some(RootKind::Profile(id)) if !profiles.profiles.contains_key(id))
        {
            guard.ui.profile_filter = None;
        }
        if matches!(&guard.ui.session_filter, Some(session) if matches!(&session.scope, RootKind::Profile(id) if !profiles.profiles.contains_key(id)))
        {
            guard.ui.session_filter = None;
        }
        guard.ui.project_filter = None;
        (
            guard.worker.take(),
            guard.storage.clone(),
            guard.wake.clone(),
            guard.local_offset_seconds,
            guard.worker_revision,
        )
    };
    drop(old_worker);
    let Some(wake_fn) = wake else {
        return;
    };
    let worker = UsageWorker::start(
        roots_from_profiles(profiles),
        claude_homes_from_profiles(profiles),
        storage,
        offset,
        move || wake_fn(),
    )
    .ok();
    let mut guard = hub().lock().expect("usage hub");
    if guard.worker_revision == revision {
        guard.worker = worker;
    }
}

fn approved_profiles(profiles: &ProfileRegistry) -> BTreeMap<Provider, BTreeSet<String>> {
    let mut approved = BTreeMap::<_, BTreeSet<_>>::new();
    for profile in profiles.profiles.values() {
        approved
            .entry(profile.provider)
            .or_default()
            .insert(profile.id.clone());
    }
    approved
}

pub(crate) fn lane_header_tokens(state: &Workspace, lane: Option<&LaneId>) -> String {
    let Some(lane) = lane else {
        return String::new();
    };
    if let Some(ctx) = state.projection.signals.contexts.get(lane)
        && let Some(tokens) = ctx.fill.input_tokens
    {
        return format_tokens(tokens);
    }
    let guard = hub().lock().expect("usage hub");
    if let Some(proj) = &guard.projection {
        if let Some(fill) = proj.contexts.get(lane)
            && let Some(tokens) = fill.input_tokens
        {
            return format_tokens(tokens);
        }
        let session_total: u64 = proj
            .ledger
            .entries
            .iter()
            .filter(|entry| entry.session == lane.session)
            .fold(0u64, |sum, entry| sum.saturating_add(entry.counts.total));
        if session_total > 0 {
            return format_tokens(session_total);
        }
    }
    String::new()
}

#[allow(dead_code)]
pub fn stop_worker() {
    let worker = {
        let mut guard = hub().lock().expect("usage hub");
        guard.worker_revision = guard.worker_revision.wrapping_add(1);
        guard.projection = None;
        guard.wake = None;
        guard.worker.take()
    };
    drop(worker);
}

/// Finishes any in-flight relay mutation before its profile can be removed.
pub(crate) fn pause_worker() {
    let worker = {
        let mut guard = hub().lock().expect("usage hub");
        guard.worker_revision = guard.worker_revision.wrapping_add(1);
        guard.worker.take()
    };
    drop(worker);
}

#[cfg(feature = "dev-fixtures")]
#[allow(dead_code)]
pub fn set_fixture_projection(projection: UsageProjection, local_offset_seconds: i64) {
    let mut guard = hub().lock().expect("usage hub");
    guard.worker = None;
    guard.projection = Some(projection);
    guard.local_offset_seconds = local_offset_seconds;
}

fn sync_worker_projection(guard: &mut UsageHub) -> bool {
    if let Some(worker) = &guard.worker
        && let Some(mut proj) = worker.take_projection()
    {
        let approved = |provider, id: &str| {
            guard
                .approved_profiles
                .get(&provider)
                .is_some_and(|profiles| profiles.contains(id))
        };
        // The worker reloads retained quotas and relay metadata for all known profiles.
        // Keep those records in storage while removing revoked scopes from the UI.
        proj.quota_samples
            .retain(|sample| approved(sample.scope.provider, &sample.scope.profile_id));
        proj.alerts
            .retain(|alert| approved(alert.scope.provider, &alert.scope.profile_id));
        proj.relay_records
            .retain(|id, _| approved(Provider::Claude, id));
        proj.last_refresh_error
            .retain(|id, _| approved(Provider::Claude, id));
        proj.last_refresh_summary
            .retain(|id, _| approved(Provider::Claude, id));
        proj.active_profiles
            .retain(|provider, id| approved(*provider, id));
        guard.projection = Some(proj);
        return true;
    }
    false
}

pub(crate) fn poll_relay_contexts() -> Option<BTreeMap<LaneId, ContextFill>> {
    let mut guard = hub().lock().expect("usage hub");
    sync_worker_projection(&mut guard).then(|| {
        guard
            .projection
            .iter()
            .flat_map(|projection| &projection.contexts)
            .filter(|(lane, fill)| {
                lane.session.provider == Provider::Claude
                    && lane.agent.is_none()
                    && fill.provenance == ContextProvenance::ClaudeRelay
            })
            .map(|(lane, fill)| (lane.clone(), fill.clone()))
            .collect()
    })
}

fn send_command(cmd: UsageCommand) {
    let mut guard = hub().lock().expect("usage hub");
    if let Some(worker) = &guard.worker {
        worker.send(cmd);
    } else if let Some(proj) = &mut guard.projection {
        apply_fixture_command(proj, cmd);
    }
}

fn apply_fixture_command(proj: &mut UsageProjection, cmd: UsageCommand) {
    match cmd {
        UsageCommand::SetAlertSettings(settings) => {
            proj.alert_settings = settings;
        }
        UsageCommand::DismissAlert(id) => {
            proj.alerts.retain(|a| a.id != id);
        }
        UsageCommand::DeclineClaudeRelay { profile_id } => {
            proj.relay_records.insert(
                profile_id.clone(),
                agent_lens_runtime::usage::relay::decline_relay(&profile_id, now_unix_seconds()),
            );
        }
        UsageCommand::SetSignedInRouteVerified(v) => {
            proj.signed_in_route_verified = v;
        }
        _ => {}
    }
}

pub(crate) fn view(state: &Workspace, cx: &mut Cx<Workspace>, t: Tokens) -> El {
    let narrow = cx
        .window_layout_with("r1c-root", |[_, _, width, _]| width < 768.0)
        .unwrap_or(false);

    let (projection, ui, offset) = {
        let mut guard = hub().lock().expect("usage hub");
        guard.ui.narrow = narrow;
        let offset = guard.local_offset_seconds;
        let projection = guard
            .projection
            .clone()
            .unwrap_or_else(|| fallback_projection(&state.projection.snapshot, offset));
        (projection, guard.ui.clone(), offset)
    };

    let now_unix = now_unix_seconds();
    let mut ledger_filter = build_ledger_filter(&ui, now_unix, offset);
    let mut entries = Cow::Borrowed(projection.ledger.entries.as_slice());
    if matches!(ledger_filter.profile, Some(RootKind::Observation(_))) {
        ledger_filter.profile = None;
        entries = Cow::Owned(
            entries
                .iter()
                .filter(|entry| matches!(entry.session.scope, RootKind::Observation(_)))
                .cloned()
                .collect(),
        );
    }
    let summary = ledger_summarize(
        &entries,
        &ledger_filter,
        &projection.session_snapshots,
        &projection.session_provenance,
        projection.ledger.skipped_unknown,
    );
    let quota_tracker = build_quota_tracker(&projection);

    let header_scope = scope_heading(state, &ui);
    let mut body = col()
        .w_full()
        .gap(t.gap)
        .child(filters_bar(state, &projection, &ui, t));

    if !projection.ledger.backfill.complete && projection.ledger.backfill.discovered_sources > 0 {
        body = body.child(notice(
            t,
            Notice::Loading,
            "Scanning older history",
            &format!(
                "Backfilled {} of {} approved sources. Totals update as scanning completes.",
                projection.ledger.backfill.scanned_sources,
                projection.ledger.backfill.discovered_sources
            ),
        ));
    }

    if projection.ledger.skipped_unknown > 0 || summary.combined.partial {
        body = body.child(caption(
            t,
            format!(
                "Partial coverage note: {} unknown/unrecognized record(s) skipped; recorded totals only.",
                projection.ledger.skipped_unknown
            ),
        ));
    }

    // Active opt-in quota notifications banner with exact Usage scope links.
    if !projection.alerts.is_empty() {
        body = body.child(alerts_section(&projection.alerts, t, state.display.private));
    }

    // Side-by-side (or stacked on narrow) provider summaries + gauges + context fill.
    body = body.child(provider_summaries(
        state,
        &projection,
        &summary,
        &quota_tracker,
        &ui,
        t,
        now_unix,
    ));

    // Daily stacked bar chart + accessible data table.
    body = body.child(daily_chart_section(&summary, &ui, t));

    // Model & effort provenance table + session/lane breakdown.
    body = body.child(model_table_section(
        state,
        &entries,
        &ledger_filter,
        &summary,
        &ui,
        t,
    ));

    // Quota alerts opt-in settings, Claude /usage refresh, and Claude status-line relay controls.
    body = body.child(controls_section(state, &projection, &ui, t));

    card(t, "r1d-usage", "Usage", &header_scope, body)
}

fn scope_heading(state: &Workspace, ui: &UsageUiState) -> String {
    let provider_label = ui.provider_filter.map_or("All providers", provider);
    let profile_label = ui
        .profile_filter
        .as_ref()
        .map_or_else(|| "All profiles".to_owned(), |p| state.profile_label(p));
    let project_label = ui.project_filter.as_deref().map_or("All projects", |p| {
        if state.display.private {
            "Private project"
        } else {
            p
        }
    });
    format!(
        "{} · {provider_label} · {profile_label} · {project_label}",
        ui.day_filter.label()
    )
}

fn filters_bar(
    state: &Workspace,
    projection: &UsageProjection,
    ui: &UsageUiState,
    t: Tokens,
) -> El {
    let projects = collect_projects(&projection.ledger.entries);
    let sessions = collect_sessions(&projection.ledger.entries);
    let profiles = collect_profiles(state, &projection.ledger.entries);

    let day_label = ui.day_filter.label();
    let proj_label = ui.project_filter.as_deref().map_or("All projects", |p| {
        if state.display.private {
            "Private project"
        } else {
            short_name(p)
        }
    });
    let sess_label = ui.session_filter.as_ref().map_or_else(
        || "All sessions".to_owned(),
        |s| {
            if state.display.private {
                "Selected session".to_owned()
            } else {
                format!("{} {}", provider(s.provider), short_id(&s.id))
            }
        },
    );
    let prof_label = ui
        .profile_filter
        .as_ref()
        .map_or_else(|| "All profiles".to_owned(), |p| state.profile_label(p));
    let prov_label = ui.provider_filter.map_or("All providers", provider);

    row()
        .role("group")
        .label("Usage filters")
        .w_full()
        .gap(t.compact)
        .flex_wrap()
        .child(
            button(t, "r1d-filter-day", day_label)
                .description("Cycle day range filter")
                .on_press_tx(|_state: &mut Workspace, tx| {
                    let mut guard = hub().lock().expect("usage hub");
                    guard.ui.day_filter = guard.ui.day_filter.next();
                    tx.focus_when_shown("r1d-filter-day", true);
                }),
        )
        .child(
            button(t, "r1d-filter-project", proj_label)
                .description("Cycle project filter")
                .on_press_tx(move |_state: &mut Workspace, tx| {
                    let mut guard = hub().lock().expect("usage hub");
                    guard.ui.project_filter =
                        cycle_option(guard.ui.project_filter.as_ref(), &projects);
                    tx.focus_when_shown("r1d-filter-project", true);
                }),
        )
        .child(
            button(t, "r1d-filter-session", &sess_label)
                .description("Cycle session filter")
                .on_press_tx(move |state: &mut Workspace, tx| {
                    let mut guard = hub().lock().expect("usage hub");
                    if guard.ui.session_filter.is_none()
                        && let Some(selected) = &state.selected
                    {
                        guard.ui.session_filter = Some(selected.session.clone());
                    } else {
                        guard.ui.session_filter =
                            cycle_option(guard.ui.session_filter.as_ref(), &sessions);
                    }
                    tx.focus_when_shown("r1d-filter-session", true);
                }),
        )
        .child(
            button(t, "r1d-filter-profile", &prof_label)
                .description("Cycle profile filter")
                .on_press_tx(move |_state: &mut Workspace, tx| {
                    let mut guard = hub().lock().expect("usage hub");
                    guard.ui.profile_filter =
                        cycle_option(guard.ui.profile_filter.as_ref(), &profiles);
                    tx.focus_when_shown("r1d-filter-profile", true);
                }),
        )
        .child(
            button(t, "r1d-filter-provider", prov_label)
                .description("Cycle adapter provider filter")
                .on_press_tx(|_state: &mut Workspace, tx| {
                    let mut guard = hub().lock().expect("usage hub");
                    guard.ui.provider_filter = match guard.ui.provider_filter {
                        None => Some(Provider::Claude),
                        Some(Provider::Claude) => Some(Provider::Codex),
                        Some(Provider::Codex) => None,
                    };
                    tx.focus_when_shown("r1d-filter-provider", true);
                }),
        )
}

fn alerts_section(alerts: &[QuotaAlert], t: Tokens, private: bool) -> El {
    let mut section = col()
        .key("r1d-usage-alerts")
        .role("region")
        .label("Quota alerts")
        .w_full()
        .gap(t.compact)
        .padding(t.gap)
        .radius(t.radius)
        .fill(t.panel)
        .child(heading(t, "Quota alerts"));
    for alert in alerts {
        let profile_text = if private {
            "Profile".to_owned()
        } else {
            alert.scope.profile_id.clone()
        };
        let color = match alert.level {
            AlertLevel::Warning => t.warning,
            AlertLevel::Critical => t.error,
        };
        let title = format!(
            "{} · {} {} {} reached {:.0}% (threshold {}%)",
            alert.level.label(),
            provider(alert.scope.provider),
            profile_text,
            alert.scope.window.label(),
            alert.used_percent,
            alert.threshold_percent
        );
        let scope_for_open = alert.scope.clone();
        let id_for_dismiss = alert.id.clone();
        let open_key = format!("r1d-alert-open-{}", sanitize_key(&alert.id));
        let dismiss_key = format!("r1d-alert-dismiss-{}", sanitize_key(&alert.id));
        let open_key_clone = open_key.clone();
        section = section.child(
            row()
                .w_full()
                .gap(t.compact)
                .items_center()
                .flex_wrap()
                .child(badge(t, alert.level.label(), color))
                .child(label(t, title).grow(1.0))
                .child(
                    button(t, &open_key, "Open usage")
                        .description("Focus this notification's exact Usage scope")
                        .on_press_tx(move |_state: &mut Workspace, tx| {
                            focus_alert_scope(&scope_for_open);
                            tx.focus_when_shown(&open_key_clone, true);
                        }),
                )
                .child(button(t, &dismiss_key, "Dismiss").on_press_tx(
                    move |_state: &mut Workspace, tx| {
                        send_command(UsageCommand::DismissAlert(id_for_dismiss.clone()));
                        tx.focus_when_shown("r1d-filter-day", true);
                    },
                )),
        );
    }
    section
}

fn focus_alert_scope(scope: &QuotaScope) {
    let mut guard = hub().lock().expect("usage hub");
    guard.ui.provider_filter = Some(scope.provider);
    guard.ui.profile_filter = Some(if scope.profile_id == "default" {
        RootKind::Default
    } else if scope.profile_id == "unassigned" {
        RootKind::Observation(0)
    } else {
        RootKind::Profile(scope.profile_id.clone())
    });
    guard.ui.session_filter = None;
}

fn provider_summaries(
    state: &Workspace,
    projection: &UsageProjection,
    summary: &UsageQuerySummary,
    tracker: &QuotaTracker,
    ui: &UsageUiState,
    t: Tokens,
    now_unix: i64,
) -> El {
    let providers: Vec<Provider> = match ui.provider_filter {
        Some(p) => vec![p],
        None => vec![Provider::Claude, Provider::Codex],
    };

    let mut cards = Vec::new();
    for prov in providers {
        cards.push(provider_card(
            state, projection, summary, tracker, ui, t, prov, now_unix,
        ));
    }

    if ui.narrow || cards.len() == 1 {
        col().w_full().gap(t.gap).children(cards)
    } else {
        row()
            .w_full()
            .gap(t.gap)
            .items_stretch()
            .children(cards.into_iter().map(|c| c.grow(1.0).min_w(0.0)))
    }
}

#[allow(clippy::too_many_arguments)]
fn provider_card(
    state: &Workspace,
    projection: &UsageProjection,
    summary: &UsageQuerySummary,
    tracker: &QuotaTracker,
    ui: &UsageUiState,
    t: Tokens,
    prov: Provider,
    now_unix: i64,
) -> El {
    let counts = summary.by_provider.get(&prov).copied().unwrap_or_default();
    let profile_id = resolve_quota_profile_id(state, projection, ui, prov);
    let accent = match prov {
        Provider::Claude => t.claude_badge,
        Provider::Codex => t.codex_badge,
    };

    let mut content = col()
        .w_full()
        .gap(t.gap)
        .child(
            row()
                .w_full()
                .gap(t.compact)
                .items_center()
                .child(heading(t, format!("{} tokens", format_tokens(counts.total))).grow(1.0))
                .child(badge(
                    t,
                    if counts.partial {
                        "Partial"
                    } else {
                        "Recorded"
                    },
                    if counts.partial { t.warning } else { accent },
                )),
        )
        .child(caption(
            t,
            format!(
                "Fresh in {} · Cache read {} · Cache write {} · Output {}{}",
                format_tokens(counts.fresh_input),
                format_tokens(counts.cache_read),
                format_tokens(counts.cache_write),
                format_tokens(counts.output),
                if counts.reasoning > 0 {
                    format!(" ({} thinking)", format_tokens(counts.reasoning))
                } else {
                    String::new()
                }
            ),
        ));

    // Context fill gauge for the selected/latest lane of this provider.
    content = content.child(context_section(state, projection, ui, t, prov));

    // Independent 5-hour and 7-day quota windows.
    for window in [QuotaWindowKind::FiveHour, QuotaWindowKind::Weekly] {
        let status = tracker.window_status(prov, &profile_id, None, window, now_unix);
        content = content.child(quota_window_meter(t, window, &status, now_unix));
    }

    let profile_display = match profile_id.as_str() {
        "default" => state.profile_label(&RootKind::Default),
        "unassigned" => "Unassigned".to_owned(),
        _ => state.profile_label(&RootKind::Profile(profile_id)),
    };

    col()
        .key(format!("r1d-provider-{}", provider(prov)))
        .role("region")
        .label(format!("{} usage summary", provider(prov)))
        .w_full()
        .gap(t.gap)
        .padding(t.padding)
        .radius(t.pane_radius)
        .fill(t.panel)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(t.compact)
                .child(heading(t, provider(prov)).grow(1.0))
                .child(caption(t, profile_display)),
        )
        .child(content)
}

fn context_section(
    state: &Workspace,
    projection: &UsageProjection,
    ui: &UsageUiState,
    t: Tokens,
    prov: Provider,
) -> El {
    let context = pick_context_fill(state, projection, ui, prov);
    let Some(fill) = context else {
        return col()
            .w_full()
            .gap(t.compact)
            .child(label(t, "Conversation context"))
            .child(caption(
                t,
                "— · Unavailable (no recorded request for this scope)",
            ));
    };

    let provenance_text = match fill.provenance {
        ContextProvenance::ClaudeRelay => "Claude status-line relay",
        ContextProvenance::ClaudeRecordedRequest => "Claude last recorded request",
        ContextProvenance::CodexLastRequest => {
            "Approximate · Codex last-request input / model window"
        }
        ContextProvenance::Unavailable => "Unavailable",
    };

    match (fill.used_percent, fill.input_tokens, fill.capacity) {
        (Some(pct), Some(input), Some(cap)) => {
            let level = fill.level(
                state.signal_settings.context_high_percent,
                state.signal_settings.context_critical_percent,
            );
            let bar_color = match level {
                Some(ContextLevel::Critical) => t.error,
                Some(ContextLevel::High) => t.warning,
                None => t.accent,
            };
            let level_badge = level.map(|lvl| {
                let (name, col) = match lvl {
                    ContextLevel::High => ("High", t.warning),
                    ContextLevel::Critical => ("Critical", t.error),
                };
                badge(t, name, col)
            });
            let prefix = if fill.approximate { "~" } else { "" };
            let value_text = format!(
                "{prefix}{pct:.0}% · {} / {} tokens",
                format_tokens(input),
                format_tokens(cap)
            );
            let mut header = row()
                .w_full()
                .items_center()
                .gap(t.compact)
                .child(label(t, "Conversation context").grow(1.0));
            if let Some(b) = level_badge {
                header = header.child(b);
            }
            col()
                .w_full()
                .gap(t.compact)
                .child(header)
                .child(progress_bar(
                    t,
                    &format!("r1d-ctx-{}", provider(prov)),
                    "Conversation context",
                    &value_text,
                    (pct as f32 / 100.0).clamp(0.0, 1.0),
                    bar_color,
                ))
                .child(caption(t, value_text))
                .child(caption(t, provenance_text))
        }
        (None, Some(input), None) => col()
            .w_full()
            .gap(t.compact)
            .child(label(t, "Conversation context"))
            .child(caption(
                t,
                format!(
                    "{} input tokens recorded · capacity unknown",
                    format_tokens(input)
                ),
            ))
            .child(caption(
                t,
                fill.unavailable_reason.unwrap_or(provenance_text),
            )),
        _ => col()
            .w_full()
            .gap(t.compact)
            .child(label(t, "Conversation context"))
            .child(caption(
                t,
                format!(
                    "— · {}",
                    fill.unavailable_reason
                        .unwrap_or("Context fill unavailable")
                ),
            )),
    }
}

fn quota_window_meter(
    t: Tokens,
    window: QuotaWindowKind,
    status: &QuotaWindowStatus,
    now_unix: i64,
) -> El {
    let title = window.title();
    match status {
        QuotaWindowStatus::Available {
            sample,
            age_seconds,
            stale,
            ..
        } => {
            let pct = sample.used_percent.clamp(0.0, 100.0);
            let bar_color = if pct >= 95.0 {
                t.error
            } else if pct >= 80.0 {
                t.warning
            } else {
                t.accent
            };
            let reset_rel = format_relative_reset(sample.resets_at, now_unix);
            let age = format_age(*age_seconds);
            let stale_tag = if *stale { " (stale)" } else { "" };
            let value_text = format!("{pct:.0}% used{stale_tag}");
            let detail_text = format!(
                "Resets {reset_rel} · sampled {age} · {} ({})",
                sample.provenance.label(),
                sample.scope.bucket
            );
            col()
                .w_full()
                .gap(t.compact)
                .child(label(t, &title))
                .child(progress_bar(
                    t,
                    &format!("r1d-quota-{:?}-{}", sample.scope.provider, window.label()),
                    &title,
                    &value_text,
                    (pct as f32 / 100.0).clamp(0.0, 1.0),
                    bar_color,
                ))
                .child(caption(t, value_text))
                .child(caption(t, detail_text))
        }
        QuotaWindowStatus::Unavailable {
            reason,
            last_observed_at,
        } => {
            let age_note = last_observed_at
                .map(|ts| {
                    let age = u64::try_from((now_unix - ts).max(0)).unwrap_or(0);
                    format!(" · last observed {}", format_age(age))
                })
                .unwrap_or_default();
            col()
                .w_full()
                .gap(t.compact)
                .child(label(t, &title))
                .child(caption(t, format!("— · Unavailable{age_note}")))
                .child(caption(t, *reason))
        }
    }
}

fn progress_bar(
    t: Tokens,
    key: &str,
    title: &str,
    description: &str,
    fill: f32,
    color: rune::Color,
) -> El {
    let clamped = fill.clamp(0.0, 1.0);
    row()
        .key(key)
        .role("progressbar")
        .label(title)
        .description(description)
        .w_full()
        .h(7.0)
        .fill(t.selected)
        .radius(t.radius)
        .child(el().grow(clamped).h_full().fill(color).radius(t.radius))
        .child(el().grow(1.0 - clamped))
}

fn daily_chart_section(summary: &UsageQuerySummary, ui: &UsageUiState, t: Tokens) -> El {
    let header = row()
        .w_full()
        .items_center()
        .gap(t.compact)
        .child(heading(t, "Local daily tokens").grow(1.0))
        .child(caption(t, "C = Claude · X = Codex"))
        .child(
            button(
                t,
                "r1d-usage-table-toggle",
                if ui.show_table {
                    "Hide table"
                } else {
                    "View table"
                },
            )
            .expanded(ui.show_table)
            .description("Toggle accessible daily token breakdown table")
            .on_press_tx(|_state: &mut Workspace, tx| {
                let mut guard = hub().lock().expect("usage hub");
                guard.ui.show_table = !guard.ui.show_table;
                tx.focus_when_shown("r1d-usage-table-toggle", true);
            }),
        );

    if summary.daily.is_empty() {
        return col()
            .w_full()
            .gap(t.gap)
            .padding(t.padding)
            .radius(t.pane_radius)
            .fill(t.panel)
            .child(header)
            .child(notice(
                t,
                Notice::Empty,
                "No token activity for this filter",
                "Observed Claude and Codex responses will populate daily totals.",
            ));
    }

    let max_total = summary
        .daily
        .values()
        .map(|by_prov| by_prov.values().map(|c| c.total).sum::<u64>())
        .max()
        .unwrap_or(1)
        .max(1);

    let mut bars = col()
        .key("r1d-daily-chart")
        .role("region")
        .label("Daily token stacked bar chart")
        .w_full()
        .gap(t.compact);

    let mut rows_desc: Vec<(&DayKey, &BTreeMap<Provider, TokenCounts>)> =
        summary.daily.iter().collect();
    rows_desc.reverse();

    for (day, by_prov) in rows_desc.iter().take(14) {
        let claude = by_prov.get(&Provider::Claude).map_or(0, |c| c.total);
        let codex = by_prov.get(&Provider::Codex).map_or(0, |c| c.total);
        let day_total = claude.saturating_add(codex);
        let c_share = (claude as f32) / (max_total as f32);
        let x_share = (codex as f32) / (max_total as f32);
        let rest = (1.0 - c_share - x_share).max(0.0);
        let desc = format!(
            "{}: {} total tokens ({} Claude, {} Codex)",
            day.as_str(),
            format_tokens(day_total),
            format_tokens(claude),
            format_tokens(codex)
        );
        bars = bars.child(
            row()
                .key(format!("r1d-bar-{}", day.as_str()))
                .role("group")
                .label(&desc)
                .w_full()
                .items_center()
                .gap(t.gap)
                .child(
                    text(day.as_str())
                        .font(t.mono_font(t.caption))
                        .color(t.muted)
                        .w(84.0),
                )
                .child(
                    row()
                        .grow(1.0)
                        .h(10.0)
                        .fill(t.selected)
                        .radius(t.radius)
                        .child(el().grow(c_share).h_full().fill(t.claude_badge))
                        .child(el().grow(x_share).h_full().fill(t.codex_badge))
                        .child(el().grow(rest)),
                )
                .child(
                    text(format!("{} tok", format_tokens(day_total)))
                        .font(t.mono_font(t.caption))
                        .color(t.text)
                        .w(96.0),
                ),
        );
    }

    let mut container = col()
        .w_full()
        .gap(t.gap)
        .padding(t.padding)
        .radius(t.pane_radius)
        .fill(t.panel)
        .child(header)
        .child(bars);

    if ui.show_table {
        let mut table = col()
            .key("r1d-daily-table")
            .role("table")
            .label("Daily token totals table")
            .w_full()
            .gap(t.compact)
            .pt(t.gap)
            .child(
                row()
                    .role("row")
                    .w_full()
                    .gap(t.gap)
                    .child(caption(t, "Day").role("columnheader").w(84.0))
                    .child(caption(t, "Claude").role("columnheader").grow(1.0))
                    .child(caption(t, "Codex").role("columnheader").grow(1.0))
                    .child(caption(t, "Total").role("columnheader").grow(1.0)),
            );
        for (day, by_prov) in rows_desc {
            let claude = by_prov.get(&Provider::Claude).map_or(0, |c| c.total);
            let codex = by_prov.get(&Provider::Codex).map_or(0, |c| c.total);
            let total = claude.saturating_add(codex);
            let partial = by_prov.values().any(|c| c.partial);
            let suffix = if partial { " (partial)" } else { "" };
            table = table.child(
                row()
                    .role("row")
                    .w_full()
                    .gap(t.gap)
                    .child(label(t, day.as_str()).role("cell").w(84.0))
                    .child(label(t, format_tokens(claude)).role("cell").grow(1.0))
                    .child(label(t, format_tokens(codex)).role("cell").grow(1.0))
                    .child(
                        label(t, format!("{}{suffix}", format_tokens(total)))
                            .role("cell")
                            .grow(1.0),
                    ),
            );
        }
        container = container.child(table);
    }

    container
}

fn model_table_section(
    state: &Workspace,
    entries: &[agent_lens_runtime::usage::ledger::LedgerEntry],
    filter: &LedgerFilter,
    summary: &UsageQuerySummary,
    ui: &UsageUiState,
    t: Tokens,
) -> El {
    use MetadataProvenance as Provenance;
    type Value<'a> = (&'a str, Provenance);
    let mut rows: BTreeMap<(Provider, &RootKind, Value<'_>, Value<'_>), TokenCounts> =
        BTreeMap::new();
    for entry in entries
        .iter()
        .filter(|entry| entry_matches_filter(entry, filter))
    {
        rows.entry((
            entry.session.provider,
            &entry.session.scope,
            (&entry.model, entry.model_provenance),
            (&entry.effort, entry.effort_provenance),
        ))
        .or_default()
        .add_assign(&entry.counts);
    }
    let mut table = col()
        .role("table")
        .label("Model and effort token breakdown")
        .w_full()
        .gap(t.compact);
    if rows.is_empty() {
        table = table.child(caption(
            t,
            "No model token rows match the selected filters.",
        ));
    } else if !ui.narrow {
        table = table.child(
            row()
                .role("row")
                .w_full()
                .gap(t.compact)
                .child(
                    caption(t, "Provider · Profile · Model / Effort")
                        .role("columnheader")
                        .grow(2.0)
                        .min_w(0.0),
                )
                .children(
                    ["Fresh in", "Cache read", "Cache write", "Output"]
                        .map(|title| caption(t, title).role("columnheader").grow(1.0).min_w(0.0)),
                ),
        );
    }
    for ((prov, scope, (model, model_prov), (effort, effort_prov)), counts) in rows {
        let profile = state.profile_label(scope);
        let model = provenance_text(state, "Model", Some(model), model_prov);
        let effort = provenance_text(state, "Effort", Some(effort), effort_prov);
        let title = format!("{} · {profile} · {model} / {effort}", provider(prov));
        let cells = [
            ("Fresh in", counts.fresh_input),
            ("Cache read", counts.cache_read),
            ("Cache write", counts.cache_write),
            ("Output", counts.output),
        ];
        table = if ui.narrow {
            table.child(
                col()
                    .role("row")
                    .w_full()
                    .gap(t.compact)
                    .child(label(t, title).role("cell"))
                    .child(
                        caption(
                            t,
                            cells
                                .map(|(name, n)| format!("{name} {}", format_tokens(n)))
                                .join(" · "),
                        )
                        .role("cell"),
                    ),
            )
        } else {
            table.child(
                row()
                    .role("row")
                    .w_full()
                    .gap(t.compact)
                    .child(label(t, title).role("cell").grow(2.0).min_w(0.0))
                    .children(cells.map(|(_, n)| {
                        label(t, format_tokens(n)).role("cell").grow(1.0).min_w(0.0)
                    })),
            )
        };
    }
    let mut section = card(
        t,
        "r1d-model-table",
        "Model and effort breakdown",
        "",
        table,
    );
    if let Some(session_key) = &ui.session_filter
        && let Some(breakdown) = summary.sessions.get(session_key)
    {
        let profile = state.profile_label(&session_key.scope);
        let provenance = &breakdown.provenance;
        let model = provenance_text(
            state,
            "Model",
            provenance.model.as_deref(),
            provenance.model_provenance,
        );
        let effort = provenance_text(
            state,
            "Effort",
            provenance.effort.as_deref(),
            provenance.effort_provenance,
        );
        section = section.child(caption(t, format!("{profile} · {model} / {effort}")));
        section = section.child(caption(
            t,
            format!(
                "Session scope breakdown: Main {} · Children {} · Combined {}",
                format_tokens(breakdown.main_only.total),
                format_tokens(breakdown.children.total),
                format_tokens(breakdown.combined.total),
            ),
        ));
        if breakdown.latest_turn_snapshot.is_some()
            || breakdown.latest_thread_snapshot.is_some()
            || breakdown.latest_reported_snapshot.is_some()
        {
            section = section.child(caption(
                t,
                format!(
                    "Codex cumulative snapshots (kept separate): turn={:?} · thread={:?} · reported={:?}",
                    breakdown.latest_turn_snapshot,
                    breakdown.latest_thread_snapshot,
                    breakdown.latest_reported_snapshot,
                ),
            ));
        }
    }

    section
}

fn provenance_text(
    state: &Workspace,
    field: &str,
    value: Option<&str>,
    provenance: MetadataProvenance,
) -> String {
    if state.display.private {
        return format!("{field} hidden");
    }
    match value.filter(|value| *value != "unknown" && !value.is_empty()) {
        Some(value) if provenance != MetadataProvenance::Missing => {
            format!(
                "{value} ({})",
                super::accounts::provenance_label(provenance)
            )
        }
        _ => format!("{field} unrecorded (missing)"),
    }
}
fn entry_matches_filter(
    entry: &agent_lens_runtime::usage::ledger::LedgerEntry,
    filter: &LedgerFilter,
) -> bool {
    if let Some(day) = &filter.day
        && &entry.day != day
    {
        return false;
    }
    if let Some(window) = &filter.days_window
        && !window.contains(&entry.day)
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
    if let Some(prov) = filter.provider
        && entry.session.provider != prov
    {
        return false;
    }
    true
}

fn controls_section(
    state: &Workspace,
    projection: &UsageProjection,
    ui: &UsageUiState,
    t: Tokens,
) -> El {
    let claude_profile = resolve_quota_profile_id(state, projection, ui, Provider::Claude);
    let relay_state = projection
        .relay_records
        .get(&claude_profile)
        .map_or(RelayConsent::Unset, |r| r.consent);
    let alert_settings = projection.alert_settings.clone();

    let mut controls = col()
        .key("r1d-usage-controls")
        .role("region")
        .label("Quota alerts, refresh, and Claude relay")
        .w_full()
        .gap(t.gap)
        .padding(t.padding)
        .radius(t.pane_radius)
        .fill(t.panel)
        .child(heading(t, "Limits refresh, alerts, and Claude relay"));

    // Opt-in quota notifications toggle + configurable thresholds.
    let alert_btn_label = if alert_settings.opt_in {
        format!(
            "Quota alerts: On ({}% / {}%)",
            alert_settings.warning_percent, alert_settings.critical_percent
        )
    } else {
        "Quota alerts: Off (opt-in)".to_owned()
    };
    let toggled = AlertSettings {
        opt_in: !alert_settings.opt_in,
        ..alert_settings.clone()
    };
    let next_warn = match alert_settings.warning_percent {
        70 => 80,
        80 => 85,
        _ => 70,
    };
    let warn_adjusted = AlertSettings::validated(
        alert_settings.opt_in,
        next_warn,
        alert_settings.critical_percent.max(next_warn + 5).min(100),
    )
    .unwrap_or_else(|| alert_settings.clone());

    controls = controls.child(
        row()
            .w_full()
            .gap(t.compact)
            .flex_wrap()
            .child(
                button(t, "r1d-alerts-toggle", &alert_btn_label).on_press_tx(
                    move |_state: &mut Workspace, tx| {
                        send_command(UsageCommand::SetAlertSettings(toggled.clone()));
                        tx.focus_when_shown("r1d-alerts-toggle", true);
                    },
                ),
            )
            .child(
                button(
                    t,
                    "r1d-alerts-threshold",
                    &format!("Warning threshold: {}%", alert_settings.warning_percent),
                )
                .on_press_tx(move |_state: &mut Workspace, tx| {
                    send_command(UsageCommand::SetAlertSettings(warn_adjusted.clone()));
                    tx.focus_when_shown("r1d-alerts-threshold", true);
                }),
            ),
    );

    // Claude /usage refresh action + gated explanation.
    let refresh_profile = claude_profile.clone();
    let refresh_btn = if projection.signed_in_route_verified {
        button(t, "r1d-refresh-limits", "Refresh Claude limits").on_press_tx(
            move |_state: &mut Workspace, tx| {
                send_command(UsageCommand::RefreshClaudeLimits {
                    profile_id: refresh_profile.clone(),
                    executable: None,
                    neutral_cwd: std::env::current_dir().ok(),
                });
                tx.focus_when_shown("r1d-refresh-limits", true);
            },
        )
    } else {
        button(t, "r1d-refresh-limits", "Refresh Claude limits")
            .disabled(true)
            .description(
                "Claude /usage refresh is gated until the installed Rust app's signed-in route is verified.",
            )
    };

    let mut relay_row = row().w_full().gap(t.compact).flex_wrap().child(refresh_btn);
    let enable_profile = claude_profile.clone();
    let decline_profile = claude_profile.clone();
    let uninstall_profile = claude_profile.clone();
    match relay_state {
        RelayConsent::Unset => {
            relay_row = relay_row
                .child(
                    button(t, "r1d-relay-enable", "Enable Claude limits").on_press_tx(
                        move |_state: &mut Workspace, tx| {
                            if let Ok(helper) = std::env::current_exe() {
                                send_command(UsageCommand::EnableClaudeRelay {
                                    profile_id: enable_profile.clone(),
                                    helper_exe: helper,
                                });
                            }
                            tx.focus_when_shown("r1d-relay-enable", true);
                        },
                    ),
                )
                .child(button(t, "r1d-relay-decline", "Decline relay").on_press_tx(
                    move |_state: &mut Workspace, tx| {
                        send_command(UsageCommand::DeclineClaudeRelay {
                            profile_id: decline_profile.clone(),
                        });
                        tx.focus_when_shown("r1d-relay-decline", true);
                    },
                ));
        }
        RelayConsent::Declined => {
            relay_row = relay_row.child(
                button(t, "r1d-relay-enable", "Enable Claude limits").on_press_tx(
                    move |_state: &mut Workspace, tx| {
                        if let Ok(helper) = std::env::current_exe() {
                            send_command(UsageCommand::EnableClaudeRelay {
                                profile_id: enable_profile.clone(),
                                helper_exe: helper,
                            });
                        }
                        tx.focus_when_shown("r1d-relay-enable", true);
                    },
                ),
            );
        }
        RelayConsent::Enabled => {
            relay_row = relay_row.child(
                button(t, "r1d-relay-uninstall", "Uninstall relay").on_press_tx(
                    move |_state: &mut Workspace, tx| {
                        send_command(UsageCommand::UninstallClaudeRelay {
                            profile_id: uninstall_profile.clone(),
                        });
                        tx.focus_when_shown("r1d-relay-uninstall", true);
                    },
                ),
            );
        }
    }
    controls = controls.child(relay_row);

    let profile_note = if state.display.private {
        "Selected Claude profile"
    } else {
        claude_profile.as_str()
    };
    let relay_status_line = match relay_state {
        RelayConsent::Unset => {
            format!("Relay ({profile_note}): not enabled yet (consent required).")
        }
        RelayConsent::Declined => {
            format!("Relay ({profile_note}): setup declined (you can enable it anytime).")
        }
        RelayConsent::Enabled => {
            format!("Relay ({profile_note}): enabled with atomic allowlisted snapshots.")
        }
    };
    controls = controls.child(caption(t, relay_status_line));

    if let Some(summary) = projection.last_refresh_summary.get(&claude_profile) {
        controls = controls.child(caption(t, format!("Last refresh: {summary}")));
    }
    if let Some(err) = projection.last_refresh_error.get(&claude_profile) {
        controls = controls.child(notice(
            t,
            Notice::Unavailable,
            "Limits refresh or relay notice",
            err,
        ));
    }

    controls
}

fn fallback_projection(snapshot: &Snapshot, local_offset_seconds: i64) -> UsageProjection {
    let mut ledger = UsageLedger::new(local_offset_seconds);
    ledger.ingest_snapshot(snapshot);
    let entries = ledger.entries().to_vec();
    let mut contexts = BTreeMap::new();
    for entry in &entries {
        if let Some(fill) = ledger.context_for_lane(&entry.lane) {
            contexts.insert(entry.lane.clone(), fill.clone());
        }
    }
    let mut tracker = QuotaTracker::default();
    let now = now_unix_seconds();
    for item in ledger.rate_limits() {
        let profile = scope_label(&item.session.scope);
        let _ = tracker.record_codex_snapshot(
            &profile,
            "local",
            item.observed_at,
            now,
            &item.snapshot,
            true,
            false,
        );
    }
    UsageProjection {
        ledger: UsageLedgerSnapshot {
            entries,
            backfill: agent_lens_runtime::usage::ledger::BackfillProgress {
                discovered_sources: 0,
                scanned_sources: 0,
                complete: true,
            },
            skipped_unknown: ledger.query(&LedgerFilter::default()).skipped_unknown,
        },
        session_snapshots: ledger.session_snapshots().clone(),
        session_provenance: ledger.session_provenance().clone(),
        contexts,
        quota_samples: tracker.all_samples().cloned().collect(),
        alerts: Vec::new(),
        alert_settings: AlertSettings::default(),
        relay_records: BTreeMap::<String, RelayProfileRecord>::new(),
        last_refresh_error: BTreeMap::new(),
        last_refresh_summary: BTreeMap::new(),
        signed_in_route_verified: false,
        active_profiles: BTreeMap::new(),
    }
}

fn build_ledger_filter(
    ui: &UsageUiState,
    now_unix: i64,
    local_offset_seconds: i64,
) -> LedgerFilter {
    let mut filter = LedgerFilter {
        project: ui.project_filter.clone(),
        session: ui.session_filter.clone(),
        profile: ui.profile_filter.clone(),
        provider: ui.provider_filter,
        ..LedgerFilter::default()
    };
    match ui.day_filter {
        DayFilter::AllDays => {}
        DayFilter::UnknownOnly => {
            filter.day = Some(DayKey::Unknown);
        }
        DayFilter::Today => {
            filter.day = Some(DayKey::from_unix_seconds(now_unix, local_offset_seconds));
        }
        DayFilter::Last7Days => {
            let mut set = BTreeSet::new();
            for offset in 0..7_i64 {
                set.insert(DayKey::from_unix_seconds(
                    now_unix - offset * 86_400,
                    local_offset_seconds,
                ));
            }
            filter.days_window = Some(set);
        }
        DayFilter::Last30Days => {
            let mut set = BTreeSet::new();
            for offset in 0..30_i64 {
                set.insert(DayKey::from_unix_seconds(
                    now_unix - offset * 86_400,
                    local_offset_seconds,
                ));
            }
            filter.days_window = Some(set);
        }
    }
    filter
}

fn build_quota_tracker(projection: &UsageProjection) -> QuotaTracker {
    let mut tracker = QuotaTracker::new(projection.alert_settings.clone());
    let now = now_unix_seconds();
    for sample in &projection.quota_samples {
        let _ = tracker.record_sample(sample.clone(), now, false);
    }
    tracker
}

fn resolve_quota_profile_id(
    state: &Workspace,
    projection: &UsageProjection,
    ui: &UsageUiState,
    prov: Provider,
) -> String {
    if let Some(scope) = &ui.profile_filter {
        return scope_label(scope);
    }
    if let Some(active) = state.profiles.active_profile_for(prov) {
        return active.id.clone();
    }
    if let Some(active) = projection.active_profiles.get(&prov) {
        return active.clone();
    }
    projection
        .ledger
        .entries
        .iter()
        .find(|e| e.session.provider == prov)
        .map_or_else(|| "default".to_owned(), |e| scope_label(&e.session.scope))
}

fn pick_context_fill<'a>(
    state: &'a Workspace,
    projection: &'a UsageProjection,
    ui: &UsageUiState,
    prov: Provider,
) -> Option<&'a ContextFill> {
    let lookup = |lane: &LaneId| {
        state
            .projection
            .signals
            .contexts
            .get(lane)
            .map(|signal| &signal.fill)
            .or_else(|| projection.contexts.get(lane))
    };
    let matches = |session: &SessionKey| {
        session.provider == prov
            && ui.profile_filter.as_ref().is_none_or(|profile| {
                matches!(
                    (profile, &session.scope),
                    (RootKind::Observation(_), RootKind::Observation(_))
                ) || profile == &session.scope
            })
            && ui.project_filter.as_ref().is_none_or(|project| {
                projection
                    .ledger
                    .entries
                    .iter()
                    .any(|entry| &entry.session == session && &entry.project == project)
            })
    };
    if let Some(session) = &ui.session_filter {
        return matches(session)
            .then(|| lookup(&LaneId::root(session.clone())))
            .flatten();
    }
    if let Some(selected) = &state.selected
        && matches(&selected.session)
        && let Some(fill) = lookup(selected)
    {
        return Some(fill);
    }
    let scopes = state
        .projection
        .signals
        .contexts
        .keys()
        .chain(projection.contexts.keys());
    scopes
        .filter(|lane| lane.agent.is_none() && matches(&lane.session))
        .filter_map(lookup)
        .max_by_key(|fill| fill.observed_at.unwrap_or(0))
}

fn collect_projects(entries: &[agent_lens_runtime::usage::ledger::LedgerEntry]) -> Vec<String> {
    let set: BTreeSet<String> = entries.iter().map(|e| e.project.clone()).collect();
    set.into_iter().collect()
}

fn collect_sessions(entries: &[agent_lens_runtime::usage::ledger::LedgerEntry]) -> Vec<SessionKey> {
    let set: BTreeSet<SessionKey> = entries.iter().map(|e| e.session.clone()).collect();
    set.into_iter().collect()
}

fn collect_profiles(
    state: &Workspace,
    entries: &[agent_lens_runtime::usage::ledger::LedgerEntry],
) -> Vec<RootKind> {
    let set: BTreeSet<RootKind> = entries
        .iter()
        .map(|e| match &e.session.scope {
            RootKind::Observation(_) => RootKind::Observation(0),
            scope => scope.clone(),
        })
        .chain(
            state
                .profiles
                .profiles
                .keys()
                .map(|id| RootKind::Profile(id.clone())),
        )
        .collect();
    set.into_iter().collect()
}

fn cycle_option<T: Clone + PartialEq>(current: Option<&T>, items: &[T]) -> Option<T> {
    match current {
        None => items.first().cloned(),
        Some(cur) => items
            .iter()
            .position(|item| item == cur)
            .and_then(|idx| items.get(idx + 1))
            .cloned(),
    }
}

fn short_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn short_id(id: &str) -> &str {
    let end = id.len().min(8);
    &id[..end]
}

fn sanitize_key(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(48)
        .collect()
}
