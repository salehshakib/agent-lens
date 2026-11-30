# Agent Lens desktop direction

Agent Lens uses one neutral, chat-first design informed by the OpenCode Rune desktop. A slim Windows title bar holds session tabs and workspace actions. The session rail sits on the window canvas. Each open pane has a rounded, solid surface with an 8 pt gutter. Chat gives the transcript and composer a shared reading measure. Files Changed opens alongside chat on a wide window and becomes a separate surface at narrow widths.

| Token | Light | Dark | High contrast |
| --- | --- | --- | --- |
| Window | `#F7F7F7` | `#0A0A0A` | `#000000` |
| Pane | `#FDFDFD` | `#171717` | `#0B0B0B` |
| Raised | `#F2F2F2` | `#222222` | `#161616` |
| Selected | `#E8E8E8` | `#2D2D2D` | `#292929` |
| Text | `#171717` | `#F5F5F5` | `#FFFFFF` |
| Muted text | `#616161` | `#A4A4A4` | `#DDDDDD` |
| Focus | `#2449B8` | `#9BB5FF` | `#FFF46B` |

- Use 4, 8, 12 and 24 pt steps. The title bar is 44 pt, the sidebar is 242 pt, and reading content is capped at 696 pt. The sidebar opens as a drawer below 768 pt.
- Use 6 pt corners for controls and 12 pt for panes and the composer. Floating controls use a soft shadow. High contrast removes the shadow and uses a 3 pt focus stroke. Light and dark use 2 pt focus strokes.
- Use bundled Inter for 12 pt metadata, 14 pt body, and 15 and 17 pt headings. The transcript uses 22 pt leading. Code and terminal output use bundled IBM Plex Mono. Highlighted code uses separate keyword, literal and type colors.
- Session rows use a single line and retain agent and project names in their accessible descriptions. Claude Code uses a white C on #A62557 and Codex a white X on #0D6979. A blue ring marks running, an ink dot marks finished and unread, and an amber diamond marks needs attention. The selected row uses a raised fill and a left accent. Diff lines carry signs and line numbers.
- Menus fade in over 150 ms and appear immediately when reduced motion is enabled. Session header and Usage display tokens and sampled capacity. The composer shows permission mode and combines the model name and effort in one chip.

## Composer pickers

The permission picker pairs each mode with a line icon and a description. The model picker groups models by agent and puts the current agent first. The selected row uses the theme accent, a check mark, and its own description ink. Scroll the model list independently of the shared effort controls below it. Claude Code has an Ultracode switch in both pickers.

Selecting another agent in an empty chat changes its identity in place. A chat with history opens a new tab for the other agent and keeps its original transcript and settings. The R1U scenes use fixture catalogs. The adapter catalogs and live Codex chat are later plan items.

[Source tokens](../../crates/ui/src/tokens.rs) · [Rendered evidence](../evidence/r1u/README.md)
