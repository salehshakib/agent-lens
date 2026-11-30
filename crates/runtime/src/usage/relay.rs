use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use agent_lens_storage::{RelayConsent, RelayProfileRecord};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::observation::Provider;

use super::quota::{
    FIVE_HOUR_MINUTES, QuotaProvenance, QuotaSample, QuotaScope, QuotaWindowKind, WEEKLY_MINUTES,
};

const MAX_RELAY_STDIN_BYTES: usize = 64 * 1024;
const MAX_SNAPSHOT_BYTES: u64 = 16 * 1024;
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelaySnapshot {
    pub profile_id: String,
    pub account_generation: String,
    pub session_id: Option<String>,
    pub captured_at: i64,
    pub context_used_percentage: Option<f64>,
    pub context_window_size: Option<u64>,
    pub five_hour_used_percent: Option<f64>,
    pub five_hour_resets_at: Option<i64>,
    pub seven_day_used_percent: Option<f64>,
    pub seven_day_resets_at: Option<i64>,
}

impl RelaySnapshot {
    pub fn into_quota_samples(&self) -> Vec<QuotaSample> {
        let mut samples = Vec::new();
        if let (Some(pct), Some(resets_at)) =
            (self.five_hour_used_percent, self.five_hour_resets_at)
            && pct.is_finite()
            && (0.0..=100.0).contains(&pct)
            && resets_at > 0
        {
            samples.push(QuotaSample {
                scope: QuotaScope {
                    provider: Provider::Claude,
                    profile_id: self.profile_id.clone(),
                    account_generation: self.account_generation.clone(),
                    bucket: "claude-default".to_owned(),
                    window: QuotaWindowKind::FiveHour,
                },
                used_percent: pct,
                resets_at,
                observed_at: self.captured_at,
                provenance: QuotaProvenance::ClaudeRelay,
                scope_verified: true,
            });
        }
        if let (Some(pct), Some(resets_at)) =
            (self.seven_day_used_percent, self.seven_day_resets_at)
            && pct.is_finite()
            && (0.0..=100.0).contains(&pct)
            && resets_at > 0
        {
            samples.push(QuotaSample {
                scope: QuotaScope {
                    provider: Provider::Claude,
                    profile_id: self.profile_id.clone(),
                    account_generation: self.account_generation.clone(),
                    bucket: "claude-default".to_owned(),
                    window: QuotaWindowKind::Weekly,
                },
                used_percent: pct,
                resets_at,
                observed_at: self.captured_at,
                provenance: QuotaProvenance::ClaudeRelay,
                scope_verified: true,
            });
        }
        let _ = (FIVE_HOUR_MINUTES, WEEKLY_MINUTES);
        samples
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayError {
    InvalidHome,
    InvalidSettingsJson,
    PrecedenceConflict(String),
    ConcurrentEdit,
    NotInstalled,
    Io(String),
}

impl std::fmt::Display for RelayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidHome => {
                f.write_str("Claude home directory must be an existing absolute path")
            }
            Self::InvalidSettingsJson => {
                f.write_str("Claude settings.json is not a valid JSON object")
            }
            Self::PrecedenceConflict(source) => write!(
                f,
                "Higher-precedence Claude configuration ({source}) overrides statusLine; user configuration preserved"
            ),
            Self::ConcurrentEdit => write!(
                f,
                "Claude settings.json statusLine was modified concurrently; user configuration preserved"
            ),
            Self::NotInstalled => {
                f.write_str("Agent Lens status-line relay is not installed for this profile")
            }
            Self::Io(detail) => write!(f, "Relay I/O failed: {detail}"),
        }
    }
}

impl std::error::Error for RelayError {}

impl From<io::Error> for RelayError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

pub fn snapshot_file_name(profile_id: &str, session_id: Option<&str>) -> String {
    let safe_profile = sanitize_token(profile_id);
    let safe_session = session_id
        .map(sanitize_token)
        .unwrap_or_else(|| "default".to_owned());
    format!("relay-{safe_profile}-{safe_session}.json")
}

fn sanitize_token(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if clean.is_empty() {
        "default".to_owned()
    } else {
        clean
    }
}

