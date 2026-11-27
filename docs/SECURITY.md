# X0U (OXO) — Security & Plugin Isolation Principles

Security in X0U is built on **least privilege**, **verifiable file integrity**, and **untrusted-by-default extensibility**.

---

## 1. Threat Model

| Asset / Surface | Primary Threats | Mitigation |
|---|---|---|
| **Microsoft OAuth Tokens** | Plaintext disk theft, accidental log leakage | OS Credential Store (Windows Credential Manager / DPAPI); strict log redaction |
| **Downloaded Game/Mod Files** | MITM tampering, corrupted downloads, zip-slip archive extraction | HTTPS-only (`rustls`), mandatory SHA-1/SHA-256 verification before execution, canonical path checks on zip extraction |
| **Process Execution (`java.exe`)** | Command/argument injection via malicious instance names or JVM flags | Direct `Command::new` with argument arrays (never `cmd.exe /c` or shell interpolation); allowlist/validate JVM flags |
| **Plugins & HUD Extensions** | Arbitrary file/network access, token exfiltration, launcher crashes, UI spoofing | Default-deny capability permissions, isolated runtime, fault containment, signed/hashed manifests |
| **Diagnostic Exports** | Accidental sharing of user tokens, local usernames, or API keys | Automated secret-redaction filter before writing diagnostic bundles |

---

## 2. Plugin Security Architecture

Plugins—including X0U's own HUD—are treated as **untrusted extensions**.

### 2.1 Plugin Manifest (`plugin.json`)
Every plugin must declare:
- `id`: Reverse-DNS identifier (e.g. `com.x0u.hud.basic`)
- `version`: Semantic version (`MAJOR.MINOR.PATCH`)
- `x0u_api_range`: Compatible host API SemVer range
- `kind`: `"hud" | "tool" | "provider"`
- `entry`: Entrypoint file relative to plugin directory (validated against path traversal)
- `permissions`: Explicit list of requested capabilities
- `checksum`: SHA-256 integrity metadata (required for registry/verified plugins)

### 2.2 Capability-Based Permission Model (Default-Deny)
Plugins start with **zero permissions**. Any capability must be declared in `plugin.json` and approved by the user on install/update:

| Permission | Grants Access To | Explicitly Denied |
|---|---|---|
| `telemetry.read` | Read-only CPU, RAM, GC, and launch timing snapshots | Modifying profiles or killing processes |
| `instance.read` | Instance names, MC version, mod list metadata | Reading/writing arbitrary filesystem paths |
| `hud.overlay` | Rendering inside a dedicated, sandboxed overlay surface | Capturing global keystrokes or reading other windows |
| `storage.local` | Scoped key-value / directory inside `plugins_data/<plugin_id>/` | Accessing launcher config, other plugins, or `%USERPROFILE%` |
| `network.domain:<host>` | Outbound HTTPS to explicitly listed domains only | Arbitrary LAN/localhost probing or unlisted domains |

> **Never permitted to plugins:** Access to OAuth tokens, Credential Manager, arbitrary shell execution, or unrestricted filesystem writes.

### 2.3 Isolation Boundaries & Lifecycle
1. **Lifecycle:** `Discovered` → `Validated` (manifest + API version) → `PermissionCheck` → `Loaded` → `Active` → `Suspended` / `Faulted` → `Unloaded`.
2. **Error Containment:** All plugin calls are wrapped in panic/exception boundaries with execution timeouts. If a plugin panics, exceeds memory/CPU budgets, or spams IPC, the Plugin Manager transitions it to `Faulted` and unloads it without impacting the Launcher Core or running Minecraft instances.
3. **Sandboxing Evolution:**
   - **V1:** Isolated WebView/WebWorker context with Tauri capability-filtered IPC (no Node.js, no raw Tauri `invoke` access to core commands).
   - **V2:** `wasmtime` (WASI) or OS-sandboxed subprocesses for non-UI compute/provider plugins.

---

## 3. Core Launcher Security Controls

- **Atomic Writes:** Downloads write to `.part` temp files, verify hash, and atomically rename into place.
- **Zip-Slip Protection:** Every archive entry path is normalized and verified to remain inside the target extraction root.
- **Tauri 2 Capabilities:** Frontend WebView only receives explicitly scoped Tauri commands; `shell:allow-execute` and broad `fs` scopes are never exposed to the frontend.
- **Dependency Hygiene:** Minimize crate/npm count; run `cargo audit` and `npm audit` in CI.
