use serde::Deserialize;
use serde_json::Value;

use super::{
    Decode, Decoded, FileEvidence, Kind, Lifecycle, Record, Role, SessionMetadata, SourceClass,
    StartupEvidence, ToolDetails, Usage, id, path, privacy, string, uuid,
};

const MAX_RECORD_ITEMS: usize = 256;
const STARTUP_PREFIX: usize = 64 * 1024;

pub(super) fn decode(class: SourceClass, value: Value) -> Decode {
    if !value.is_object() {
        return Decode::Malformed;
    }
    let session_id = value["sessionId"].as_str().and_then(uuid);
    if value.get("sessionId").is_some() && session_id.is_none() {
        return Decode::Malformed;
    }
    let mut decoded = Decoded {
        session_id,
        ..Decoded::default()
    };
    let base = Record {
        timestamp: string(&value, "timestamp"),
        id: id(&value, "uuid"),
        parent_id: id(&value, "parentUuid"),
        block_index: value["apiBlockIndex"].as_u64(),
        ..Record::default()
    };
    let records = match class {
        SourceClass::ClaudePresence => {
            if decoded.session_id.is_none() {
                return Decode::Malformed;
            }
            presence(&value, &base)
        }
        SourceClass::ClaudeChildMetadata => {
            decoded.lane_id = id(&value, "agentId");
            if value.get("agentId").is_some() && decoded.lane_id.is_none() {
                return Decode::Malformed;
            }
            child_metadata(&value, &base)
        }
        SourceClass::ClaudeMain | SourceClass::ClaudeChild => {
            if class == SourceClass::ClaudeChild && value.get("agentId").is_some() {
                decoded.lane_id = id(&value, "agentId");
                if decoded.lane_id.is_none() {
                    return Decode::Malformed;
                }
            }
            transcript(&value, base)
        }
        _ => Err(Decode::Malformed),
    };
    match records {
        Ok(records) => {
            decoded.records = records;
            decoded.into_outcome()
        }
        Err(outcome) => outcome,
    }
}

fn record(base: &Record, kind: Kind) -> Record {
    Record {
        kind,
        ..base.clone()
    }
}

