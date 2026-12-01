//! Local profile settings, home canonicalization/overlap checks, read-only Accounts
//! state projection, and user-initiated official status terminal handoff.
//!
//! Automatic live probing of `claude auth status --json` and `codex login status`
//! remains gated in R1E (`PROBE_ENABLED = false`); verified-probe enablement belongs to R2J.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use agent_lens_platform::{
    LaunchSpec, ProcessIdentity, canonical_local_directory, open_scoped_terminal, validate_launch,
};
use agent_lens_storage::{
    AccountState, ActiveProfileRecord, ApprovedRoot, Profile, ProfileMetadata, RetainedState,
    ShellRetainedState,
};
#[cfg(feature = "dev-fixtures")]
use serde_json::Value;

use crate::observation::{Provider, Root, RootKind};
use crate::usage::refresh::resolve_claude_executable;

/// R1E keeps automatic live account probing gated off; R2J enables verified probes.
pub const VERIFIED_PROBE_ENABLED: bool = false;
pub const R1E_PROBE_GATED_REASON: &str =
    "Automatic account checks are unavailable. View status in the provider’s terminal.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedProfile {
    pub id: String,
    pub label: String,
    pub provider: Provider,
    pub root_id: String,
    pub home_path: PathBuf,
    pub canonical_path: PathBuf,
    pub is_default_home: bool,
    pub active: bool,
    pub account_state: AccountState,
    /// Verified in-memory mode (e.g. subscription / Console / API); never written to logs or exports.
    pub auth_mode: Option<String>,
    pub last_checked_at: Option<i64>,
    pub unknown_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileError {
    EmptyId,
    EmptyLabel,
    InvalidPath(String),
    ReparseAlias(String),
    DuplicateHome(String),
    OverlappingHome(String),
    DuplicateId(String),
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyId => f.write_str(
                "Profile ID must be between 1 and 128 bytes without control characters.",
            ),
            Self::EmptyLabel => f.write_str(
                "Profile label must be between 1 and 256 bytes without control characters.",
            ),
            Self::InvalidPath(msg) => write!(f, "Invalid profile home path: {msg}"),
            Self::ReparseAlias(msg) => write!(
                f,
                "Profile home cannot be a symlink or reparse alias: {msg}"
            ),
            Self::DuplicateHome(msg) => {
                write!(f, "Profile home duplicates an existing profile: {msg}")
            }
            Self::OverlappingHome(msg) => {
                write!(f, "Profile home overlaps an existing profile: {msg}")
            }
            Self::DuplicateId(id) => write!(f, "Profile ID `{id}` already exists."),
        }
    }
}

impl std::error::Error for ProfileError {}

#[cfg(feature = "dev-fixtures")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountCheckResult {
    pub state: AccountState,
    pub auth_mode: Option<String>,
    pub checked_at: i64,
    pub unknown_reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ProfileRegistry {
    pub profiles: BTreeMap<String, SavedProfile>,
    pub active_profiles: BTreeMap<Provider, String>,
    pub probe_enabled: bool,
}

