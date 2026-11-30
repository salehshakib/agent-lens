//! Allowlisted observations from Codex rollouts and the advisory session index.

use super::{
    Decode, Decoded, FileEvidence, Kind, Lifecycle, RateLimitSnapshot, RateLimitWindow, Record,
    Role, SessionMetadata, SourceClass, ToolDetails, Usage, Value, id, path, privacy, string, uuid,
};

const MAX_PARTS: usize = 128;
const MAX_ARGUMENT_BYTES: usize = 256 * 1024;
const MAX_JOINED_BYTES: usize = 64 * 1024;
const MAX_LABEL_BYTES: usize = 256;

type Records = Result<Vec<Record>, Decode>;

pub(super) fn decode(class: SourceClass, value: Value) -> Decode {
    if !value.is_object() {
        return Decode::Malformed;
    }
    if class == SourceClass::CodexIndex {
        return index(&value);
    }
    if !matches!(class, SourceClass::CodexRollout | SourceClass::CodexArchive) {
        return Decode::Unknown;
    }
    let Some(kind) = tag(&value, "type") else {
        return Decode::Malformed;
    };
    if matches!(kind, "world_state" | "inter_agent_communication_metadata") {
        return Decode::Drop;
    }
    if !matches!(
        kind,
        "session_meta"
            | "turn_context"
            | "event_msg"
            | "response_item"
            | "token_usage_record"
            | "compacted"
    ) {
        return Decode::Unknown;
    }
    let Some(payload) = value.get("payload").filter(|payload| payload.is_object()) else {
        return Decode::Malformed;
    };
    let mut session_id = match payload.get("thread_id") {
        Some(thread) => match thread.as_str().and_then(uuid) {
            Some(thread) => Some(thread),
            None => return Decode::Malformed,
        },
        None => None,
    };
    let attribution = &payload["turn_attribution"];
    let base = Record {
        timestamp: timestamp(&value, "timestamp"),
        id: id(payload, "id"),
        parent_id: id(attribution, "parent_turn_id"),
        turn_id: id(payload, "turn_id").or_else(|| id(attribution, "turn_id")),
        root_turn_id: id(payload, "root_turn_id").or_else(|| id(attribution, "root_turn_id")),
        ..Record::default()
    };

    let records = match kind {
        "session_meta" => {
            let Some(thread) = thread_id(payload, "id") else {
                return Decode::Malformed;
            };
            if session_id
                .as_ref()
                .is_some_and(|claimed| claimed != &thread)
            {
                return Decode::Malformed;
            }
            let record = session_meta(base, payload, &thread);
            session_id = Some(thread);
            Ok(vec![record])
        }
        "turn_context" => Ok(vec![settings(base, payload, "effort")]),
        "event_msg" => event(base, payload),
        "response_item" => response(base, payload),
        "token_usage_record" => Ok(exact_usage(&base, payload)),
        "compacted" => Ok(vec![with_kind(
            &Record {
                id: id(payload, "compaction_response_id"),
                ..base
            },
            Kind::Compacted,
        )]),
        _ => unreachable!(),
    };
    match records {
        Ok(records) => Decoded {
            session_id,
            records,
            ..Decoded::default()
        }
        .into_outcome(),
        Err(outcome) => outcome,
    }
}

fn index(value: &Value) -> Decode {
    let Some(session_id) = thread_id(value, "id") else {
        return Decode::Malformed;
    };
    let timestamp = timestamp(value, "updated_at");
    if timestamp.is_none() {
        return Decode::Malformed;
    }
    Decoded {
        session_id: Some(session_id),
        records: vec![Record {
            timestamp,
            kind: Kind::Index {
                title: label(value, "thread_name"),
            },
            ..Record::default()
        }],
        ..Decoded::default()
    }
    .into_outcome()
}