fn presence(value: &Value, base: &Record) -> Result<Vec<Record>, Decode> {
    let Some(pid) = value["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
    else {
        return Err(Decode::Malformed);
    };
    if pid == 0 {
        return Err(Decode::Malformed);
    }
    let metadata = SessionMetadata {
        cwd: path(value, "cwd"),
        version: version(value),
        source: id(value, "entrypoint"),
        ..SessionMetadata::default()
    };
    let lifecycle = Lifecycle {
        status: id(value, "status"),
        started_at: value["startedAt"].as_u64(),
        updated_at: value["updatedAt"]
            .as_u64()
            .or(value["statusUpdatedAt"].as_u64()),
        status_updated_at: value["statusUpdatedAt"].as_u64(),
        pid: Some(pid),
        process_start: value["procStart"].as_u64(),
        pid_domain: id(value, "pidDomain"),
        ..Lifecycle::default()
    };
    Ok(vec![
        record(base, Kind::Session(metadata)),
        record(base, Kind::Lifecycle(lifecycle)),
    ])
}

fn child_metadata(value: &Value, base: &Record) -> Result<Vec<Record>, Decode> {
    let metadata = SessionMetadata {
        model: id(value, "model").or_else(|| id(value, "pickedEffortModel")),
        effort: id(value, "effort"),
        agent_type: id(value, "agentType"),
        ..SessionMetadata::default()
    };
    let lifecycle = Lifecycle {
        label: string(value, "description"),
        tool_use_id: id(value, "toolUseId"),
        finished: value["finished"].as_bool(),
        stopped: value["stoppedByUser"].as_bool(),
        depth: value["spawnDepth"].as_u64(),
        ..Lifecycle::default()
    };
    if metadata == SessionMetadata::default() && lifecycle == Lifecycle::default() {
        return Err(Decode::Unknown);
    }
    Ok(vec![
        record(base, Kind::Session(metadata)),
        record(base, Kind::Lifecycle(lifecycle)),
    ])
}

fn transcript(value: &Value, mut base: Record) -> Result<Vec<Record>, Decode> {
    match value["type"].as_str() {
        Some("user") => message(value, base, Role::User),
        Some("assistant") => message(value, base, Role::Assistant),
        Some("attachment") => attachment(value, &base),
        Some("ai-title") => Ok(vec![record(
            &base,
            Kind::Session(SessionMetadata {
                title: string(value, "aiTitle"),
                ..SessionMetadata::default()
            }),
        )]),
        Some("last-prompt") => Ok(vec![record(
            &base,
            Kind::Session(SessionMetadata {
                fallback_title: string(value, "lastPrompt"),
                leaf_id: id(value, "leafUuid"),
                ..SessionMetadata::default()
            }),
        )]),
        Some("system") if value["subtype"] == "compact_boundary" => {
            base.parent_id = id(value, "logicalParentUuid").or(base.parent_id);
            Ok(vec![record(&base, Kind::Compacted)])
        }
        Some("file-history-delta" | "file-history-snapshot") => Ok(checkpoints(value, base)),
        Some(
            "queue-operation" | "tools-used" | "session-owner" | "atis-latch" | "api-request"
            | "api-request-blob" | "api-request-shape" | "mode" | "pr-link" | "system",
        ) => Err(Decode::Drop),
        Some(_) => Err(Decode::Unknown),
        None => Err(Decode::Malformed),
    }
}

fn version(value: &Value) -> Option<String> {
    let version = value["version"].as_str()?;
    (version_number(version) && !privacy::is_secret(version)).then(|| version.to_owned())
}

fn version_number(value: &str) -> bool {
    let (core, suffix) = value
        .split_once(['-', '+'])
        .map_or((value, None), |(core, suffix)| (core, Some(suffix)));
    let mut parts = core.split('.');
    let core_valid = [4, 4, 5].iter().all(|limit| {
        parts.next().is_some_and(|part| {
            !part.is_empty()
                && part.len() <= *limit
                && part.bytes().all(|byte| byte.is_ascii_digit())
        })
    }) && parts.next().is_none();
    core_valid
        && suffix.is_none_or(|suffix| {
            !suffix.is_empty()
                && suffix.len() <= 40
                && suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.-+".contains(&byte))
        })
}

fn message(value: &Value, mut base: Record, role: Role) -> Result<Vec<Record>, Decode> {
    let message = &value["message"];
    let assistant = role == Role::Assistant;
    let expected_role = if assistant { "assistant" } else { "user" };
    if message["role"] != expected_role {
        return Err(Decode::Malformed);
    }
    let content = &message["content"];
    if !content.is_string() && !content.is_array() && !content.is_null() {
        return Err(Decode::Malformed);
    }
    if !assistant && (value["isMeta"] == true || value["isCompactSummary"] == true) {
        return Err(Decode::Drop);
    }
    if assistant {
        base.response_id = id(message, "id").or_else(|| id(value, "requestId"));
    }
    let metadata = SessionMetadata {
        cwd: path(value, "cwd"),
        branch: string(value, "gitBranch"),
        version: version(value),
        model: id(message, "model"),
        effort: id(value, "perTurnEffort").or_else(|| id(value, "effort")),
        ..SessionMetadata::default()
    };
    let restricted = value["cwd"].is_string() && metadata.cwd.is_none();
    let mut records = Vec::new();
    if metadata != SessionMetadata::default() {
        records.push(record(&base, Kind::Session(metadata)));
    }
    if assistant {
        let api_error = value["isApiErrorMessage"] == true;
        let stopped = value["isAbortedMidStream"] == true;
        let reason = id(message, "stop_reason");
        if api_error || stopped || reason.is_some() {
            records.push(record(
                &base,
                Kind::Lifecycle(Lifecycle {
                    status: if api_error {
                        Some("api_error".into())
                    } else if stopped {
                        Some("aborted".into())
                    } else {
                        reason
                    },
                    stopped: stopped.then_some(true),
                    error: api_error.then(|| "API error".into()),
                    ..Lifecycle::default()
                }),
            ));
        }
        if api_error {
            return Ok(records);
        }
    }

    let blocks = content.as_array().map_or(&[][..], Vec::as_slice);
    let result_count = blocks
        .iter()
        .filter(|block| block["type"] == "tool_result")
        .count();
    let show_text = assistant
        || (result_count == 0
            && value.get("sourceToolAssistantUUID").is_none()
            && value.get("sourceToolUseID").is_none());
    if show_text && !assistant {
        base.turn_id = id(value, "promptId");
    }
    if show_text && let Some(text) = string(message, "content") {
        records.push(message_text(&base, role, text));
    }
    for block in blocks.iter().take(MAX_RECORD_ITEMS) {
        match block["type"].as_str() {
            Some("text") if show_text => {
                if let Some(text) = string(block, "text") {
                    records.push(message_text(&base, role, text));
                }
            }
            Some("thinking" | "redacted_thinking") if assistant => {
                records.push(record(
                    &base,
                    Kind::Reasoning {
                        summary: None,
                        duration_ms: value["thinkingDurationMs"].as_u64(),
                    },
                ));
            }
            Some("image" | "document") if show_text => {
                records.push(record(
                    &base,
                    Kind::Attachment {
                        label: string(block, "title").or_else(|| id(block, "type")),
                    },
                ));
            }
            Some("tool_use") if assistant => {
                records.push(tool_call(value, block, &base, restricted))
            }
            Some("tool_result") if !assistant => {
                tool_result(
                    value,
                    block,
                    &base,
                    result_count == 1,
                    restricted,
                    &mut records,
                );
            }
            _ => {}
        }
    }
    if assistant && let Some(usage) = response_usage(&message["usage"], base.response_id.clone()) {
        records.push(record(&base, Kind::Usage(usage)));
    }
    Ok(records)
}

fn message_text(base: &Record, role: Role, text: String) -> Record {
    record(
        base,
        Kind::Message {
            role,
            text,
            phase: None,
        },
    )
}

fn response_usage(value: &Value, response_id: Option<String>) -> Option<Usage> {
    let cache_creation = &value["cache_creation"];
    let usage = Usage {
        input: value["input_tokens"].as_u64(),
        cached_input: value["cache_read_input_tokens"].as_u64(),
        cache_write_input: value["cache_creation_input_tokens"].as_u64(),
        cache_write_5m_input: cache_creation["ephemeral_5m_input_tokens"].as_u64(),
        cache_write_1h_input: cache_creation["ephemeral_1h_input_tokens"].as_u64(),
        output: value["output_tokens"].as_u64(),
        reasoning_output: value["output_tokens_details"]["thinking_tokens"].as_u64(),
        ..Usage::default()
    };
    if usage == Usage::default() {
        return None;
    }
    Some(Usage {
        scope: Some("response".into()),
        response_id,
        ..usage
    })
}

fn tool_call(owner: &Value, block: &Value, base: &Record, restricted: bool) -> Record {
    let name = id(block, "name")
        .filter(|name| !name.starts_with("mcp__"))
        .unwrap_or_else(|| "Tool".into());
    let input = &block["input"];
    let mut details = ToolDetails::default();
    if !restricted && input.is_object() {
        match name.as_str() {
            "Bash" => {
                details.command = input["command"]
                    .as_str()
                    .and_then(|command| privacy::text(command).filter(|clean| clean == command));
                details.label = string(input, "description");
                details.background = legacy_bool(&input["run_in_background"]);
                details.cwd = path(owner, "cwd");
            }
            "Read" | "Edit" | "Write" => {
                details.file = file_call(input, &name);
                details.cwd = path(owner, "cwd");
            }
            "Glob" | "Grep" => {
                details.file = path(input, "path").map(|path| FileEvidence {
                    path,
                    operation: Some("mention".into()),
                    ..FileEvidence::default()
                });
                details.label = string(input, "pattern");
            }
            "Agent" | "Task"
                if name == "Agent"
                    || id(input, "subagent_type").is_some() && input["prompt"].is_string() =>
            {
                details.label = string(input, "description");
                details.background = legacy_bool(&input["run_in_background"]);
                details.status = Some("spawn_requested".into());
            }
            "TaskOutput" | "TaskStop" => details.task_id = task_id(input, "task_id"),
            "SendMessage" => {
                details.label = string(input, "summary");
                details.related_id = id(input, "to").or_else(|| id(input, "recipient"));
            }
            _ => {}
        }
    }
    record(
        base,
        Kind::ToolCall {
            call_id: id(block, "id"),
            name,
            details,
        },
    )
}

fn legacy_bool(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| match value.as_str() {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    })
}

