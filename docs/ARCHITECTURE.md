# X0U (OXO) — Architecture & Module Boundaries

> **Status:** Proposed Architecture Baseline  
> **Scope:** Modular Monolith Desktop Application (Tauri 2 + Rust + React/TypeScript/Vite)

---

## 1. Architectural Overview

X0U is structured as a **modular monolith**: a single desktop application composed of strongly-bounded Rust backend modules and a React/TypeScript frontend communicating exclusively over typed Tauri IPC commands and events.

```mermaid
flowchart TB
    subgraph UI["Frontend (React + TypeScript + Vite)"]
        AppUI["Launcher UI"]
        PerfUI["Performance & Diagnostics UI"]
        ModUI["Mod & Provider Browser UI"]
        PluginUI["Plugin & HUD Manager UI"]
    end

    subgraph IPC["Tauri 2 IPC Boundary (Commands + Events)"]
        Commands["Typed Commands"]
        Events["Async Event Bus"]
    end

    subgraph Core["Rust Backend (Modular Monolith)"]
        LauncherCore["Launcher Core"]
        InstanceMgr["Instance Manager"]
        JavaMgr["Java Runtime Manager"]
        Downloader["Version & Asset Downloader"]
        Integrity["File Integrity Verification"]
        ModMgr["Mod & Modpack Manager"]
        Providers["Independent Provider System"]
        PerfEngine["Performance Optimization Engine"]
        PerfProfiles["Performance Profiles"]
        CrashAnalyzer["Crash Detection & Analysis"]
        PluginSys["Plugin System"]
        HudBridge["Extensible HUD Bridge"]
        Settings["Settings & Configuration"]
        Logging["Logging & Diagnostics"]
        Platform["OS Abstraction Layer (Windows-first)"]
    end

    UI <--> IPC
    IPC <--> LauncherCore
    LauncherCore --> InstanceMgr
    LauncherCore --> Settings
    LauncherCore --> Logging
    InstanceMgr --> JavaMgr
    InstanceMgr --> Downloader
    InstanceMgr --> PerfEngine
    InstanceMgr --> CrashAnalyzer
    Downloader --> Integrity
    ModMgr --> Providers
    ModMgr --> Integrity
    PerfEngine --> PerfProfiles
    PluginSys --> HudBridge
    PluginSys -. "Read-only Telemetry" .-> PerfEngine
    Core --> Platform
```

---

## 2. Proposed Directory Structure

```text
x0u-launcher/
├── README.md
├── package.json                    # Frontend dependencies & scripts (Vite/React/TS)
├── tsconfig.json
├── vite.config.ts
├── index.html
├── docs/
│   ├── ARCHITECTURE.md
│   ├── ROADMAP.md
│   ├── TECHNICAL_DECISIONS.md
│   ├── SECURITY.md
│   └── MVP.md
├── src/                            # Frontend (React + TypeScript)
│   ├── main.tsx
│   ├── App.tsx
│   ├── api/                        # Typed Tauri IPC wrappers & event listeners
│   ├── components/                 # Shared UI primitives
│   ├── features/
│   │   ├── instances/              # Instance list, creation, launch controls
│   │   ├── performance/            # Profiles, JVM tuning, live telemetry charts
│   │   ├── mods/                   # Provider search, mod list, conflict view
│   │   ├── diagnostics/            # Crash reports, log viewer, export bundle
│   │   ├── plugins/                # Plugin manager, permission prompts, HUD config
│   │   └── settings/               # Global settings, Java runtimes, accounts
│   ├── hooks/
│   └── types/                      # Shared DTOs matching Rust IPC contracts
├── plugins/                        # First-party reference plugins (e.g. x0u-hud-basic)
│   └── x0u-hud-basic/
│       ├── plugin.json             # Plugin manifest
│       └── ...
└── src-tauri/                      # Backend (Rust + Tauri 2)
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── capabilities/               # Tauri 2 ACL capability files
    └── src/
        ├── main.rs                 # Desktop entry point
        ├── lib.rs                  # AppState assembly & Tauri builder
        ├── ipc/                    # Tauri command handlers & event emitters
        ├── core/                   # Launcher Core & orchestration
        ├── instances/              # Minecraft Instance Manager
        ├── java/                   # Java Runtime Manager
        ├── download/               # Version & Asset Downloader
        ├── integrity/              # File Integrity Verification (SHA-1/SHA-256)
        ├── mods/                   # Mod & Modpack Manager
        ├── providers/              # Independent Provider System & adapters
        │   ├── mod.rs              # Unified ProviderAdapter trait & registry
        │   ├── official.rs         # Mojang / Official Minecraft resources
        │   ├── modrinth.rs         # Modrinth adapter
        │   ├── github.rs           # GitHub Releases adapter
        │   └── curseforge.rs       # CurseForge adapter (capability-gated)
        ├── performance/            # Performance Optimization Engine & Profiles
        ├── crash/                  # Crash Detection & Analysis
        ├── plugins/                # Plugin System & permission enforcement
        ├── hud/                    # Extensible HUD host bridge (not HUD UI itself)
        ├── settings/               # Settings & Configuration
        ├── logging/                # Logging & Diagnostics
        └── platform/               # OS Abstraction Layer
            ├── mod.rs              # Platform traits (paths, process, jvm_scan, overlay)
            └── windows.rs          # Windows implementation
```

