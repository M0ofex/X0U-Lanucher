use std::sync::Arc;

use crate::logging::LoggingGuard;
use crate::platform::PlatformPaths;

/// Shared backend state wired at application startup.
pub struct AppState {
    pub platform_paths: Arc<dyn PlatformPaths>,
    _logging_guard: LoggingGuard,
}

impl AppState {
    pub fn new(platform_paths: Arc<dyn PlatformPaths>, logging_guard: LoggingGuard) -> Self {
        Self {
            platform_paths,
            _logging_guard: logging_guard,
        }
    }
}
