# X0U (OXO) — Performance Benchmark Methodology

Performance is X0U's primary differentiator. Every performance claim must be backed by **repeatable, hardware-contextualized measurements**—never invented targets or unverified FPS promises.

---

## 1. Benchmark Environment Record

Every benchmark run must record:
- **OS & Build:** e.g. Windows 11 (exact build number)
- **CPU & RAM:** Model, core/thread count, total physical memory
- **Storage:** NVMe / SATA SSD / HDD
- **Build Profile:** `release` (LTO/opt-level noted) vs `dev`

---

## 2. Core Metrics & Repeatable Methodology

| Metric | Measurement Method | Notes |
|---|---|---|
| **Cold Startup Time** | Measure wall-clock time from process launch (`x0u-launcher.exe`) to first interactive `main` window render + `get_system_baseline` IPC completion. Run 5 cold starts (cache cleared/OS rebooted or distinct cold run) and report median & p95. | Uses `tracing` startup span + frontend `performance.now()` marker. |
| **Idle RAM & CPU Consumption** | Launch app, wait 30 seconds at idle home screen with no active downloads or running instances. Sample process tree (Rust host + WebView2 renderer) Working Set / Private Bytes and CPU % over 60 seconds at 1s intervals. | Report median and peak across the 60s window. |
| **UI Responsiveness** | Measure frame time / input-to-paint latency during heavy background activity (e.g. concurrent asset hashing or mod search). | Main UI thread must remain unblocked; long work runs on `tokio` / blocking thread pools. |
| **Instance Creation Time** | Measure elapsed time from `create_instance` IPC call to `instance.json` and isolated directory creation on disk (10 iterations, median & p95). | Phase 1+ metric. |
| **Java Runtime Discovery Time** | Measure elapsed time for `JvmDiscoverer::discover_local_jvms()` across Windows Registry + common install paths + `PATH` (5 iterations, median & p95). | Phase 1+ metric. |
| **Download Throughput & Verification Overhead** | Download a fixed reference asset set (or local HTTP fixture server to eliminate ISP variance) and measure: (a) raw download MB/s, (b) SHA-1/SHA-256 verification MB/s, and (c) total wall-clock overhead of atomic `.part` write + hash check. | Phase 1+ metric. |

---

## 3. Baseline Status

- **Phase 0:** Scaffolding complete; automated benchmark harness and Phase 1–2 runtime metrics will be populated once `instances`, `java`, `download`, and `performance` modules are implemented.