fn file_call(input: &Value, name: &str) -> Option<FileEvidence> {
    Some(FileEvidence {
        path: path(input, "file_path")?,
        operation: Some(name.to_ascii_lowercase()),
        status: Some("pending".into()),
        ..FileEvidence::default()
    })
}

fn tool_result(
    owner: &Value,
    block: &Value,
    base: &Record,
    only_result: bool,
    restricted: bool,
    records: &mut Vec<Record>,
) {
    let call_id = id(block, "tool_use_id");
    let attributed = call_id.is_some()
        && (owner
            .get("sourceToolUseID")
            .map_or(only_result, |_| id(owner, "sourceToolUseID") == call_id));
    let meta = if attributed {
        &owner["toolUseResult"]
    } else {
        &Value::Null
    };
    let child_id = id(meta, "agentId");
    let task_id = task_id(meta, "backgroundTaskId");
    let scheduled =
        task_id.is_some() || (child_id.is_some() && legacy_bool(&meta["isAsync"]) == Some(true));
    let exit_code = meta["exitCode"].as_i64();
    let interrupted = meta["interrupted"] == true;
    let failed = block["is_error"] == true
        || interrupted
        || attributed && id(owner, "toolDenialKind").is_some()
        || exit_code.is_some_and(|code| code != 0);
    let status = if failed {
        "failed"
    } else if scheduled {
        "scheduled"
    } else if block["is_error"] == false || exit_code == Some(0) || !block["content"].is_null() {
        "success"
    } else {
        "unknown"
    };
    let restricted = restricted
        || ["filePath", "backgroundCwdHint"]
            .into_iter()
            .any(|field| meta[field].is_string() && path(meta, field).is_none());
    let text = (!restricted)
        .then(|| result_text(meta, &block["content"]))
        .flatten();
    let file = (!restricted).then(|| result_file(meta, status)).flatten();
    records.push(record(
        base,
        Kind::ToolResult {
            call_id: call_id.clone(),
            text,
            failed: (status != "unknown").then_some(failed),
            details: ToolDetails {
                cwd: (!restricted)
                    .then(|| path(meta, "backgroundCwdHint"))
                    .flatten(),
                status: Some(status.into()),
                background: scheduled.then_some(true),
                child_id: child_id.clone(),
                task_id: task_id.clone(),
                related_id: id(owner, "sourceToolAssistantUUID"),
                exit_code,
                file,
                ..ToolDetails::default()
            },
        },
    ));
    if let Some(child_id) = child_id {
        records.push(record(
            base,
            Kind::Agent {
                id: child_id,
                status: task_status(meta, "status"),
            },
        ));
    }
    if interrupted || (attributed && owner["toolEndsTurn"] == true) {
        records.push(record(
            base,
            Kind::Lifecycle(Lifecycle {
                status: Some(
                    if interrupted {
                        "interrupted"
                    } else {
                        "tool_ends_turn"
                    }
                    .into(),
                ),
                stopped: interrupted.then_some(true),
                task_id,
                tool_use_id: call_id.clone(),
                ..Lifecycle::default()
            }),
        ));
    }
    if attributed
        && !restricted
        && let Some(kind) = startup_kind(result_startup(meta))
    {
        let mut startup_base = base.clone();
        startup_base.parent_id = call_id;
        records.push(record(&startup_base, kind));
    }
}

