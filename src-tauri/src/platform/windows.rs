use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Mutex;
use std::time::Duration;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;
use zeroize::Zeroize;

use crate::error::{X0uError, X0uResult};
use crate::platform::dpapi::{dpapi_protect, dpapi_unprotect};
use crate::platform::{
    validate_credential_key, BrowserOpener, CredentialStore, JvmCandidate, JvmDiscoverer,
    OverlayHost, OverlaySurfaceMode, PlatformPaths, ProcessLauncher, SpawnSpec,
    CREDENTIAL_SERVICE_NAMESPACE,
};

pub struct WindowsPlatform {
    qualifier: &'static str,
    organization: &'static str,
    application: &'static str,
    secrets_dir_override: Option<PathBuf>,
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self {
            qualifier: "io",
            organization: "x0u",
            application: "X0U",
            secrets_dir_override: None,
        }
    }

    #[cfg(test)]
    fn with_secrets_dir(secrets_dir: PathBuf) -> Self {
        Self {
            secrets_dir_override: Some(secrets_dir),
            ..Self::new()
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

const WINDOWS_CRED_MAX_BLOB_BYTES: usize = 2560;
const CRED_META_SCHEMA_VERSION: u32 = 1;
const RENAME_MAX_ATTEMPTS: u32 = 5;
const RENAME_RETRY_DELAY_MS: u64 = 20;
const NAMED_MUTEX_TIMEOUT_MS: u32 = 10_000;

static CRED_STORE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ActiveCredentialBackend {
    CredentialManager,
    Dpapi,
    Deleted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialBackendMeta {
    schema_version: u32,
    active_backend: ActiveCredentialBackend,
}

fn sha256_key_hex(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// RAII guard for a per-key Windows named mutex (`Local\x0u_cred_<sha256(key)>`).
struct NamedMutexGuard {
    handle: HANDLE,
}

impl Drop for NamedMutexGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: Handle was acquired via CreateMutexW and is owned by this guard.
            unsafe {
                ReleaseMutex(self.handle);
                CloseHandle(self.handle);
            }
        }
    }
}

fn acquire_cross_process_key_lock(key: &str) -> X0uResult<NamedMutexGuard> {
    let mutex_name = format!("Local\\x0u_cred_{}", sha256_key_hex(key));
    let wide_name: Vec<u16> = mutex_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: `wide_name` is NUL-terminated UTF-16 and valid for the duration of CreateMutexW.
    let handle = unsafe { CreateMutexW(ptr::null(), 0, wide_name.as_ptr()) };
    if handle.is_null() {
        return Err(X0uError::CredentialStore(
            "failed to create Windows cross-process credential mutex".into(),
        ));
    }

    // SAFETY: `handle` is a valid synchronization handle returned by CreateMutexW.
    let wait_res = unsafe { WaitForSingleObject(handle, NAMED_MUTEX_TIMEOUT_MS) };
    match wait_res {
        WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(NamedMutexGuard { handle }),
        _ => {
            unsafe {
                CloseHandle(handle);
            }
            Err(X0uError::CredentialStore(
                "timed out or failed acquiring Windows cross-process credential mutex".into(),
            ))
        }
    }
}

fn write_bytes_durable_atomic(tmp_path: &Path, dest_path: &Path, bytes: &[u8]) -> X0uResult<()> {
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(tmp_path)
            .map_err(|e| X0uError::CredentialStore(format!("failed creating temp file: {e}")))?;
        file.write_all(bytes).map_err(|e| {
            let _ = std::fs::remove_file(tmp_path);
            X0uError::CredentialStore(format!("failed writing temp file: {e}"))
        })?;
        file.sync_all().map_err(|e| {
            let _ = std::fs::remove_file(tmp_path);
            X0uError::CredentialStore(format!("failed syncing temp file: {e}"))
        })?;
    }

    for attempt in 1..=RENAME_MAX_ATTEMPTS {
        match std::fs::rename(tmp_path, dest_path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let raw = err.raw_os_error();
                let transient = err.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(raw, Some(5 | 32 | 33));
                if transient && attempt < RENAME_MAX_ATTEMPTS {
                    std::thread::sleep(Duration::from_millis(RENAME_RETRY_DELAY_MS));
                    continue;
                }
                let _ = std::fs::remove_file(tmp_path);
                return Err(X0uError::CredentialStore(format!(
                    "failed committing atomic file replacement: {err}"
                )));
            }
        }
    }

    let _ = std::fs::remove_file(tmp_path);
    Err(X0uError::CredentialStore(
        "exhausted retries committing atomic file replacement".into(),
    ))
}

