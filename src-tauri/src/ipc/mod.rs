use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::core::AppState;
use crate::download::mojang::ManifestVersionEntry;
use crate::error::X0uResult;
use crate::instances::InstanceRecord;
use crate::java::compatibility::CompatibilityResolution;
use crate::java::temurin::TemurinPackageMetadata;
use crate::java::{JavaInventory, JavaRuntimeEntry};
use crate::settings::LauncherSettings;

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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftJavaCompatibilityReport {
    pub resolution: CompatibilityResolution,
    pub compatible_runtimes: Vec<JavaRuntimeEntry>,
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
        ModuleBoundaryStatus { name: "platform", phase: "Phase 1A (Windows JVM)", ready: true },
        ModuleBoundaryStatus { name: "logging", phase: "Phase 0 (Tracing)", ready: true },
        ModuleBoundaryStatus { name: "integrity", phase: "Phase 1B (SHA-1/256 & Zip)", ready: true },
        ModuleBoundaryStatus { name: "java", phase: "Phase 1A (Managed Temurin)", ready: true },
        ModuleBoundaryStatus { name: "settings", phase: "Phase 1B (Atomic Config)", ready: true },
        ModuleBoundaryStatus { name: "download", phase: "Phase 1B (Mojang Cache)", ready: true },
        ModuleBoundaryStatus { name: "instances", phase: "Phase 1B (Isolated CRUD)", ready: true },
        ModuleBoundaryStatus { name: "performance", phase: "Phase 2", ready: false },
        ModuleBoundaryStatus { name: "crash", phase: "Phase 2", ready: false },
        ModuleBoundaryStatus { name: "providers", phase: "Phase 3", ready: false },
        ModuleBoundaryStatus { name: "mods", phase: "Phase 3", ready: false },
        ModuleBoundaryStatus { name: "plugins", phase: "Phase 4", ready: false },
        ModuleBoundaryStatus { name: "hud", phase: "Phase 4", ready: false },
    ]
}

#[tauri::command]
pub async fn list_java_runtimes(state: State<'_, AppState>) -> X0uResult<JavaInventory> {
    state.java_manager.list_inventory().await
}

#[tauri::command]
pub async fn fetch_temurin_runtime(
    state: State<'_, AppState>,
    major_version: u32,
) -> X0uResult<TemurinPackageMetadata> {
    state.java_manager.fetch_temurin_metadata(major_version).await
}

#[tauri::command]
pub async fn install_temurin_runtime(
    app: AppHandle,
    state: State<'_, AppState>,
    major_version: u32,
) -> X0uResult<JavaRuntimeEntry> {
    state
        .java_manager
        .install_temurin_runtime(major_version, |progress| {
            let _ = app.emit("x0u://java-install-progress", progress);
        })
        .await
}

#[tauri::command]
pub async fn set_default_java_runtime(
    state: State<'_, AppState>,
    runtime_id: String,
) -> X0uResult<JavaInventory> {
    state.java_manager.set_default_runtime(&runtime_id).await
}

#[tauri::command]
pub fn remove_managed_java_runtime(
    state: State<'_, AppState>,
    runtime_id: String,
) -> X0uResult<()> {
    state.java_manager.remove_managed_runtime(&runtime_id)
}

#[tauri::command]
pub async fn resolve_java_for_minecraft(
    state: State<'_, AppState>,
    mc_version: String,
) -> X0uResult<MinecraftJavaCompatibilityReport> {
    let (resolution, compatible_runtimes) = state
        .java_manager
        .find_compatible_runtimes(&mc_version)
        .await?;
    Ok(MinecraftJavaCompatibilityReport {
        resolution,
        compatible_runtimes,
    })
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> X0uResult<LauncherSettings> {
    state.settings_manager.load()
}

#[tauri::command]
pub fn update_settings(
    state: State<'_, AppState>,
    settings: LauncherSettings,
) -> X0uResult<LauncherSettings> {
    state.settings_manager.save(&settings)
}

#[tauri::command]
pub async fn list_mojang_versions(
    state: State<'_, AppState>,
    include_snapshots: Option<bool>,
) -> X0uResult<Vec<ManifestVersionEntry>> {
    let manifest = state.download_manager.fetch_version_manifest().await?;
    let allow_snapshots = include_snapshots.unwrap_or(false);
    Ok(manifest
        .versions
        .into_iter()
        .filter(|v| allow_snapshots || v.kind == "release")
        .collect())
}

#[tauri::command]
pub fn list_instances(state: State<'_, AppState>) -> X0uResult<Vec<InstanceRecord>> {
    state.instance_manager.list_instances()
}

#[tauri::command]
pub fn create_instance(
    state: State<'_, AppState>,
    name: String,
    minecraft_version: String,
    java_runtime_id: Option<String>,
    memory_mb: Option<u32>,
) -> X0uResult<InstanceRecord> {
    let settings = state.settings_manager.load()?;
    let mem = memory_mb.unwrap_or(settings.default_memory_mb);
    state
        .instance_manager
        .create_instance(&name, &minecraft_version, java_runtime_id, mem)
}

#[tauri::command]
pub async fn prepare_instance(
    app: AppHandle,
    state: State<'_, AppState>,
    instance_id: String,
) -> X0uResult<InstanceRecord> {
    let settings = state.settings_manager.load()?;
    let app_state_ev = app.clone();
    let app_prog_ev = app.clone();
    state
        .instance_manager
        .prepare_instance(
            &instance_id,
            settings.max_concurrent_downloads as usize,
            move |ev| {
                let _ = app_state_ev.emit("x0u://instance-state", ev);
            },
            move |ev| {
                let _ = app_prog_ev.emit("x0u://download-progress", ev);
            },
        )
        .await
}

#[tauri::command]
pub fn delete_instance(state: State<'_, AppState>, instance_id: String) -> X0uResult<()> {
    state.instance_manager.delete_instance(&instance_id)
}
