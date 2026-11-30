use std::path::{Path, PathBuf};

use super::{FileEvidence, FileOperation, privacy};

const MAX_DIFF: usize = 256 * 1024;
const NO_NEWLINE: &str = "\\ No newline at end of file";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiffCompleteness {
    Unavailable,
    Partial,
    Hunks,
    Complete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
    pub old_line: Option<u64>,
    pub new_line: Option<u64>,
    pub no_newline: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffHunk {
    pub old_start: u64,
    pub old_count: u64,
    pub new_start: u64,
    pub new_count: u64,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiffSides {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedDiff {
    pub path: PathBuf,
    pub moved_to: Option<PathBuf>,
    pub patch: String,
    pub hunks: Vec<DiffHunk>,
    pub sides: Option<DiffSides>,
    pub completeness: DiffCompleteness,
}

pub(super) fn recorded(
    path: &Path,
    moved_to: Option<&Path>,
    operation: FileOperation,
    file: &FileEvidence,
) -> Option<RecordedDiff> {
    let known_sides = file
        .before
        .as_deref()
        .and_then(safe_text)
        .zip(file.after.as_deref().and_then(safe_text));
    let complete = known_sides.as_ref().is_some_and(|(before, after)| {
        (operation == FileOperation::Add && before.is_empty()
            || operation == FileOperation::Delete && after.is_empty())
            && [before, after]
                .iter()
                .all(|text| !text.contains("[redacted]") && !text.ends_with('…'))
    });
    let patch = file.patch.as_deref().and_then(safe_text);
    let (patch, hunks, mut completeness, sides) = if let Some((patch, hunks)) = patch
        .as_ref()
        .and_then(|patch| Some((patch.clone(), unified_hunks(patch)?)))
    {
        let sides = complete
            .then(|| known_sides.as_ref().expect("verified sides"))
            .and_then(|(before, after)| {
                complete_hunk_matches(&hunks, before, after).then(|| DiffSides {
                    before: before.clone(),
                    after: after.clone(),
                })
            });
        let completeness = if sides.is_some() {
            DiffCompleteness::Complete
        } else {
            DiffCompleteness::Hunks
        };
        (patch, hunks, completeness, sides)
    } else if let Some((before, after)) = known_sides {
        let patch = sides_patch(&before, &after, complete)?;
        let hunks = if !complete || patch.is_empty() {
            Vec::new()
        } else {
            unified_hunks(&patch)?
        };
        let sides = complete.then_some(DiffSides { before, after });
        let completeness = if complete {
            DiffCompleteness::Complete
        } else {
            DiffCompleteness::Partial
        };
        (patch, hunks, completeness, sides)
    } else {
        let patch = patch
            .filter(|patch| file.status.as_deref() == Some("pending") && proposal_excerpt(patch))?;
        (patch, Vec::new(), DiffCompleteness::Partial, None)
    };
    if file.status.as_deref() == Some("pending") && completeness == DiffCompleteness::Hunks {
        completeness = DiffCompleteness::Partial;
    }
    Some(RecordedDiff {
        path: path.to_path_buf(),
        moved_to: moved_to.map(Path::to_path_buf),
        patch,
        hunks,
        sides,
        completeness,
    })
}

fn safe_text(text: &str) -> Option<String> {
    if text.len() > MAX_DIFF || text.contains('\0') {
        return None;
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.chars().all(|ch| matches!(ch, ' ' | '\t' | '\n')) {
        return Some(normalized);
    }
    (privacy::text(&normalized).as_deref() == Some(&normalized)).then_some(normalized)
}

fn hunk_range(value: &str, prefix: char) -> Option<(u64, u64)> {
    let value = value.strip_prefix(prefix)?;
    let (start, count) = value.split_once(',').unwrap_or((value, "1"));
    if ![start, count]
        .iter()
        .all(|field| !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let start: u64 = start.parse().ok()?;
    let count: u64 = count.parse().ok()?;
    (start.checked_add(count).is_some() && (start > 0 || count == 0)).then_some((start, count))
}

fn unified_hunks(patch: &str) -> Option<Vec<DiffHunk>> {
    let mut lines = patch.lines().peekable();
    let mut hunks: Vec<DiffHunk> = Vec::new();
    let mut old_ended = false;
    let mut new_ended = false;
    while let Some(header) = lines.next() {
        if hunks.is_empty()
            && ["diff --git ", "index ", "--- ", "+++ "]
                .iter()
                .any(|prefix| header.starts_with(prefix))
        {
            continue;
        }
        let (old, rest) = header.strip_prefix("@@ ")?.split_once(' ')?;
        let (new, suffix) = rest.split_once(" @@")?;
        if !suffix.is_empty() && !suffix.starts_with(' ') {
            return None;
        }
        let (old_start, old_count) = hunk_range(old, '-')?;
        let (new_start, new_count) = hunk_range(new, '+')?;
        if (old_count == 0 && new_count == 0)
            || hunks.last().is_some_and(|prior| {
                old_start < prior.old_start + prior.old_count
                    || new_start < prior.new_start + prior.new_count
            })
        {
            return None;
        }
        let mut hunk = DiffHunk {
            old_start,
            old_count,
            new_start,
            new_count,
            lines: Vec::new(),
        };
        let (mut old_at, mut new_at) = (old_start, new_start);
        while lines.peek().is_some_and(|line| !line.starts_with("@@ ")) {
            let line = lines.next()?;
            if line == NO_NEWLINE {
                let last = hunk.lines.last_mut()?;
                if last.no_newline {
                    return None;
                }
                last.no_newline = true;
                old_ended |= last.old_line.is_some();
                new_ended |= last.new_line.is_some();
                continue;
            }
            let (kind, has_old, has_new) = match line.as_bytes().first()? {
                b' ' => (DiffLineKind::Context, true, true),
                b'-' => (DiffLineKind::Removed, true, false),
                b'+' => (DiffLineKind::Added, false, true),
                _ => return None,
            };
            if has_old && (old_ended || old_at == old_start + old_count)
                || has_new && (new_ended || new_at == new_start + new_count)
            {
                return None;
            }
            hunk.lines.push(DiffLine {
                kind,
                text: line[1..].to_owned(),
                old_line: has_old.then_some(old_at),
                new_line: has_new.then_some(new_at),
                no_newline: false,
            });
            old_at += u64::from(has_old);
            new_at += u64::from(has_new);
        }
        if old_at - old_start != old_count || new_at - new_start != new_count {
            return None;
        }
        hunks.push(hunk);
    }
    (!hunks.is_empty()).then_some(hunks)
}

fn sides_patch(before: &str, after: &str, complete: bool) -> Option<String> {
    let old_count = before.lines().count();
    let new_count = after.lines().count();
    if old_count == 0 && new_count == 0 {
        return Some(String::new());
    }
    let mut patch = if complete {
        format!(
            "@@ -{},{old_count} +{},{new_count} @@\n",
            usize::from(old_count > 0),
            usize::from(new_count > 0)
        )
    } else {
        String::from("@@\n")
    };
    for (side, prefix) in [(before, '-'), (after, '+')] {
        if side.is_empty() {
            continue;
        }
        for line in side.lines() {
            patch.push(prefix);
            patch.push_str(line);
            patch.push('\n');
            if patch.len() > MAX_DIFF {
                return None;
            }
        }
        if !side.ends_with('\n') {
            patch.push_str(NO_NEWLINE);
            patch.push('\n');
        }
    }
    (patch.len() <= MAX_DIFF).then_some(patch)
}

fn complete_hunk_matches(hunks: &[DiffHunk], before: &str, after: &str) -> bool {
    let [hunk] = hunks else { return false };
    let side_matches = |side: &str, old: bool| {
        let (start, count) = if old {
            (hunk.old_start, hunk.old_count)
        } else {
            (hunk.new_start, hunk.new_count)
        };
        if side.is_empty() {
            return start == 0 && count == 0;
        }
        let mut expected = side.lines();
        let mut last = None;
        for line in &hunk.lines {
            if (if old { line.old_line } else { line.new_line }).is_none() {
                continue;
            }
            if expected.next() != Some(line.text.as_str()) {
                return false;
            }
            last = Some(line.no_newline);
        }
        start == 1 && expected.next().is_none() && last == Some(!side.ends_with('\n'))
    };
    side_matches(before, true) && side_matches(after, false)
}

fn proposal_excerpt(patch: &str) -> bool {
    let lines = patch
        .lines()
        .filter(|line| !line.is_empty() && *line != "*** End of File");
    let mut changed = false;
    for line in lines {
        if line.starts_with(['+', '-']) {
            changed = true;
        } else if !line.starts_with(' ')
            && line != "@@"
            && (!line.starts_with("@@ ") || line.starts_with("@@ -"))
        {
            return false;
        }
    }
    changed
}