fn result_text(meta: &Value, content: &Value) -> Option<String> {
    let rendered = match (string(meta, "stdout"), string(meta, "stderr")) {
        (Some(stdout), Some(stderr)) => privacy::text(&format!("{stdout}\n\nStderr\n{stderr}")),
        (stdout, stderr) => stdout.or(stderr).or_else(|| {
            if let Some(text) = content.as_str() {
                return privacy::text(text);
            }
            let blocks = content.as_array()?;
            let parts = blocks
                .iter()
                .take(MAX_RECORD_ITEMS)
                .filter_map(|part| match part["type"].as_str() {
                    Some("text") => part["text"].as_str(),
                    Some("image") => Some("[Image]"),
                    Some("document") => Some("[Document]"),
                    _ => None,
                });
            bounded_text(parts)
        }),
    }?;
    let normalized = rendered.to_ascii_lowercase();
    (!normalized.contains("<persisted-output")
        && !normalized.contains("tool-results/")
        && !normalized.contains("tool-results\\"))
    .then_some(rendered)
}

fn bounded_text<'a>(parts: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut text = String::new();
    for part in parts {
        if !text.is_empty() {
            text.push('\n');
        }
        let mut length = part.len().min(STARTUP_PREFIX.saturating_sub(text.len()));
        while !part.is_char_boundary(length) {
            length -= 1;
        }
        text.push_str(&part[..length]);
        if length < part.len() || text.len() >= STARTUP_PREFIX {
            break;
        }
    }
    privacy::text(&text)
}

