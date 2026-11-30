# Agent Lens R1U evidence

## Composer picker rework

| Item | Result and implementation |
| --- | --- |
| 1. Permission menu structure | Done. Modes header, Shift+Tab hint, line icons, descriptions and a checked accent row within the raised popover. [pickers.rs:348](../../../crates/ui/src/design/composer/pickers.rs#L348) · [pickers.rs:525](../../../crates/ui/src/design/composer/pickers.rs#L525) |
| 2. Claude mode labels and shortcut | Done. Manual maps to `default`, Edit automatically to `acceptEdits`, Plan to `plan`, and Auto to `auto`. The `bypassPermissions` row is conditional and hidden in the default fixture. The chip displays the active mode. [pickers.rs:93](../../../crates/ui/src/design/composer/pickers.rs#L93) · [pickers.rs:711](../../../crates/ui/src/design/composer/pickers.rs#L711) · [composer.rs:198](../../../crates/ui/src/design/composer.rs#L198) |
| 3. Effort and Ultracode controls | Done. Five effort positions, plus a Claude Ultracode switch that starts off. Both pickers share the controls. [pickers.rs:583](../../../crates/ui/src/design/composer/pickers.rs#L583) · [pickers.rs:655](../../../crates/ui/src/design/composer/pickers.rs#L655) |
| 4. Agent-specific controls | Done. Codex uses Workspace write and Full access presets with effort. Claude shows Ultracode and the composer folds effort into the model chip. [pickers.rs:93](../../../crates/ui/src/design/composer/pickers.rs#L93) · [pickers.rs:348](../../../crates/ui/src/design/composer/pickers.rs#L348) · [composer.rs:198](../../../crates/ui/src/design/composer.rs#L198) |
| 5. Keyboard | Done. Replayed visible focus, arrows, Enter, Shift+Tab, the effort keyboard step, Space on Ultracode and Escape focus return. [pickers.rs:744](../../../crates/ui/src/design/composer/pickers.rs#L744) · [capture.ps1:439](capture.ps1#L439) |
| 6. Permission captures and contrast | Done. Four permission variants and all 36 main-screen PNG/tree pairs were refreshed. Normal and selected descriptions exceeded 4.5:1 in every picker capture. [capture.ps1:423](capture.ps1#L423) |
| 7. Checks and report | Done. Rust checks, locked fixture build and offline workspace test command exited 0. [Verification](#verification) · [checks.txt:5](checks.txt#L5) |
| 8. Model picker structure | Done. Scrollable grouped rows, theme-accent selection and check mark, shared effort and Claude Ultracode, and a combined model and effort chip. [pickers.rs:436](../../../crates/ui/src/design/composer/pickers.rs#L436) · [composer.rs:198](../../../crates/ui/src/design/composer.rs#L198) |
| 9. Agent model groups | Done. Claude Code and Codex have separate badges, recommended defaults and explicit models with descriptions. [pickers.rs:160](../../../crates/ui/src/design/composer/pickers.rs#L160) |
| 10. Cross-agent model picking | Done. An empty chat changes agent in place. A populated chat shows the other-agent hint, opens a new tab on selection and preserves the source transcript, draft and composer settings. [design.rs:157](../../../crates/ui/src/design.rs#L157) · [design.rs:189](../../../crates/ui/src/design.rs#L189) · [capture.ps1:472](capture.ps1#L472) |

All listed models, settings and actions in these scenes are fixture data. Adapter catalogs supply the actual choices later. Live Codex chat belongs to R3A.

## Captures

| Menu | Claude dark | Claude light | Claude high contrast | Codex dark |
| --- | --- | --- | --- | --- |
| Permissions | [PNG](permission-modes-dark-wide.png) | [PNG](permission-modes-light-wide.png) | [PNG](permission-modes-high-contrast-wide.png) | [PNG](permission-modes-codex-dark-wide.png) |
| Models | [PNG](model-picker-dark-wide.png) | [PNG](model-picker-light-wide.png) | [PNG](model-picker-high-contrast-wide.png) | [PNG](model-picker-codex-dark-wide.png) |

[Chat with sidebar](preview-chat-dark-wide.png) · [Chat with sidebar collapsed](preview-chat-dark-wide-collapsed.png) · [Chat comparison](compare-chat-dark.png) · [Files Changed dark comparison](compare-changes-dark.png) · [Files Changed light comparison](compare-changes-light.png)

The six main surfaces use `rune-<screen>-<theme>-<viewport>` filenames and companion accessibility trees. The sizes are 1440 × 900 and 420 × 760. The gallery includes nine additional scroll captures.

| Surface | Wide dark | Narrow dark |
| --- | --- | --- |
| Chat | [PNG](rune-chat-dark-wide.png) | [PNG](rune-chat-dark-narrow.png) |
| Files Changed | [PNG](rune-changes-dark-wide.png) | [PNG](rune-changes-dark-narrow.png) |
| Agent map | [PNG](rune-agents-dark-wide.png) | [PNG](rune-agents-dark-narrow.png) |
| Usage | [PNG](rune-usage-dark-wide.png) | [PNG](rune-usage-dark-narrow.png) |
| All projects | [PNG](rune-projects-dark-wide.png) | [PNG](rune-projects-dark-narrow.png) |
| Component gallery | [PNG](rune-gallery-dark-wide.png) | [PNG](rune-gallery-dark-narrow.png) |

## Verification

The picker contrast audit measured opaque description ink against its nearest painted background in the captured trees.

| Theme | Normal description | Selected description on accent |
| --- | ---: | ---: |
| Light | 5.53:1 | 6.41:1 |
| Dark, including Codex | 6.38:1 | 6.01:1 |
| High contrast | 13.32:1 | 9.46:1 |

### Check results

| Check | Result |
| --- | --- |
| Rust check script | Exit 0. Dependency directions, format, Clippy and locked offline build passed. [Output](checks.txt#L5) |
| Workspace tests | Exit 0. The workspace registered zero Rust tests. [Output](checks.txt#L48) |
| Picker captures and replays | Eight PNGs passed, including Claude and Codex, and the keyboard checks passed. [Contrast](checks.txt#L146) · [Replay](checks.txt#L296) |
| Main screen matrix | 36 PNG/tree pairs, nine gallery scroll checkpoints, sidebar and reduced-motion replays, and three updated comparisons passed. [Matrix](checks.txt#L1017) · [Comparisons](checks.txt#L1073) |
| Narrow model picker | At 420 × 760 the popover fit within the viewport and the accessibility tree had zero warnings. |

Run the complete Windows check and capture harness from the worktree root. Use the supplied main-chat screenshot to regenerate the matching comparison. The focused `-Group Pickers` run covers the eight menu captures and their interaction replays. Use `-Group Matrix` to refresh the main screens, shell replays, and comparisons separately.

~~~powershell
powershell -NoProfile -ExecutionPolicy Bypass -File docs/evidence/r1u/capture.ps1 -ChatReference '<path-to-the-supplied-chat-screenshot>'
~~~

## Reference notes

The Rune shell uses a 44 pt title bar, small pane gaps and rounded neutral surfaces. The supplied main-chat and marked session-list images guided the one-line sidebar, right-aligned prompts and transcript rhythm. The Rune hero images guided Files Changed, and the terminal showcase guided its Terminal tab. The supplied Claude mode image and described model menu guided the two composer pickers. [Direction and tokens](../../design/direction.md) · [Attribution](../../../THIRD_PARTY_NOTICES.md#L3)

~~~text
NEED_FETCH
None.

NEEDS_CLAUDE
None.
~~~