fn session_meta(mut base: Record, payload: &Value, thread: &str) -> Record {
    let child = &payload["source"]["subagent"]["thread_spawn"];
    let direct = thread_id(payload, "parent_thread_id");
    let nested = thread_id(child, "parent_thread_id");
    let parent_conflict = direct.as_deref() == Some(thread)
        || nested.as_deref() == Some(thread)
        || (direct.is_some() && nested.is_some() && direct != nested);
    let parent_thread = direct.or(nested).filter(|_| !parent_conflict);
    let source = if child.is_object() {
        Some("subagent".to_owned())
    } else {
        label(payload, "thread_source")
            .or_else(|| label(payload, "source"))
            .or_else(|| label(payload, "originator"))
    };
    base.timestamp = timestamp(payload, "timestamp").or(base.timestamp);
    base.kind = Kind::Session(SessionMetadata {
        cwd: path(payload, "cwd"),
        branch: label(&payload["git"], "branch"),
        version: id(payload, "cli_version"),
        title: label(payload, "agent_nickname").or_else(|| label(child, "agent_nickname")),
        parent_thread,
        parent_conflict,
        session_group: thread_id(payload, "session_id"),
        agent_type: label(payload, "agent_role").or_else(|| label(child, "agent_role")),
        history_start_ordinal: count(payload, "subagent_history_start_ordinal"),
        source,
        ..SessionMetadata::default()
    });
    base
}

fn settings(mut base: Record, payload: &Value, effort: &str) -> Record {
    let collaboration = &payload["collaboration_mode"]["settings"];
    base.kind = Kind::Session(SessionMetadata {
        cwd: path(payload, "cwd"),
        model: label(payload, "model").or_else(|| label(collaboration, "model")),
        effort: label(payload, effort).or_else(|| label(collaboration, "reasoning_effort")),
        ..SessionMetadata::default()
    });
    base
}

fn event(base: Record, payload: &Value) -> Records {
    let Some(kind) = tag(payload, "type") else {
        return Err(Decode::Malformed);
    };
    match kind {
        "task_started" | "task_complete" | "turn_aborted" => Ok(lifecycle(&base, payload, kind)),
        "thread_settings_applied" => {
            let Some(settings_value) = payload
                .get("thread_settings")
                .filter(|value| value.is_object())
            else {
                return Err(Decode::Malformed);
            };
            Ok(vec![settings(base, settings_value, "reasoning_effort")])
        }
        "token_count" => Ok(observed_usage(&base, payload)),
        "user_message" => {
            let Some(raw) = tag(payload, "message") else {
                return Err(Decode::Malformed);
            };
            let mut records = message(&base, Role::User, privacy::text(raw), Some("fallback"));
            if ["images", "local_images"].iter().any(|field| {
                payload[field]
                    .as_array()
                    .is_some_and(|images| !images.is_empty())
            }) {
                records.push(attachment(&base));
            }
            Ok(records)
        }
        "item_completed" => completed_item(base, &payload["item"]),
        _ => Err(Decode::Unknown),
    }
}

fn lifecycle(base: &Record, payload: &Value, kind: &str) -> Vec<Record> {
    let error = payload.get("error").filter(|error| !error.is_null());
    let status = match kind {
        "task_started" => "running",
        "task_complete" if error.is_some() => "failed",
        "task_complete" => "completed",
        "turn_aborted" if tag(payload, "reason") == Some("interrupted") => "interrupted",
        _ => "aborted",
    };
    let mut records = vec![with_kind(
        base,
        Kind::Lifecycle(Lifecycle {
            status: Some(status.to_owned()),
            started_at: count(payload, "started_at"),
            updated_at: count(payload, "completed_at"),
            duration_ms: count(payload, "duration_ms"),
            finished: Some(kind != "task_started"),
            failed: (kind == "task_complete").then_some(error.is_some()),
            error: error.and_then(|value| string(value, "message")),
            context_window: count(payload, "model_context_window"),
            ..Lifecycle::default()
        }),
    )];
    if kind == "task_complete" {
        records.extend(message(
            base,
            Role::Assistant,
            string(payload, "last_agent_message"),
            Some("fallback"),
        ));
    }
    records
}

