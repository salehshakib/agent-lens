# Codex work order template

[Plan index](../README.md)

Claude pastes this into each `codex exec` launch. Fill the fields in angle brackets. Each phase ends with a **Codex work order.** block that holds its branch, owned paths and effort.

## 1. User's words

> <the user's message, word for word>

Phase: <link to the phase heading, for example `implementation/r2-implementation.md#r2a`>

## 2. Context note

- Repo: `agent-lens` · Branch: `<branch>` · Worktree: `<worktree path>`
- Base commit: `<sha>`
- Work order block: <paste the phase's **Codex work order.** block>

## 3. Steps

1. Plan first. Copy the phase checklist into `docs/evidence/<phase>/README.md` as a numbered list.
2. Build. Work through the list in order.
3. Run the checks below.
4. Report each item as done or not done, with `file:line` and the check output.

## 4. Checks

Run each from the worktree root and save the output to `docs/evidence/<phase>/checks.txt`.

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --offline -- -D warnings`
- `cargo test --workspace --offline`
- `cargo build --workspace --offline --locked`

## 5. Limits

- Edit only the paths in **Owns**. Do not edit the paths in **must not edit**.
- You have no network, no `.git` write access and no real user homes.
- If a crate is missing from the offline cache, stop and report under `## NEED_FETCH`.
- If a step needs network, a live CLI, real homes or git, stop and report under `## NEEDS_CLAUDE`. Build the harness or fixture for it and say what Claude must run.
- Never guess around a blocker.

## 6. Multi-agent rule

You are the lead. Write the checklist and any shared types first. Give each subagent a self-contained brief and a disjoint set of files. Run at most 3 subagents at a time. Then integrate their work, run the checks and write the report yourself.

## 7. After Codex finishes

Claude reviews the diff against the user's words, commits, opens the PR and cleans up the worktree.
