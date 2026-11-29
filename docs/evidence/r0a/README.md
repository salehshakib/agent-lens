# Agent Lens R0A evidence

## Plan and checklist

1. **Done.** Use Rune in the existing repository and carry forward the extension archive decision. [Decision record](../../plan/open-decisions.md#d3--extension-lifecycle)
2. **Done.** Pin Rune, build the two-crate Windows workspace offline, and use app-owned labels, colors and layout in a thin desktop shell. [Rune pin](../../../Cargo.toml#L10) · [Entrypoint](../../../apps/desktop/src/main.rs#L3) · [Shell](../../../crates/ui/src/lib.rs#L120) · [Palette](../../../crates/ui/src/style.rs#L4)
3. **Done.** Prototype the All projects sidebar, virtualized selectable transcript, multiline composer, inline Files card, and anchored Agent map with a synthetic Stop action. The selected code row keeps focus across a 1120-to-420-point resize. [Sidebar](../../../crates/ui/src/sidebar.rs#L6) · [Virtual rows](../../../crates/ui/src/transcript.rs#L74) · [Composer](../../../crates/ui/src/composer.rs#L9) · [Files card](../../../crates/ui/src/composer.rs#L152) · [Agent map](../../../crates/ui/src/lib.rs#L266)
4. **Needs manual check.** Headless verification covers keyboard routing, multiline text selection, injected paste, synthetic IME preedit, accessibility semantics, reduced motion, and Escape focus return. Native clipboard interoperability, Narrator and real IME composition are pending. [Input and focus evidence](#input-and-focus) · [Manual steps](#needs-manual-check)
5. **Done.** Use the same shell and synthetic fixture state in the window, PNG and tree captures, and scripted replay. The two navigation trees are byte-identical. [Fixture scenes](../../../crates/ui/src/lib.rs#L120) · [Commands](capture.ps1#L30) · [Full output](checks.txt)
6. **Done on Windows.** Record actual native and headless DX12 selection, the first frame, virtualized scroll behavior, forced WARP, and the missing-adapter diagnostic. [GPU and scrolling](#gpu-and-scrolling)
7. **Not done.** macOS Metal and Linux Vulkan runs require their respective runners. [Platform evidence](#gpu-and-scrolling)

## Environment

| Setting | Value |
| --- | --- |
| OS | Windows 11 x64 26H2, build 26300.10075 |
| Toolchain | Rust 1.99.1, host x86_64-pc-windows-msvc, with Clippy and rustfmt |
| SDK and linker | Windows SDK 10.0.26100.0, Visual Studio 2022 Build Tools, MSVC 14.44.35207. The workspace uses the reference app's hybrid CRT flags. |
| Rune | 15041b21d7f9728c9c9284be4871d6c0924f11b9. All eight Rune workspace patches use the same pin. |
| GPU prerequisite | Rune's Windows host uses DX12. This run used the display-driving AMD Radeon(TM) Graphics adapter and explicitly exercised Microsoft Basic Render Driver for software rendering. |
| Fonts | The shell uses Rune's bundled Inter Regular, Medium and SemiBold. The desktop entrypoint disables system font lookup in headless mode, so the tool row's system monospace request falls back to Inter in captures. The normal window can use system monospace. |
| Viewports | Wide 1120 × 760 and narrow 420 × 760 logical points, both at 1.0 device pixels per point. The narrow projects drawer replaces the sidebar below 680 points. |
| Fixture | The `fresh` scene is the fixed starting state for both navigation runs. Fixture rows, token counts, and limits are built in. Rune replays a 60 fps virtual timeline. App state is in memory and uses no provider files, processes, network, or wall clock. |

The proof uses one charcoal palette and one slash command, `/files`. Switching fixture conversations resets the draft and locally added turns.

## Captures

| Scene | 1120 × 760 | 420 × 760 |
| --- | --- | --- |
| Fresh chat | [PNG](fresh-wide.png) · [Element tree](fresh-wide.json) | [PNG](fresh-narrow.png) · [Element tree](fresh-narrow.json) |
| Inline Files card | [PNG](slash-card-wide.png) · [Element tree](slash-card-wide.json) | [PNG](slash-card-narrow.png) · [Element tree](slash-card-narrow.json) |

All four PNG dimensions match the viewport. The fresh trees show initial composer focus. The card appears in the transcript after the `/files` message at both widths. The baseline trees report no key warnings.

## Input and focus

- Keyboard replay enters the [projects drawer](nav-drawer.json), opens Export reliability, reaches [Stop agent](nav-agent-map.json) and confirms the [stopped fixture state](nav-stopped.json). Escape returns focus to the Agent map trigger. The [first](nav-run-1.json) and [second](nav-run-2.json) final trees have the same SHA-256. The [reduced-motion replay](nav-reduced-motion.json) confirms the same focus return with Rune reporting reduced motion enabled.
- The transcript uses 163 virtual rows. Scrolling toward older history changes the mounted range from 149–159 to 137–158, then scrolling down brings back the code row. The code row's complete multiline selection and focus are present [before](transcript-before-resize.json) and [after](transcript-after-resize.json) resizing. The script routes the copy chord to the selection. The CLI headless runtime isolates the OS clipboard, so the native clipboard round trip is a manual check.
- [Synthetic IME preedit](composer-preedit.json) survives Return without sending a message. An [injected two-line paste](composer-pasted.json) retains the newline. Typing slash and pressing Down [focuses the option](composer-command-focused.json), Escape [returns to the draft](composer-command-returned.json), and Enter after selecting `/files` displays the [inline card](composer-inline-card.json).
- The trees include Rune's accessibility tree with named navigation, transcript, composer and dialog elements. The stopped popup reports the disabled action and its reason. Narrator announcements and OS IME candidate handling require the native checks below.

## GPU and scrolling

- **Native Windows.** Rune selected AMD Radeon(TM) Graphics over DX12 and logged that the window surface drew with that adapter. The [first-frame trace](native-first-frame.jsonl) contains a 1120 × 760, scale 1 CPU submission. This is an automated window launch and submission observation.
- **Offscreen Windows.** The four AMD DX12 baselines logged GPU initialization of 593–828 ms and first-frame times of 162–203 ms in this debug build. The 76-frame scroll-to-older checkpoint recorded a CPU p95 of 8.96 ms with one frame over 16.67 ms after the first. The script visits older rows and returns to the tool row. [Command output](checks.txt)
- **Software adapter.** `WGPU_ADAPTER_NAME=Microsoft Basic Render Driver` produced a DX12 CPU adapter and [420 × 760 PNG](warp-fresh-narrow.png) with a 235 ms first frame. An explicitly missing adapter exited 2 and printed the requested name in the error. These probes exercise software rendering and missing-adapter reporting. Recovery after a real hardware-device loss remains unmeasured.
- **Other platforms.** No macOS Metal or Linux Vulkan runner was available. Browser and plugin scope remain pending in the [decision record](../../plan/open-decisions.md).

## Commands and full output

From the repository root with the locked dependency cache available:

~~~powershell
powershell.exe -NoProfile -NonInteractive -File docs/evidence/r0a/capture.ps1
$env:CARGO_NET_OFFLINE = 'true'
cargo build --offline --locked --target-dir target/r0a-clean
~~~

[capture.ps1](capture.ps1) records the exact arguments and exit code for every check and capture in [checks.txt](checks.txt). It runs `cargo fmt --all -- --check`, `cargo clippy --offline --workspace --all-targets -- -D warnings`, and `cargo build --offline --locked` with `CARGO_NET_OFFLINE=true`. All three passed. Formatting produced empty output. The build with an initially empty target directory passed in 2m 55s and preserved the lockfile's SHA-256. [Full cold build output](clean-build.txt)

The [initial online bootstrap](bootstrap-build.txt) reached the pinned Rune Git object and then hit this sandbox's Schannel `SEC_E_NO_CREDENTIALS` error against crates.io. The process was stopped after repeated retries. Claude populated the dependency cache and generated `Cargo.lock` outside the sandbox. All subsequent Cargo checks used the offline cache and the same lockfile. The Rune API references came from the pinned local checkout because Context7 MCP was unavailable.

`git diff --check` passed with empty output.

## Needs manual check

Start the normal app from the repository root with `cargo run --offline --locked`.

1. **Native window and clipboard.** Open Export reliability in **All projects**. Scroll up past the long **Read export/retry.rs** row and back. Drag across at least two code lines, press Ctrl+C, click the composer and press Ctrl+V. Verify indentation, line breaks and caret position. Press Shift+Enter in the composer and check that it inserts a newline.
2. **Keyboard and reduced motion.** Use Tab and Shift+Tab to navigate the project list, transcript, composer, commands and Agent map. Type `/`, press Down, then Enter to open the Files card. Open Agent map from its trigger and press Escape. Verify a visible focus indicator returns to Agent map. Repeat after turning off **Settings → Accessibility → Visual effects → Animation effects**.
3. **Screen reader.** Press Win+Ctrl+Enter to start Narrator. Navigate the project sidebar, transcript and composer by keyboard. Open Agent map and confirm the dialog name, button names, the status change after Stop agent, and the announcement after Escape returns to the trigger.
4. **Real IME.** Select Microsoft Japanese IME in Hiragana mode. In the composer type `nihon`, press Space to choose a conversion and Enter to commit. Verify that composition commits without sending. Repeat with Escape during composition and check that it cancels composition. Confirm the IME candidate window follows the composer caret.
5. **DPI change.** Open Export reliability. Tab to the code in **Read export/retry.rs** and select two lines. Move the window from a 100% display to a 150% display and back. Confirm focus, selection, scroll position, popup anchoring and readable text after each move.

## Files added

- Workspace configuration — `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml`.
- Desktop and UI — `apps/desktop/Cargo.toml`, `apps/desktop/src/main.rs`, `crates/ui/Cargo.toml`, `crates/ui/src/lib.rs`, `crates/ui/src/style.rs`, `crates/ui/src/sidebar.rs`, `crates/ui/src/transcript.rs`, `crates/ui/src/composer.rs`.
- Evidence scripts and logs in this directory — `README.md`, `capture.ps1`, `navigation.json`, `transcript-interaction.json`, `composer-interaction.json`, `bootstrap-build.txt`, `checks.txt`, `clean-build.txt`, `native-first-frame.jsonl`.
- Baseline artifacts — `fresh-wide.png`, `fresh-wide.json`, `fresh-narrow.png`, `fresh-narrow.json`, `slash-card-wide.png`, `slash-card-wide.json`, `slash-card-narrow.png`, `slash-card-narrow.json`, `warp-fresh-narrow.png`.
- Checkpoint trees — `nav-drawer.json`, `nav-agent-map.json`, `nav-stopped.json`, `nav-run-1.json`, `nav-run-2.json`, `nav-reduced-motion.json`, `transcript-latest.json`, `transcript-older.json`, `transcript-before-resize.json`, `transcript-after-resize.json`, `composer-preedit.json`, `composer-pasted.json`, `composer-command-focused.json`, `composer-command-returned.json`, `composer-inline-card.json`.

Modified `.gitignore` for `/target/` and updated the verified boxes in the [R0A implementation checklist](../../plan/implementation/r0-implementation.md#r0a).
