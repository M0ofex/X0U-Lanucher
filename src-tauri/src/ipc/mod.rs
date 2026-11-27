use serde::Serialize;
use tauri::State;

use crate::core::AppState;
use crate::error::X0uResult;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemBaseline {
    pub product_name: &'static str,
    pub pronunciation: &'static str,
    pub version: &'static str,
    pub os: &'static str,
    pub arch: &'static str,
    pub data_dir: String,
    pub log_dir: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleBoundaryStatus {
    pub name: &'static str,
    pub phase: &'static str,
    pub ready: bool,
}

#[tauri::command]
pub fn get_system_baseline(state: State<'_, AppState>) -> X0uResult<SystemBaseline> {
    let data_dir = state.platform_paths.data_dir()?;
    let log_dir = state.platform_paths.log_dir()?;

    Ok(SystemBaseline {
        product_name: "X0U",
        pronunciation: "OXO",
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        data_dir: data_dir.display().to_string(),
        log_dir: log_dir.display().to_string(),
    })
}

#[tauri::command]
pub fn list_module_boundaries() -> Vec<ModuleBoundaryStatus> {
    vec![
        ModuleBoundaryStatus { name: "core", phase: "Phase 0 (Baseline)", ready: true },
        ModuleBoundaryStatus { name: "platform", phase: "Phase 0 (Windows Traits)", ready: true },
        ModuleBoundaryStatus { name: "logging", phase: "Phase 0 (Tracing)", ready: true },
        ModuleBoundaryStatus { name: "settings", phase: "Phase 1", ready: false },
        ModuleBoundaryStatus { name: "integrity", phase: "Phase 1", ready: false },
        ModuleBoundaryStatus { name: "download", phase: "Phase 1", ready: false },
        ModuleBoundaryStatus { name: "java", phase: "Phase 1", ready: false },
        ModuleBoundaryStatus { name: "instances", phase: "Phase 1", ready: false },
        ModuleBoundaryStatus { name: "performance", phase: "Phase 2", ready: false },
        ModuleBoundaryStatus { name: "crash", phase: "Phase 2", ready: false },
        ModuleBoundaryStatus { name: "providers", phase: "Phase 3", ready: false },
        ModuleBoundaryStatus { name: "mods", phase: "Phase 3", ready: false },
        ModuleBoundaryStatus { name: "plugins", phase: "Phase 4", ready: false },
        ModuleBoundaryStatus { name: "hud", phase: "Phase 4", ready: false },
    ]
}
