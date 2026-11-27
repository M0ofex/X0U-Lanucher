use std::path::PathBuf;

use directories::ProjectDirs;

use crate::error::{X0uError, X0uResult};
use crate::platform::{
    CredentialStore, JvmCandidate, JvmDiscoverer, OverlayHost, OverlaySurfaceMode, PlatformPaths,
    ProcessLauncher, SpawnSpec,
};

pub struct WindowsPlatform {
    qualifier: &'static str,
    organization: &'static str,
    application: &'static str,
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self {
            qualifier: "io",
            organization: "x0u",
            application: "X0U",
        }
    }

    fn project_dirs(&self) -> X0uResult<ProjectDirs> {
        ProjectDirs::from(self.qualifier, self.organization, self.application).ok_or_else(|| {
            X0uError::Platform("unable to resolve Windows KnownFolders via ProjectDirs".into())
        })
    }
}

impl Default for WindowsPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformPaths for WindowsPlatform {
    fn data_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.project_dirs()?.data_local_dir().to_path_buf())
    }

    fn config_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.project_dirs()?.config_dir().to_path_buf())
    }

    fn cache_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.project_dirs()?.cache_dir().to_path_buf())
    }

    fn log_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.data_dir()?.join("logs"))
    }

    fn instances_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.data_dir()?.join("instances"))
    }
}

impl ProcessLauncher for WindowsPlatform {
    fn validate_spawn_spec(&self, spec: &SpawnSpec) -> X0uResult<()> {
        if !spec.executable.is_absolute() {
            return Err(X0uError::Platform(
                "executable path must be absolute to avoid PATH hijacking".into(),
            ));
        }
        if spec.args.iter().any(|a| a.contains('\0')) {
            return Err(X0uError::Platform(
                "process arguments must not contain NUL bytes".into(),
            ));
        }
        Ok(())
    }
}

impl JvmDiscoverer for WindowsPlatform {
    fn discover_local_jvms(&self) -> X0uResult<Vec<JvmCandidate>> {
        Err(X0uError::NotImplemented(
            "Windows JVM discovery is scheduled for Phase 1".into(),
        ))
    }
}

impl CredentialStore for WindowsPlatform {
    fn store_secret(&self, _key: &str, _secret: &str) -> X0uResult<()> {
        Err(X0uError::NotImplemented(
            "Windows Credential Manager integration is scheduled for Phase 1".into(),
        ))
    }

    fn load_secret(&self, _key: &str) -> X0uResult<Option<String>> {
        Err(X0uError::NotImplemented(
            "Windows Credential Manager integration is scheduled for Phase 1".into(),
        ))
    }

    fn delete_secret(&self, _key: &str) -> X0uResult<()> {
        Err(X0uError::NotImplemented(
            "Windows Credential Manager integration is scheduled for Phase 1".into(),
        ))
    }
}

impl OverlayHost for WindowsPlatform {
    fn supported_modes(&self) -> Vec<OverlaySurfaceMode> {
        vec![OverlaySurfaceMode::BorderlessWindow]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_windows_directories() {
        let platform = WindowsPlatform::new();
        let data = platform.data_dir().expect("data_dir should resolve");
        let logs = platform.log_dir().expect("log_dir should resolve");
        assert!(logs.starts_with(&data));
    }

    #[test]
    fn rejects_relative_executable_in_spawn_spec() {
        let platform = WindowsPlatform::new();
        let spec = SpawnSpec {
            executable: PathBuf::from("java.exe"),
            args: vec!["-version".into()],
            working_dir: PathBuf::from("C:\\temp"),
        };
        assert!(platform.validate_spawn_spec(&spec).is_err());
    }
}
