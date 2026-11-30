const MAX_TEXT: usize = 256 * 1024;
const PRIVATE_TAGS: &[&str] = &[
    "system-reminder",
    "environment_context",
    "user_instructions",
    "developer_instructions",
];

pub(super) fn text(value: &str) -> Option<String> {
    let limited = &value[..value.floor_char_boundary(MAX_TEXT.min(value.len()))];
    let cleaned = strip_controls(limited);
    let mut visible = remove_private(&cleaned);
    if limited.len() < value.len() {
        visible.push('…');
    }
    let mut redacted = String::with_capacity(visible.len());
    for (index, line) in visible.split('\n').enumerate() {
        if index > 0 {
            redacted.push('\n');
        }
        if is_secret(line) || sensitive_path(line) {
            redacted.push_str("[redacted]");
        } else {
            redacted.push_str(line);
        }
    }
    (!redacted.trim().is_empty()).then_some(redacted)
}

pub(super) fn path(value: &str) -> Option<String> {
    (value.len() <= 4096 && !value.chars().any(char::is_control) && !sensitive_path(value))
        .then(|| text(value))
        .flatten()
        .filter(|clean| clean == value)
}

pub(super) fn is_secret(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    if lower.contains("bearer ") || lower.contains("bearer\t") {
        return true;
    }
    lower
        .split(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '-' | '_'))
        .any(|word| {
            let key_prefixes = [
                "sk-",
                "ghp_",
                "gho_",
                "ghu_",
                "ghs_",
                "ghr_",
                "github_pat_",
                "xoxb-",
                "xoxa-",
                "xoxp-",
                "xoxr-",
                "xoxs-",
            ];
            key_prefixes.iter().any(|prefix| {
                word.strip_prefix(prefix)
                    .is_some_and(|tail| tail.len() >= 8)
            }) || (word.starts_with("akia") && word.len() == 20)
        })
        || lower.match_indices(['=', ':']).any(|(position, _)| {
            let label = lower[..position]
                .trim_end_matches(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\''))
                .rsplit(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-'))
                .next()
                .unwrap_or_default();
            [
                "apikey",
                "api_key",
                "api-key",
                "accesstoken",
                "access_token",
                "access-token",
                "refreshtoken",
                "refresh_token",
                "refresh-token",
                "clientsecret",
                "client_secret",
                "client-secret",
                "password",
                "authorization",
            ]
            .iter()
            .any(|secret| label.ends_with(secret))
        })
}

pub(super) fn sensitive_path(value: &str) -> bool {
    let mut previous = "";
    let lower = value.to_ascii_lowercase();
    for segment in lower.split(|ch: char| ch.is_whitespace() || "/\\\"'`=,;:()[]<>".contains(ch)) {
        let sensitive = matches!(
            segment,
            ".aws"
                | ".ssh"
                | ".gnupg"
                | ".azure"
                | ".kube"
                | ".docker"
                | ".env"
                | ".netrc"
                | ".npmrc"
                | ".pypirc"
                | "id_rsa"
                | "id_ed25519"
                | "id_rsa.pub"
                | "id_ed25519.pub"
        ) || segment.starts_with(".env.")
            || segment.ends_with(".pem")
            || segment.ends_with(".pfx")
            || segment.ends_with(".key")
            || segment.rsplit_once('.').is_some_and(|(name, ext)| {
                matches!(
                    name,
                    "auth"
                        | "credential"
                        | "credentials"
                        | ".credentials"
                        | "secret"
                        | "secrets"
                        | "token"
                        | "tokens"
                ) && matches!(ext, "json" | "toml" | "yaml" | "yml" | "txt" | "ini")
            })
            || matches!(
                (previous, segment),
                (".claude", "projects" | "tasks" | "sessions")
                    | (
                        ".codex",
                        "sessions" | "archived_sessions" | "thread-writer-locks"
                    )
            )
            || (previous == "tasks" && segment.ends_with(".output"))
            || (previous == "subagents"
                && segment.starts_with("agent-")
                && (segment.ends_with(".jsonl") || segment.ends_with(".meta.json")));
        if sensitive {
            return true;
        }
        if !segment.is_empty() {
            previous = segment;
        }
    }
    false
}

fn strip_controls(input: &str) -> String {
    let mut clean = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => match chars.next() {
                Some('[') => consume_csi(&mut chars),
                Some(']' | 'P' | 'X' | '^' | '_') => consume_terminal_string(&mut chars),
                Some(' '..='/') => {
                    while chars.peek().is_some_and(|ch| matches!(ch, ' '..='/')) {
                        chars.next();
                    }
                    chars.next();
                }
                _ => {}
            },
            '\u{9b}' => consume_csi(&mut chars),
            '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => {
                consume_terminal_string(&mut chars);
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\r' => clean.push('\n'),
            '\n' | '\t' => clean.push(ch),
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            _ if !ch.is_control() => clean.push(ch),
            _ => {}
        }
    }
    clean
}

fn consume_csi(chars: &mut impl Iterator<Item = char>) {
    for ch in chars {
        if ('@'..='~').contains(&ch) {
            break;
        }
    }
}

fn consume_terminal_string(chars: &mut impl Iterator<Item = char>) {
    let mut escaped = false;
    for ch in chars {
        if matches!(ch, '\u{7}' | '\u{9c}') || (escaped && ch == '\\') {
            break;
        }
        escaped = ch == '\u{1b}';
    }
}

fn remove_private(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let rest = &lower[cursor..];
        let tag = PRIVATE_TAGS
            .iter()
            .filter_map(|tag| {
                let at = rest.find(&format!("<{tag}"))?;
                Some((at, *tag))
            })
            .min();
        let key = rest.match_indices("-----begin ").find_map(|(at, _)| {
            rest[at..]
                .lines()
                .next()
                .is_some_and(|line| line.contains("private key-----"))
                .then_some(at)
        });
        if let Some(at) = key.filter(|at| tag.is_none_or(|(tag_at, _)| *at < tag_at)) {
            result.push_str(&input[cursor..cursor + at]);
            result.push_str("[redacted]");
            let end = rest[at..].find("-----end ").and_then(|end| {
                let end = at + end + "-----end ".len();
                Some(end + rest[end..].find("private key-----")? + "private key-----".len())
            });
            cursor += end.unwrap_or(rest.len());
        } else if let Some((at, tag)) = tag {
            result.push_str(&input[cursor..cursor + at]);
            let close = format!("</{tag}");
            let end = rest[at..].find(&close).and_then(|end| {
                let end = at + end + close.len();
                Some(end + rest[end..].find('>')? + 1)
            });
            cursor += end.unwrap_or(rest.len());
        } else {
            result.push_str(&input[cursor..]);
            break;
        }
    }
    result
}