fn result_file(meta: &Value, status: &str) -> Option<FileEvidence> {
    let created = meta["type"] == "create";
    Some(FileEvidence {
        path: path(meta, "filePath")?,
        operation: Some(if created { "add" } else { "edit" }.into()),
        patch: patch(&meta["structuredPatch"]),
        before: if created {
            Some(String::new())
        } else {
            file_text(&meta["oldString"])
        },
        after: file_text(if created {
            &meta["content"]
        } else {
            &meta["newString"]
        }),
        status: Some(
            if status == "success" {
                "applied"
            } else {
                status
            }
            .into(),
        ),
        ..FileEvidence::default()
    })
}

fn file_text(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    if text.is_empty() {
        return Some(String::new());
    }
    privacy::text(text).filter(|clean| clean == text)
}

fn patch(value: &Value) -> Option<String> {
    let hunks = value.as_array()?;
    if hunks.is_empty() || hunks.len() > MAX_RECORD_ITEMS {
        return None;
    }
    let mut patch = String::new();
    for hunk in hunks {
        let old_start = hunk["oldStart"].as_u64()?;
        let old_lines = hunk["oldLines"].as_u64()?;
        let new_start = hunk["newStart"].as_u64()?;
        let new_lines = hunk["newLines"].as_u64()?;
        patch.push_str(&format!(
            "@@ -{old_start},{old_lines} +{new_start},{new_lines} @@\n"
        ));
        let mut old_seen = 0;
        let mut new_seen = 0;
        for line in hunk["lines"].as_array()? {
            let line = line.as_str()?;
            if patch.len().saturating_add(line.len()) >= STARTUP_PREFIX
                || line.contains(['\r', '\n'])
            {
                return None;
            }
            match line.as_bytes().first()? {
                b' ' => {
                    old_seen += 1;
                    new_seen += 1;
                }
                b'+' => new_seen += 1,
                b'-' => old_seen += 1,
                b'\\' if line == "\\ No newline at end of file" => {}
                _ => return None,
            }
            patch.push_str(line);
            patch.push('\n');
        }
        if (old_seen, new_seen) != (old_lines, new_lines) {
            return None;
        }
    }
    privacy::text(&patch).filter(|clean| clean == &patch)
}

