use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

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

fn push_if_java_exe(
    seen: &mut BTreeSet<PathBuf>,
    out: &mut Vec<JvmCandidate>,
    candidate_exe: PathBuf,
    source: &str,
) {
    if !candidate_exe.is_file() {
        return;
    }
    let canonical = std::fs::canonicalize(&candidate_exe).unwrap_or(candidate_exe);
    if seen.insert(canonical.clone()) {
        out.push(JvmCandidate {
            path: canonical,
            source: source.to_string(),
            major_version: None,
        });
    }
}

fn scan_jdk_parent_dir(
    seen: &mut BTreeSet<PathBuf>,
    out: &mut Vec<JvmCandidate>,
    parent: &Path,
    source: &str,
) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            push_if_java_exe(seen, out, path.join("bin").join("java.exe"), source);
        }
    }
}

fn scan_registry_java_homes(
    seen: &mut BTreeSet<PathBuf>,
    out: &mut Vec<JvmCandidate>,
    subkey_path: &str,
    value_name: &str,
    source: &str,
) {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(root) = hklm.open_subkey(subkey_path) else {
        return;
    };
    for key_name in root.enum_keys().flatten() {
        if let Ok(sub) = root.open_subkey(&key_name) {
            if let Ok(home) = sub.get_value::<String, _>(value_name) {
                push_if_java_exe(seen, out, PathBuf::from(home).join("bin").join("java.exe"), source);
            }
            if let Ok(msi) = sub.open_subkey("hotspot\\MSI") {
                if let Ok(home) = msi.get_value::<String, _>("Path") {
                    push_if_java_exe(seen, out, PathBuf::from(home).join("bin").join("java.exe"), source);
                }
            }
        }
    }
}

impl JvmDiscoverer for WindowsPlatform {
    fn discover_local_jvms(&self) -> X0uResult<Vec<JvmCandidate>> {
        let mut seen = BTreeSet::new();
        let mut candidates = Vec::new();

        // 1. JAVA_HOME and JRE_HOME
        for var in ["JAVA_HOME", "JRE_HOME"] {
            if let Ok(home) = std::env::var(var) {
                push_if_java_exe(
                    &mut seen,
                    &mut candidates,
                    PathBuf::from(home).join("bin").join("java.exe"),
                    var,
                );
            }
        }

        // 2. PATH entries
        if let Ok(path_var) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_var) {
                push_if_java_exe(&mut seen, &mut candidates, dir.join("java.exe"), "PATH");
            }
        }

        // 3. Common Windows JDK installation directories
        let mut common_parents = vec![
            PathBuf::from(r"C:\Program Files\Eclipse Adoptium"),
            PathBuf::from(r"C:\Program Files\Java"),
            PathBuf::from(r"C:\Program Files\Microsoft"),
            PathBuf::from(r"C:\Program Files\Zulu"),
            PathBuf::from(r"C:\Program Files\Amazon Corretto"),
            PathBuf::from(r"C:\Program Files\BellSoft"),
        ];
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            common_parents.push(PathBuf::from(local_app_data).join("Programs").join("Eclipse Adoptium"));
        }
        for parent in common_parents {
            scan_jdk_parent_dir(&mut seen, &mut candidates, &parent, "Windows Common Dir");
        }

        // 4. Windows Registry (JavaSoft, Adoptium, Microsoft)
        for (subkey, value, label) in [
            (r"SOFTWARE\JavaSoft\JDK", "JavaHome", "Registry (JavaSoft JDK)"),
            (r"SOFTWARE\JavaSoft\Java Runtime Environment", "JavaHome", "Registry (JavaSoft JRE)"),
            (r"SOFTWARE\Eclipse Adoptium\JDK", "Path", "Registry (Eclipse Adoptium)"),
            (r"SOFTWARE\Microsoft\JDK", "Path", "Registry (Microsoft JDK)"),
        ] {
            scan_registry_java_homes(&mut seen, &mut candidates, subkey, value, label);
        }

        Ok(candidates)
    }
}

impl CredentialStore for WindowsPlatform {
    fn store_secret(&self, _key: &str, _secret: &str) -> X0uResult<()> {
        Err(X0uError::NotImplemented(
            "Windows Credential Manager integration is scheduled for Phase 1B+".into(),
        ))
    }

    fn load_secret(&self, _key: &str) -> X0uResult<Option<String>> {
        Err(X0uError::NotImplemented(
            "Windows Credential Manager integration is scheduled for Phase 1B+".into(),
        ))
    }

    fn delete_secret(&self, _key: &str) -> X0uResult<()> {
        Err(X0uError::NotImplemented(
            "Windows Credential Manager integration is scheduled for Phase 1B+".into(),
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