fn completed_item(mut base: Record, item: &Value) -> Records {
    let Some(kind) = tag(item, "type") else {
        return Err(Decode::Malformed);
    };
    let Some(native_id) = id(item, "id") else {
        return Err(Decode::Malformed);
    };
    base.id = Some(native_id.clone());
    let records = match kind {
        "UserMessage" => {
            let content = &item["content"];
            let mut records = message(
                &base,
                Role::User,
                content_text(content, &["text", "input_text"], None),
                None,
            );
            if array(content).any(|part| matches!(tag(part, "type"), Some("image" | "local_image")))
            {
                records.push(attachment(&base));
            }
            records
        }
        "AgentMessage" => message(
            &base,
            Role::Assistant,
            content_text(&item["content"], &["text", "output_text"], None),
            phase(item),
        ),
        "Reasoning" => vec![with_kind(
            &base,
            Kind::Reasoning {
                summary: join_text(array(&item["summary_text"]).filter_map(Value::as_str)),
                duration_ms: None,
            },
        )],
        "SubAgentActivity" => {
            let Some(child) = thread_id(item, "agent_thread_id") else {
                return Err(Decode::Malformed);
            };
            let status = tag(item, "kind")
                .filter(|kind| matches!(*kind, "started" | "interacted" | "completed"));
            vec![with_kind(
                &base,
                Kind::Agent {
                    id: child,
                    status: status.map(str::to_owned),
                },
            )]
        }
        "CommandExecution" => command(&base, item, &native_id),
        "FileChange" => file_change(&base, item, &native_id),
        "McpToolCall" => mcp_call(&base, item, &native_id),
        "WebSearch" | "Extension" => {
            let name = if kind == "WebSearch" {
                "Web search"
            } else {
                "Extension"
            };
            search(&base, item, name, Some(native_id), true)
        }
        "Plan" => message(&base, Role::Assistant, string(item, "text"), Some("plan")),
        "ContextCompaction" => vec![with_kind(&base, Kind::Compacted)],
        _ => return Err(Decode::Unknown),
    };
    Ok(records)
}

fn response(mut base: Record, payload: &Value) -> Records {
    let Some(kind) = tag(payload, "type") else {
        return Err(Decode::Malformed);
    };
    let metadata = &payload["internal_chat_message_metadata_passthrough"];
    base.turn_id = base.turn_id.or_else(|| id(metadata, "turn_id"));
    base.timestamp = timestamp(metadata, "create_time").or(base.timestamp);
    let records = match kind {
        "message" => match tag(payload, "role") {
            Some("assistant") => message(
                &base,
                Role::Assistant,
                content_text(&payload["content"], &["output_text"], None),
                phase(payload),
            ),
            Some("user") => {
                let tags = metadata
                    .get("content_item_kinds")
                    .or_else(|| payload["metadata"].get("content_item_kinds"))
                    .or_else(|| payload.get("content_item_kinds"));
                if tags.is_some_and(|tags| !tags.is_array()) {
                    return Err(Decode::Malformed);
                }
                message(
                    &base,
                    Role::User,
                    content_text(&payload["content"], &["input_text"], tags),
                    None,
                )
            }
            Some("developer" | "system") => return Err(Decode::Drop),
            _ => return Err(Decode::Unknown),
        },
        "agent_message" => message(
            &base,
            Role::Agent,
            content_text(&payload["content"], &["input_text"], None),
            None,
        ),
        "reasoning" => vec![with_kind(
            &base,
            Kind::Reasoning {
                summary: content_text(&payload["summary"], &["summary_text"], None),
                duration_ms: None,
            },
        )],
        "function_call" | "custom_tool_call" => response_call(&base, payload)?,
        "function_call_output" | "custom_tool_call_output" => {
            let Some(call_id) = id(payload, "call_id") else {
                return Err(Decode::Malformed);
            };
            vec![with_kind(
                &base,
                Kind::ToolResult {
                    call_id: Some(call_id),
                    text: result_text(&payload["output"], &["input_text"]),
                    failed: None,
                    details: ToolDetails::default(),
                },
            )]
        }
        "web_search_call" => search(&base, payload, "Web search", base.id.clone(), false),
        "additional_tools" => return Err(Decode::Drop),
        _ => return Err(Decode::Unknown),
    };
    Ok(records)
}

