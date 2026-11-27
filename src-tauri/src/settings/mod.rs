//! Settings & Configuration (Phase 1B).
//! Manages global configuration, schema versioning, and atomic persistence.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{X0uError, X0uResult};
use crate::platform::PlatformPaths;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
const MIN_CONCURRENT_DOWNLOADS: u32 = 1;
const MAX_CONCURRENT_DOWNLOADS: u32 = 16;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LauncherSettings {
    pub schema_version: u32,
    pub max_concurrent_downloads: u32,
    pub default_memory_mb: u32,
    pub include_snapshots: bool,
}

impl Default for LauncherSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            max_concurrent_downloads: 6,
            default_memory_mb: 2048,
            include_snapshots: false,
        }
    }
}

impl LauncherSettings {
    pub fn validate(&self) -> X0uResult<()> {
        if self.max_concurrent_downloads < MIN_CONCURRENT_DOWNLOADS
            || self.max_concurrent_downloads > MAX_CONCURRENT_DOWNLOADS
        {
            return Err(X0uError::Validation(format!(
                "maxConcurrentDownloads must be between {MIN_CONCURRENT_DOWNLOADS} and {MAX_CONCURRENT_DOWNLOADS}"
            )));
        }
        if self.default_memory_mb < 512 {
            return Err(X0uError::Validation(
                "defaultMemoryMb must be at least 512 MB".into(),
            ));
        }
        Ok(())
    }
}

pub struct SettingsManager {
    paths: Arc<dyn PlatformPaths>,
}

impl SettingsManager {
    pub fn new(paths: Arc<dyn PlatformPaths>) -> Self {
        Self { paths }
    }

    pub fn settings_path(&self) -> X0uResult<PathBuf> {
        Ok(self.paths.config_dir()?.join("settings.json"))
    }

    pub fn load(&self) -> X0uResult<LauncherSettings> {
        let path = self.settings_path()?;
        if !path.is_file() {
            return Ok(LauncherSettings::default());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| X0uError::Io(format!("failed reading {}: {e}", path.display())))?;
        let parsed: LauncherSettings = serde_json::from_str(&raw)
            .map_err(|e| X0uError::Validation(format!("invalid settings JSON in {}: {e}", path.display())))?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn save(&self, settings: &LauncherSettings) -> X0uResult<LauncherSettings> {
        settings.validate()?;
        let mut to_save = settings.clone();
        to_save.schema_version = SETTINGS_SCHEMA_VERSION;

        let path = self.settings_path()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| X0uError::Io(format!("failed creating {}: {e}", parent.display())))?;
        }
        let tmp_path = path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(&to_save)
            .map_err(|e| X0uError::Io(format!("failed serializing settings: {e}")))?;
        std::fs::write(&tmp_path, serialized)
            .map_err(|e| X0uError::Io(format!("failed writing {}: {e}", tmp_path.display())))?;
        std::fs::rename(&tmp_path, &path)
            .map_err(|e| X0uError::Io(format!("failed committing {}: {e}", path.display())))?;
        Ok(to_save)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestPaths(PathBuf);
    impl PlatformPaths for TestPaths {
        fn data_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("data")) }
        fn config_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("config")) }
        fn cache_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("cache")) }
        fn log_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("logs")) }
        fn instances_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("instances")) }
    }

    #[test]
    fn loads_defaults_and_persists_atomically() {
        let root = std::env::temp_dir().join("x0u_settings_test");
        let _ = std::fs::remove_dir_all(&root);
        let mgr = SettingsManager::new(Arc::new(TestPaths(root.clone())));

        let defaults = mgr.load().expect("should return defaults when missing");
        assert_eq!(defaults, LauncherSettings::default());

        let updated = LauncherSettings {
            schema_version: 1,
            max_concurrent_downloads: 8,
            default_memory_mb: 4096,
            include_snapshots: true,
        };
        mgr.save(&updated).expect("should save valid settings");

        let reloaded = mgr.load().expect("should reload persisted settings");
        assert_eq!(reloaded, updated);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_out_of_bounds_settings() {
        let bad = LauncherSettings {
            max_concurrent_downloads: 0,
            ..LauncherSettings::default()
        };
        assert!(bad.validate().is_err());

        let bad_mem = LauncherSettings {
            default_memory_mb: 128,
            ..LauncherSettings::default()
        };
        assert!(bad_mem.validate().is_err());
    }
}
