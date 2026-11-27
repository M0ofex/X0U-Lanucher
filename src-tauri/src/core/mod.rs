use std::sync::Arc;

use crate::download::DownloadManager;
use crate::instances::InstanceManager;
use crate::java::JavaRuntimeManager;
use crate::logging::LoggingGuard;
use crate::platform::{JvmDiscoverer, PlatformPaths};
use crate::settings::SettingsManager;

/// Shared backend state wired at application startup.
pub struct AppState {
    pub platform_paths: Arc<dyn PlatformPaths>,
    pub settings_manager: SettingsManager,
    pub download_manager: Arc<DownloadManager>,
    pub instance_manager: InstanceManager,
    pub java_manager: JavaRuntimeManager,
    _logging_guard: LoggingGuard,
}

impl AppState {
    pub fn new(
        platform_paths: Arc<dyn PlatformPaths>,
        jvm_discoverer: Arc<dyn JvmDiscoverer>,
        logging_guard: LoggingGuard,
    ) -> Self {
        let settings_manager = SettingsManager::new(Arc::clone(&platform_paths));
        let download_manager = Arc::new(DownloadManager::new(Arc::clone(&platform_paths)));
        let instance_manager =
            InstanceManager::new(Arc::clone(&platform_paths), Arc::clone(&download_manager));
        let java_manager = JavaRuntimeManager::new(Arc::clone(&platform_paths), jvm_discoverer);
        Self {
            platform_paths,
            settings_manager,
            download_manager,
            instance_manager,
            java_manager,
            _logging_guard: logging_guard,
        }
    }
}