fn command(base: &Record, item: &Value, native_id: &str) -> Vec<Record> {
    let argv = item["command"].as_array().into_iter().flatten();
    let restricted = argv
        .clone()
        .filter_map(Value::as_str)
        .any(privacy::sensitive_path)
        || tag(item, "cwd").is_some_and(privacy::sensitive_path)
        || item["parsed_cmd"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|command| tag(command, "path"))
            .any(privacy::sensitive_path);
    let command = if restricted || !argv.clone().all(Value::is_string) {
        None
    } else {
        join_with(argv.take(MAX_PARTS).filter_map(Value::as_str), " ")
    };
    let exit_code = item["exit_code"].as_i64();
    let status = tool_status(item);
    let failed = tool_failed(status.as_deref(), exit_code);
    let mut records = tool_pair(
        base,
        native_id,
        "Command",
        ToolDetails {
            command,
            cwd: path(item, "cwd"),
            ..ToolDetails::default()
        },
        if restricted { None } else { outputs(item) },
        failed,
        ToolDetails {
            exit_code,
            status,
            duration_ms: item_duration(item),
            ..ToolDetails::default()
        },
    );
    records.extend(array(&item["parsed_cmd"]).filter_map(|command| {
        let operation = match tag(command, "type")? {
            "read" if failed == Some(false) => "read",
            "read" | "search" | "list_files" => "mention",
            _ => return None,
        };
        Some(with_kind(
            base,
            Kind::File(FileEvidence {
                path: path(command, "path")?,
                operation: Some(operation.to_owned()),
                status: (operation == "read").then(|| "inferred".to_owned()),
                ..FileEvidence::default()
            }),
        ))
    }));
    records
}

fn file_change(base: &Record, item: &Value, native_id: &str) -> Vec<Record> {
    let status = tool_status(item);
    let failed = tool_failed(status.as_deref(), None);
    let status = match failed {
        Some(false) => "applied",
        Some(true) => "failed",
        None => "unknown",
    };
    let changes = item["changes"].as_object();
    let restricted = changes.is_some_and(|changes| {
        changes.iter().any(|(name, change)| {
            privacy::sensitive_path(name)
                || tag(change, "move_path").is_some_and(privacy::sensitive_path)
        })
    });
    let mut records = tool_pair(
        base,
        native_id,
        "File change",
        ToolDetails::default(),
        if restricted { None } else { outputs(item) },
        failed,
        ToolDetails {
            status: Some(status.to_owned()),
            ..ToolDetails::default()
        },
    );
    if let Some(changes) = changes {
        records.extend(changes.iter().take(MAX_PARTS).filter_map(|(name, change)| {
            let path_name = privacy::path(name)?;
            let moved_to = path(change, "move_path");
            let kind = match tag(change, "type")? {
                "add" => "add",
                "delete" => "delete",
                "update" if moved_to.is_some() => "move",
                "update" if change["move_path"].is_null() => "edit",
                _ => return None,
            };
            let (before, after) = match (kind, tag(change, "content").and_then(file_text)) {
                ("add", Some(text)) => (Some(String::new()), Some(text)),
                ("delete", Some(text)) => (Some(text), Some(String::new())),
                _ => (None, None),
            };
            Some(with_kind(
                base,
                Kind::File(FileEvidence {
                    path: path_name,
                    operation: Some(kind.to_owned()),
                    patch: tag(change, "unified_diff").and_then(file_text),
                    before,
                    after,
                    moved_to,
                    status: Some(status.to_owned()),
                }),
            ))
        }));
    }
    records
}

fn mcp_call(base: &Record, item: &Value, native_id: &str) -> Vec<Record> {
    let result = &item["result"];
    let status = tool_status(item);
    let failed = result["isError"]
        .as_bool()
        .or_else(|| tool_failed(status.as_deref(), None));
    let name = id(item, "tool").unwrap_or_else(|| "MCP tool".to_owned());
    tool_pair(
        base,
        native_id,
        &name,
        ToolDetails::default(),
        content_text(&result["content"], &["text"], None),
        failed,
        ToolDetails {
            status,
            duration_ms: item_duration(item),
            ..ToolDetails::default()
        },
    )
}