fn credential_entry(key: &str) -> X0uResult<keyring::Entry> {
    let valid_key = validate_credential_key(key)?;
    keyring::Entry::new(CREDENTIAL_SERVICE_NAMESPACE, valid_key).map_err(|e| {
        X0uError::CredentialStore(format!("failed to initialize credential entry: {e}"))
    })
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeleteFailurePoint {
    AfterTombstoneCommit,
    AfterDpapiDeletion,
    AfterCredMgrDeletion,
}

impl WindowsPlatform {
    fn secrets_dir(&self) -> X0uResult<PathBuf> {
        if let Some(ref dir) = self.secrets_dir_override {
            return Ok(dir.clone());
        }
        Ok(self.data_dir()?.join("auth").join("secrets"))
    }

    fn meta_path(&self, key: &str) -> X0uResult<PathBuf> {
        Ok(self
            .secrets_dir()?
            .join(format!("{}.meta.json", sha256_key_hex(key))))
    }

    fn dpapi_path(&self, key: &str) -> X0uResult<PathBuf> {
        Ok(self
            .secrets_dir()?
            .join(format!("{}.dpapi", sha256_key_hex(key))))
    }

    fn read_meta(&self, key: &str) -> X0uResult<Option<CredentialBackendMeta>> {
        let path = self.meta_path(key)?;
        if !path.is_file() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&path).map_err(|e| {
            X0uError::CredentialStore(format!("failed reading credential metadata: {e}"))
        })?;
        let meta: CredentialBackendMeta = serde_json::from_str(&raw).map_err(|e| {
            X0uError::CredentialStore(format!("corrupted credential metadata: {e}"))
        })?;
        Ok(Some(meta))
    }

    fn write_meta_atomic(&self, key: &str, backend: ActiveCredentialBackend) -> X0uResult<()> {
        let dir = self.secrets_dir()?;
        std::fs::create_dir_all(&dir)
            .map_err(|e| X0uError::CredentialStore(format!("failed creating secrets dir: {e}")))?;
        let path = self.meta_path(key)?;
        let tmp = dir.join(format!("{}.meta.json.tmp", sha256_key_hex(key)));
        let meta = CredentialBackendMeta {
            schema_version: CRED_META_SCHEMA_VERSION,
            active_backend: backend,
        };
        let serialized = serde_json::to_string_pretty(&meta).map_err(|e| {
            X0uError::CredentialStore(format!("failed serializing credential metadata: {e}"))
        })?;
        write_bytes_durable_atomic(&tmp, &path, serialized.as_bytes())
    }

    fn write_dpapi_verified(&self, key: &str, secret: &str) -> X0uResult<()> {
        let dir = self.secrets_dir()?;
        std::fs::create_dir_all(&dir)
            .map_err(|e| X0uError::CredentialStore(format!("failed creating secrets dir: {e}")))?;
        let path = self.dpapi_path(key)?;
        let tmp = dir.join(format!("{}.dpapi.tmp", sha256_key_hex(key)));

        let encrypted = dpapi_protect(secret.as_bytes())?;
        write_bytes_durable_atomic(&tmp, &path, &encrypted)?;

        // Read back and decrypt to verify integrity before metadata switch
        let mut verified = self.read_dpapi_secret(key)?.ok_or_else(|| {
            X0uError::CredentialStore("DPAPI verification read returned missing file".into())
        })?;
        let matches = verified == secret;
        verified.zeroize();
        if !matches {
            return Err(X0uError::CredentialStore(
                "DPAPI verification mismatch after write".into(),
            ));
        }
        Ok(())
    }

    fn read_dpapi_secret(&self, key: &str) -> X0uResult<Option<String>> {
        let path = self.dpapi_path(key)?;
        if !path.is_file() {
            return Ok(None);
        }
        let ciphertext = std::fs::read(&path).map_err(|e| {
            X0uError::CredentialStore(format!("failed reading DPAPI secret file: {e}"))
        })?;
        let mut plain_bytes = dpapi_unprotect(&ciphertext)?;
        let text = String::from_utf8(std::mem::take(&mut plain_bytes)).map_err(|e| {
            let mut raw = e.into_bytes();
            raw.zeroize();
            X0uError::CredentialStore("DPAPI decrypted payload is not valid UTF-8".into())
        })?;
        Ok(Some(text))
    }

    fn write_cred_mgr_verified(&self, key: &str, secret: &str) -> X0uResult<()> {
        let entry = credential_entry(key)?;
        entry.set_password(secret).map_err(|_| {
            X0uError::CredentialStore(format!(
                "failed storing credential for key '{key}' in Windows Credential Manager"
            ))
        })?;
        let mut readback = match entry.get_password() {
            Ok(v) => v,
            Err(_) => {
                return Err(X0uError::CredentialStore(format!(
                    "failed verifying credential for key '{key}' in Windows Credential Manager"
                )))
            }
        };
        let matches = readback == secret;
        readback.zeroize();
        if !matches {
            return Err(X0uError::CredentialStore(format!(
                "Windows Credential Manager verification mismatch for key '{key}'"
            )));
        }
        Ok(())
    }

    fn read_cred_mgr_secret(&self, key: &str) -> X0uResult<Option<String>> {
        let entry = credential_entry(key)?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(X0uError::CredentialStore(format!(
                "failed loading credential for key '{key}' from Windows Credential Manager"
            ))),
        }
    }

    fn delete_cred_mgr_secret(&self, key: &str) -> X0uResult<()> {
        let entry = credential_entry(key)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(X0uError::CredentialStore(format!(
                "failed deleting credential for key '{key}' from Windows Credential Manager"
            ))),
        }
    }

    fn delete_secret_internal(
        &self,
        valid_key: &str,
        #[cfg(test)] fail_at: Option<DeleteFailurePoint>,
    ) -> X0uResult<()> {
        let meta_path = self.meta_path(valid_key)?;
        let dpapi_path = self.dpapi_path(valid_key)?;
        let dir = self.secrets_dir()?;
        let hash = sha256_key_hex(valid_key);

        // 1. Atomically write and durably commit the Deleted tombstone first
        self.write_meta_atomic(valid_key, ActiveCredentialBackend::Deleted)?;

        #[cfg(test)]
        if fail_at == Some(DeleteFailurePoint::AfterTombstoneCommit) {
            return Err(X0uError::CredentialStore(
                "injected failure after tombstone commit".into(),
            ));
        }

        // 2. Remove DPAPI files and temporary files
        if dpapi_path.exists() {
            std::fs::remove_file(&dpapi_path).map_err(|e| {
                X0uError::CredentialStore(format!("failed deleting DPAPI secret: {e}"))
            })?;
        }
        let _ = std::fs::remove_file(dir.join(format!("{hash}.dpapi.tmp")));
        let _ = std::fs::remove_file(dir.join(format!("{hash}.meta.json.tmp")));

        #[cfg(test)]
        if fail_at == Some(DeleteFailurePoint::AfterDpapiDeletion) {
            return Err(X0uError::CredentialStore(
                "injected failure after DPAPI deletion".into(),
            ));
        }

        // 3. Remove Credential Manager entry
        self.delete_cred_mgr_secret(valid_key)?;

        #[cfg(test)]
        if fail_at == Some(DeleteFailurePoint::AfterCredMgrDeletion) {
            return Err(X0uError::CredentialStore(
                "injected failure after Credential Manager deletion".into(),
            ));
        }

        // 4. Confirm both backends are deleted before removing the tombstone
        if dpapi_path.exists() {
            return Err(X0uError::CredentialStore(
                "DPAPI secret file still exists after deletion".into(),
            ));
        }
        if self.read_cred_mgr_secret(valid_key)?.is_some() {
            self.delete_cred_mgr_secret(valid_key)?;
            if self.read_cred_mgr_secret(valid_key)?.is_some() {
                return Err(X0uError::CredentialStore(
                    "Credential Manager entry still exists after deletion".into(),
                ));
            }
        }

        if meta_path.exists() {
            std::fs::remove_file(&meta_path).map_err(|e| {
                X0uError::CredentialStore(format!("failed deleting credential tombstone: {e}"))
            })?;
        }
        Ok(())
    }
}

