use std::path::PathBuf;

use serde::Serialize;

use crate::error::X0uResult;

#[cfg(target_os = "windows")]
pub mod windows;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JvmCandidate {
    pub path: PathBuf,
    pub source: String,
    pub major_version: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnSpec {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlaySurfaceMode {
    BorderlessWindow,
    ExternalCompanion,
}

/// OS-abstracted filesystem paths for X0U.
pub trait PlatformPaths: Send + Sync {
    fn data_dir(&self) -> X0uResult<PathBuf>;
    fn config_dir(&self) -> X0uResult<PathBuf>;
    fn cache_dir(&self) -> X0uResult<PathBuf>;
    fn log_dir(&self) -> X0uResult<PathBuf>;
    fn instances_dir(&self) -> X0uResult<PathBuf>;
}

/// OS-abstracted process spawning (must never use shell interpolation).
pub trait ProcessLauncher: Send + Sync {
    fn validate_spawn_spec(&self, spec: &SpawnSpec) -> X0uResult<()>;
}

/// OS-abstracted local Java runtime discovery.
pub trait JvmDiscoverer: Send + Sync {
    fn discover_local_jvms(&self) -> X0uResult<Vec<JvmCandidate>>;
}

/// OS-abstracted secret storage (Windows Credential Manager / DPAPI on Windows).
pub trait CredentialStore: Send + Sync {
    fn store_secret(&self, key: &str, secret: &str) -> X0uResult<()>;
    fn load_secret(&self, key: &str) -> X0uResult<Option<String>>;
    fn delete_secret(&self, key: &str) -> X0uResult<()>;
}

/// OS-abstracted overlay host capability for extensible HUD plugins.
pub trait OverlayHost: Send + Sync {
    fn supported_modes(&self) -> Vec<OverlaySurfaceMode>;
}

pub fn create_platform_paths() -> Box<dyn PlatformPaths> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPlatform::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        compile_error!("Only Windows is implemented in Phase 1; add OS module behind platform/ traits.");
    }
}

pub fn create_jvm_discoverer() -> Box<dyn JvmDiscoverer> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPlatform::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        compile_error!("Only Windows is implemented in Phase 1; add OS module behind platform/ traits.");
    }
}