fn response_call(base: &Record, payload: &Value) -> Records {
    let Some(call_id) = id(payload, "call_id") else {
        return Err(Decode::Malformed);
    };
    let name = id(payload, "name").unwrap_or_else(|| "Tool".to_owned());
    let mut details = ToolDetails {
        status: tool_status(payload),
        ..ToolDetails::default()
    };
    if payload.get("namespace").is_none()
        && matches!(
            name.as_str(),
            "exec_command" | "shell" | "shell_command" | "write_stdin"
        )
        && let Some(args) = tool_arguments(payload)
    {
        if name == "write_stdin" {
            details.related_id = id(&args, "session_id")
                .or_else(|| count(&args, "session_id").map(|value| value.to_string()));
        } else {
            details.command = string(&args, "cmd").or_else(|| string(&args, "command"));
            details.cwd = path(&args, "workdir");
        }
    }
    let proposed = if name == "apply_patch" && tag(payload, "type") == Some("custom_tool_call") {
        tag(payload, "input").map(|patch| proposed_files(base, patch))
    } else {
        None
    };
    let mut records = vec![with_kind(
        base,
        Kind::ToolCall {
            call_id: Some(call_id),
            name,
            details,
        },
    )];
    if let Some(mut proposed) = proposed {
        records.append(&mut proposed);
    }
    Ok(records)
}

fn proposed_files(base: &Record, raw: &str) -> Vec<Record> {
    let raw = raw.trim_end_matches(['\r', '\n']);
    let Some(body) = raw
        .strip_prefix("*** Begin Patch\r\n")
        .or_else(|| raw.strip_prefix("*** Begin Patch\n"))
        .and_then(|body| body.strip_suffix("\n*** End Patch"))
    else {
        return Vec::new();
    };
    let mut headers = body
        .split_inclusive('\n')
        .scan(0_usize, |start, line| {
            let offset = *start;
            *start += line.len();
            Some((offset, line))
        })
        .filter_map(|(offset, line)| {
            let header = line.trim_end_matches(['\r', '\n']);
            let fields = header.strip_prefix("*** ")?;
            let (kind, name) = fields.split_once(" File: ")?;
            matches!(kind, "Add" | "Delete" | "Update").then_some((
                offset,
                offset + line.len(),
                kind,
                name,
            ))
        })
        .peekable();
    let mut records = Vec::new();
    while records.len() < MAX_PARTS {
        let Some((_, after_header, kind, name)) = headers.next() else {
            break;
        };
        let Some(path) = privacy::path(name) else {
            continue;
        };
        let end = headers.peek().map_or(body.len(), |(start, ..)| *start);
        let mut patch = &body[after_header..end];
        let mut moved_to = None;
        if kind == "Update"
            && let Some(rest) = patch.strip_prefix("*** Move to: ")
        {
            let (destination, after_move) = rest.split_once('\n').unwrap_or((rest, ""));
            moved_to = privacy::path(destination.trim_end_matches('\r'));
            if moved_to.is_none() {
                continue;
            }
            patch = after_move;
        }
        let operation = match kind {
            "Add" => "add",
            "Delete" => "delete",
            _ if moved_to.is_some() => "move",
            _ => "edit",
        };
        records.push(with_kind(
            base,
            Kind::File(FileEvidence {
                path,
                operation: Some(operation.to_owned()),
                patch: file_text(patch.trim_end_matches('\r')),
                moved_to,
                status: Some("pending".to_owned()),
                ..FileEvidence::default()
            }),
        ));
    }
    records
}

