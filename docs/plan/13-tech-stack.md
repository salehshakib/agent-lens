# 13. Tech stack, builds, and packaging

[← 12](12-accounts.md) · [Plan index](README.md) · [14 →](14-security.md)

## Rendering and toolkit

Rune is the recommended framework to prove in R0. The inspected Rune revision documents native windows via winit, retained rendering, GPU composition, IME and AccessKit integration. Its renderer documents D3D12 with WARP fallback on Windows, Vulkan on Linux and Metal on macOS. Rune also has a WebGPU browser target. The browser cannot directly start or inspect local provider CLIs and their profiles as the desktop runtime can. Browser distribution would need a separate trust and transport design. R0 measures behavior on Windows and exercises macOS/Linux before platform promises are made. [Framework decision](open-decisions.md#d1--desktop-gui-framework) · [Rune architecture at the inspected revision](https://github.com/anomalyco/rune/blob/15041b21d7f9728c9c9284be4871d6c0924f11b9/ARCHITECTURE.md)

Pin one known-good Rune `dev` commit for every Rune dependency and the revision-matched workspace-level Cargo patches documented by that checkout. Start the evaluation from `15041b21d7f9728c9c9284be4871d6c0924f11b9`, the Rune checkout used by the inspected OpenCode Rune snapshot. Exact production pins depend on R0. The local README calls Rune pre-release, making upgrade regressions, patched dependencies and Windows packaging part of the gate. Record the Rust toolchain, lockfile policy and build commands together after proving a clean checkout. [Rune dependency guidance](https://github.com/anomalyco/rune/blob/15041b21d7f9728c9c9284be4871d6c0924f11b9/README.md) · [OpenCode workspace manifest](https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/Cargo.toml)

Build original Agent Lens components over the Rune candidate and evaluate its toolkit for editable text, popovers, menus, selectable Markdown, list virtualization and diff presentation. The native shell and transcript render without Electron or Chromium. Use app-owned theme tokens and verify screen-reader names, focus order, high contrast, reduced motion, clipboard and IME on supported platforms. Keep adapters, model and runtime independent of Rune so the UI candidate can be replaced without reworking provider state.

## Runtime and local data

| Layer | Proposed implementation and proof |
| --- | --- |
| Workspace | Cargo workspace, locked dependency graph, native binaries and downward dependencies from app and feature crates. Use the R0 proof to select the Rust stable toolchain and platform targets. [Workspace boundaries](07-architecture.md#workspace-and-dependencies) |
| Async and processes | Tokio for native process stdio, cancellation and scheduling. Keep the UI thread separate. Use bounded blocking work and isolate native process tree and terminal APIs in `crates/platform`. Prove Windows Job Object ownership and OS-specific alternatives independently. |
| Parsing and watching | Serde JSON for typed envelopes and allowlisted projections. Start with native watch hints through a candidate such as `notify` plus independent polling and positional byte tail reads. Verify Windows rename, reparse, file sharing and watcher semantics with fixture writers. |
| Storage | SQLite through a candidate such as `rusqlite` for app-owned metadata, source cursors and bounded aggregates. Start with a single writer and ordered transactions, version migrations and crash-replay checks. Verify the packaging implications of the SQLite build. No opens of live provider databases are needed for normal operation. |
| Local settings and cache | Place user-level preferences and metadata in platform app data, cache under the platform cache directory, and transient files in app-owned temp. Resolve native directories with a candidate such as `directories`. Keep defaults and migrations versioned. Never repurpose a provider home as the Agent Lens database. [Privacy](14-security.md) |
| Extensibility | Compiled, independently scoped feature crates and Rust provider adapters. If approved, evaluate strict built-in Luau presentation plugins with a versioned capability contract, release embedding, and dev-only hot reload. Defer third-party execution until its scope is decided. |

These are implementation candidates. Their versions, build footprint, accessibility coverage and operating-system behavior have not been verified for Agent Lens.

## Build profiles and headless verification

| Profile | Proposed use |
| --- | --- |
| `dev` | Debug symbols, incremental app builds and headless tooling. Use for runtime and UI debugging. |
| `dev-fast` | Inherit development behavior and reduce debug emission. Compare actual clean and incremental link times, compiler memory and binary size before tuning codegen units or package optimization. |
| `release-quick` | Optimized smoke and packaging iterations. Compare with the release configuration to catch profile-specific behavior. |
| `perf` | Optimized binary with usable profiling symbols for startup, long transcripts, frame pacing and cancellation latency. |
| `release` | Locked, optimized distribution build. Choose thin LTO or another setting from measurements and keep signing inputs traceable to the built commit. |

Keep optional plugins, story scenes and tooling out of the initial release build unless required. Measure on Windows MSVC first. Compare linker or build-cache options against the actual workspace before recommending them. Use OpenCode Rune's profile separation and fast-build scripts as references, then set Agent Lens performance baselines from its own shell and fixtures. [OpenCode fast builds](https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/docs/fast-builds.md)

Provide an app fixture mode using synthetic or scrubbed local data, a fixed clock, controlled viewport/theme and isolated app/config roots. Keep it offline and side-effect free. Once implemented, exercise the same shell composition with Rune's `--snap` PNG, `--tree` element tree and `--script` input playback. Inspect screenshots for layout and glyph issues, inspect trees for semantic roles/focus, and replay keyboard, pointer, sidebar, approval-card and agent-popup flows. Verify fixture mode starts with discovery and process handles disabled. Toolkit headless entrypoints can skip native readiness callbacks, so fixture initialization belongs in explicit app setup. Run native manual checks for GPU backends, screen readers, IME, file pickers, system notifications, authentication and OS process cleanup. [Rune examples](https://github.com/anomalyco/rune/blob/15041b21d7f9728c9c9284be4871d6c0924f11b9/examples/README.md) · [Verification gates](15-milestones.md)

## Packaging and update

| Platform | Proposed first package and update path |
| --- | --- |
| Windows 11 x64 | Signed, per-user installer EXE, Start menu entry and registered uninstall. Ship the native app and its approved runtime/relay assets. Use separate signed update payloads when R4 proves the update path. Measure startup and scan overhead before considering an EXE/DLL split. |
| macOS | Signed and notarized `.app` distributed in a DMG. Verify arm64 first and scope Intel support through the release decision. Use signed update packages after proving staged install and rollback. |
| Linux | Verify x64 AppImage first on a stated distro/glibc baseline and exercise Wayland/X11 as applicable. Consider DEB/RPM and arm64 when supported. Use signed release downloads or package-manager updates. |

Use the release candidate to verify clean per-user install, restart, an upgrade that preserves versioned app state, rollback or recovery after interrupted update, and uninstall without altering provider homes. Keep provider CLI binaries external and let each user install and authenticate their own. Inspect the exact deliverables for runtime files, license and third-party notices, icon, version and artifacts that must stay out of a public package. [OpenCode release reference](https://github.com/anomalyco/opencode-rune/blob/b4e92f0c3bd1325ad21b1b1947d994d267a8ac87/docs/releasing.md) · [R4 implementation](implementation/r4-implementation.md)

Start with user-visible manual downloads. For approved Windows and macOS automatic updates, use a separate release channel and signed metadata that binds version, platform, architecture, payload URL, digest and signing identity. Download to staging, verify before execution, and switch versions only after the owned processes and app state are ready. Retain a verified rollback copy or an installer recovery route. Reject wrong publisher, target, version or digest. Use protected signing/publishing jobs and keep build jobs separate from credentials. Disable update checks in fixtures. Keep update traffic separate from the offline observation path. Linux update automation beyond package managers requires its own packaging proof. [Release choices](open-decisions.md#d7--release-packaging-and-updates)
