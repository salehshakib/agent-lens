# Agent Lens R1U evidence

## Plan and checklist

1. **Not done.** Study each reference from its public README, docs, screenshots and official release builds. Write `docs/design/references.md` with adoption and rejection rationale, sources, and applicable licenses for transcript, tool and agent rows, diffs, composer and slash menu, status line, sidebar, Agent map, approvals and Usage. The nine sections and source inventory are written. The local Rune port’s README, release instructions, repository license and screenshots were reviewed. Direct upstream review and official build checks remain pending. [Surface notes](../../design/references.md#L7) · [Review command and pass criteria](../../design/references.md#L68)
2. **Done.** Write two chat-first visual directions covering density, grid, type, color, radius, elevation and motion. Both are implemented and rendered on identical fixtures. [Workbench](../../design/direction.md#L5) · [Thread](../../design/direction.md#L18) · [Matrix result](checks.txt#L899)
3. **Done.** Implement light, dark and high-contrast palettes, spacing and type, UI and monospace font tokens, radius, elevation, reduced-motion durations, semantic colors and focus rings. Palette and rendered text reached 5.87:1 or higher across the matrix. Palette focus contrast reached 6.50:1 or higher. [Tokens](../../../crates/ui/src/tokens.rs#L19) · [Contrast output](checks.txt#L77)
4. **Done.** Implement the shared app frame, sidebar rows, tabs, header with Views, transcript rows, inline card, composer and slash menu, status line, overlay and popover, buttons, badges, state chips, and empty, loading, error and unavailable states. Windows replay shows visible focus from Projects to Views to Agent map, with return to Views after Escape. [Components](../../../crates/ui/src/components.rs#L23) · [Composer](../../../crates/ui/src/design/composer.rs#L43) · [Replay output](checks.txt#L907)
5. **Done.** Add the `design-gallery` fixture and synthetic Chat, All projects, Agent map and Usage mocks. Captured all 60 baseline PNG/tree pairs and 18 gallery scroll PNGs on Windows. [Scene registration](../../../crates/ui/src/design.rs#L77) · [Gallery](../../../crates/ui/src/design.rs#L563) · [Matrix result](checks.txt#L899)

## Checks

Run the capture harness from the worktree root.

~~~powershell
powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1u/capture.ps1
cargo clippy --workspace --all-targets --offline -- -D warnings
~~~

| Check | Result |
| --- | --- |
| `scripts/check-rust.ps1` | Exit 0. Formatting, all-feature Clippy with warnings denied, locked offline build and dependency direction passed. [Output](checks.txt#L5) |
| `cargo test --workspace --offline` | Exit 0. The workspace registered zero Rust tests. [Output](checks.txt#L18) |
| Default-feature Clippy | Exit 0 with warnings denied. [Output](checks.txt#L957) |
| Windows capture matrix | Exit 0. All 60 PNG dimensions, scene keys, theme flags and accessibility roots matched, and the captured trees reported zero warnings. The lowest measured tree text contrast was 5.87:1. The gallery scroll replay passed all 18 checkpoints. [Output](checks.txt#L96) · [Matrix result](checks.txt#L899) |
| Focus and reduced motion | Six keyboard checkpoints passed. Views showed a visible focus ring. With reduced motion the popover was fully opaque 50 ms after Enter and Escape restored focus. [Focus PNG](keyboard-views.png) · [Focus output](checks.txt#L907) · [Reduced-motion output](checks.txt#L945) |
| `git diff --check` | Exit 0. The capture harness also confirmed that the lockfile hash stayed fixed. [Output](checks.txt#L966) |

## Capture review

Workbench uses compact indigo surfaces and a 216 pt project rail. Thread uses rounded plum surfaces and a 252 pt rail. Both use the same synthetic conversation, project, lane, and usage data and switch to a Projects drawer below 680 pt.

| Surface | Workbench | Thread |
| --- | --- | --- |
| Chat | [Light wide](workbench-chat-light-wide.png) · [Dark narrow](workbench-chat-dark-narrow.png) | [Light wide](thread-chat-light-wide.png) · [Dark narrow](thread-chat-dark-narrow.png) |
| All projects | [Light wide](workbench-projects-light-wide.png) · [Dark drawer](workbench-projects-dark-narrow.png) | [Light wide](thread-projects-light-wide.png) · [Dark drawer](thread-projects-dark-narrow.png) |
| Agent map | [Light wide](workbench-agents-light-wide.png) · [Dark narrow](workbench-agents-dark-narrow.png) | [Light wide](thread-agents-light-wide.png) · [Dark narrow](thread-agents-dark-narrow.png) |
| Usage | [Light wide](workbench-usage-light-wide.png) · [Dark narrow](workbench-usage-dark-narrow.png) | [Light wide](thread-usage-light-wide.png) · [Dark narrow](thread-usage-dark-narrow.png) |
| Component gallery | [Light wide](workbench-gallery-light-wide.png) · [High contrast narrow](workbench-gallery-high-contrast-narrow.png) | [Light wide](thread-gallery-light-wide.png) · [High contrast narrow](thread-gallery-high-contrast-narrow.png) |

The baseline files use `<direction>-<screen>-<theme>-<width>.{png,json}`. Each direction has five scenes captured in light, dark and high contrast at 1120 × 760 and 420 × 760 logical points, scale 1. Rune rendered offscreen on Windows 11 build 26300.10075 with AMD Radeon DX12, 60 fps and a fixed 0.25 s capture time. High contrast uses an explicit fixture scene override. The gallery adds a scroll checkpoint at the bottom for both widths and at the middle for narrow. [Scroll replay](gallery-scroll.json) · [Workbench narrow bottom](workbench-gallery-dark-narrow-bottom.png) · [Thread narrow bottom](thread-gallery-dark-narrow-bottom.png)

## Implementation scope

The assistant renderer handles headings, lists, emphasis, inline code and fenced code. Views opens Agent map and Usage. The slash menu exposes Files and Usage. Static controls include unavailable descriptions. The mono token requests platform monospace in the window. The R0 headless entrypoint disables system font loading and uses Rune’s bundled fallback in the captures.

## NEED_FETCH

None. The pinned workspace and fixture build resolved from the offline cache.

## NEEDS_CLAUDE

Run the [upstream PowerShell commands](../../design/references.md#upstream-verification) in a network-enabled session. Review the returned README and release material, official docs and available screenshots. Exercise compatible official builds in disposable environments. Pass when every reference has a documentation permalink, applicable source and asset license, screenshot permalink where available, and either a tagged release with observed behavior or a recorded lack of a compatible artifact.

Show the user both sets of PNGs and record the selected direction in [Open decisions](../../plan/open-decisions.md). R1C remains gated on approval of the four mocks in the chosen direction.