impl ProfileRegistry {
    pub fn from_storage(retained: &RetainedState, shell: &ShellRetainedState) -> Self {
        let mut reg = Self {
            profiles: BTreeMap::new(),
            active_profiles: BTreeMap::new(),
            probe_enabled: VERIFIED_PROBE_ENABLED,
        };
        let roots: BTreeMap<&str, &ApprovedRoot> =
            retained.roots.iter().map(|r| (r.id.as_str(), r)).collect();
        let meta_map: BTreeMap<&str, &ProfileMetadata> = shell
            .profile_metadata
            .iter()
            .map(|m| (m.profile_id.as_str(), m))
            .collect();
        for p in &retained.profiles {
            let Some(provider) = parse_provider(&p.provider_id) else {
                continue;
            };
            let Some(root) = roots.get(p.root_id.as_str()) else {
                continue;
            };
            let meta = meta_map.get(p.id.as_str()).copied();
            let home_path = PathBuf::from(&root.path);
            let account_state = meta.map_or(AccountState::Unknown, |m| m.account_state);
            let unknown_reason = (account_state == AccountState::Unknown).then(|| {
                meta.and_then(|m| m.unknown_reason.clone())
                    .unwrap_or_else(|| R1E_PROBE_GATED_REASON.to_owned())
            });
            reg.profiles.insert(
                p.id.clone(),
                SavedProfile {
                    id: p.id.clone(),
                    label: meta.map_or_else(|| p.id.clone(), |m| m.label.clone()),
                    provider,
                    root_id: p.root_id.clone(),
                    is_default_home: meta.map_or_else(
                        || default_home_matches(provider, &home_path),
                        |m| m.is_default_home,
                    ),
                    canonical_path: home_path.clone(),
                    home_path,
                    active: false,
                    account_state,
                    auth_mode: None,
                    last_checked_at: meta.and_then(|m| m.last_checked_at),
                    unknown_reason,
                },
            );
        }
        for active in &shell.active_profiles {
            if let Some(provider) = parse_provider(&active.provider_id) {
                reg.set_active(provider, &active.profile_id);
            }
        }
        // Older retained stores have no active selection. Use the first stable profile ID.
        for provider in [Provider::Claude, Provider::Codex] {
            if !reg.active_profiles.contains_key(&provider)
                && let Some(id) = reg
                    .profiles
                    .values()
                    .find(|profile| profile.provider == provider)
                    .map(|profile| profile.id.clone())
            {
                reg.set_active(provider, &id);
            }
        }
        reg
    }

    pub fn validate_and_register(
        &mut self,
        id: &str,
        label: &str,
        provider: Provider,
        root_id: &str,
        home_path: &Path,
        is_default_home: bool,
    ) -> Result<(ApprovedRoot, Profile, ProfileMetadata), ProfileError> {
        let id = id.trim();
        let label = label.trim();
        if !validate_profile_id(id) || !validate_profile_id(root_id) {
            return Err(ProfileError::EmptyId);
        }
        if !valid_local_text(label) {
            return Err(ProfileError::EmptyLabel);
        }
        if self.profiles.contains_key(id) {
            return Err(ProfileError::DuplicateId(id.to_owned()));
        }
        if !home_path.is_absolute() {
            return Err(ProfileError::InvalidPath(
                "Home path must be absolute.".to_owned(),
            ));
        }
        let canonical = validate_non_reparse_directory(home_path)?;
        let is_actual_default = default_home_matches(provider, &canonical);
        if is_default_home && !is_actual_default {
            return Err(ProfileError::InvalidPath(
                "The saved home does not match the provider’s default directory.".to_owned(),
            ));
        }
        let is_default_home = is_actual_default;
        let candidate_key = path_compare_key(&canonical);
        for existing in self.profiles.values() {
            let existing_key = path_compare_key(&existing.canonical_path);
            if candidate_key == existing_key {
                return Err(ProfileError::DuplicateHome(
                    existing.home_path.display().to_string(),
                ));
            }
            if candidate_key.starts_with(&existing_key) || existing_key.starts_with(&candidate_key)
            {
                return Err(ProfileError::OverlappingHome(
                    existing.home_path.display().to_string(),
                ));
            }
        }

        let canonical_path = canonical.to_str().ok_or_else(|| {
            ProfileError::InvalidPath("Home path must be valid Unicode.".to_owned())
        })?;
        let approved_root = ApprovedRoot {
            id: root_id.to_owned(),
            path: canonical_path.to_owned(),
        };
        let active = !self.active_profiles.contains_key(&provider);
        if active {
            self.active_profiles.insert(provider, id.to_owned());
        }
        let saved = SavedProfile {
            id: id.to_owned(),
            label: label.to_owned(),
            provider,
            root_id: root_id.to_owned(),
            home_path: canonical.clone(),
            canonical_path: canonical.clone(),
            is_default_home,
            active,
            account_state: AccountState::Unknown,
            auth_mode: None,
            last_checked_at: None,
            unknown_reason: Some(R1E_PROBE_GATED_REASON.to_owned()),
        };
        let profile = Profile {
            id: id.to_owned(),
            provider_id: provider_id_str(provider).to_owned(),
            root_id: root_id.to_owned(),
        };
        let metadata = ProfileMetadata {
            profile_id: id.to_owned(),
            label: label.to_owned(),
            is_default_home,
            last_checked_at: None,
            account_state: AccountState::Unknown,
            unknown_reason: saved.unknown_reason.clone(),
        };
        self.profiles.insert(id.to_owned(), saved);
        Ok((approved_root, profile, metadata))
    }

