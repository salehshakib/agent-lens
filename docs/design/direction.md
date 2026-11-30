# Agent Lens desktop design directions

Both candidates open into Chat. The transcript sits above a multiline composer, with conversation tabs and a Views control above it. All projects, Agent map and Usage preserve the current conversation as context. At widths below 680 logical points the sidebar becomes a Projects drawer. The conversation and composer keep the available width.

## Workbench

A compact reading lane for people switching between active runs. The persistent project list provides a stable left edge. Square corners and aligned evidence rows make tool outcomes easy to scan. The selected conversation and disclosure controls use indigo.

| Decision | Workbench |
| --- | --- |
| Density and grid | 4 / 8 / 12 / 20 pt spacing. 216 pt project rail. Chat column capped at 676 pt. |
| Type | Inter body at 14 pt, metadata at 12 pt, section headings at 16 pt and conversation title at 20 pt. Monospace for code and recorded patches. |
| Light | Canvas `#F5F6FA`, panel `#EAEDF6`, surface `#FFFFFF`, text `#171F31`, muted `#46536D`, accent `#3646A1`. |
| Dark | Canvas `#131822`, panel `#1B2230`, surface `#232C3D`, text `#EDF0F9`, muted `#B6C2D9`, accent `#B8C4FF`. |
| Edges and elevation | 4 pt corners. Borders separate ordinary surfaces. Floating panels use a compact 14 pt shadow. |
| Motion | 120 ms opacity transition for disclosure. Reduced motion snaps to the final state. |

## Thread

A more generous reading lane for reviewing a long conversation. A wider sidebar makes room for context labels. Rounded surfaces and a wider measure give prompts and replies a clear rhythm. Plum marks selection, with separate colors and labels for agent outcomes.

| Decision | Thread |
| --- | --- |
| Density and grid | 6 / 10 / 16 / 26 pt spacing. 252 pt project rail. Chat column capped at 728 pt. |
| Type | Inter body at 15 pt, metadata at 12 pt, section headings at 17 pt and conversation title at 23 pt. Monospace for code and recorded patches. |
| Light | Canvas `#FBF7F5`, panel `#F2E9E9`, surface `#FFFCFA`, text `#302634`, muted `#605063`, accent `#773456`. |
| Dark | Canvas `#1B1720`, panel `#271D2B`, surface `#302537`, text `#F8EEF2`, muted `#D5BACD`, accent `#F5ACD1`. |
| Edges and elevation | 12 pt corners. Borders separate ordinary surfaces. Floating panels use a 26 pt shadow. |
| Motion | 160 ms opacity transition for disclosure. Reduced motion snaps to the final state. |

## Shared behavior

High contrast uses white text on near-black surfaces, bright semantic inks, a 3 pt yellow focus ring and no shadow. The two candidates keep their own spacing, type scale and layout in this mode. Selected and disabled controls retain readable labels. Diff additions and removals carry signs, and agent state colors accompany text labels.

The fixture compares both candidates on identical conversation, project, agent and usage data. Choose the direction by comparing transcript density, project scanning and narrow-width reading. The approval record belongs in [Open decisions](../plan/open-decisions.md) after user review. [Desktop UI](../plan/08-ui.md) · [Rendered evidence](../evidence/r1u/README.md)