impl CredentialStore for WindowsPlatform {
    fn store_secret(&self, key: &str, secret: &str) -> X0uResult<()> {
        let valid_key = validate_credential_key(key)?;
        if secret.is_empty() || secret.contains('\0') {
            return Err(X0uError::Validation(
                "credential secret must be non-empty and contain no NUL bytes".into(),
            ));
        }

        let _in_proc = CRED_STORE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cross_proc = acquire_cross_process_key_lock(valid_key)?;

        let previous_backend = self.read_meta(valid_key)?.map(|m| m.active_backend);
        let utf16_bytes = secret.encode_utf16().count() * 2;
        let target_backend = if utf16_bytes <= WINDOWS_CRED_MAX_BLOB_BYTES {
            ActiveCredentialBackend::CredentialManager
        } else {
            ActiveCredentialBackend::Dpapi
        };

        // 1. Write and verify the new backend first
        match target_backend {
            ActiveCredentialBackend::CredentialManager => {
                self.write_cred_mgr_verified(valid_key, secret)?;
            }
            ActiveCredentialBackend::Dpapi => {
                self.write_dpapi_verified(valid_key, secret)?;
            }
            ActiveCredentialBackend::Deleted => unreachable!(),
        }

        // 2. Atomically commit active-backend metadata
        self.write_meta_atomic(valid_key, target_backend)?;

        // 3. Only after metadata commit, remove the previous backend if it changed
        match (previous_backend, target_backend) {
            (Some(ActiveCredentialBackend::Dpapi), ActiveCredentialBackend::CredentialManager) => {
                let _ = std::fs::remove_file(self.dpapi_path(valid_key)?);
            }
            (Some(ActiveCredentialBackend::CredentialManager), ActiveCredentialBackend::Dpapi) => {
                let _ = self.delete_cred_mgr_secret(valid_key);
            }
            _ => {}
        }

        Ok(())
    }