    pub fn set_active(
        &mut self,
        provider: Provider,
        profile_id: &str,
    ) -> Option<ActiveProfileRecord> {
        let profile = self.profiles.get(profile_id)?;
        if profile.provider != provider {
            return None;
        }
        self.active_profiles.insert(provider, profile_id.to_owned());
        for p in self.profiles.values_mut() {
            if p.provider == provider {
                p.active = p.id == profile_id;
            }
        }
        Some(ActiveProfileRecord {
            provider_id: provider_id_str(provider).to_owned(),
            profile_id: profile_id.to_owned(),
        })
    }

    pub fn remove_profile(
        &mut self,
        profile_id: &str,
    ) -> Option<(SavedProfile, Option<ActiveProfileRecord>)> {
        let removed = self.profiles.remove(profile_id)?;
        let next_active = if self
            .active_profiles
            .get(&removed.provider)
            .is_some_and(|id| id == profile_id)
        {
            self.active_profiles.remove(&removed.provider);
            self.profiles
                .values()
                .find(|profile| profile.provider == removed.provider)
                .map(|profile| profile.id.clone())
                .and_then(|next_id| self.set_active(removed.provider, &next_id))
        } else {
            None
        };
        Some((removed, next_active))
    }

    #[cfg(feature = "dev-fixtures")]
    pub fn apply_simulated_check(
        &mut self,
        profile_id: &str,
        result: AccountCheckResult,
    ) -> Option<ProfileMetadata> {
        let profile = self.profiles.get_mut(profile_id)?;
        profile.account_state = result.state;
        profile.auth_mode = result.auth_mode;
        profile.last_checked_at = Some(result.checked_at);
        profile.unknown_reason = result.unknown_reason;
        Some(ProfileMetadata {
            profile_id: profile.id.clone(),
            label: profile.label.clone(),
            is_default_home: profile.is_default_home,
            last_checked_at: profile.last_checked_at,
            account_state: profile.account_state,
            unknown_reason: profile.unknown_reason.clone(),
        })
    }

    pub fn profile_label(&self, scope: &RootKind) -> String {
        match scope {
            RootKind::Default => "Default profile".to_owned(),
            RootKind::Observation(_) => "Unassigned".to_owned(),
            RootKind::Profile(id) => self
                .profiles
                .get(id)
                .map_or_else(|| id.clone(), |p| p.label.clone()),
        }
    }

    pub fn active_profile_for(&self, provider: Provider) -> Option<&SavedProfile> {
        let id = self.active_profiles.get(&provider)?;
        self.profiles.get(id)
    }

    pub fn list_by_provider(&self, provider: Provider) -> Vec<&SavedProfile> {
        self.profiles
            .values()
            .filter(|p| p.provider == provider)
            .collect()
    }
}

pub fn provider_id_str(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "claude",
        Provider::Codex => "codex",
    }
}

pub fn parse_provider(raw: &str) -> Option<Provider> {
    match raw {
        "claude" | "claude-code" => Some(Provider::Claude),
        "codex" => Some(Provider::Codex),
        _ => None,
    }
}

pub fn account_state_label(state: AccountState) -> &'static str {
    match state {
        AccountState::SignedIn => "Signed in",
        AccountState::SignedOut => "Signed out",
        AccountState::ExternalConfiguration => "External configuration",
        AccountState::Unknown => "Unknown",
    }
}

