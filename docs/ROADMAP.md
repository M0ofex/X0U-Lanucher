# X0U (OXO) — Implementation Roadmap

This roadmap organizes X0U into incremental, verifiable phases. Each phase produces a working, testable vertical slice without fake functionality or hardcoded sample data.

---

## Phase 0: Project & Toolchain Scaffolding
**Goal:** Establish the repository baseline, build pipeline, CI checks, and empty module boundaries.

- Initialize Git repository, `.gitignore`, formatting (`rustfmt`, `prettier`/`eslint`), and workspace structure.
- Scaffold Tauri 2 + Rust (`src-tauri/`) + React + TypeScript + Vite (`src/`).
- Define core error types (`X0uError`), `AppState`, `tracing` logging setup, and `platform/` Windows abstraction traits.
- Verify clean `cargo check`, `cargo test`, `npm run build`, and Tauri dev startup.
- **Exit Gate:** Empty shell app launches on Windows with structured logs and passing baseline CI checks.

---

## Phase 1: Core Launcher & Vanilla Playability
**Goal:** Download, verify, and launch official Minecraft Java Edition on Windows.

- **Settings & Configuration:** Atomic load/save + schema versioning.
- **File Integrity Verification:** SHA-1/SHA-256 verification and atomic file writes.
- **Version & Asset Downloader:** Mojang Version Manifest v2, libraries, natives, and asset index with concurrent queue and progress events.
- **Java Runtime Manager:** Windows JVM discovery + managed Adoptium/compatible JDK download & extraction + MC-to-Java version mapping.
- **Instance Manager:** Create/delete/configure isolated instances.
- **Auth & Launch:** Microsoft OAuth2 login (tokens in Windows Credential Manager) + safe process spawning (no shell interpolation).
- **Exit Gate:** End-to-end launch of Vanilla Minecraft Java Edition on Windows from a clean machine without pre-installed Java.

---

## Phase 2: Performance Engine & Diagnostics
**Goal:** Deliver X0U's primary differentiator—measurable performance optimization and crash diagnostics.

- **Performance Profiles:** Presets (Balanced, Low-Memory, High-Throughput) + per-instance overrides.
- **JVM Argument Synthesizer:** Validated GC flags (G1GC/ZGC), heap sizing based on detected system RAM, and Java version guards.
- **Resource & Startup Telemetry:** Real-time RSS memory, CPU %, and time-to-window/startup phase timings.
- **Crash Detection & Analysis:** Parse exit codes, `latest.log`, `crash-reports/`, and `hs_err_pid` logs into actionable diagnostics.
- **Diagnostic Export:** Redacted zip bundle (logs, system specs, profile config) for troubleshooting.
- **Exit Gate:** Measurable startup/memory telemetry recorded per launch; crash analyzer accurately classifies common Java/MC failure modes.

---

## Phase 3: Independent Provider System & Mod Management
**Goal:** Enable modular mod/modpack management without provider lock-in.

- **Unified Provider Interface:** `ProviderAdapter` trait with capability flags, rate-limiting, and license metadata.
- **Adapters:**
  - Official Minecraft resources
  - Modrinth adapter (primary MVP/Phase 3 mod source)
  - GitHub Releases adapter
  - CurseForge adapter (gated behind API key & distribution compliance)
- **Mod & Modpack Manager:** Install, enable/disable, update, dependency resolution, and per-instance lockfile.
- **Modloader Support:** Fabric installer integration (followed by NeoForge/Forge).
- **Mod Compatibility Analysis:** Detect duplicate mods, mismatched MC/loader versions, and known performance conflicts.
- **Exit Gate:** Search, install, verify, and launch a modded Fabric instance with dependency resolution and compatibility checks.

---

## Phase 4: Plugin System & Extensible HUD
**Goal:** Introduce untrusted plugin execution with explicit permissions and the first-party HUD plugin.

- **Plugin System:** `plugin.json` manifest parser, SemVer & API compatibility checks, lifecycle manager, and fault containment.
- **Permission Model:** Default-deny capability grants (`telemetry.read`, `hud.overlay`, `instance.read`, etc.) with user consent UI.
- **Extensible HUD Bridge:** Read-only telemetry stream + Windows overlay window host.
- **Reference HUD Plugin (`x0u-hud-basic`):** Standalone plugin displaying live CPU/RAM/GC telemetry and instance status without touching core code.
- **Exit Gate:** HUD plugin can be enabled, disabled, or replaced cleanly; a crashing plugin is isolated and never crashes X0U core.

---

## Phase 5: Hardening, Ecosystem & Cross-Platform Prep
**Goal:** Production polish, stronger sandboxing, and multi-OS readiness.

- **Advanced Plugin Sandboxing:** `wasmtime` (WASI) or out-of-process JSON-RPC isolation for compute plugins.
- **Ecosystem Features:** Modpack import/export (`.mrpack` / X0U portable bundle), profile sharing (local file export).
- **Cross-Platform Abstraction:** Implement `platform/linux.rs` and `platform/macos.rs` behind existing traits.
- **Exit Gate:** Security audit passed; reproducible builds and automated E2E test suite green.