pub fn build_relay_command(
    helper_exe: &Path,
    profile_id: &str,
    snapshot_dir: &Path,
    prior_command: Option<&str>,
) -> String {
    let mut parts = vec![
        quote_arg(&helper_exe.to_string_lossy()),
        "--claude-relay".to_owned(),
        "--profile".to_owned(),
        quote_arg(profile_id),
        "--snapshot-dir".to_owned(),
        quote_arg(&snapshot_dir.to_string_lossy()),
    ];
    if let Some(prior) = prior_command
        && !prior.trim().is_empty()
    {
        parts.push("--chain".to_owned());
        parts.push(quote_arg(prior));
    }
    parts.join(" ")
}

fn quote_arg(arg: &str) -> String {
    let escaped = arg.replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn read_settings_object(path: &Path) -> Result<(Map<String, Value>, Option<String>), RelayError> {
    match fs::read_to_string(path) {
        Ok(raw) => {
            let parsed: Value =
                serde_json::from_str(&raw).map_err(|_| RelayError::InvalidSettingsJson)?;
            let map = parsed
                .as_object()
                .cloned()
                .ok_or(RelayError::InvalidSettingsJson)?;
            Ok((map, Some(raw)))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok((Map::new(), None)),
        Err(err) => Err(err.into()),
    }
}

fn check_precedence(
    claude_home: &Path,
    managed_settings_path: Option<&Path>,
) -> Result<(), RelayError> {
    let local_settings = claude_home.join("settings.local.json");
    if local_settings.is_file() {
        let (local_map, _) = read_settings_object(&local_settings)?;
        if local_map.contains_key("statusLine") {
            return Err(RelayError::PrecedenceConflict(
                "settings.local.json".to_owned(),
            ));
        }
    }
    if let Some(managed) = managed_settings_path
        && managed.is_file()
    {
        let (managed_map, _) = read_settings_object(managed)?;
        if managed_map.contains_key("statusLine") {
            return Err(RelayError::PrecedenceConflict(
                "managed settings".to_owned(),
            ));
        }
    }
    Ok(())
}

fn extract_status_command(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("command").and_then(Value::as_str))
}

/// Install or verify the idempotent Claude status-line relay in `<claude_home>/settings.json`.
/// Preserves unrelated keys and records the exact prior `statusLine` JSON value for reversible
/// uninstall. Detects concurrent edits and higher-precedence conflicts without overwriting them.
pub fn install_relay(
    claude_home: &Path,
    profile_id: &str,
    helper_exe: &Path,
    snapshot_dir: &Path,
    existing_record: Option<&RelayProfileRecord>,
    managed_settings_path: Option<&Path>,
    now_unix: i64,
) -> Result<RelayProfileRecord, RelayError> {
    if !claude_home.is_absolute() || !claude_home.is_dir() || !helper_exe.is_absolute() {
        return Err(RelayError::InvalidHome);
    }
    check_precedence(claude_home, managed_settings_path)?;

    let settings_path = claude_home.join("settings.json");
    let (mut map, initial_raw) = read_settings_object(&settings_path)?;

    let current_status = map.get("statusLine").cloned();
    if let Some(record) = existing_record
        && record.consent == RelayConsent::Enabled
        && let Some(expected_cmd) = &record.managed_command
    {
        let current_cmd = current_status.as_ref().and_then(extract_status_command);
        if current_cmd == Some(expected_cmd.as_str()) {
            // Already installed and owned by Agent Lens (idempotent).
            return Ok(record.clone());
        }
        return Err(RelayError::ConcurrentEdit);
    }

    let prior_command = current_status
        .as_ref()
        .and_then(extract_status_command)
        .map(str::to_owned);
    let prior_json = current_status
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|err| RelayError::Io(err.to_string()))?;

    let managed_command = build_relay_command(
        helper_exe,
        profile_id,
        snapshot_dir,
        prior_command.as_deref(),
    );

    // Re-read immediately before atomic replacement to detect concurrent edits.
    let (_, check_raw) = read_settings_object(&settings_path)?;
    if check_raw != initial_raw {
        return Err(RelayError::ConcurrentEdit);
    }

    map.insert(
        "statusLine".to_owned(),
        serde_json::json!({
            "type": "command",
            "command": managed_command,
        }),
    );

    let serialized = serde_json::to_string_pretty(&Value::Object(map))
        .map_err(|err| RelayError::Io(err.to_string()))?;
    atomic_write(&settings_path, format!("{serialized}\n").as_bytes())?;

    Ok(RelayProfileRecord {
        profile_id: profile_id.to_owned(),
        consent: RelayConsent::Enabled,
        prior_status_line_json: prior_json,
        managed_command: Some(managed_command),
        updated_at: now_unix,
    })
}