/// Detect whether ambient environment variables conflict with the selected profile's home
/// or force external API/cloud-provider auth.
pub fn detect_ambient_override(
    profile: &SavedProfile,
    ambient_env: &[(String, String)],
) -> Option<String> {
    let find = |name: &str| -> Option<&str> {
        ambient_env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    };
    if let Some(reason) = conflicting_home_override(
        profile,
        find(config_variable(profile.provider)).map(Path::new),
    ) {
        return Some(reason.to_owned());
    }
    match profile.provider {
        Provider::Claude => {
            if find("ANTHROPIC_API_KEY").is_some()
                || find("CLAUDE_CODE_USE_BEDROCK").is_some()
                || find("CLAUDE_CODE_USE_VERTEX").is_some()
                || find("CLAUDE_CODE_USE_FOUNDRY").is_some()
            {
                return Some(
                    "External API or cloud-provider environment variable is active.".to_owned(),
                );
            }
        }
        Provider::Codex => {
            if find("OPENAI_API_KEY").is_some() {
                return Some("External OPENAI_API_KEY environment variable is active.".to_owned());
            }
        }
    }
    None
}

fn config_variable(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "CLAUDE_CONFIG_DIR",
        Provider::Codex => "CODEX_HOME",
    }
}

fn conflicting_home_override(
    profile: &SavedProfile,
    directory: Option<&Path>,
) -> Option<&'static str> {
    let directory = directory.filter(|path| !path.as_os_str().is_empty())?;
    if profile.provider == Provider::Claude && profile.is_default_home {
        return Some("Unset CLAUDE_CONFIG_DIR to use the selected default Claude home.");
    }
    (path_compare_key(directory) != path_compare_key(&profile.canonical_path))
        .then_some("The provider home override points to a different saved home.")
}

/// Interpret the sanitized Claude status fixture. Live format verification belongs to R2J.
#[cfg(feature = "dev-fixtures")]
pub fn decode_claude_auth_status(
    exit_code: i32,
    stdout: &[u8],
    checked_at: i64,
) -> AccountCheckResult {
    let Ok(text) = std::str::from_utf8(stdout) else {
        return AccountCheckResult {
            state: AccountState::Unknown,
            auth_mode: None,
            checked_at,
            unknown_reason: Some("Official CLI status output was not valid UTF-8.".to_owned()),
        };
    };
    let Ok(val) = serde_json::from_str::<Value>(text.trim()) else {
        return AccountCheckResult {
            state: AccountState::Unknown,
            auth_mode: None,
            checked_at,
            unknown_reason: Some(format!(
                "Unrecognized Claude status format (exit {exit_code})."
            )),
        };
    };
    let Some(logged_in) = val.get("loggedIn").and_then(Value::as_bool) else {
        return AccountCheckResult {
            state: AccountState::Unknown,
            auth_mode: None,
            checked_at,
            unknown_reason: Some("Claude status JSON lacked a verified loggedIn field.".to_owned()),
        };
    };
    if !logged_in {
        return AccountCheckResult {
            state: AccountState::SignedOut,
            auth_mode: None,
            checked_at,
            unknown_reason: None,
        };
    }
    let auth_method = val
        .get("authMethod")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let sub_type = val
        .get("subscriptionType")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let api_provider = val
        .get("apiProvider")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if matches!(api_provider, Some("bedrock" | "vertex" | "foundry"))
        || matches!(auth_method, Some("api-key" | "external"))
    {
        let mode = api_provider
            .or(auth_method)
            .unwrap_or("External")
            .to_owned();
        return AccountCheckResult {
            state: AccountState::ExternalConfiguration,
            auth_mode: Some(mode),
            checked_at,
            unknown_reason: None,
        };
    }

    let mode = match (sub_type, auth_method) {
        (Some(sub), _) => Some(sub.to_owned()),
        (None, Some(method)) => Some(method.to_owned()),
        (None, None) => None,
    };
    AccountCheckResult {
        state: AccountState::SignedIn,
        auth_mode: mode,
        checked_at,
        unknown_reason: None,
    }
}

