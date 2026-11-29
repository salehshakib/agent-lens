# R4 implementation — Desktop packaging and distribution

[← R3](r3-implementation.md) · [Plan index](../README.md) · [R5 →](r5-implementation.md)

R4 produces reproducible native releases for Windows first, then macOS and Linux. Each phase has one owner. Build and verify a distribution candidate after R2/R3 acceptance on the supported version matrix. Release tooling can be prototyped earlier after the relevant packaging and signing choices are approved. Treat the [tech stack](../13-tech-stack.md) and [open decisions](../open-decisions.md) as gates on choices of release formats, channels and update mechanism.

## R4A

**Windows 11 x64 installation.** Own per-user Windows install packaging.

- [ ] Build a versioned per-user desktop installer and portable development handoff where approved. Keep executable, config/data and provider homes distinct. Verify shortcuts, launch identity, uninstall registration and recovery from an interrupted installation.
- [ ] Build with the approved release profile and inspect the exact shipped payload. Include the project license, approved brand/icon assets and notices. Exclude provider binaries, fixture tooling, sample account data and developer configuration. Measure install size and clean first launch before considering extra launcher layers.
- [ ] Sign official Windows packages and binaries with the approved release identity. Record version, architecture and checksums for the exact artifacts that pass verification. Identify the installed CLI as a separate prerequisite via the support page/onboarding.
- [ ] Keep uninstall safe for provider data. Offer app data handling as an explicit user choice and respect files owned by other installs.

**Verify.** In a clean Windows 11 x64 non-admin environment, inspect signing and install, launch, upgrade and uninstall end-to-end. Verify startup both with and without installed provider CLIs, path/shortcut correctness, separate profiles and no credential/provider files inside artifacts. Check that an interrupted replacement preserves a usable prior install.

**Codex work order.**
- Branch and worktree: `r4/phase-a` · `../agent-lens-wt-r4a`
- Depends on: R2 and R3 accepted on the supported version matrix
- Owns: per-user Windows installer packaging, payload inspection and signing scripts; must not edit: app runtime crates
- Prefetch: packaging tool crates or tools chosen in the approved release format, none confirmed yet; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: building the installer, signing with the release identity, and the clean Windows 11 x64 non-admin install, upgrade, interrupted-install and uninstall run; Codex writes the scripts and checklists
- User gate: user approves the release format, brand/icon assets and signing identity
- Effort: high — packaging, signing and install lifecycle
- Done when: every checklist box is checked with file:line in `docs/evidence/r4a/README.md`, checks pass, and the Verify steps are recorded.

## R4B

**macOS and Linux packages.** Own secondary desktop packaging and native acceptance after R4A proves the payload boundaries and install lifecycle.

- [ ] Produce a macOS app bundle from a native build and package the agreed download. Qualify the proposed arm64 DMG first, and validate any adopted Intel target separately. Sign and notarize the release artifacts with the approved identity. Verify terminal opening, file selection, app permissions, Metal rendering and quoting for approved paths.
- [ ] Produce Linux desktop packages for agreed distro/architecture targets. Qualify the proposed x64 AppImage against an explicit distro/glibc baseline, then evaluate DEB/RPM and arm64 if selected. Declare runtime/GPU dependencies and identify supported Wayland/X11 configurations. Verify Vulkan or supported fallback, install/upgrades/uninstall, desktop entry and file associations if provided.
- [ ] Record OS, GPU, driver, provider version, and validated capabilities for each leg. Provide a descriptive action state for unsupported provider/protocol controls. Keep Linux package-manager/manual updates as the initial recommendation pending the chosen release path.
- [ ] Reuse the app data directory policy, approved installer asset inventory and signing/verification controls from R4A.

**Verify.** On each selected target, inspect the final package, run a clean native install, startup fixture and basic observation/chat smoke with a supported CLI, then uninstall and inspect preserved provider state. Record signing/notarization and documented supporting GPU environments. Add no support claim for an unqualified target.

**Codex work order.**
- Branch and worktree: `r4/phase-b` · `../agent-lens-wt-r4b`
- Depends on: R4A merged (payload boundaries and install lifecycle)
- Owns: macOS and Linux packaging scripts and native acceptance checklists; must not edit: app runtime crates
- Prefetch: packaging tool crates for the chosen formats, none confirmed yet; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: building, signing and notarizing on real macOS and Linux machines, and the clean install, startup and smoke checks on each target
- User gate: user approves the target list (arm64 DMG, x64 AppImage, any DEB/RPM or Intel) and the signing identity
- Effort: high — cross-platform packaging, signing and notarization
- Split: step 1 = macOS (item 1), step 2 = Linux (item 2), step 3 = shared evidence and policy reuse (items 3 and 4)
- Done when: every checklist box is checked with file:line in `docs/evidence/r4b/README.md`, checks pass, and the Verify steps are recorded.

## R4C

**Update and release gates.** Own signed artifacts, candidate verification and the update flow for the packages qualified in R4A/B.

- [ ] Review the currently applicable provider terms and branding for distributing a wrapper around installed official CLIs. Document user-owned sign-in and availability per supported provider and local setup. Obtain release approval before publishing.
- [ ] Publish coherent version/platform/architecture metadata with a signed feed or signed manifest for the approved update route. Bind each artifact to its digest, OS signing identity as applicable, version and architecture. Keep signing isolated in the protected release flow and verify before activating a package. Keep manual installation/update available when an automated route is absent or fails.
- [ ] Stage updates outside the working installation. Verify identity and hash before replacement, reject rollback attempts outside the approved recovery mechanism, and prompt at a safe idle point. Allow users to defer restart while drafts, queued work, or owned channels need attention. Keep prior executable and compatible schema recovery viable on failed activation. Preserve saved profiles, provider data and recoverable session state across restart.
- [ ] Document channels and consume only the approved release source. Keep provider CLI updates independently managed by each user's installation. Record package digest, compatibility and smoke procedures so the operator can reproduce the release gate.

**Verify.** Exercise a successful upgrade, corrupted artifact, tampered manifest, wrong architecture, untrusted signer, active owned session, offline feed, interrupted install and failed first startup on disposable installs. Check the working app binary and scoped configuration remain usable, previous generation recovery is available where promised, and the exact staged artifact matches the release digest. Repeat packaged smoke checks for supported platforms before distribution.

**Codex work order.**
- Branch and worktree: `r4/phase-c` · `../agent-lens-wt-r4c`
- Depends on: R4A and R4B merged
- Owns: signed manifest, update staging and rollback logic, and the release gate procedure; must not edit: installer payload definitions from R4A and R4B
- Prefetch: signature and hash verification crates for the approved update route, none confirmed yet; Claude runs `cargo fetch` before launch
- Claude does outside the sandbox: signing the feed in the protected release flow, publishing to the approved release source, and the upgrade, tampered-manifest and failed-startup checks on disposable installs
- User gate: user gives release approval after the provider terms and branding review, and picks the update route
- Effort: high — update security, signature verification and rollback
- Done when: every checklist box is checked with file:line in `docs/evidence/r4c/README.md`, checks pass, and the Verify steps are recorded.