    fn load_secret(&self, key: &str) -> X0uResult<Option<String>> {
        let valid_key = validate_credential_key(key)?;
        let _in_proc = CRED_STORE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cross_proc = acquire_cross_process_key_lock(valid_key)?;

        match self.read_meta(valid_key)? {
            Some(meta) => match meta.active_backend {
                ActiveCredentialBackend::CredentialManager => self.read_cred_mgr_secret(valid_key),
                ActiveCredentialBackend::Dpapi => self.read_dpapi_secret(valid_key),
                // Tombstone: never fall back to Credential Manager
                ActiveCredentialBackend::Deleted => Ok(None),
            },
            // No metadata: only check Credential Manager (ignores unindexed incomplete .dpapi)
            None => self.read_cred_mgr_secret(valid_key),
        }
    }

    fn delete_secret(&self, key: &str) -> X0uResult<()> {
        let valid_key = validate_credential_key(key)?;
        let _in_proc = CRED_STORE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cross_proc = acquire_cross_process_key_lock(valid_key)?;

        self.delete_secret_internal(
            valid_key,
            #[cfg(test)]
            None,
        )
    }
}

impl OverlayHost for WindowsPlatform {
    fn supported_modes(&self) -> Vec<OverlaySurfaceMode> {
        vec![OverlaySurfaceMode::BorderlessWindow]
    }
}

