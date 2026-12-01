use std::fmt;
use std::path::PathBuf;

use serde::Serialize;
use zeroize::Zeroize;

use crate::error::{X0uError, X0uResult};

#[cfg(target_os = "windows")]
pub mod dpapi;
#[cfg(target_os = "windows")]
pub mod windows;

pub const CREDENTIAL_SERVICE_NAMESPACE: &str = "io.x0u.launcher";
const MAX_CREDENTIAL_KEY_LEN: usize = 256;

/// Wrapper for secret strings (tokens, credentials) that redacts `Debug` and `Display`
/// output and zeroizes its owned buffer on `Drop`.
///
/// Limitation: temporary `String` / `&str` copies outside `SecretString` (e.g. values
/// returned by `CredentialStore::load_secret` or passed via `expose_secret()`) are not
/// automatically zeroized unless wrapped or zeroized by the caller.
#[derive(PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Validates a credential identifier before passing it to an OS credential backend.
pub fn validate_credential_key(key: &str) -> X0uResult<&str> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(X0uError::Validation(
            "credential key cannot be empty or whitespace".into(),
        ));
    }
    if trimmed != key {
        return Err(X0uError::Validation(
            "credential key must not have leading or trailing whitespace".into(),
        ));
    }
    if key.contains('\0') || key.chars().any(char::is_control) {
        return Err(X0uError::Validation(
            "credential key must not contain control characters".into(),
        ));
    }
    if key.len() > MAX_CREDENTIAL_KEY_LEN {
        return Err(X0uError::Validation(format!(
            "credential key exceeds maximum length of {MAX_CREDENTIAL_KEY_LEN} bytes"
        )));
    }
    Ok(key)
}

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

/// OS-abstracted secret storage (Windows Credential Manager on Windows).
pub trait CredentialStore: Send + Sync {
    fn store_secret(&self, key: &str, secret: &str) -> X0uResult<()>;
    fn load_secret(&self, key: &str) -> X0uResult<Option<String>>;
    fn delete_secret(&self, key: &str) -> X0uResult<()>;
}

/// OS-abstracted overlay host capability for extensible HUD plugins.
pub trait OverlayHost: Send + Sync {
    fn supported_modes(&self) -> Vec<OverlaySurfaceMode>;
}

/// OS-abstracted external system browser launcher.
pub trait BrowserOpener: Send + Sync {
    fn open_external_url(&self, url: &str) -> X0uResult<()>;
}

pub fn create_platform_paths() -> Box<dyn PlatformPaths> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPlatform::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        compile_error!(
            "Only Windows is implemented in Phase 1; add OS module behind platform/ traits."
        );
    }
}

pub fn create_jvm_discoverer() -> Box<dyn JvmDiscoverer> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPlatform::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        compile_error!(
            "Only Windows is implemented in Phase 1; add OS module behind platform/ traits."
        );
    }
}

pub fn create_credential_store() -> Box<dyn CredentialStore> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPlatform::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        compile_error!(
            "Only Windows is implemented in Phase 1; add OS module behind platform/ traits."
        );
    }
}

pub fn create_browser_opener() -> Box<dyn BrowserOpener> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPlatform::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        compile_error!(
            "Only Windows is implemented in Phase 1; add OS module behind platform/ traits."
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    struct MockCredentialStore {
        entries: Mutex<HashMap<String, String>>,
        fail_next: Mutex<bool>,
    }

    impl MockCredentialStore {
        fn new() -> Self {
            Self {
                entries: Mutex::new(HashMap::new()),
                fail_next: Mutex::new(false),
            }
        }

        fn simulate_backend_failure(&self) {
            *self.fail_next.lock().unwrap() = true;
        }

        fn check_failure(&self) -> X0uResult<()> {
            let mut flag = self.fail_next.lock().unwrap();
            if *flag {
                *flag = false;
                return Err(X0uError::CredentialStore(
                    "simulated backend failure".into(),
                ));
            }
            Ok(())
        }
    }

    impl CredentialStore for MockCredentialStore {
        fn store_secret(&self, key: &str, secret: &str) -> X0uResult<()> {
            validate_credential_key(key)?;
            if secret.is_empty() {
                return Err(X0uError::Validation("secret cannot be empty".into()));
            }
            self.check_failure()?;
            self.entries
                .lock()
                .unwrap()
                .insert(key.to_string(), secret.to_string());
            Ok(())
        }

        fn load_secret(&self, key: &str) -> X0uResult<Option<String>> {
            validate_credential_key(key)?;
            self.check_failure()?;
            Ok(self.entries.lock().unwrap().get(key).cloned())
        }

        fn delete_secret(&self, key: &str) -> X0uResult<()> {
            validate_credential_key(key)?;
            self.check_failure()?;
            self.entries.lock().unwrap().remove(key);
            Ok(())
        }
    }

    #[test]
    fn secret_string_redacts_debug_and_display() {
        let secret = SecretString::new("super-secret-oauth-token");
        assert_eq!(format!("{secret:?}"), "SecretString([REDACTED])");
        assert_eq!(format!("{secret}"), "[REDACTED]");
        assert_eq!(secret.expose_secret(), "super-secret-oauth-token");
    }

    #[test]
    fn validates_credential_keys() {
        assert!(validate_credential_key("").is_err());
        assert!(validate_credential_key("   ").is_err());
        assert!(validate_credential_key(" key").is_err());
        assert!(validate_credential_key("key\0name").is_err());
        assert!(validate_credential_key(&"a".repeat(257)).is_err());
        assert_eq!(
            validate_credential_key("account:ms_refresh").unwrap(),
            "account:ms_refresh"
        );
    }

    #[test]
    fn mock_credential_store_handles_crud_missing_and_errors() {
        let store = MockCredentialStore::new();
        assert_eq!(store.load_secret("acc1:refresh").unwrap(), None);

        store.store_secret("acc1:refresh", "tok-123").unwrap();
        assert_eq!(
            store.load_secret("acc1:refresh").unwrap().as_deref(),
            Some("tok-123")
        );

        store.simulate_backend_failure();
        assert!(matches!(
            store.load_secret("acc1:refresh"),
            Err(X0uError::CredentialStore(_))
        ));

        store.delete_secret("acc1:refresh").unwrap();
        assert_eq!(store.load_secret("acc1:refresh").unwrap(), None);
    }
}