fn search(
    base: &Record,
    item: &Value,
    name: &str,
    call_id: Option<String>,
    completed: bool,
) -> Vec<Record> {
    let action = &item["action"];
    let query = string(action, "query")
        .or_else(|| string(item, "query"))
        .or_else(|| join_text(array(&action["queries"]).filter_map(Value::as_str)))
        .or_else(|| string(action, "url"));
    let mut records = vec![with_kind(
        base,
        Kind::ToolCall {
            call_id: call_id.clone(),
            name: name.to_owned(),
            details: ToolDetails {
                label: query,
                status: tool_status(item),
                ..ToolDetails::default()
            },
        },
    )];
    if completed {
        records.push(with_kind(
            base,
            Kind::ToolResult {
                call_id,
                text: item["results"]
                    .as_array()
                    .map(|results| format!("{} results", results.len())),
                failed: tool_failed(tool_status(item).as_deref(), None),
                details: ToolDetails {
                    duration_ms: count(item, "durationMs"),
                    ..ToolDetails::default()
                },
            },
        ));
    }
    records
}

fn exact_usage(base: &Record, payload: &Value) -> Vec<Record> {
    let mut records = Vec::new();
    if let Some(response_id) = id(payload, "response_id")
        && let Some(mut usage) = usage(&payload["usage"], "response")
    {
        usage.response_id = Some(response_id);
        records.push(with_kind(base, Kind::Usage(usage)));
    }
    records.extend(usage_records(
        base,
        payload,
        [
            ("turn_token_usage", "turn"),
            ("thread_token_usage", "thread"),
        ],
    ));
    records
}

fn observed_usage(base: &Record, payload: &Value) -> Vec<Record> {
    let info = &payload["info"];
    let mut records = Vec::new();
    if info.is_object() {
        let includes_reasoning = info["last_usage_includes_reasoning"].as_bool();
        for mut record in usage_records(
            base,
            info,
            [
                ("total_token_usage", "reported"),
                ("last_token_usage", "last-response"),
            ],
        ) {
            if let Kind::Usage(usage) = &mut record.kind
                && usage.scope.as_deref() == Some("last-response")
            {
                usage.last_usage_includes_reasoning = includes_reasoning;
            }
            records.push(record);
        }
        if let Some(window) = count(info, "model_context_window").filter(|count| *count > 0) {
            records.push(with_kind(
                base,
                Kind::Lifecycle(Lifecycle {
                    context_window: Some(window),
                    ..Lifecycle::default()
                }),
            ));
        }
    }
    if let Some(limits) = rate_limit_snapshot(&payload["rate_limits"]) {
        records.push(with_kind(
            base,
            Kind::Usage(Usage {
                scope: Some("rate-limits".to_owned()),
                rate_limits: Some(limits),
                ..Usage::default()
            }),
        ));
    }
    records
}

fn rate_limit_snapshot(value: &Value) -> Option<RateLimitSnapshot> {
    if !value.is_object() {
        return None;
    }
    let primary = rate_limit_window(&value["primary"]);
    let secondary = rate_limit_window(&value["secondary"]);
    if primary.is_none() && secondary.is_none() {
        return None;
    }
    Some(RateLimitSnapshot {
        limit_id: id(value, "limit_id"),
        limit_name: label(value, "limit_name"),
        primary,
        secondary,
    })
}

fn rate_limit_window(value: &Value) -> Option<RateLimitWindow> {
    if !value.is_object() {
        return None;
    }
    let used_percent = value.get("used_percent")?.as_f64()?;
    if !used_percent.is_finite() || !(0.0..=100.0).contains(&used_percent) {
        return None;
    }
    let window_minutes = count(value, "window_minutes").filter(|minutes| *minutes > 0)?;
    let resets_at = value.get("resets_at")?.as_i64().filter(|ts| *ts > 0)?;
    Some(RateLimitWindow {
        used_percent,
        window_minutes,
        resets_at,
    })
}

fn usage_records<'a>(
    base: &'a Record,
    value: &'a Value,
    fields: [(&'static str, &'static str); 2],
) -> impl Iterator<Item = Record> + 'a {
    fields.into_iter().filter_map(move |(field, scope)| {
        usage(&value[field], scope).map(|usage| with_kind(base, Kind::Usage(usage)))
    })
}