/// Reversibly uninstall the Agent Lens status-line relay from `<claude_home>/settings.json`.
/// Restores the prior `statusLine` (or removes the key if absent) ONLY if Agent Lens still
/// owns the setting. Subsequent user edits are preserved intact.
pub fn uninstall_relay(
    claude_home: &Path,
    snapshot_dir: &Path,
    record: &RelayProfileRecord,
    now_unix: i64,
) -> Result<RelayProfileRecord, RelayError> {
    if !claude_home.is_absolute() || !claude_home.is_dir() {
        return Err(RelayError::InvalidHome);
    }
    let Some(expected_cmd) = record.managed_command.as_deref() else {
        return Err(RelayError::NotInstalled);
    };

    let settings_path = claude_home.join("settings.json");
    let (mut map, _) = read_settings_object(&settings_path)?;
    let current_cmd = map.get("statusLine").and_then(extract_status_command);
    if current_cmd != Some(expected_cmd) {
        return Err(RelayError::ConcurrentEdit);
    }

    match &record.prior_status_line_json {
        Some(prior_json) => {
            let prior_value: Value =
                serde_json::from_str(prior_json).map_err(|err| RelayError::Io(err.to_string()))?;
            map.insert("statusLine".to_owned(), prior_value);
        }
        None => {
            map.remove("statusLine");
        }
    }

    let serialized = serde_json::to_string_pretty(&Value::Object(map))
        .map_err(|err| RelayError::Io(err.to_string()))?;
    atomic_write(&settings_path, format!("{serialized}\n").as_bytes())?;

    cleanup_profile_snapshots(snapshot_dir, &record.profile_id)?;

    Ok(RelayProfileRecord {
        profile_id: record.profile_id.clone(),
        consent: RelayConsent::Unset,
        prior_status_line_json: None,
        managed_command: None,
        updated_at: now_unix,
    })
}

pub fn decline_relay(profile_id: &str, now_unix: i64) -> RelayProfileRecord {
    RelayProfileRecord {
        profile_id: profile_id.to_owned(),
        consent: RelayConsent::Declined,
        prior_status_line_json: None,
        managed_command: None,
        updated_at: now_unix,
    }
}