fn attachment(value: &Value, base: &Record) -> Result<Vec<Record>, Decode> {
    let details = &value["attachment"];
    match details["type"].as_str() {
        Some("task_status") => {
            let Some(task_id) = task_id(details, "taskId") else {
                return Err(Decode::Malformed);
            };
            Ok(vec![record(
                base,
                Kind::Lifecycle(Lifecycle {
                    status: task_status(details, "status"),
                    task_id: Some(task_id),
                    tool_use_id: id(value, "sourceToolUseID"),
                    label: string(details, "description"),
                    ..Lifecycle::default()
                }),
            )])
        }
        Some("file") => {
            let label = path(details, "displayPath").or_else(|| path(details, "filename"));
            Ok(vec![record(base, Kind::Attachment { label })])
        }
        Some(_) => Err(Decode::Drop),
        None => Err(Decode::Malformed),
    }
}

fn task_status(value: &Value, field: &str) -> Option<String> {
    match value[field].as_str()? {
        "stopped" => Some("interrupted".into()),
        status @ ("running" | "completed" | "failed" | "interrupted" | "aborted") => {
            Some(status.into())
        }
        _ => None,
    }
}

fn task_id(value: &Value, field: &str) -> Option<String> {
    id(value, field).filter(|id| {
        id.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
    })
}

fn checkpoints(value: &Value, mut base: Record) -> Vec<Record> {
    if value["type"] == "file-history-delta" {
        base.parent_id = id(value, "snapshotMessageId").or_else(|| id(value, "messageId"));
        return path(value, "trackingPath")
            .map(|path| vec![checkpoint(&base, path)])
            .unwrap_or_default();
    }
    let snapshot = &value["snapshot"];
    base.parent_id = id(snapshot, "messageId").or_else(|| id(value, "messageId"));
    base.timestamp = base.timestamp.or_else(|| string(snapshot, "timestamp"));
    snapshot["trackedFileBackups"]
        .as_object()
        .into_iter()
        .flat_map(|backups| backups.keys())
        .take(MAX_RECORD_ITEMS)
        .filter_map(|path| privacy::path(path).map(|path| checkpoint(&base, path)))
        .collect()
}

fn checkpoint(base: &Record, path: String) -> Record {
    record(
        base,
        Kind::File(FileEvidence {
            path,
            operation: Some("checkpoint".into()),
            ..FileEvidence::default()
        }),
    )
}

struct Startup {
    thread_id: String,
    evidence: StartupEvidence,
    cwd: Option<String>,
}

impl Startup {
    fn into_kind(self) -> Kind {
        Kind::Startup {
            thread_id: self.thread_id,
            evidence: self.evidence,
            cwd: self.cwd,
        }
    }
}

pub(super) fn startup(bytes: &[u8]) -> Decode {
    let bounded = &bytes[..bytes.len().min(STARTUP_PREFIX)];
    let bounded = bounded.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bounded);
    let lines: Vec<_> = bounded
        .split_inclusive(|byte| *byte == b'\n')
        .filter_map(|line| line.strip_suffix(b"\n"))
        .map(|line| std::str::from_utf8(line.strip_suffix(b"\r").unwrap_or(line)).unwrap_or(""))
        .collect();
    let mut found = None;
    match startup_kind(scan_lines(&lines, &mut found).map(|()| found)) {
        Some(kind) => Decoded {
            records: vec![record(&Record::default(), kind)],
            ..Decoded::default()
        }
        .into_outcome(),
        None => Decode::Drop,
    }
}

fn startup_kind(result: Result<Option<Startup>, ()>) -> Option<Kind> {
    match result {
        Ok(found) => found.map(Startup::into_kind),
        Err(()) => Some(Kind::StartupConflict),
    }
}

fn result_startup(meta: &Value) -> Result<Option<Startup>, ()> {
    let mut found = None;
    for stream in ["stdout", "stderr"]
        .into_iter()
        .filter_map(|field| meta[field].as_str())
    {
        let lines: Vec<_> = startup_prefix(stream).lines().collect();
        scan_lines(&lines, &mut found)?;
    }
    Ok(found)
}

fn startup_prefix(value: &str) -> &str {
    if value.len() <= STARTUP_PREFIX {
        return value;
    }
    let end = value.as_bytes()[..STARTUP_PREFIX]
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    &value[..end]
}