impl BrowserOpener for WindowsPlatform {
    fn open_external_url(&self, raw_url: &str) -> X0uResult<()> {
        if raw_url.contains('\0') {
            return Err(X0uError::Validation("URL contains NUL byte".into()));
        }
        let parsed = url::Url::parse(raw_url)
            .map_err(|e| X0uError::Validation(format!("invalid external URL: {e}")))?;
        if parsed.scheme() != "https" {
            return Err(X0uError::Validation(
                "external browser URL must use https scheme".into(),
            ));
        }

        let wide_op: Vec<u16> = "open\0".encode_utf16().collect();
        let wide_url: Vec<u16> = parsed
            .as_str()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: `wide_op` and `wide_url` are NUL-terminated UTF-16 strings; SW_SHOWNORMAL = 1.
        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                wide_op.as_ptr(),
                wide_url.as_ptr(),
                ptr::null(),
                ptr::null(),
                1,
            )
        };
        if (result as isize) <= 32 {
            return Err(X0uError::Platform(format!(
                "ShellExecuteW failed to open system browser (code {})",
                result as isize
            )));
        }
        Ok(())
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

    #[test]
    fn windows_credential_store_rejects_invalid_inputs() {
        let platform = WindowsPlatform::new();
        assert!(matches!(
            platform.store_secret("", "secret"),
            Err(X0uError::Validation(_))
        ));
        assert!(matches!(
            platform.store_secret("valid-key", ""),
            Err(X0uError::Validation(_))
        ));
        assert!(matches!(
            platform.load_secret("   "),
            Err(X0uError::Validation(_))
        ));
        assert!(matches!(
            platform.delete_secret("bad\0key"),
            Err(X0uError::Validation(_))
        ));
    }

    #[test]
    fn windows_credential_store_boundary_and_dpapi_transitions() {
        struct TestGuard<'a> {
            platform: &'a WindowsPlatform,
            key: String,
            dir: PathBuf,
        }
        impl Drop for TestGuard<'_> {
            fn drop(&mut self) {
                let _ = self.platform.delete_secret(&self.key);
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }

        let dir = std::env::temp_dir().join(format!("x0u_cred_trans_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let platform = WindowsPlatform::with_secrets_dir(dir.clone());
        let key = format!("x0u_test_trans_{}", std::process::id());
        let _guard = TestGuard {
            platform: &platform,
            key: key.clone(),
            dir: dir.clone(),
        };

        // Exact boundary: 1280 ASCII chars = 2560 UTF-16 bytes -> Credential Manager
        let at_limit = "a".repeat(1280);
        platform.store_secret(&key, &at_limit).unwrap();
        assert_eq!(
            platform.read_meta(&key).unwrap().unwrap().active_backend,
            ActiveCredentialBackend::CredentialManager
        );
        assert_eq!(
            platform.load_secret(&key).unwrap().as_deref(),
            Some(at_limit.as_str())
        );
        assert!(!platform.dpapi_path(&key).unwrap().exists());

        // Transition CredMgr -> DPAPI: 1281 ASCII chars = 2562 UTF-16 bytes
        let over_limit = "b".repeat(1281);
        platform.store_secret(&key, &over_limit).unwrap();
        assert_eq!(
            platform.read_meta(&key).unwrap().unwrap().active_backend,
            ActiveCredentialBackend::Dpapi
        );
        assert_eq!(
            platform.load_secret(&key).unwrap().as_deref(),
            Some(over_limit.as_str())
        );
        assert!(platform.dpapi_path(&key).unwrap().is_file());
        // Old Credential Manager entry must have been removed after transition
        assert_eq!(platform.read_cred_mgr_secret(&key).unwrap(), None);

        // Transition DPAPI -> CredMgr: shrink back to small secret
        let small = "small-oauth-token";
        platform.store_secret(&key, small).unwrap();
        assert_eq!(
            platform.read_meta(&key).unwrap().unwrap().active_backend,
            ActiveCredentialBackend::CredentialManager
        );
        assert_eq!(platform.load_secret(&key).unwrap().as_deref(), Some(small));
        assert!(!platform.dpapi_path(&key).unwrap().exists());

        // Delete clears both backends
        platform.delete_secret(&key).unwrap();
        assert_eq!(platform.load_secret(&key).unwrap(), None);
        assert!(!platform.meta_path(&key).unwrap().exists());
    }

    #[test]
    fn windows_credential_store_interrupted_transition_and_corrupt_dpapi() {
        struct TestGuard<'a> {
            platform: &'a WindowsPlatform,
            key: String,
            dir: PathBuf,
        }
        impl Drop for TestGuard<'_> {
            fn drop(&mut self) {
                let _ = self.platform.delete_secret(&self.key);
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }

        let dir = std::env::temp_dir().join(format!("x0u_cred_recov_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let platform = WindowsPlatform::with_secrets_dir(dir.clone());
        let key = format!("x0u_test_recov_{}", std::process::id());
        let _guard = TestGuard {
            platform: &platform,
            key: key.clone(),
            dir: dir.clone(),
        };

        // Case 1: Interrupted CredMgr -> DPAPI before meta.json commit (unindexed .dpapi)
        platform.store_secret(&key, "valid-old-secret").unwrap();
        platform
            .write_dpapi_verified(&key, &"z".repeat(1500))
            .unwrap();
        // meta.json still says CredentialManager -> must return old valid secret, never stale/uncommitted DPAPI
        assert_eq!(
            platform.load_secret(&key).unwrap().as_deref(),
            Some("valid-old-secret")
        );

        // Case 2: Interrupted after meta.json commit to DPAPI (stale CredMgr still present)
        platform
            .write_meta_atomic(&key, ActiveCredentialBackend::Dpapi)
            .unwrap();
        assert_eq!(
            platform.load_secret(&key).unwrap().as_deref(),
            Some("z".repeat(1500).as_str())
        );

        // Case 3: Corrupted DPAPI blob returns explicit error
        std::fs::write(platform.dpapi_path(&key).unwrap(), b"corrupted-dpapi-bytes").unwrap();
        assert!(matches!(
            platform.load_secret(&key),
            Err(X0uError::CredentialStore(_))
        ));
    }

    #[test]
    fn windows_credential_store_concurrent_same_key_operations() {
        use std::sync::Arc;
        let dir = std::env::temp_dir().join(format!("x0u_cred_conc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let platform = Arc::new(WindowsPlatform::with_secrets_dir(dir.clone()));
        let key = format!("x0u_test_conc_{}", std::process::id());

        let mut handles = Vec::new();
        for i in 0..6 {
            let p = Arc::clone(&platform);
            let k = key.clone();
            handles.push(std::thread::spawn(move || {
                let val = if i % 2 == 0 {
                    format!("small-{i}")
                } else {
                    "x".repeat(1400)
                };
                p.store_secret(&k, &val).unwrap();
                let loaded = p.load_secret(&k).unwrap();
                assert!(loaded.is_some());
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        platform.delete_secret(&key).unwrap();
        assert_eq!(platform.load_secret(&key).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_credential_store_roundtrip_and_cleanup() {
        struct TestCredentialGuard<'a> {
            platform: &'a WindowsPlatform,
            key: String,
            dir: PathBuf,
        }
        impl Drop for TestCredentialGuard<'_> {
            fn drop(&mut self) {
                let _ = self.platform.delete_secret(&self.key);
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }

        let dir = std::env::temp_dir().join(format!("x0u_cred_rt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let platform = WindowsPlatform::with_secrets_dir(dir.clone());
        let test_key = format!("x0u_test_cred_{}", std::process::id());
        let _guard = TestCredentialGuard {
            platform: &platform,
            key: test_key.clone(),
            dir,
        };

        let _ = platform.delete_secret(&test_key);
        assert_eq!(platform.load_secret(&test_key).unwrap(), None);

        platform
            .store_secret(&test_key, "test-secret-value")
            .expect("Windows Credential Manager store should succeed");
        assert_eq!(
            platform.load_secret(&test_key).unwrap().as_deref(),
            Some("test-secret-value")
        );

        platform
            .delete_secret(&test_key)
            .expect("Windows Credential Manager delete should succeed");
        assert_eq!(platform.load_secret(&test_key).unwrap(), None);
    }

    #[test]
    fn windows_credential_store_tombstone_deletion_recovery() {
        struct TestGuard<'a> {
            platform: &'a WindowsPlatform,
            key: String,
            dir: PathBuf,
        }
        impl Drop for TestGuard<'_> {
            fn drop(&mut self) {
                let _ = self.platform.delete_secret(&self.key);
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }

        let dir = std::env::temp_dir().join(format!("x0u_cred_tomb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let platform = WindowsPlatform::with_secrets_dir(dir.clone());
        let key = format!("x0u_test_tomb_{}", std::process::id());
        let _guard = TestGuard {
            platform: &platform,
            key: key.clone(),
            dir: dir.clone(),
        };

        // Seed BOTH Credential Manager and DPAPI so any resurrection would be caught
        platform.store_secret(&key, "small-secret").unwrap();
        platform.write_dpapi_verified(&key, &"d".repeat(1400)).unwrap();

        // 1. Fail immediately after tombstone commit: CredMgr & DPAPI still exist,
        //    but load_secret MUST return Ok(None) and NEVER resurrect!
        assert!(platform
            .delete_secret_internal(&key, Some(DeleteFailurePoint::AfterTombstoneCommit))
            .is_err());
        assert_eq!(
            platform.read_meta(&key).unwrap().unwrap().active_backend,
            ActiveCredentialBackend::Deleted
        );
        assert_eq!(platform.load_secret(&key).unwrap(), None);
        assert!(platform.read_cred_mgr_secret(&key).unwrap().is_some());

        // 2. Fail after DPAPI deletion (before CredMgr deletion): tombstone remains, load_secret returns Ok(None)
        assert!(platform
            .delete_secret_internal(&key, Some(DeleteFailurePoint::AfterDpapiDeletion))
            .is_err());
        assert!(!platform.dpapi_path(&key).unwrap().exists());
        assert_eq!(platform.load_secret(&key).unwrap(), None);

        // 3. Fail after CredMgr deletion (before tombstone removal): CredMgr is gone, tombstone remains
        assert!(platform
            .delete_secret_internal(&key, Some(DeleteFailurePoint::AfterCredMgrDeletion))
            .is_err());
        assert_eq!(platform.read_cred_mgr_secret(&key).unwrap(), None);
        assert!(platform.meta_path(&key).unwrap().is_file());
        assert_eq!(platform.load_secret(&key).unwrap(), None);

        // 4. Resume cleanup with normal delete_secret -> removes tombstone; repeated delete is idempotent
        platform.delete_secret(&key).unwrap();
        assert!(!platform.meta_path(&key).unwrap().exists());
        platform.delete_secret(&key).unwrap();
        assert_eq!(platform.load_secret(&key).unwrap(), None);
    }

    #[test]
    fn windows_named_mutex_recovers_from_abandoned_owner() {
        let key = format!("x0u_test_mutex_{}", std::process::id());
        let mutex_name = format!("Local\\x0u_cred_{}", sha256_key_hex(&key));
        let wide_name: Vec<u16> = mutex_name.encode_utf16().chain(std::iter::once(0)).collect();

        // Spawn a thread that acquires the Win32 named mutex and exits WITHOUT releasing it,
        // forcing Windows to mark the mutex abandoned (WAIT_ABANDONED).
        let t = std::thread::spawn(move || {
            let h = unsafe { CreateMutexW(ptr::null(), 0, wide_name.as_ptr()) };
            assert!(!h.is_null());
            let res = unsafe { WaitForSingleObject(h, 5_000) };
            assert_eq!(res, WAIT_OBJECT_0);
            // Intentionally leak handle / exit thread without ReleaseMutex to simulate crash
        });
        t.join().unwrap();

        // Our guard must recover cleanly from WAIT_ABANDONED
        let guard = acquire_cross_process_key_lock(&key)
            .expect("should recover from abandoned Windows named mutex");
        drop(guard);
    }

    #[test]
    fn windows_cross_process_named_mutex_serialization() {
        use std::io::{BufRead, BufReader};
        use std::process::{Child, Command, Stdio};
        use std::sync::mpsc;

        // Child process branch: invoked by parent with X0U_CHILD_MUTEX_KEY set
        if let Ok(child_key) = std::env::var("X0U_CHILD_MUTEX_KEY") {
            println!("CHILD_WAITING");
            let _ = std::io::stdout().flush();
            let _guard = acquire_cross_process_key_lock(&child_key)
                .expect("child should acquire mutex after parent releases");
            println!("CHILD_ACQUIRED");
            let _ = std::io::stdout().flush();
            return;
        }

        struct ChildGuard(Option<Child>);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                if let Some(mut c) = self.0.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        }

        let key = format!("x0u_xproc_key_{}", std::process::id());
        let other_key = format!("x0u_xproc_other_{}", std::process::id());

        // 1. Parent acquires mutex for `key`
        let parent_guard = acquire_cross_process_key_lock(&key)
            .expect("parent should acquire named mutex");

        // 2. Different credential key acquires its own mutex independently
        let other_guard = acquire_cross_process_key_lock(&other_key)
            .expect("independent key mutex should not block");
        drop(other_guard);

        // 3. Spawn separate OS child process targeting the same `key`
        let exe = std::env::current_exe().expect("current_exe should resolve");
        let mut child = Command::new(exe)
            .args([
                "--exact",
                "platform::windows::tests::windows_cross_process_named_mutex_serialization",
                "--nocapture",
            ])
            .env("X0U_CHILD_MUTEX_KEY", &key)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("should spawn child test process");

        let stdout = child.stdout.take().expect("child stdout should be piped");
        let mut child_guard = ChildGuard(Some(child));

        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });

        // Wait for child to signal it is entering acquire_cross_process_key_lock
        let mut saw_waiting = false;
        while let Ok(line) = rx.recv_timeout(Duration::from_secs(5)) {
            if line.trim() == "CHILD_WAITING" {
                saw_waiting = true;
                break;
            }
        }
        assert!(saw_waiting, "child process did not signal CHILD_WAITING");

        // 4. Child must NOT acquire while parent holds the mutex
        let premature = rx.recv_timeout(Duration::from_millis(300));
        assert!(
            premature.is_err(),
            "child acquired mutex prematurely while parent still held it: {premature:?}"
        );

        // 5. Parent releases mutex -> child must acquire and exit 0
        drop(parent_guard);

        let mut saw_acquired = false;
        while let Ok(line) = rx.recv_timeout(Duration::from_secs(5)) {
            if line.trim() == "CHILD_ACQUIRED" {
                saw_acquired = true;
                break;
            }
        }
        assert!(saw_acquired, "child did not acquire mutex after parent release");

        let status = child_guard
            .0
            .take()
            .unwrap()
            .wait()
            .expect("child wait should succeed");
        assert!(status.success(), "child process exited with {status}");
    }

    #[test]
    fn windows_atomic_meta_replacement_when_destination_exists() {
        use std::os::windows::fs::OpenOptionsExt;

        struct DirGuard(PathBuf);
        impl Drop for DirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = std::env::temp_dir().join(format!("x0u_meta_repl_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _dir_guard = DirGuard(dir.clone());
        let platform = WindowsPlatform::with_secrets_dir(dir.clone());
        let key = format!("x0u_test_repl_{}", std::process::id());
        let hash = sha256_key_hex(&key);
        let meta_path = platform.meta_path(&key).unwrap();
        let tmp_path = dir.join(format!("{hash}.meta.json.tmp"));

        // 1. Initial write
        platform
            .write_meta_atomic(&key, ActiveCredentialBackend::CredentialManager)
            .unwrap();
        assert_eq!(
            platform.read_meta(&key).unwrap().unwrap().active_backend,
            ActiveCredentialBackend::CredentialManager
        );
        assert!(!tmp_path.exists());

        // 2. Replace existing destination
        platform
            .write_meta_atomic(&key, ActiveCredentialBackend::Dpapi)
            .unwrap();
        assert_eq!(
            platform.read_meta(&key).unwrap().unwrap().active_backend,
            ActiveCredentialBackend::Dpapi
        );
        assert!(!tmp_path.exists());

        // 3. Hold exclusive lock (share_mode = 0) on existing destination so rename fails;
        //    verify previous metadata remains intact and .tmp is cleaned up.
        let locked_dest = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&meta_path)
            .unwrap();

        let err_res = platform.write_meta_atomic(&key, ActiveCredentialBackend::CredentialManager);
        assert!(matches!(err_res, Err(X0uError::CredentialStore(_))));
        drop(locked_dest);

        assert!(!tmp_path.exists());
        assert_eq!(
            platform.read_meta(&key).unwrap().unwrap().active_backend,
            ActiveCredentialBackend::Dpapi
        );
    }
}
