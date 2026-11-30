# R1U interaction references

Agent Lens starts from a Claude Code-style conversation. Secondary views inspect the same session and return the reader to their prior place in Chat. [Desktop UI](../plan/08-ui.md)

The local OpenCode (Rune) clone at `b4e92f0c3bd1325ad21b1b1947d994d267a8ac87` supplied its README, release instructions, license and two screenshots. The other entries are leads from the R1U reference table and known interaction patterns. Direct upstream review and published-build verification are pending. This document records interaction ideas and uses links for attribution to the original materials. [R1U reference table](../plan/implementation/r1-implementation.md#r1u)

## Transcript

- **Adopt.** Rune’s unboxed assistant prose and bounded code blocks preserve reading rhythm. The Codex density lead suggests keeping execution markers compact between longer turns. Give user and assistant distinct labels and render Markdown structure. [Rune terminal screenshot][rune-terminal] · [Codex sources](#sources-and-licenses)
- **Reject.** A persistent workspace or terminal split would shrink Chat and make it harder to reflow at the drawer width. Keep investigation behind Views. [Rune terminal screenshot][rune-terminal] · [OpenHands workspace lead](#sources-and-licenses)

## Tool and agent rows

- **Adopt.** OpenCode’s folded-call and Codex’s execution-row leads suggest a disclosure with verb, target and outcome available before expansion. Add the lane name and a text status to agent rows. Keep a stable focus target for each disclosure. [OpenCode and Codex sources](#sources-and-licenses)
- **Reject.** Default expansion of every action and observation would interrupt the conversation. A summary stays at its observed position when the related result or child arrives later. Unknown and partial results get their own labels. [OpenHands and OpenCode sources](#sources-and-licenses)

## Diffs

- **Adopt.** Rune’s file-and-patch view shows visible line numbers and marks for additions and removals. Zed’s inline review lead brings the patch to the relevant turn. Use a compact unified patch with the path and explicit addition and removal marks. [Rune light hero][rune-hero] · [Zed sources](#sources-and-licenses)
- **Reject.** A side-by-side patch inside the transcript would divide the narrow reading area. A recorded patch gets its own evidence action because the current file can change. [Rune light hero][rune-hero] · [Agent Lens file actions](../plan/05-subagents-and-files.md#files-view)

## Composer and slash menu

- **Adopt.** Rune keeps the draft at the bottom and puts mode, model and effort close to the input. Use the OpenCode and Kilo picker leads to scope these labels. The keyboard-openable slash menu shows each command’s result, and Escape leaves the draft intact. [Rune light hero][rune-hero] · [OpenCode and Kilo sources](#sources-and-licenses)
- **Reject.** A generic Plan/Act toggle would imply execution authority before the selected adapter has established it. Expose modes according to the selected adapter’s capabilities. [Cline and Kilo sources](#sources-and-licenses)

## Status line

- **Adopt.** Codex’s status line and Cline’s context bar suggest stable positions for short values. Show model, effort and context, then the independently available 5-hour and weekly quota windows. Let these labels wrap at narrow width. [Codex and Cline sources](#sources-and-licenses)
- **Reject.** A bare gauge or an aggregate percentage hides the unit and scope. Include numeric text and visible labels for unreported or stale values. [Cline sources](#sources-and-licenses) · [Agent Lens usage rules](../plan/06-usage-and-limits.md)

## All projects sidebar

- **Adopt.** Rune keeps the selected session, search and new-session actions together. T3 Code is the lead for scanning Claude Code and Codex sessions together, and Goose and opcode are the history and project browser leads. Group by project and recency, show provider and profile, and carry selection into the drawer. [Rune terminal screenshot][rune-terminal] · [T3 Code, Goose and opcode sources](#sources-and-licenses)
- **Reject.** A flat or provider-first list would fragment mixed-provider work in one repository. Keep global account and settings actions separate from the project’s history. [T3 Code and Goose sources](#sources-and-licenses)

## Agent map

- **Adopt.** Vibe Kanban is the lead for scanning several active runs, and Zed’s thread view suggests a direct route to transcript detail. Show the root and verified children with text status and an exact Open transcript action where available. [Vibe Kanban and Zed sources](#sources-and-licenses)
- **Reject.** Columns organized by run state would obscure the parent and launch relationship. Preserve the connection to the spawning lane in both wide and narrow layouts. [Vibe Kanban sources](#sources-and-licenses) · [Agent Lens map](../plan/08-ui.md#agent-map-and-agent-detail)

## Approvals

- **Adopt.** Codex approvals and Cline approval cards suggest keeping the operation close to its decision. A scoped card identifies the target with separately named Allow and Deny controls. Keep the card at the point where the proposal appeared. [Codex and Cline sources](#sources-and-licenses)
- **Reject.** A general confirmation with only the provider name can authorize the wrong operation. Keep permission mode separate from the individual decision and show a reason for unavailable actions. [Codex and Cline sources](#sources-and-licenses)

## Usage

- **Adopt.** The opcode dashboard suggests project and session drill-down, and Cline’s context bar suggests a compact glance. The inline card gives the scope, observed tokens, context and independent quota windows. Put full detail under Views. [opcode and Cline sources](#sources-and-licenses)
- **Reject.** A cost-led summary or a gauge without reset or provenance obscures what Agent Lens observed. Keep local token totals, context fill and profile quota windows distinct, including unavailable values. [opcode and Cline sources](#sources-and-licenses) · [Agent Lens usage detail](../plan/08-ui.md#usage-detail)

## Sources and licenses

| Reference | Primary sources for the interaction notes | Review and license |
| --- | --- | --- |
| OpenCode | [README](https://github.com/anomalyco/opencode#readme), [docs](https://opencode.ai/docs/), [releases](https://github.com/anomalyco/opencode/releases) | Pending direct review. [License](https://api.github.com/repos/anomalyco/opencode/license). |
| OpenCode (Rune) | [Pinned README](https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/README.md), [light hero][rune-hero], [terminal screenshot][rune-terminal], [pinned release docs](https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/docs/releasing.md), [releases](https://github.com/anomalyco/opencode-rune/releases) | Local source and both screenshots reviewed. Repository license MIT, copyright 2026 Anomaly. Separate screenshot redistribution terms and release behavior unverified. [Pinned license](https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/LICENSE). |
| Codex | [README](https://github.com/openai/codex#readme), [CLI docs](https://developers.openai.com/codex/cli/), [releases](https://github.com/openai/codex/releases) | Pending direct review. [License](https://api.github.com/repos/openai/codex/license). |
| Zed | [README](https://github.com/zed-industries/zed#readme), [agent panel docs](https://zed.dev/docs/ai/agent-panel), [releases](https://github.com/zed-industries/zed/releases) | Pending direct review. Check component-specific terms. [License](https://api.github.com/repos/zed-industries/zed/license). |
| OpenHands | [README](https://github.com/OpenHands/OpenHands#readme), [docs](https://docs.openhands.dev/), [releases](https://github.com/OpenHands/OpenHands/releases) | Pending direct review. Check component-specific terms. [License](https://api.github.com/repos/OpenHands/OpenHands/license). |
| T3 Code | [README](https://github.com/pingdotgg/t3code#readme), [project site](https://t3.codes/), [releases](https://github.com/pingdotgg/t3code/releases) | Pending direct review. [License](https://api.github.com/repos/pingdotgg/t3code/license). |
| Cline | [README](https://github.com/cline/cline#readme), [docs](https://docs.cline.bot/), [releases](https://github.com/cline/cline/releases) | Pending direct review. [License](https://api.github.com/repos/cline/cline/license). |
| Goose | [README](https://github.com/aaif-goose/goose#readme), [docs](https://block.github.io/goose/docs/), [releases](https://github.com/aaif-goose/goose/releases) | Pending direct review. [License](https://api.github.com/repos/aaif-goose/goose/license). |
| Vibe Kanban | [README](https://github.com/BloopAI/vibe-kanban#readme), [docs](https://vibekanban.com/docs), [releases](https://github.com/BloopAI/vibe-kanban/releases) | Pending direct review. [License](https://api.github.com/repos/BloopAI/vibe-kanban/license). |
| Kilo | [README](https://github.com/Kilo-Org/kilocode#readme), [docs](https://kilo.ai/docs), [releases](https://github.com/Kilo-Org/kilocode/releases) | Pending direct review. [License](https://api.github.com/repos/Kilo-Org/kilocode/license). |
| opcode | [README and screenshots](https://github.com/winfunc/opcode#readme), [releases](https://github.com/winfunc/opcode/releases) | Pending direct review. [License](https://api.github.com/repos/winfunc/opcode/license). |

## Upstream verification

Run this in a network-enabled PowerShell session to retrieve links and license metadata for each project’s README, repository license and official releases. Open the displayed links.

~~~powershell
$projects = @(
    'anomalyco/opencode', 'anomalyco/opencode-rune', 'openai/codex',
    'zed-industries/zed', 'OpenHands/OpenHands', 'pingdotgg/t3code',
    'cline/cline', 'aaif-goose/goose', 'BloopAI/vibe-kanban',
    'Kilo-Org/kilocode', 'winfunc/opcode'
)
foreach ($project in $projects) {
    $api = "https://api.github.com/repos/$project"
    $readme = Invoke-RestMethod "$api/readme"
    $license = Invoke-RestMethod "$api/license"
    $releases = Invoke-RestMethod "$api/releases?per_page=3"
    [pscustomobject]@{
        Project = $project
        Readme = $readme.html_url
        License = $license.license.spdx_id
        LicenseSource = $license.html_url
        Releases = @($releases.html_url)
    }
}
~~~

Open the documentation and screenshots linked above or from each upstream README. Exercise the official build where a compatible artifact is available, using a disposable user environment and synthetic project data. The review passes when each lead has a documentation permalink, a screenshot permalink where available, applicable source and asset license terms, and a release tag and platform with a concrete observed behavior. Record source evidence against each confirmed adoption or rejection. Record missing compatible releases or unclear license terms against the affected project.

[rune-hero]: https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/docs/assets/app-hero-light.png
[rune-terminal]: https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/docs/assets/showcase-terminal.png
