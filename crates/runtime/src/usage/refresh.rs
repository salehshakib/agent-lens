use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agent_lens_platform::{LaunchSpec, spawn};
use serde_json::Value;
use tokio::io::AsyncReadExt;

use crate::observation::{Provider, timestamp_order_key};

use super::quota::{QuotaProvenance, QuotaSample, QuotaScope, QuotaWindowKind, WEEKLY_MINUTES};

const UNIX_EPOCH_SECONDS: i64 = 62_135_596_800;
const MAX_PROBE_BYTES: usize = 256 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

pub const CLAUDE_USAGE_ARGV: [&str; 12] = [
    "-p",
    "/usage",
    "--output-format",
    "stream-json",
    "--verbose",
    "--model",
    "haiku",
    "--tools",
    "",
    "--no-session-persistence",
    "--setting-sources",
    "project",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefreshEligibility {
    Eligible {
        executable: PathBuf,
        cwd: PathBuf,
        config_home: Option<PathBuf>,
    },
    Gated {
        reason: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RefreshOutcome {
    pub samples: Vec<QuotaSample>,
    pub num_turns: Option<u64>,
    pub provenance: QuotaProvenance,
    pub redacted_summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefreshError {
    Gated(&'static str),
    LaunchFailed(String),
    Timeout,
    NonZeroExit(u32),
    UnexpectedModelTurn(u64),
    UnrecognizedOutput,
}

impl std::fmt::Display for RefreshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gated(reason) => f.write_str(reason),
            Self::LaunchFailed(detail) => write!(f, "Claude refresh launch failed: {detail}"),
            Self::Timeout => f.write_str("Claude /usage probe timed out"),
            Self::NonZeroExit(code) => write!(f, "Claude /usage probe exited with code {code}"),
            Self::UnexpectedModelTurn(turns) => {
                write!(
                    f,
                    "Claude /usage probe executed {turns} unexpected model turn(s)"
                )
            }
            Self::UnrecognizedOutput => {
                f.write_str("Claude /usage probe returned no recognized limit windows")
            }
        }
    }
}

impl std::error::Error for RefreshError {}

pub fn claude_usage_args() -> Vec<OsString> {
    let mut args: Vec<OsString> = CLAUDE_USAGE_ARGV.iter().map(OsString::from).collect();
    args.push(OsString::from("--strict-mcp-config"));
    args
}

/// Resolve an approved native Claude executable path without searching shells or shims.
pub fn resolve_claude_executable(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit
        && is_native_executable(path)
    {
        return Some(path.to_path_buf());
    }
    let mut candidates = Vec::new();
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local_app_data).join("Programs/claude/claude.exe"));
    }
    if let Some(home) = std::env::home_dir() {
        candidates.push(home.join(".local/bin/claude.exe"));
        candidates.push(home.join(".local/bin/claude"));
    }
    if let Some(app_data) = std::env::var_os("APPDATA") {
        candidates.push(PathBuf::from(app_data).join("npm/claude.exe"));
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("claude.exe"));
            #[cfg(not(windows))]
            candidates.push(dir.join("claude"));
        }
    }
    candidates
        .into_iter()
        .find(|path| is_native_executable(path))
}