fn cleanup_profile_snapshots(snapshot_dir: &Path, profile_id: &str) -> io::Result<()> {
    if !snapshot_dir.is_dir() {
        return Ok(());
    }
    let prefix = format!("relay-{}-", sanitize_token(profile_id));
    for entry in fs::read_dir(snapshot_dir)? {
        let entry = entry?;
        if let Some(name) = entry.file_name().to_str()
            && name.starts_with(&prefix)
            && name.ends_with(".json")
        {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// Extract ONLY allowlisted fields from Claude status-line stdin JSON.
pub fn parse_relay_stdin(
    raw: &[u8],
    profile_id: &str,
    account_generation: &str,
    captured_at: i64,
) -> Option<RelaySnapshot> {
    if raw.len() > MAX_RELAY_STDIN_BYTES {
        return None;
    }
    let value: Value = serde_json::from_slice(raw).ok()?;
    if !value.is_object() {
        return None;
    }
    let session_id = value
        .get("session_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(str::to_owned);

    let ctx = &value["context_window"];
    let context_used_percentage = ctx
        .get("used_percentage")
        .and_then(Value::as_f64)
        .filter(|p| p.is_finite() && (0.0..=100.0).contains(p));
    let context_window_size = ctx
        .get("context_window_size")
        .and_then(Value::as_u64)
        .filter(|size| *size > 0);

    let limits = &value["rate_limits"];
    let (five_hour_used_percent, five_hour_resets_at) = parse_relay_window(&limits["five_hour"]);
    let (seven_day_used_percent, seven_day_resets_at) = parse_relay_window(&limits["seven_day"]);

    Some(RelaySnapshot {
        profile_id: profile_id.to_owned(),
        account_generation: account_generation.to_owned(),
        session_id,
        captured_at,
        context_used_percentage,
        context_window_size,
        five_hour_used_percent,
        five_hour_resets_at,
        seven_day_used_percent,
        seven_day_resets_at,
    })
}

fn parse_relay_window(window: &Value) -> (Option<f64>, Option<i64>) {
    if !window.is_object() {
        return (None, None);
    }
    let pct = window
        .get("used_percentage")
        .and_then(Value::as_f64)
        .or_else(|| {
            window
                .get("utilization")
                .and_then(Value::as_f64)
                .map(|u| if u <= 1.0 { u * 100.0 } else { u })
        })
        .filter(|p| p.is_finite() && (0.0..=100.0).contains(p));
    let resets_at = window
        .get("resets_at")
        .and_then(Value::as_i64)
        .filter(|ts| *ts > 0);
    (pct, resets_at)
}

/// Process a status-line relay invocation: persist allowlisted snapshot atomically,
/// then chain original stdin to `prior_command` (if any) and return the status-line stdout.
pub fn process_relay_stdin(
    stdin_bytes: &[u8],
    profile_id: &str,
    account_generation: &str,
    snapshot_dir: &Path,
    prior_command: Option<&str>,
    captured_at: i64,
) -> io::Result<Vec<u8>> {
    if let Some(snapshot) =
        parse_relay_stdin(stdin_bytes, profile_id, account_generation, captured_at)
    {
        fs::create_dir_all(snapshot_dir)?;
        let path = snapshot_dir.join(snapshot_file_name(
            profile_id,
            snapshot.session_id.as_deref(),
        ));
        let json = serde_json::to_vec(&snapshot).map_err(io::Error::other)?;
        atomic_write(&path, &json)?;
    }

    if let Some(command) = prior_command.filter(|cmd| !cmd.trim().is_empty()) {
        run_chained_command(command, stdin_bytes)
    } else {
        Ok(b"Agent Lens\n".to_vec())
    }
}

fn run_chained_command(command: &str, stdin_bytes: &[u8]) -> io::Result<Vec<u8>> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", command]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(stdin_bytes)?;
    }
    let output = child.wait_with_output()?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(io::Error::other(format!(
            "chained statusLine exited with {:?}",
            output.status.code()
        )))
    }
}

/// Read all valid allowlisted relay snapshots for a profile from `snapshot_dir`,
/// filtering strictly to the requested `profile_id` and `account_generation`.
pub fn read_profile_snapshots(
    snapshot_dir: &Path,
    profile_id: &str,
    expected_generation: Option<&str>,
) -> Vec<RelaySnapshot> {
    let Ok(entries) = fs::read_dir(snapshot_dir) else {
        return Vec::new();
    };
    let prefix = format!("relay-{}-", sanitize_token(profile_id));
    let mut seen_sessions = BTreeSet::new();
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with(&prefix) || !name.ends_with(".json") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SNAPSHOT_BYTES {
            continue;
        }
        let Ok(file) = fs::File::open(&path) else {
            continue;
        };
        let mut buf = Vec::new();
        if file
            .take(MAX_SNAPSHOT_BYTES + 1)
            .read_to_end(&mut buf)
            .is_err()
            || buf.len() as u64 > MAX_SNAPSHOT_BYTES
        {
            continue;
        }
        let Ok(snapshot) = serde_json::from_slice::<RelaySnapshot>(&buf) else {
            continue;
        };
        if snapshot.profile_id != profile_id {
            continue;
        }
        if let Some(expected) = expected_generation
            && snapshot.account_generation != expected
        {
            continue;
        }
        if seen_sessions.insert((snapshot.session_id.clone(), snapshot.captured_at)) {
            result.push(snapshot);
        }
    }
    result.sort_by_key(|s| std::cmp::Reverse(s.captured_at));
    result
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent directory"))?;
    fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("atomic");
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.tmp.{}.{seq}", std::process::id()));
    let result = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn now_unix_seconds() -> i64 {
    super::refresh::now_unix_seconds()
}

pub fn default_snapshot_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("claude-relay-snapshots")
}
