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
use crate::platform::create_platform_paths;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let platform_paths: Arc<dyn platform::PlatformPaths> = Arc::from(create_platform_paths());
    let log_dir = platform_paths
        .log_dir()
        .expect("failed to resolve platform log directory");

    let logging_guard =
        logging::init_logging(&log_dir).expect("failed to initialize X0U structured logging");

    info!(
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        version = env!("CARGO_PKG_VERSION"),
        "X0U (OXO) Phase 0 baseline starting"
    );

    let state = AppState::new(platform_paths, logging_guard);

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            ipc::get_system_baseline,
            ipc::list_module_boundaries,
        ])
        .run(tauri::generate_context!())
        .expect("error while running X0U Tauri application");
}
