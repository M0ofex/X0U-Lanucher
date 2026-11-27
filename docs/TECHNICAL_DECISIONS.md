# X0U (OXO) — Technical Decisions & Open Questions

This document clearly separates **confirmed decisions**, **architectural recommendations**, and **unresolved questions** requiring approval before implementation.

---

## 1. Confirmed Decisions (Locked)

These decisions are established and must not be altered without explicit re-approval:

| Area | Decision |
|---|---|
| **Product Identity** | X0U (pronounced "OXO"), Minecraft Java Ecosystem Launcher |
| **Primary Differentiator** | Performance (measurable, evidence-based) |
| **Desktop Framework** | Tauri 2 |
| **Backend Language** | Rust |
| **Frontend Stack** | React + TypeScript + Vite |
| **Architecture Style** | Modular monolith (no premature microservices) |
| **Provider Architecture** | Independent & modular via adapter pattern |
| **HUD Architecture** | Plugin-based (not hardcoded into core) |
| **Plugin Security Posture** | Untrusted by default; explicit permission model |
| **Initial Target OS** | Windows (with OS abstraction layer for future platforms) |
| **Cloud Dependency** | None mandatory (local-first) |
| **Initial Launch Targets** | Vanilla + Fabric |
| **Plugin Isolation** | Phased isolation (V1 capability-checked WebView/Worker bridge → V2 WASM/subprocess) |
| **V1 HUD Mechanism** | Borderless Windowed overlay (extensible interface; no DLL injection) |
| **Frontend Package Manager** | `npm` |

---

## 2. Recommended Technical Choices (Pending Confirmation)

These choices align with the confirmed stack and principles, and are reversible during Phase 0:

1. **Async Runtime & HTTP Client (Rust):** `tokio` + `reqwest` (with `rustls` to avoid OpenSSL build friction on Windows) + `serde`/`serde_json`.
2. **IPC Type Safety:** `tauri-specta` or `ts-rs` to auto-generate TypeScript types from Rust IPC structs/enums, preventing frontend/backend contract drift.
3. **Structured Logging:** `tracing` + `tracing-subscriber` + `tracing-appender` for rotating file logs and span-based performance timing.
4. **Archive & Hashing:** `sha1`, `sha2`, and `zip` crates with explicit path-traversal checks.
5. **Local Storage Split:**
   - Human-readable **JSON/TOML** for `settings` and `instance.json` (portable, inspectable).
   - **SQLite** (via `rusqlite` or `sqlx`) for mod index cache, download cache metadata, and performance telemetry history.
6. **Frontend State & Styling:** Zustand or React Context + TanStack Query for async IPC caching; Tailwind CSS for fast, consistent UI iteration.

---

## 3. Unresolved Decisions Requiring Approval

### Decision 1: Microsoft Authentication & Account Storage
- **Context:** Launching official Minecraft Java Edition online requires Microsoft OAuth2 (MSA → Xbox Live → XSTS → Minecraft Services).
- **Options:**
  - *Option A (Recommended):* OAuth2 Device Code / PKCE flow using a registered Azure AD/Microsoft App Client ID, storing refresh tokens in **Windows Credential Manager**.
  - *Option B:* Embedded WebView login (heavier, harder to maintain across WebView2 updates).
- **Question:** Do we have an Azure App registration for X0U, and should offline/local test profiles be supported strictly for unauthenticated local testing?

### Decision 2: CurseForge Provider Integration & API Key Policy
- **Context:** CurseForge requires an API key and restricts redistribution/automated downloads for authors who opt out of third-party API distribution.
- **Options:**
  - *Option A (Recommended):* Implement CurseForge as an optional adapter where capability flags handle `requires_api_key` and `browser_handoff` cleanly (never embedding a secret key in an open-source client binary).
  - *Option B:* Defer CurseForge entirely until post-MVP and launch with Modrinth + GitHub Releases + Official Mojang.
- **Question:** Should CurseForge be deferred to Phase 3b (post-MVP) with Modrinth as the primary MVP mod provider?

### Decision 3: Plugin Runtime & Sandboxing Strategy (V1 vs V2)
- **Context:** Plugins (including the HUD) are untrusted. True OS-level or WASM sandboxing adds complexity.
- **Options:**
  - *Option A (Recommended Phased):* **V1:** Declarative JSON/JS plugins running in isolated Tauri WebViews/WebWorkers with a capability-checked IPC bridge (zero direct FS/OS access). **V2:** Add `wasmtime` (WASI) or out-of-process JSON-RPC for compute-heavy plugins.
  - *Option B:* Build `wasmtime` WASM host from Day 1 (delays MVP significantly).
- **Question:** Is the phased V1 (isolated WebView/Worker + capability bridge) → V2 (WASM/subprocess) approach approved?

### Decision 4: In-Game HUD Rendering Approach on Windows
- **Context:** Minecraft Java Edition uses OpenGL (LWJGL). Rendering an external HUD over fullscreen games has Windows-specific constraints.
- **Options:**
  - *Option A (Recommended for V1):* Tauri transparent, always-on-top, click-through overlay window (works cleanly in Borderless Windowed mode; zero game-process injection, zero anti-cheat risk).
  - *Option B:* Native OpenGL DLL hook / companion Fabric/NeoForge mod (works in exclusive fullscreen, but high maintenance and anti-cheat/compatibility risk).
- **Question:** Confirm Borderless-Windowed Tauri overlay window as the V1 HUD mechanism?

### Decision 5: Package Manager & Monorepo Tooling
- **Context:** Current environment has `node v26.13.1` and `npm 11.20.0` installed; `pnpm` is not installed.
- **Options:**
  - *Option A:* Standardize on `npm` (zero extra setup).
  - *Option B:* Adopt `pnpm` for faster workspace installs.
- **Question:** Use `npm` or require `pnpm`?

### Decision 6: Modloader Support Priority
- **Context:** Supporting all modloaders (Fabric, Quilt, NeoForge, Forge) at once multiplies installer and compatibility-matrix complexity.
- **Recommendation:** Support **Vanilla + Fabric** first in MVP, then add **NeoForge** and **Forge/Quilt** in Phase 3.
- **Question:** Approve Vanilla + Fabric as the initial launch target?
