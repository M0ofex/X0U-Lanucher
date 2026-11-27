# X0U (OXO) — MVP Scope & Acceptance Criteria

## 1. MVP Definition

The **MVP (v0.1)** proves X0U's core value proposition on **Windows**: a fast, clean, reliable Minecraft Java Edition launcher with **real performance profiling** and **clean architectural seams** for independent providers and plugins.

No feature in the MVP may use fake data, mocked telemetry, or hardcoded sample outputs.

---

## 2. In-Scope for MVP

| Module | MVP Scope | Acceptance Criteria |
|---|---|---|
| **Launcher Core & UI** | Tauri 2 + React/TS/Vite desktop app on Windows | Cold start under target budget; clean shutdown; structured error banners |
| **Settings & Logging** | Global settings persistence + rotating `tracing` logs + diagnostic export | Settings survive restart; diagnostic zip excludes any auth tokens |
| **Instance Manager** | Create, list, configure, and delete isolated Minecraft instances | Each instance has an isolated game directory and `instance.json` |
| **Java Runtime Manager** | Detect local Windows JVMs + download/manage compatible Adoptium JDK | Launches MC on a machine with no pre-installed Java |
| **Version & Asset Downloader** | Mojang Manifest v2 download with concurrent queue & progress events | Downloads Vanilla client, libraries, natives, and assets reliably |
| **File Integrity Verification** | Mandatory SHA-1/SHA-256 verification + atomic writes | Corrupted/tampered files are detected and re-downloaded automatically |
| **Auth & Launch** | Microsoft OAuth2 login (Credential Manager storage) + safe process spawn | Authenticated Vanilla Minecraft launches and closes cleanly |
| **Performance Profiles & Engine** | 3 built-in profiles + per-instance RAM/GC tuning + live RSS/CPU telemetry | Real JVM args applied; live memory/CPU telemetry reflects actual OS process |
| **Crash Detection & Analysis** | Exit code + `latest.log` / `crash-reports/` parser | Non-zero exits surface parsed error summary and suggested fix |
| **Provider & Mod Seam (Foundation)** | `ProviderAdapter` trait + Official Mojang + Modrinth basic search/install (Fabric) | Can install a Fabric mod from Modrinth with SHA verification |
| **Plugin/HUD Seam (Foundation)** | Manifest validator + read-only telemetry event stream + minimal reference HUD window | Reference HUD plugin displays live telemetry without core hardcoding |

---

## 3. Explicitly Out-of-Scope for MVP

To keep the MVP focused and avoid over-engineering, the following are **deferred to later phases**:

- **Linux and macOS builds** (keep behind `platform/` traits, do not implement/test yet).
- **CurseForge integration** (pending API key & distribution compliance decision).
- **NeoForge / Forge / Quilt installers** (Vanilla + Fabric first).
- **WASM (`wasmtime`) plugin runtime** (use isolated WebView/Worker capability bridge first).
- **In-game OpenGL/DirectX DLL injection HUD** (V1 HUD uses Borderless-Windowed Tauri overlay).
- **Third-party plugin marketplace / auto-updater**.
- **Cloud sync, user accounts, friends list, or social features**.
- **Custom skin/cape editors or server hosting**.

---

## 4. MVP Quality, Testing & Performance Gates

1. **Automated Tests:**
   - Unit tests for manifest parsing, SemVer compatibility, JVM arg generation, zip-slip protection, and SHA-1/SHA-256 verification.
   - Integration tests for `InstanceManager` CRUD, `ProviderAdapter` contract (using recorded HTTP fixtures, not fake app logic), and crash-log parser fixtures.
2. **Security Checks:**
   - Zero plaintext token storage; `cargo audit` and `npm audit` clean.
   - No shell interpolation in process launcher.
3. **Measurable Performance Targets (Windows Baseline):**
   - Launcher idle RAM footprint and cold-start time benchmarked and recorded in CI/dev logs.
   - Zero UI thread blocking during file hashing or asset downloads.
