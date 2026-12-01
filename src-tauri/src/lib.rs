pub mod auth;
pub mod core;
pub mod crash;
pub mod download;
pub mod error;
pub mod hud;
pub mod instances;
pub mod integrity;
pub mod ipc;
pub mod java;
pub mod logging;
pub mod mods;
pub mod performance;
pub mod platform;
pub mod plugins;
pub mod providers;
pub mod settings;

use std::sync::Arc;

use tracing::info;

use crate::core::AppState;
use crate::platform::{create_jvm_discoverer, create_platform_paths};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let platform_paths: Arc<dyn platform::PlatformPaths> = Arc::from(create_platform_paths());
    let jvm_discoverer: Arc<dyn platform::JvmDiscoverer> = Arc::from(create_jvm_discoverer());
    let log_dir = platform_paths
        .log_dir()
        .expect("failed to resolve platform log directory");

    let logging_guard =
        logging::init_logging(&log_dir).expect("failed to initialize X0U structured logging");

    info!(
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        version = env!("CARGO_PKG_VERSION"),
        "X0U (OXO) Phase 1A Java Runtime Manager starting"
    );

    let state = AppState::new(platform_paths, jvm_discoverer, logging_guard);

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            ipc::get_system_baseline,
            ipc::list_module_boundaries,
            ipc::list_java_runtimes,
            ipc::fetch_temurin_runtime,
            ipc::install_temurin_runtime,
            ipc::set_default_java_runtime,
            ipc::remove_managed_java_runtime,
            ipc::resolve_java_for_minecraft,
            ipc::get_settings,
            ipc::update_settings,
            ipc::list_mojang_versions,
            ipc::list_instances,
            ipc::create_instance,
            ipc::prepare_instance,
            ipc::delete_instance,
        ])
        .run(tauri::generate_context!())
        .expect("error while running X0U Tauri application");
}