/// Interpret the sanitized Codex status fixture. Live format verification belongs to R2J.
#[cfg(feature = "dev-fixtures")]
pub fn decode_codex_login_status(
    exit_code: i32,
    stdout: &[u8],
    stderr: &[u8],
    checked_at: i64,
) -> AccountCheckResult {
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    let lower = combined.to_ascii_lowercase();
    if lower.contains("not logged in") || lower.contains("logged out") {
        return AccountCheckResult {
            state: AccountState::SignedOut,
            auth_mode: None,
            checked_at,
            unknown_reason: None,
        };
    }
    if lower.contains("logged in using an api key") || lower.contains("openai_api_key") {
        return AccountCheckResult {
            state: AccountState::ExternalConfiguration,
            auth_mode: Some("API key".to_owned()),
            checked_at,
            unknown_reason: None,
        };
    }
    if lower.contains("logged in") && exit_code == 0 {
        let mode = if lower.contains("chatgpt") {
            Some("ChatGPT subscription".to_owned())
        } else {
            None
        };
        return AccountCheckResult {
            state: AccountState::SignedIn,
            auth_mode: mode,
            checked_at,
            unknown_reason: None,
        };
    }
    AccountCheckResult {
        state: AccountState::Unknown,
        auth_mode: None,
        checked_at,
        unknown_reason: Some(format!(
            "Unrecognized Codex login status output (exit {exit_code})."
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalStatusError {
    ExecutableNotFound(Provider),
    InvalidNeutralCwd,
    InvalidProfileHome,
    HomeOverride(&'static str),
    LaunchFailed(String),
}

impl std::fmt::Display for TerminalStatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ExecutableNotFound(p) => write!(
                f,
                "Verified native {} executable was not found.",
                provider_id_str(*p)
            ),
            Self::InvalidNeutralCwd => f.write_str("A neutral working directory is unavailable."),
            Self::InvalidProfileHome => {
                f.write_str("The selected profile home is missing, changed, or unavailable.")
            }
            Self::HomeOverride(reason) => f.write_str(reason),
            Self::LaunchFailed(msg) => write!(f, "Failed to open scoped terminal: {msg}"),
        }
    }
}

impl std::error::Error for TerminalStatusError {}

pub fn resolve_codex_executable(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return is_native_exe(path).then(|| path.to_path_buf());
    }
    let mut candidates = Vec::new();
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local_app_data).join("Programs/codex/codex.exe"));
    }
    if let Some(home) = std::env::home_dir() {
        candidates.push(home.join(".local/bin/codex.exe"));
        candidates.push(home.join(".local/bin/codex"));
    }
    if let Some(app_data) = std::env::var_os("APPDATA") {
        candidates.push(PathBuf::from(app_data).join("npm/codex.exe"));
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("codex.exe"));
            #[cfg(not(windows))]
            candidates.push(dir.join("codex"));
        }
    }
    candidates.into_iter().find(|p| is_native_exe(p))
}

