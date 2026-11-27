# X0U (OXO)

**X0U** (pronounced **"OXO"**) is a next-generation **Minecraft Java Edition** ecosystem launcher engineered for **performance, flexibility, and extensibility**.

> **Project Status:** Phase 0 — Project Scaffolding & Baseline Verified.  
> Core Tauri 2 + Rust + React/TypeScript/Vite workspace, module boundaries, `tracing` logging, and Windows platform traits are initialized. Feature modules (auth, download, launch, performance engine, plugins) are stubbed for Phases 1–4.

---

## Vision & Identity

Traditional Minecraft launchers treat launching, optimization, mod management, and overlays as tightly coupled features. X0U separates them into a **modular monolith** with clean internal boundaries:

- **Product Name:** X0U (pronounced **OXO**)
- **Category:** Minecraft Java Ecosystem Launcher
- **Primary Differentiator:** Performance (measurable startup, JVM, memory, and runtime diagnostics — never unverified FPS claims)
- **Initial Target Platform:** Windows (with OS-specific behavior isolated behind platform abstraction traits for future Linux/macOS support)

---

## Confirmed Technical Stack

| Layer | Confirmed Choice | Notes |
|---|---|---|
| **Desktop Framework** | Tauri 2 | Native WebView, low memory footprint, Rust IPC |
| **Backend** | Rust | Memory safety, async I/O, process & file integrity control |
| **Frontend** | React + TypeScript | Typed UI layer communicating via Tauri IPC |
| **Build Tooling** | Vite | Fast frontend bundling and HMR |
| **Architecture** | Modular Monolith | Independent modules; no premature microservices |
| **Providers** | Independent & Modular | Adapter-based (Modrinth, CurseForge, GitHub, Official, future) |
| **HUD System** | Plugin-Based | Untrusted extension with explicit permissions, not hardcoded |

---

## Core Architectural Principles

1. **Modular monolith first** — Clear module boundaries in a single deployable desktop app.
2. **Provider independence** — Core logic never hardcodes Modrinth, CurseForge, or any single source.
3. **Separation of concerns** — Launcher core, performance engine, mod management, and plugin ecosystem are decoupled.
4. **Zero-trust plugins** — Plugins (including the HUD) are untrusted by default and require explicit capability permissions.
5. **OS abstraction** — Windows-specific APIs live behind platform traits.
6. **No fake functionality** — Every feature must be backed by real data, real verification, and measurable telemetry.
7. **No mandatory cloud** — X0U operates locally-first without requiring proprietary cloud accounts or servers.

---

## Documentation Index

- **[Architecture & Module Boundaries](docs/ARCHITECTURE.md)** — Directory structure, 14 core modules, OS abstraction, and inter-module contracts.
- **[Performance Benchmark Methodology](docs/BENCHMARKS.md)** — Repeatable baseline measurements and methodology.
- **[Implementation Roadmap](docs/ROADMAP.md)** — Phased delivery plan from scaffolding to plugin ecosystem.
- **[Technical Decisions & Open Questions](docs/TECHNICAL_DECISIONS.md)** — Confirmed decisions, recommendations, and unresolved items requiring approval.
- **[Security & Plugin Isolation](docs/SECURITY.md)** — Threat model, capability-based permissions, integrity verification, and sandboxing strategy.
- **[MVP Scope & Acceptance Criteria](docs/MVP.md)** — What is in-scope for v0.1, what is explicitly deferred, and quality gates.

---

## Development Workflows

```powershell
# Frontend tests & build
npm test
npm run build

# Backend tests & check
cargo test --manifest-path src-tauri/Cargo.toml

# Tauri development & production build
npm run tauri dev
npm run tauri build
```