fn scan_lines(lines: &[&str], found: &mut Option<Startup>) -> Result<(), ()> {
    for (index, line) in lines.iter().enumerate() {
        let hit = line
            .strip_prefix("AGENT_LENS_CODEX_SESSION=")
            .and_then(uuid)
            .map(|thread_id| Startup {
                thread_id,
                evidence: StartupEvidence::LauncherMarker,
                cwd: None,
            })
            .or_else(|| json_startup(line))
            .or_else(|| native_startup(&lines[index..]));
        let Some(hit) = hit else { continue };
        match found {
            Some(prior) => {
                if prior.thread_id != hit.thread_id
                    || matches!((&prior.cwd, &hit.cwd), (Some(left), Some(right)) if !same_cwd(left, right))
                {
                    return Err(());
                }
                prior.cwd = prior.cwd.take().or(hit.cwd);
                if hit.evidence == StartupEvidence::LauncherMarker
                    || prior.evidence == StartupEvidence::JsonThreadStarted
                {
                    prior.evidence = hit.evidence;
                }
            }
            None => *found = Some(hit),
        }
    }
    Ok(())
}

fn same_cwd(left: &str, right: &str) -> bool {
    if left.as_bytes().get(1) == Some(&b':') && right.as_bytes().get(1) == Some(&b':') {
        left.replace('\\', "/")
            .eq_ignore_ascii_case(&right.replace('\\', "/"))
    } else {
        left == right
    }
}

fn json_startup(line: &str) -> Option<Startup> {
    #[derive(Deserialize)]
    struct Header<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
        thread_id: &'a str,
    }
    if !line.starts_with('{') || line.len() > 2048 {
        return None;
    }
    let header: Header<'_> = serde_json::from_str(line).ok()?;
    (header.kind == "thread.started").then_some(())?;
    let thread_id = uuid(header.thread_id)?;
    Some(Startup {
        thread_id,
        evidence: StartupEvidence::JsonThreadStarted,
        cwd: None,
    })
}

fn native_startup(lines: &[&str]) -> Option<Startup> {
    const REQUIRED: &[&str] = &["workdir", "model", "provider", "approval", "sandbox"];
    const OPTIONAL: &[&str] = &["workspace roots", "reasoning effort", "reasoning summaries"];
    if !version_number(lines.first()?.strip_prefix("OpenAI Codex v")?)
        || lines.get(1) != Some(&"--------")
    {
        return None;
    }
    let mut fields = Vec::new();
    let mut cwd = None;
    for (index, raw) in lines.iter().enumerate().skip(2).take(10) {
        let line = without_sgr(raw);
        if let Some(thread_id) = line.strip_prefix("session id: ").and_then(uuid) {
            return (cwd.is_some()
                && lines.get(index + 1) == Some(&"--------")
                && REQUIRED.iter().all(|name| fields.contains(name)))
            .then_some(Startup {
                thread_id,
                evidence: StartupEvidence::NativeStartup,
                cwd,
            });
        }
        let (name, value) = line.split_once(": ")?;
        let name = REQUIRED
            .iter()
            .chain(OPTIONAL)
            .copied()
            .find(|field| *field == name)?;
        if value.starts_with(char::is_whitespace) || value.is_empty() || fields.contains(&name) {
            return None;
        }
        if name == "workdir" {
            cwd = privacy::path(value);
        }
        fields.push(name);
    }
    None
}

fn without_sgr(value: &str) -> String {
    let mut clean = String::new();
    let mut rest = value;
    while let Some((head, tail)) = rest.split_once("\x1b[") {
        clean.push_str(head);
        let parameter_bytes = tail
            .bytes()
            .take_while(|byte| byte.is_ascii_digit() || *byte == b';')
            .count();
        if tail.as_bytes().get(parameter_bytes) == Some(&b'm') {
            rest = &tail[parameter_bytes + 1..];
        } else {
            clean.push_str("\x1b[");
            rest = tail;
        }
    }
    clean.push_str(rest);
    clean
}
