use std::sync::Arc;

use crate::java::JavaRuntimeManager;
use crate::logging::LoggingGuard;
use crate::platform::{JvmDiscoverer, PlatformPaths};

/// Shared backend state wired at application startup.
pub struct AppState {
    pub platform_paths: Arc<dyn PlatformPaths>,
    pub java_manager: JavaRuntimeManager,
    _logging_guard: LoggingGuard,
}

impl AppState {
    pub fn new(
        platform_paths: Arc<dyn PlatformPaths>,
        jvm_discoverer: Arc<dyn JvmDiscoverer>,
        logging_guard: LoggingGuard,
    ) -> Self {
        let java_manager = JavaRuntimeManager::new(Arc::clone(&platform_paths), jvm_discoverer);
        Self {
            platform_paths,
            java_manager,
            _logging_guard: logging_guard,
        }
    }
}
