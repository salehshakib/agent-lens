# Agent Lens R1U evidence

## Checklist

1. **Done.** Reviewed the OpenCode Rune hero, terminal and appearance PNGs, the supplied chat and session-list screenshots, and desktop layout, file review and theme code. [Reference notes](#reference-notes) · [Attribution](../../../THIRD_PARTY_NOTICES.md#L3)
2. **Done.** Replaced the two earlier directions and captures with one neutral direction in light, dark and high contrast. Updated the comparison and approval text. [direction.md:3](../../design/direction.md#L3) · [tokens.rs:59](../../../crates/ui/src/tokens.rs#L59) · [r1-implementation.md:70](../../plan/implementation/r1-implementation.md#L70) · [08-ui.md:89](../../plan/08-ui.md#L89)
3. **Done.** Built the title-bar tabs, sidebar, chat header and token ring, expandable transcript sections, syntax and check cards, and composer. Retained Agent map, tokens and limit Usage, and All projects. [chrome.rs:167](../../../crates/ui/src/design/chrome.rs#L167) · [design.rs:434](../../../crates/ui/src/design.rs#L434) · [design.rs:463](../../../crates/ui/src/design.rs#L463) · [design.rs:645](../../../crates/ui/src/design.rs#L645) · [design.rs:697](../../../crates/ui/src/design.rs#L697) · [composer.rs:229](../../../crates/ui/src/design/composer.rs#L229)
4. **Done.** Built Files Changed with a Git tree, split patch and Terminal tab. At 420 pt it uses a unified patch and a title-bar control to switch between chat and files. [workspace.rs:151](../../../crates/ui/src/design/workspace.rs#L151) · [workspace.rs:297](../../../crates/ui/src/design/workspace.rs#L297) · [workspace.rs:497](../../../crates/ui/src/design/workspace.rs#L497) · [workspace.rs:596](../../../crates/ui/src/design/workspace.rs#L596)
5. **Done.** Captured all six surfaces at 1440 × 900 and 420 × 760 in light, dark and high contrast. Generated the attached-chat comparison and both hero comparisons. [capture.ps1:185](capture.ps1#L185) · [checks.txt:595](checks.txt#L595) · [checks.txt:651](checks.txt#L651)
6. **Done.** Rust checks, offline workspace tests, the Windows matrix, keyboard focus, reduced motion and gallery scroll passed. Minimum measured text contrast was 5.05:1. [checks.txt:5](checks.txt#L5) · [checks.txt:77](checks.txt#L77) · [checks.txt:145](checks.txt#L145) · [checks.txt:603](checks.txt#L603)
7. **Done.** Recorded each checklist result, the check output and handoff blocks in this evidence report. [Checks](#checks) · [Handoff](#handoff)
8. **Done.** The sidebar toggle stays visible in both states. Session rows use a single line, filled badges, aligned running, unread and attention indicators, and a selected-row accent. Enter collapses and restores the pane with focus on the toggle. [chrome.rs:167](../../../crates/ui/src/design/chrome.rs#L167) · [chrome.rs:407](../../../crates/ui/src/design/chrome.rs#L407) · [chrome.rs:497](../../../crates/ui/src/design/chrome.rs#L497) · [chrome.rs:544](../../../crates/ui/src/design/chrome.rs#L544) · [checks.txt:101](checks.txt#L101)
9. **Done.** Rendered the Agent Lens eye and bundled IBM Plex Mono. The composer shows Auto and offers all five requested Claude Code permission modes. [chrome.rs:74](../../../crates/ui/src/design/chrome.rs#L74) · [design.rs:183](../../../crates/ui/src/design.rs#L183) · [composer.rs:118](../../../crates/ui/src/design/composer.rs#L118) · [Permission menu PNG](permission-modes-dark-wide.png)

## Captures

[Dark chat with sidebar](preview-chat-dark-wide.png) · [Dark chat with sidebar collapsed](preview-chat-dark-wide-collapsed.png) · [Claude Code permission menu](permission-modes-dark-wide.png)

| Surface | Wide dark | Narrow dark |
| --- | --- | --- |
| Chat | [PNG](rune-chat-dark-wide.png) | [PNG](rune-chat-dark-narrow.png) |
| Files Changed | [PNG](rune-changes-dark-wide.png) | [PNG](rune-changes-dark-narrow.png) |
| Agent map | [PNG](rune-agents-dark-wide.png) | [PNG](rune-agents-dark-narrow.png) |
| Usage | [PNG](rune-usage-dark-wide.png) | [PNG](rune-usage-dark-narrow.png) |
| All projects | [PNG](rune-projects-dark-wide.png) | [PNG](rune-projects-dark-narrow.png) |
| Component gallery | [PNG](rune-gallery-dark-wide.png) | [PNG](rune-gallery-dark-narrow.png) |

Each `rune-<screen>-<theme>-<viewport>` capture has a companion accessibility tree. Theme names are `light`, `dark` and `high-contrast`. The gallery has nine additional scroll captures.

[Chat comparison](compare-chat-dark.png) · [Files Changed dark comparison](compare-changes-dark.png) · [Files Changed light comparison](compare-changes-light.png)

## Checks

| Check | Result |
| --- | --- |
| `scripts/check-rust.ps1` | Exit 0. Formatting, dependency direction, all-features Clippy and locked offline build passed. [Output](checks.txt#L5) |
| `cargo test --workspace --offline` | Exit 0. The workspace registered zero Rust tests. [Output](checks.txt#L18) |
| Locked offline fixture build | Exit 0. [Output](checks.txt#L90) |
| Windows capture matrix | 36 PNG/tree pairs with matching dimensions and zero tree warnings. All nine gallery scroll checkpoints passed. [Output](checks.txt#L127) · [Matrix result](checks.txt#L595) |
| Contrast | Minimum 5.05:1 for opaque text against a solid fill. Minimum code and diff palette ratio was 5.46:1. [Output](checks.txt#L77) |
| Keyboard and reduced motion | Sidebar opens, collapses and restores. Narrow keyboard focus returns to Views after Escape. The reduced-motion menu reached full opacity by the opening checkpoint. [Sidebar replay](checks.txt#L101) · [Focus replay](checks.txt#L603) · [Reduced-motion replay](checks.txt#L641) |
| Comparisons and lockfile | Three comparisons generated. Cargo.lock hash unchanged. [Output](checks.txt#L651) |
| Final spot checks | Default-feature Clippy and diff whitespace checks passed. Click replays exposed all five permission modes and the terminal transcript. [Output](checks.txt#L656) |

The shell, conversation and workspace are synthetic R1U fixtures. The microphone and other controls requiring external services are shown as fixture controls. The standalone Windows capture command is:

~~~powershell
powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1u/capture.ps1 -ChatReference '<path-to-the-supplied-chat-screenshot>'
~~~

## Reference notes

Reviewed the read-only OpenCode Rune checkout's dark and light hero, terminal and appearance PNGs. At the reference's 2× scale the shell uses a 44 pt title bar, roughly 8 pt pane gutters, rounded panes, 28 pt control rows and 14 pt conversation text with 22 pt leading. The sidebar sits on the window canvas. The composer places its controls along the bottom of a raised surface. Split review uses a file tree and aligned old and new lines.

Source reviewed in the checkout included `shell/view/{chrome,titlebar,header,session,composer}.rs`, `shell/view/sidebar/rows.rs`, `crates/opencode-ui/src/{palette,panel_chrome,style,themes}.rs`, and `apps/desktop/assets/theme.json`. The supplied main-chat image guides chat. The marked session screenshot guides the one-line list and its status column. The hero images guide Files Changed, and the terminal showcase guides the Terminal tab.

## Handoff

~~~text
NEED_FETCH
None.

NEEDS_CLAUDE
None.
~~~