---

## 3. Core Module Responsibilities & Boundaries

| # | Module | Owns | Does NOT Own |
|---|---|---|---|
| 1 | **Launcher Core** | Application lifecycle, `AppState` wiring, command orchestration, auth session coordination | Direct HTTP downloads, UI rendering, provider-specific logic |
| 2 | **Minecraft Instance Manager** | Instance CRUD, isolated directories, `instance.json` manifest, modloader metadata, launch pipeline | Downloading raw Mojang assets directly, JVM flag heuristics |
| 3 | **Java Runtime Manager** | Local JVM discovery, Java version/arch detection, managed runtime downloads, MC-to-Java compatibility matrix | Running Minecraft processes directly |
| 4 | **Version & Asset Downloader** | Mojang Version Manifest v2 parsing, concurrent download queue, resume/retry, bandwidth throttling | Hash verification policy (delegates to Integrity), UI progress bars |
| 5 | **File Integrity Verification** | SHA-1 / SHA-256 hashing, atomic temp-file-then-rename writes, zip-slip path validation, repair triggers | Network transport |
| 6 | **Mod & Modpack Manager** | Per-instance mod inventory, enable/disable, dependency & conflict resolution, lockfile state | Provider API formats (consumes `ProviderAdapter` outputs) |
| 7 | **Independent Provider System** | `ProviderAdapter` trait, capability flags, search aggregation, rate-limit handling, license/attribution metadata | Instance directory layout or mod installation |
| 8 | **Performance Optimization Engine** | JVM argument synthesis, GC selection (G1GC/ZGC/Shenandoah), memory bounds, mod redundancy/conflict hints, live process telemetry | Hardcoding unverified FPS claims; UI charting |
| 9 | **Performance Profiles** | Named presets (e.g., Balanced, Low-Memory, High-Throughput) + per-instance overrides + baseline metrics | Process spawning |
| 10 | **Crash Detection & Analysis** | Exit-code inspection, `latest.log` / `crash-reports/` / `hs_err_pid` parsing, rule-based root-cause hints | Modifying game files automatically without user consent |
| 11 | **Plugin System** | Manifest parsing, compatibility checks, capability-based permission enforcement, lifecycle, fault isolation | Core launcher operations; unrestricted OS access |
| 12 | **Extensible HUD System** | Host-side telemetry subscription channel & overlay window lifecycle for HUD plugins | Hardcoded HUD widgets or game-memory injection |
| 13 | **Settings & Configuration** | Global config (`settings.toml`/`json`), schema migration, atomic persistence | Secrets/OAuth tokens (delegated to OS credential store via `platform/`) |
| 14 | **Logging & Diagnostics** | `tracing` structured logs, rotating log files, redacted diagnostic zip export | Application state mutation |
| 15 | **OS Abstraction Layer** | `PlatformPaths`, `ProcessLauncher`, `JvmDiscoverer`, `CredentialStore`, `OverlayHost` traits + Windows impl | Business logic |

---

## 4. Communication Contracts

### 4.1 Frontend ↔ Backend (Tauri IPC)
- **Commands (Request/Response):** Stateless async invocations returning `Result<T, X0uError>` where `X0uError` is a structured, serializable error enum (`code`, `message`, `recoverable`, `context`).
- **Events (Backend → Frontend):** Typed push events for long-running operations:
  - `x0u://download-progress` (`task_id`, `completed_bytes`, `total_bytes`, `files_done`, `files_total`)
  - `x0u://instance-state` (`instance_id`, `state`: `Idle | Preparing | Launching | Running | Crashed | Stopped`)
  - `x0u://telemetry-sample` (`instance_id`, `timestamp_ms`, `rss_bytes`, `cpu_pct`, `gc_pause_ms`)
  - `x0u://plugin-event` (`plugin_id`, `kind`, `payload`)