fn usage(value: &Value, scope: &str) -> Option<Usage> {
    let mut usage = Usage {
        input: count(value, "input_tokens"),
        cached_input: count(value, "cached_input_tokens"),
        cache_write_input: count(value, "cache_write_input_tokens"),
        output: count(value, "output_tokens"),
        reasoning_output: count(value, "reasoning_output_tokens"),
        total: count(value, "total_tokens"),
        ..Usage::default()
    };
    if usage == Usage::default() {
        return None;
    }
    usage.scope = Some(scope.to_owned());
    Some(usage)
}

fn tool_pair(
    base: &Record,
    call_id: &str,
    name: &str,
    call: ToolDetails,
    result: Option<String>,
    failed: Option<bool>,
    details: ToolDetails,
) -> Vec<Record> {
    vec![
        with_kind(
            base,
            Kind::ToolCall {
                call_id: Some(call_id.to_owned()),
                name: name.to_owned(),
                details: call,
            },
        ),
        with_kind(
            base,
            Kind::ToolResult {
                call_id: Some(call_id.to_owned()),
                text: result,
                failed,
                details,
            },
        ),
    ]
}

fn tool_arguments(payload: &Value) -> Option<Value> {
    let raw = tag(payload, "arguments")?;
    if raw.len() > MAX_ARGUMENT_BYTES {
        return None;
    }
    let args: Value = serde_json::from_str(raw).ok()?;
    args.is_object().then_some(args)
}

fn tool_status(value: &Value) -> Option<String> {
    let state = tag(value, "status")?;
    matches!(
        state,
        "in_progress" | "running" | "completed" | "applied" | "failed" | "declined" | "pending"
    )
    .then(|| state.to_owned())
}

fn tool_failed(status: Option<&str>, exit_code: Option<i64>) -> Option<bool> {
    if matches!(status, Some("failed" | "declined")) || exit_code.is_some_and(|code| code != 0) {
        Some(true)
    } else if matches!(status, Some("completed" | "applied")) || exit_code == Some(0) {
        Some(false)
    } else {
        None
    }
}

fn item_duration(item: &Value) -> Option<u64> {
    let duration = &item["duration"];
    let nanos = count(duration, "nanos").unwrap_or_default();
    if let Some(seconds) = count(duration, "secs")
        && nanos < 1_000_000_000
    {
        return seconds.checked_mul(1000)?.checked_add(nanos / 1_000_000);
    }
    count(item, "completed_at_ms")?.checked_sub(count(item, "started_at_ms")?)
}

fn outputs(item: &Value) -> Option<String> {
    join_text(
        ["stdout", "stderr"]
            .into_iter()
            .filter_map(|field| tag(item, field)),
    )
    .or_else(|| string(item, "aggregated_output"))
    .or_else(|| string(item, "formatted_output"))
}

fn result_text(value: &Value, accepted: &[&str]) -> Option<String> {
    value
        .as_str()
        .and_then(privacy::text)
        .or_else(|| content_text(value, accepted, None))
}

fn content_text(value: &Value, accepted: &[&str], tags: Option<&Value>) -> Option<String> {
    join_text(array(value).enumerate().filter_map(|(index, part)| {
        let part_type = tag(part, "type")?;
        if accepted.contains(&part_type)
            && tags.is_none_or(|tags| tags.get(index).and_then(Value::as_str) == Some("user.text"))
        {
            return tag(part, "text");
        }
        None
    }))
}

fn join_text<'a>(parts: impl Iterator<Item = &'a str>) -> Option<String> {
    join_with(parts, "\n")
}

fn join_with<'a>(parts: impl Iterator<Item = &'a str>, separator: &str) -> Option<String> {
    let mut joined = String::new();
    for part in parts.filter_map(privacy::text) {
        if !joined.is_empty() {
            joined.push_str(separator);
        }
        joined.push_str(&part);
        if joined.len() >= MAX_JOINED_BYTES {
            break;
        }
    }
    // Redact across part boundaries and apply the projection's final text bound.
    privacy::text(&joined)
}