fn is_native_executable(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    #[cfg(windows)]
    {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn check_eligibility(
    configured_home: Option<&Path>,
    use_default_home: bool,
    executable: Option<&Path>,
    neutral_cwd: Option<&Path>,
    signed_in_route_verified: bool,
) -> RefreshEligibility {
    if !signed_in_route_verified {
        return RefreshEligibility::Gated {
            reason: "Claude /usage refresh is gated until the installed Rust app's signed-in route is verified.",
        };
    }
    let config_home = if use_default_home {
        None
    } else {
        let Some(home) = configured_home.filter(|p| p.is_absolute() && p.is_dir()) else {
            return RefreshEligibility::Gated {
                reason: "Configure an approved Claude profile home before refreshing limits.",
            };
        };
        Some(home.to_path_buf())
    };
    let Some(exe) = resolve_claude_executable(executable) else {
        return RefreshEligibility::Gated {
            reason: "Native Claude executable was not found in approved locations.",
        };
    };
    let Some(cwd) = neutral_cwd.filter(|p| p.is_absolute() && p.is_dir()) else {
        return RefreshEligibility::Gated {
            reason: "A trusted neutral working directory is unavailable for the refresh probe.",
        };
    };
    RefreshEligibility::Eligible {
        executable: exe,
        cwd: cwd.to_path_buf(),
        config_home,
    }
}

pub fn build_launch_spec(
    executable: PathBuf,
    cwd: PathBuf,
    config_home: Option<&Path>,
    base_env: &[(OsString, OsString)],
) -> LaunchSpec {
    let mut env: Vec<(OsString, OsString)> = base_env
        .iter()
        .filter(|(k, _)| {
            let name = k.to_string_lossy();
            !name.eq_ignore_ascii_case("CLAUDE_CONFIG_DIR")
        })
        .cloned()
        .collect();
    if let Some(home) = config_home {
        env.push((
            OsString::from("CLAUDE_CONFIG_DIR"),
            home.as_os_str().to_os_string(),
        ));
    }
    LaunchSpec {
        executable,
        cwd,
        args: claude_usage_args(),
        environment: env,
    }
}

/// Run the live `claude -p "/usage"` probe via the platform launcher and decode the result.
/// Failed refreshes never overwrite prior eligible samples in `QuotaTracker`.
pub async fn run_refresh_probe(
    eligibility: RefreshEligibility,
    profile_id: &str,
    account_generation: &str,
    now_unix: i64,
    local_offset_seconds: i64,
) -> Result<RefreshOutcome, RefreshError> {
    let RefreshEligibility::Eligible {
        executable,
        cwd,
        config_home,
    } = eligibility
    else {
        let RefreshEligibility::Gated { reason } = eligibility else {
            unreachable!()
        };
        return Err(RefreshError::Gated(reason));
    };

    let base_env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let spec = build_launch_spec(executable, cwd, config_home.as_deref(), &base_env);
    let (process, mut io) = tokio::task::spawn_blocking(move || spawn(&spec))
        .await
        .map_err(|err| RefreshError::LaunchFailed(err.to_string()))?
        .map_err(|err| RefreshError::LaunchFailed(err.to_string()))?;

    drop(io.stdin);
    let mut stdout_buf = Vec::new();
    let read_fut = async {
        let mut chunk = [0u8; 4096];
        loop {
            let n = io.stdout.read(&mut chunk).await.unwrap_or(0);
            if n == 0 || stdout_buf.len() >= MAX_PROBE_BYTES {
                break;
            }
            let remaining = MAX_PROBE_BYTES - stdout_buf.len();
            stdout_buf.extend_from_slice(&chunk[..n.min(remaining)]);
        }
    };
    if tokio::time::timeout(PROBE_TIMEOUT, read_fut).await.is_err() {
        let _ = process.terminate();
        return Err(RefreshError::Timeout);
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let exit_code = loop {
        match process.try_wait() {
            Ok(Some(code)) => break code,
            Ok(None) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Ok(None) => {
                let _ = process.terminate();
                return Err(RefreshError::Timeout);
            }
            Err(err) => return Err(RefreshError::LaunchFailed(err.to_string())),
        }
    };

    if exit_code != 0 {
        return Err(RefreshError::NonZeroExit(exit_code));
    }

    let text = String::from_utf8_lossy(&stdout_buf);
    decode_usage_probe_output(
        &text,
        profile_id,
        account_generation,
        now_unix,
        local_offset_seconds,
    )
}

/// Decode `claude -p "/usage"` stream-json (or text) output.
/// Prefers the structured `usage_report.rate_limits.limits` shape and falls back to
/// recognized `/usage` text lines. Rejects probes that ran model turns (`num_turns > 0`).
pub fn decode_usage_probe_output(
    raw: &str,
    profile_id: &str,
    account_generation: &str,
    now_unix: i64,
    local_offset_seconds: i64,
) -> Result<RefreshOutcome, RefreshError> {
    let mut num_turns = None;
    let mut structured_samples = Vec::new();
    let mut fallback_text = String::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('{')
            && let Ok(value) = serde_json::from_str::<Value>(trimmed)
        {
            if let Some(turns) = value.get("num_turns").and_then(Value::as_u64) {
                num_turns = Some(turns);
            }
            collect_structured_limits(
                &value,
                profile_id,
                account_generation,
                now_unix,
                &mut structured_samples,
            );
            collect_text_fragments(&value, &mut fallback_text);
        } else {
            fallback_text.push_str(trimmed);
            fallback_text.push('\n');
        }
    }

    if let Some(turns) = num_turns
        && turns > 0
    {
        return Err(RefreshError::UnexpectedModelTurn(turns));
    }

    if !structured_samples.is_empty() {
        let summary = format_redacted_summary(
            &structured_samples,
            num_turns,
            QuotaProvenance::ClaudeRefreshStructured,
        );
        return Ok(RefreshOutcome {
            samples: structured_samples,
            num_turns,
            provenance: QuotaProvenance::ClaudeRefreshStructured,
            redacted_summary: summary,
        });
    }

    let text_samples = decode_text_fallback(
        &fallback_text,
        profile_id,
        account_generation,
        now_unix,
        local_offset_seconds,
    );
    if !text_samples.is_empty() {
        let summary =
            format_redacted_summary(&text_samples, num_turns, QuotaProvenance::ClaudeRefreshText);
        return Ok(RefreshOutcome {
            samples: text_samples,
            num_turns,
            provenance: QuotaProvenance::ClaudeRefreshText,
            redacted_summary: summary,
        });
    }

    Err(RefreshError::UnrecognizedOutput)
}

fn collect_structured_limits(
    value: &Value,
    profile_id: &str,
    account_generation: &str,
    now_unix: i64,
    out: &mut Vec<QuotaSample>,
) {
    let limits = value
        .get("usage_report")
        .and_then(|r| r.get("rate_limits"))
        .and_then(|rl| rl.get("limits"))
        .or_else(|| value.get("rate_limits").and_then(|rl| rl.get("limits")))
        .or_else(|| {
            value
                .get("result")
                .and_then(|r| r.get("usage_report"))
                .and_then(|ur| ur.get("rate_limits"))
                .and_then(|rl| rl.get("limits"))
        });

    let Some(items) = limits.and_then(Value::as_array) else {
        return;
    };

    for item in items {
        let Some(kind) = item.get("kind").and_then(Value::as_str) else {
            continue;
        };
        let Some(percent) = item.get("percent").and_then(Value::as_f64) else {
            continue;
        };
        if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
            continue;
        }
        let Some(resets_at_str) = item.get("resets_at").and_then(Value::as_str) else {
            continue;
        };
        let Some((seconds, _)) = timestamp_order_key(resets_at_str) else {
            continue;
        };
        let resets_at = seconds.saturating_sub(UNIX_EPOCH_SECONDS);
        if resets_at <= 0 {
            continue;
        }
        let (window, bucket) = match kind {
            "session" => (QuotaWindowKind::FiveHour, "claude-default".to_owned()),
            "weekly_all" => (QuotaWindowKind::Weekly, "claude-default".to_owned()),
            other => (
                QuotaWindowKind::Other(WEEKLY_MINUTES),
                format!("claude-{other}"),
            ),
        };
        out.push(QuotaSample {
            scope: QuotaScope {
                provider: Provider::Claude,
                profile_id: profile_id.to_owned(),
                account_generation: account_generation.to_owned(),
                bucket,
                window,
            },
            used_percent: percent,
            resets_at,
            observed_at: now_unix,
            provenance: QuotaProvenance::ClaudeRefreshStructured,
            scope_verified: true,
        });
    }
}

fn collect_text_fragments(value: &Value, out: &mut String) {
    if let Some(s) = value.get("result").and_then(Value::as_str) {
        out.push_str(s);
        out.push('\n');
    }
    if let Some(s) = value.get("content").and_then(Value::as_str) {
        out.push_str(s);
        out.push('\n');
    }
    if let Some(s) = value.get("text").and_then(Value::as_str) {
        out.push_str(s);
        out.push('\n');
    }
    if let Some(arr) = value
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
    {
        for block in arr {
            if let Some(s) = block.get("text").and_then(Value::as_str) {
                out.push_str(s);
                out.push('\n');
            }
        }
    }
}

fn decode_text_fallback(
    text: &str,
    profile_id: &str,
    account_generation: &str,
    now_unix: i64,
    local_offset_seconds: i64,
) -> Vec<QuotaSample> {
    let mut samples = Vec::new();
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    for (idx, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        let window = if lower.contains("current session") {
            Some(QuotaWindowKind::FiveHour)
        } else if lower.contains("current week (all models)") {
            Some(QuotaWindowKind::Weekly)
        } else {
            None
        };
        let Some(window) = window else {
            continue;
        };
        let window_slice = &lines[idx..lines.len().min(idx + 4)];
        let joined = window_slice.join(" ");
        let Some(percent) = extract_percent(&joined) else {
            continue;
        };
        let resets_at = extract_reset_unix(&joined, now_unix, local_offset_seconds)
            .unwrap_or_else(|| now_unix + i64::try_from(window.minutes() * 60).unwrap_or(18_000));
        samples.push(QuotaSample {
            scope: QuotaScope {
                provider: Provider::Claude,
                profile_id: profile_id.to_owned(),
                account_generation: account_generation.to_owned(),
                bucket: "claude-default".to_owned(),
                window,
            },
            used_percent: percent,
            resets_at,
            observed_at: now_unix,
            provenance: QuotaProvenance::ClaudeRefreshText,
            scope_verified: true,
        });
    }
    samples
}

fn extract_percent(text: &str) -> Option<f64> {
    let pct_idx = text.find('%')?;
    let prefix = text[..pct_idx].trim_end();
    let num_start = prefix
        .rfind(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .map_or(0, |idx| idx + 1);
    let num = prefix[num_start..].parse::<f64>().ok()?;
    (num.is_finite() && (0.0..=100.0).contains(&num)).then_some(num)
}

fn extract_reset_unix(text: &str, now_unix: i64, local_offset_seconds: i64) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    let pos = lower.find("resets")?;
    let tail = text[pos + "resets".len()..].trim_start_matches([':', ' ']);
    if let Some((seconds, _)) = tail.split_whitespace().next().and_then(timestamp_order_key) {
        return Some(seconds.saturating_sub(UNIX_EPOCH_SECONDS));
    }
    // Try parsing "Jan 4 at 9am" or "Dec 31 at 11:59pm" with year-rollover safety.
    let tokens: Vec<&str> = tail.split_whitespace().collect();
    if let Some(month_num) = tokens.first().and_then(|m| parse_month(m))
        && let Some(day_num) = tokens
            .get(1)
            .and_then(|d| d.trim_end_matches(',').parse::<u8>().ok())
    {
        let (hour, minute) = tokens
            .iter()
            .find_map(|tok| parse_clock_time(tok))
            .unwrap_or((0, 0));
        let (cur_year, cur_month, cur_day) = civil_from_unix(now_unix + local_offset_seconds);
        let mut year = cur_year;
        if (month_num, day_num) < (cur_month, cur_day) {
            year += 1;
        }
        let days = days_from_civil(year, month_num, day_num)?;
        let local_secs = days * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60;
        return Some(local_secs - local_offset_seconds);
    }
    if let Some((hour, minute)) = tokens.first().and_then(|t| parse_clock_time(t)) {
        let local_now = now_unix + local_offset_seconds;
        let day = local_now.div_euclid(86_400);
        let mut target_local = day * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60;
        if target_local <= local_now {
            target_local += 86_400;
        }
        return Some(target_local - local_offset_seconds);
    }
    None
}

fn parse_month(token: &str) -> Option<u8> {
    match token.to_ascii_lowercase().get(..3)? {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_clock_time(token: &str) -> Option<(u8, u8)> {
    let clean = token.trim_end_matches(['.', ',', ')']).to_ascii_lowercase();
    let (core, pm) = if let Some(s) = clean.strip_suffix("pm") {
        (s, Some(true))
    } else if let Some(s) = clean.strip_suffix("am") {
        (s, Some(false))
    } else {
        (clean.as_str(), None)
    };
    let (h, m) = if let Some((h_str, m_str)) = core.split_once(':') {
        (h_str.parse::<u8>().ok()?, m_str.parse::<u8>().ok()?)
    } else if pm.is_some() {
        (core.parse::<u8>().ok()?, 0)
    } else {
        return None;
    };
    if m > 59 {
        return None;
    }
    let hour = match pm {
        Some(true) if h == 12 => 12,
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        Some(false) if h < 12 => h,
        None if h <= 23 => h,
        _ => return None,
    };
    Some((hour, m))
}

fn civil_from_unix(local_unix: i64) -> (i32, u8, u8) {
    let z = local_unix.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + i64::from(m <= 2)) as i32;
    (year, m as u8, d as u8)
}

fn days_from_civil(year: i32, month: u8, day: u8) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + (doe as i64) - 719_468)
}

fn format_redacted_summary(
    samples: &[QuotaSample],
    num_turns: Option<u64>,
    provenance: QuotaProvenance,
) -> String {
    let windows: Vec<String> = samples
        .iter()
        .map(|s| {
            format!(
                "{}({}): {:.1}% resets@{}",
                s.scope.window.label(),
                s.scope.bucket,
                s.used_percent,
                s.resets_at
            )
        })
        .collect();
    format!(
        "{} · num_turns={:?} · {}",
        provenance.label(),
        num_turns,
        windows.join(", ")
    )
}

pub fn now_unix_seconds() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    )
    .unwrap_or(0)
}