### 4.2 Provider Adapter Contract (`providers/mod.rs`)
Every external source implements `ProviderAdapter`:
- `metadata() -> ProviderInfo` (id, display name, capability flags: `supports_search`, `supports_modpacks`, `requires_api_key`, `allows_direct_download`, `attribution_required`)
- `search(query: SearchQuery) -> Result<PagedResult<ProjectSummary>>`
- `get_versions(project_id: &str, filter: VersionFilter) -> Result<Vec<VersionArtifact>>`
- `resolve_download(artifact_id: &str) -> Result<DownloadDescriptor>` (URL or browser-handoff URL if restricted, expected hash + algorithm, license)

This ensures X0U never assumes identical APIs, rate limits, or download permissions across Modrinth, CurseForge, GitHub, and Official Mojang endpoints.

### 4.3 Launch Pipeline Contract (Sequential Flow)

```mermaid
sequenceDiagram
    participant UI as Frontend
    participant Core as Launcher Core
    participant Inst as Instance Manager
    participant Java as Java Runtime Mgr
    participant DL as Downloader + Integrity
    participant Perf as Performance Engine
    participant OS as Platform (Windows)

    UI->>Core: launch_instance(instance_id)
    Core->>Inst: resolve_launch_plan(instance_id)
    Inst->>Java: ensure_compatible_jvm(mc_version, config)
    Java-->>Inst: jvm_binary_path
    Inst->>DL: verify_or_download_assets(version_manifest)
    DL-->>Inst: verified_classpath & natives
    Inst->>Perf: build_jvm_args(profile, jvm_info, system_ram)
    Perf-->>Inst: validated_args[]
    Inst->>OS: spawn_process(jvm_binary_path, validated_args[], game_dir)
    OS-->>Core: process_handle (PID)
    Core-->>UI: emit instance-state: Running
```

### 4.4 Plugin & HUD Contract
- Plugins declare a `plugin.json` manifest with `id`, `version` (SemVer), `x0u_api_range`, `entry`, `kind` (`"hud" | "tool" | "provider"`), and `permissions[]`.
- The **HUD** is not a core module's UI—it is a plugin of `kind: "hud"` that requests `telemetry.read` and `hud.overlay` permissions.
- Core emits read-only telemetry snapshots over a bounded channel; plugins cannot mutate instance state or read user credentials.

---

## 5. OS Abstraction Strategy

All OS-specific behavior is isolated in `src-tauri/src/platform/`:
- **Paths:** Windows `%APPDATA%` / `%LOCALAPPDATA%` via `directories` or Win32 KnownFolders; future XDG on Linux, `Application Support` on macOS.
- **Process Management:** Windows Job Objects / detached process creation without shell interpolation; future POSIX `setsid`/process groups.
- **JVM Discovery:** Windows Registry (`HKLM\SOFTWARE\JavaSoft`, Adoptium/Zulu/Corretto keys) + common install dirs + `PATH`; future `/usr/lib/jvm` and `/Library/Java/JavaVirtualMachines`.
- **Credential Storage:** Windows Credential Manager / DPAPI; future Secret Service / Keychain.
- **Overlay Hosting:** Windows transparent/topmost WebView window management; future compositor-specific overlay hooks.

### 5.1 HUD Rendering Extensibility & Future Fullscreen Options
- **V1 (Initial):** Transparent, always-on-top, click-through Tauri overlay window (`OverlaySurfaceMode::BorderlessWindow`) for Borderless Windowed Minecraft. Zero game-process injection and zero anti-cheat risk.
- **Extensible Contract:** `src-tauri/src/hud/mod.rs` (`HudRenderSurface`) and `platform::OverlayHost` abstract the rendering surface and telemetry stream (`HudTelemetrySnapshot`) so X0U is not permanently locked to borderless mode.
- **Future Fullscreen Compatibility Options & Risks (Deferred):**
  - *Companion Fabric/NeoForge Mod Bridge (Recommended if exclusive fullscreen HUD is needed):* Renders inside Minecraft's own render loop via an explicit, opt-in local IPC/socket bridge. **Risk:** Tied to modloader/MC version updates; requires user to install the companion mod.
  - *DXGI / OpenGL Present Hook / DLL Injection (Explicitly Rejected):* Hooking `SwapBuffers` or D3D/DXGI present calls works in exclusive fullscreen without a mod, **but** carries severe stability risks, driver/overlay conflicts, and high false-positive anti-cheat/antivirus flags. X0U will **not** use DLL injection or unsafe process manipulation.