fn file_text(value: &str) -> Option<String> {
    if value.len() <= MAX_JOINED_BYTES && value.bytes().all(|byte| b" \r\n\t".contains(&byte)) {
        return Some(value.to_owned());
    }
    privacy::text(value)
}

fn message(base: &Record, role: Role, text: Option<String>, phase: Option<&str>) -> Vec<Record> {
    text.map(|text| {
        with_kind(
            base,
            Kind::Message {
                role,
                text,
                phase: phase.map(str::to_owned),
            },
        )
    })
    .into_iter()
    .collect()
}

fn attachment(base: &Record) -> Record {
    with_kind(
        base,
        Kind::Attachment {
            label: Some("Image attachment".to_owned()),
        },
    )
}

fn phase(value: &Value) -> Option<&str> {
    tag(value, "phase").filter(|phase| matches!(*phase, "commentary" | "final_answer"))
}

fn timestamp(value: &Value, field: &str) -> Option<String> {
    let stamp = tag(value, field)?;
    timestamp_order_key(stamp)?;
    Some(stamp.to_owned())
}

pub(crate) fn timestamp_order_key(stamp: &str) -> Option<(i64, u32)> {
    let bytes = stamp.as_bytes();
    if !(20..=35).contains(&bytes.len())
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || !bytes[..19]
            .iter()
            .enumerate()
            .all(|(offset, byte)| matches!(offset, 4 | 7 | 10 | 13 | 16) || byte.is_ascii_digit())
    {
        return None;
    }
    let year = decimal(&bytes[..4])?;
    let month = decimal(&bytes[5..7])?;
    let day = decimal(&bytes[8..10])?;
    let hour = decimal(&bytes[11..13])?;
    let minute = decimal(&bytes[14..16])?;
    let second = decimal(&bytes[17..19])?;
    if year == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let months = [
        31,
        28 + u32::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let preceding_months = (month - 1) as usize;
    if day == 0 || day > months[preceding_months] {
        return None;
    }
    let ordinal = months[..preceding_months].iter().sum::<u32>() + day - 1;
    let preceding_years = year - 1;
    let days = preceding_years * 365 + preceding_years / 4 - preceding_years / 100
        + preceding_years / 400
        + ordinal;

    let tail = &bytes[19..];
    let zone = tail
        .iter()
        .position(|byte| matches!(byte, b'Z' | b'+' | b'-'))?;
    let fraction = match &tail[..zone] {
        [] => 0,
        [b'.', digits @ ..] if (1..=9).contains(&digits.len()) => {
            decimal(digits)? * 10_u32.pow(9 - digits.len() as u32)
        }
        _ => return None,
    };
    let offset = match &tail[zone..] {
        [b'Z'] => 0,
        [sign @ (b'+' | b'-'), a, b, b':', c, d] => {
            let hours = decimal(&[*a, *b])?;
            let minutes = decimal(&[*c, *d])?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let offset = i64::from(hours * 3600 + minutes * 60);
            if *sign == b'+' { offset } else { -offset }
        }
        _ => return None,
    };
    let local = i64::from(days) * 86_400 + i64::from(hour * 3600 + minute * 60 + second);
    Some((local - offset, fraction))
}

fn decimal(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0, |total, &byte| {
        byte.is_ascii_digit()
            .then(|| total * 10 + u32::from(byte - b'0'))
    })
}

fn with_kind(base: &Record, kind: Kind) -> Record {
    Record {
        kind,
        ..base.clone()
    }
}

fn tag<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str()
}

fn label(value: &Value, field: &str) -> Option<String> {
    let clean = string(value, field)?;
    let trimmed = clean.trim();
    let end = trimmed.floor_char_boundary(trimmed.len().min(MAX_LABEL_BYTES));
    Some(trimmed[..end].to_owned())
}

fn thread_id(value: &Value, field: &str) -> Option<String> {
    uuid(tag(value, field)?)
}

fn count(value: &Value, field: &str) -> Option<u64> {
    value.get(field)?.as_u64()
}

fn array(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten().take(MAX_PARTS)
}