fn is_native_exe(path: &Path) -> bool {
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

pub fn build_official_status_launch(
    profile: &SavedProfile,
    explicit_executable: Option<&Path>,
    neutral_cwd: &Path,
) -> Result<LaunchSpec, TerminalStatusError> {
    let canonical = validate_non_reparse_directory(&profile.home_path)
        .map_err(|_| TerminalStatusError::InvalidProfileHome)?;
    if path_compare_key(&canonical) != path_compare_key(&profile.canonical_path)
        || (profile.is_default_home && !default_home_matches(profile.provider, &canonical))
    {
        return Err(TerminalStatusError::InvalidProfileHome);
    }
    let ambient = std::env::var_os(config_variable(profile.provider));
    if let Some(reason) = conflicting_home_override(profile, ambient.as_deref().map(Path::new)) {
        return Err(TerminalStatusError::HomeOverride(reason));
    }
    let executable = match profile.provider {
        _ if explicit_executable.is_some() => explicit_executable
            .filter(|path| is_native_exe(path))
            .map(Path::to_path_buf),
        Provider::Claude => resolve_claude_executable(None),
        Provider::Codex => resolve_codex_executable(None),
    }
    .ok_or(TerminalStatusError::ExecutableNotFound(profile.provider))?;
    if !neutral_cwd.is_absolute() || !neutral_cwd.is_dir() {
        return Err(TerminalStatusError::InvalidNeutralCwd);
    }
    let args = match profile.provider {
        Provider::Claude => &["auth", "status", "--json"][..],
        Provider::Codex => &["login", "status"][..],
    };
    let environment = scoped_child_environment(profile);
    let spec = LaunchSpec {
        executable,
        cwd: neutral_cwd.to_path_buf(),
        args: args.iter().copied().map(OsString::from).collect(),
        environment,
    };
    validate_launch(&spec).map_err(|e| TerminalStatusError::LaunchFailed(e.to_string()))?;
    Ok(spec)
}

pub fn open_official_status_terminal(
    profile: &SavedProfile,
    explicit_executable: Option<&Path>,
    neutral_cwd: &Path,
) -> Result<ProcessIdentity, TerminalStatusError> {
    let spec = build_official_status_launch(profile, explicit_executable, neutral_cwd)?;
    open_scoped_terminal(&spec).map_err(|e| TerminalStatusError::LaunchFailed(e.to_string()))
}

pub fn scoped_child_environment(profile: &SavedProfile) -> Vec<(OsString, OsString)> {
    const KEEP_VARS: [&str; 12] = [
        "SYSTEMROOT",
        "COMSPEC",
        "WINDIR",
        "PATH",
        "PATHEXT",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
    ];
    let mut env = Vec::new();
    for var in KEEP_VARS {
        if let Some(val) = std::env::var_os(var) {
            env.push((OsString::from(var), val));
        }
    }
    // Claude's default has distinct provider behavior when its override is set.
    if profile.provider != Provider::Claude || !profile.is_default_home {
        env.push((
            OsString::from(config_variable(profile.provider)),
            profile.canonical_path.as_os_str().to_owned(),
        ));
    }
    env
}

fn validate_non_reparse_directory(path: &Path) -> Result<PathBuf, ProfileError> {
    if !path.is_absolute() {
        return Err(ProfileError::InvalidPath(
            "Home path must be absolute.".to_owned(),
        ));
    }
    let canonical =
        canonical_local_directory(path).map_err(|e| ProfileError::InvalidPath(e.to_string()))?;
    let meta = fs::symlink_metadata(path).map_err(|e| ProfileError::InvalidPath(e.to_string()))?;
    if meta.file_type().is_symlink() || is_windows_reparse(&meta) {
        return Err(ProfileError::ReparseAlias(path.display().to_string()));
    }
    if !meta.is_dir() {
        return Err(ProfileError::InvalidPath(
            "Home path must be an existing directory.".to_owned(),
        ));
    }
    // Verify no intermediate component redirected via symlink/junction.
    if path_compare_key(&canonical) != path_compare_key(path) {
        return Err(ProfileError::ReparseAlias(format!(
            "{} resolves to {}",
            path.display(),
            canonical.display()
        )));
    }
    Ok(canonical)
}

#[cfg(windows)]
fn is_windows_reparse(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_windows_reparse(_meta: &fs::Metadata) -> bool {
    false
}

pub fn default_home_matches(provider: Provider, path: &Path) -> bool {
    let name = match provider {
        Provider::Claude => ".claude",
        Provider::Codex => ".codex",
    };
    std::env::home_dir().is_some_and(|home| {
        home.is_absolute() && path_compare_key(path) == path_compare_key(&home.join(name))
    })
}

fn path_compare_key(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let cleaned = stripped.trim_end_matches(['\\', '/']);
    #[cfg(windows)]
    {
        PathBuf::from(cleaned.replace('/', "\\").to_lowercase())
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(cleaned)
    }
}

pub fn format_last_checked(last_checked_at: Option<i64>, now_unix: i64) -> String {
    let Some(ts) = last_checked_at else {
        return "Never checked".to_owned();
    };
    let age = now_unix.saturating_sub(ts).max(0);
    if age < 60 {
        format!("{age}s ago")
    } else if age < 3600 {
        format!("{}m ago", age / 60)
    } else if age < 86_400 {
        format!("{}h ago", age / 3600)
    } else {
        format!("{}d ago", age / 86_400)
    }
}

pub fn validate_profile_id(id: &str) -> bool {
    id.len() <= 128 && valid_local_text(id)
}

fn valid_local_text(text: &str) -> bool {
    !text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedHome {
    pub provider: Provider,
    pub path: PathBuf,
    pub is_default_home: bool,
    pub session_estimate: usize,
}

/// Detect existing default homes with the R1A resolver. An isolated launch
/// only inspects resolver candidates below the supplied disposable base.
pub fn detected_default_homes_within(base: Option<&Path>) -> Vec<DetectedHome> {
    let base = base.map(path_compare_key);
    let candidates: Vec<Root> = [Provider::Claude, Provider::Codex]
        .into_iter()
        .filter_map(Root::environment_default)
        .filter(|root| {
            base.as_ref().is_none_or(|base| {
                path_compare_key(root.path())
                    .strip_prefix(base)
                    .is_ok_and(|relative| {
                        !relative.as_os_str().is_empty()
                            && relative
                                .components()
                                .all(|part| matches!(part, std::path::Component::Normal(_)))
                    })
            })
        })
        .collect();
    detect_homes_from_roots(&candidates)
}

pub fn detect_homes_from_roots(roots: &[Root]) -> Vec<DetectedHome> {
    let mut found = Vec::new();
    for root in roots {
        let Ok(canonical) = validate_non_reparse_directory(root.path()) else {
            continue;
        };
        let provider = root.provider();
        let is_default_home = default_home_matches(provider, &canonical);
        let session_estimate = root.estimate_sessions();
        found.push(DetectedHome {
            provider,
            path: canonical,
            is_default_home,
            session_estimate,
        });
    }
    found
}

#[cfg(test)]
mod r1f_tests {
    use super::*;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> Self {
            let pid = std::process::id();
            let raw = std::env::temp_dir().join(format!("agent-lens-r1f-{name}-{pid}"));
            let _ = fs::remove_dir_all(&raw);
            fs::create_dir_all(&raw).unwrap();
            let path = canonical_local_directory(&raw).unwrap_or(raw);
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn detect_homes_counts_sessions_without_reading_contents() {
        let temp = TestDir::new("detect-homes");
        let claude = temp.path().join(".claude");
        let codex = temp.path().join(".codex");
        let project = claude.join("projects/demo");
        let rollouts = codex.join("sessions/2026/01/03");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&rollouts).unwrap();
        fs::write(
            project.join("11111111-1111-4111-8111-111111111111.jsonl"),
            b"",
        )
        .unwrap();
        fs::write(
            rollouts.join("rollout-2026-01-03T10-00-00-22222222-2222-4222-8222-222222222222.jsonl"),
            b"",
        )
        .unwrap();

        let roots = vec![
            Root::default_home(Provider::Claude, temp.path(), None),
            Root::default_home(Provider::Codex, temp.path(), None),
        ];
        let detected = detect_homes_from_roots(&roots);
        assert_eq!(detected.len(), 2);
        assert_eq!(detected[0].provider, Provider::Claude);
        assert_eq!(detected[0].session_estimate, 1);
        assert_eq!(detected[1].provider, Provider::Codex);
        assert_eq!(detected[1].session_estimate, 1);
    }

    #[test]
    fn remove_profile_promotes_fallback_active_profile() {
        let temp = TestDir::new("remove-profile");
        let home_a = temp.path().join("claude-a");
        let home_b = temp.path().join("claude-b");
        fs::create_dir_all(&home_a).unwrap();
        fs::create_dir_all(&home_b).unwrap();

        let mut registry = ProfileRegistry::default();
        registry
            .validate_and_register("p-a", "A", Provider::Claude, "r-a", &home_a, false)
            .unwrap();
        registry
            .validate_and_register("p-b", "B", Provider::Claude, "r-b", &home_b, false)
            .unwrap();
        assert_eq!(
            registry
                .active_profile_for(Provider::Claude)
                .map(|p| p.id.as_str()),
            Some("p-a")
        );

        let (removed, next_active) = registry.remove_profile("p-a").expect("removed");
        assert_eq!(removed.id, "p-a");
        assert_eq!(
            next_active.as_ref().map(|a| a.profile_id.as_str()),
            Some("p-b")
        );
        assert_eq!(
            registry
                .active_profile_for(Provider::Claude)
                .map(|p| p.id.as_str()),
            Some("p-b")
        );
        assert!(registry.profiles.get("p-b").is_some_and(|p| p.active));
    }
}
