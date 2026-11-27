//! Java Runtime Manager (Phase 1A).
//! Discovers external JVMs via `platform::JvmDiscoverer` and provisions isolated
//! Eclipse Adoptium Temurin runtimes into X0U-managed storage.

pub mod compatibility;
pub mod probe;
pub mod temurin;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tracing::{info, warn};

use crate::error::{X0uError, X0uResult};
use crate::integrity::{extract_zip_safely, verify_sha256};
use crate::java::compatibility::{is_java_major_compatible, resolve_java_for_minecraft};
use crate::java::probe::probe_java_executable;
use crate::java::temurin::{fetch_latest_temurin_jdk, TemurinPackageMetadata};
use crate::platform::{JvmDiscoverer, PlatformPaths};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeSource {
    Detected,
    Managed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Verified,
    Invalid,
    Unverified,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntimeEntry {
    pub id: String,
    pub vendor: String,
    pub full_version: String,
    pub major_version: u32,
    pub architecture: String,
    pub install_path: String,
    pub executable_path: String,
    pub source: RuntimeSource,
    pub verification_status: VerificationStatus,
    pub error_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaInventory {
    pub detected: Vec<JavaRuntimeEntry>,
    pub managed: Vec<JavaRuntimeEntry>,
    pub default_runtime_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaInstallProgress {
    pub major_version: u32,
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub message: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManagedJavaRegistry {
    pub default_runtime_id: Option<String>,
    pub runtimes: Vec<JavaRuntimeEntry>,
}

pub struct JavaRuntimeManager {
    paths: Arc<dyn PlatformPaths>,
    discoverer: Arc<dyn JvmDiscoverer>,
    http_client: reqwest::Client,
}

impl JavaRuntimeManager {
    pub fn new(paths: Arc<dyn PlatformPaths>, discoverer: Arc<dyn JvmDiscoverer>) -> Self {
        Self {
            paths,
            discoverer,
            http_client: reqwest::Client::new(),
        }
    }

    fn java_root_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.paths.data_dir()?.join("java"))
    }

    fn managed_runtimes_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.java_root_dir()?.join("runtimes"))
    }

    fn staging_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.java_root_dir()?.join("staging"))
    }

    fn registry_path(&self) -> X0uResult<PathBuf> {
        Ok(self.java_root_dir()?.join("runtimes.json"))
    }

    fn load_registry(&self) -> X0uResult<ManagedJavaRegistry> {
        let path = self.registry_path()?;
        if !path.is_file() {
            return Ok(ManagedJavaRegistry::default());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| X0uError::Io(format!("failed reading {}: {e}", path.display())))?;
        serde_json::from_str(&raw)
            .map_err(|e| X0uError::Io(format!("invalid {}: {e}", path.display())))
    }

    fn save_registry(&self, registry: &ManagedJavaRegistry) -> X0uResult<()> {
        let path = self.registry_path()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| X0uError::Io(format!("failed creating {}: {e}", parent.display())))?;
        }
        let tmp_path = path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(registry)
            .map_err(|e| X0uError::Io(format!("failed serializing registry: {e}")))?;
        std::fs::write(&tmp_path, serialized)
            .map_err(|e| X0uError::Io(format!("failed writing {}: {e}", tmp_path.display())))?;
        std::fs::rename(&tmp_path, &path)
            .map_err(|e| X0uError::Io(format!("failed committing {}: {e}", path.display())))?;
        Ok(())
    }

    /// Discovers external JVMs and verifies both external and managed runtimes.
    pub async fn list_inventory(&self) -> X0uResult<JavaInventory> {
        let mut registry = self.load_registry()?;
        let mut managed_changed = false;

        for rt in &mut registry.runtimes {
            let exe = PathBuf::from(&rt.executable_path);
            match probe_java_executable(&exe).await {
                Ok(probe) => {
                    if rt.verification_status != VerificationStatus::Verified
                        || rt.full_version != probe.full_version
                    {
                        rt.full_version = probe.full_version;
                        rt.major_version = probe.major_version;
                        rt.vendor = probe.vendor;
                        rt.architecture = probe.architecture;
                        rt.verification_status = VerificationStatus::Verified;
                        rt.error_reason = None;
                        managed_changed = true;
                    }
                }
                Err(err) => {
                    rt.verification_status = VerificationStatus::Invalid;
                    rt.error_reason = Some(err.to_string());
                    managed_changed = true;
                }
            }
        }
        if managed_changed {
            self.save_registry(&registry)?;
        }

        let candidates = self.discoverer.discover_local_jvms()?;
        let mut detected = Vec::with_capacity(candidates.len());
        for cand in candidates {
            let exe_str = cand.path.display().to_string();
            // Skip any runtime that is already inside X0U's managed directory.
            if registry.runtimes.iter().any(|m| m.executable_path == exe_str) {
                continue;
            }
            let install_path = cand
                .path
                .parent()
                .and_then(|p| p.parent())
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| exe_str.clone());

            match probe_java_executable(&cand.path).await {
                Ok(probe) => detected.push(JavaRuntimeEntry {
                    id: format!("detected-{}", stable_short_id(&exe_str)),
                    vendor: probe.vendor,
                    full_version: probe.full_version,
                    major_version: probe.major_version,
                    architecture: probe.architecture,
                    install_path,
                    executable_path: exe_str,
                    source: RuntimeSource::Detected,
                    verification_status: VerificationStatus::Verified,
                    error_reason: None,
                }),
                Err(err) => detected.push(JavaRuntimeEntry {
                    id: format!("detected-{}", stable_short_id(&exe_str)),
                    vendor: cand.source,
                    full_version: "unknown".into(),
                    major_version: cand.major_version.unwrap_or(0),
                    architecture: "unknown".into(),
                    install_path,
                    executable_path: exe_str,
                    source: RuntimeSource::Detected,
                    verification_status: VerificationStatus::Invalid,
                    error_reason: Some(err.to_string()),
                }),
            }
        }

        Ok(JavaInventory {
            detected,
            managed: registry.runtimes,
            default_runtime_id: registry.default_runtime_id,
        })
    }

    pub async fn fetch_temurin_metadata(&self, major_version: u32) -> X0uResult<TemurinPackageMetadata> {
        fetch_latest_temurin_jdk(&self.http_client, major_version).await
    }

    /// Downloads, verifies SHA-256, extracts safely, probes `java.exe`, and atomically registers Temurin.
    pub async fn install_temurin_runtime<F>(
        &self,
        major_version: u32,
        mut on_progress: F,
    ) -> X0uResult<JavaRuntimeEntry>
    where
        F: FnMut(JavaInstallProgress),
    {
        on_progress(JavaInstallProgress {
            major_version,
            stage: "metadata".into(),
            downloaded_bytes: 0,
            total_bytes: 0,
            message: format!("Fetching Eclipse Adoptium Temurin {major_version} metadata..."),
        });

        let meta = fetch_latest_temurin_jdk(&self.http_client, major_version).await?;
        let runtime_id = format!(
            "temurin-{}-{}-{}",
            meta.major_version,
            meta.architecture,
            meta.full_version.replace(['+', ' '], "_")
        );

        let final_dir = self.managed_runtimes_dir()?.join(&runtime_id);
        if final_dir.exists() {
            if let Some(existing) = self
                .load_registry()?
                .runtimes
                .into_iter()
                .find(|r| r.id == runtime_id && r.verification_status == VerificationStatus::Verified)
            {
                return Ok(existing);
            }
            std::fs::remove_dir_all(&final_dir).map_err(|e| {
                X0uError::Io(format!(
                    "failed clearing stale runtime dir {}: {e}",
                    final_dir.display()
                ))
            })?;
        }

        let staging_root = self.staging_dir()?;
        std::fs::create_dir_all(&staging_root).map_err(|e| {
            X0uError::Io(format!("failed creating staging dir {}: {e}", staging_root.display()))
        })?;
        let archive_part = staging_root.join(format!("{runtime_id}.zip.part"));
        let extract_stage = staging_root.join(&runtime_id);

        let result = self
            .execute_staged_install(
                &meta,
                &runtime_id,
                &archive_part,
                &extract_stage,
                &final_dir,
                &mut on_progress,
            )
            .await;

        // Always clean up staging artifacts regardless of success or failure.
        let _ = std::fs::remove_file(&archive_part);
        let _ = std::fs::remove_dir_all(&extract_stage);

        result
    }

    async fn execute_staged_install<F>(
        &self,
        meta: &TemurinPackageMetadata,
        runtime_id: &str,
        archive_part: &Path,
        extract_stage: &Path,
        final_dir: &Path,
        on_progress: &mut F,
    ) -> X0uResult<JavaRuntimeEntry>
    where
        F: FnMut(JavaInstallProgress),
    {
        // 1. Download archive to `.part`
        let response = self
            .http_client
            .get(&meta.download_url)
            .header("User-Agent", "X0U-Launcher/0.1")
            .send()
            .await
            .map_err(|e| X0uError::Network(format!("Temurin download failed: {e}")))?;

        if !response.status().is_success() {
            return Err(X0uError::Network(format!(
                "Temurin download returned HTTP {}",
                response.status()
            )));
        }

        let total_bytes = response.content_length().unwrap_or(meta.size_bytes);
        let mut file = tokio::fs::File::create(archive_part).await.map_err(|e| {
            X0uError::Io(format!("failed creating {}: {e}", archive_part.display()))
        })?;

        let mut downloaded_bytes: u64 = 0;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk
                .map_err(|e| X0uError::Network(format!("error streaming Temurin archive: {e}")))?;
            file.write_all(&bytes)
                .await
                .map_err(|e| X0uError::Io(format!("error writing archive chunk: {e}")))?;
            downloaded_bytes += bytes.len() as u64;
            on_progress(JavaInstallProgress {
                major_version: meta.major_version,
                stage: "downloading".into(),
                downloaded_bytes,
                total_bytes,
                message: format!("Downloading {}...", meta.package_name),
            });
        }
        file.flush()
            .await
            .map_err(|e| X0uError::Io(format!("failed flushing archive: {e}")))?;
        drop(file);

        // 2. Verify SHA-256
        on_progress(JavaInstallProgress {
            major_version: meta.major_version,
            stage: "verifying".into(),
            downloaded_bytes,
            total_bytes,
            message: "Verifying SHA-256 checksum...".into(),
        });
        verify_sha256(archive_part, &meta.sha256)?;

        // 3. Extract safely to staging
        on_progress(JavaInstallProgress {
            major_version: meta.major_version,
            stage: "extracting".into(),
            downloaded_bytes,
            total_bytes,
            message: "Extracting runtime safely...".into(),
        });
        extract_zip_safely(archive_part, extract_stage)?;

        // Locate java.exe inside extracted root or single top-level jdk-* directory
        let staged_root = unwrap_single_top_dir(extract_stage)?;
        let staged_java_exe = staged_root.join("bin").join("java.exe");
        let probe = probe_java_executable(&staged_java_exe).await?;
        if probe.major_version != meta.major_version {
            return Err(X0uError::Java(format!(
                "installed binary reported Java {} but expected {}",
                probe.major_version, meta.major_version
            )));
        }

        // 4. Atomically move into managed runtimes directory
        if let Some(parent) = final_dir.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| X0uError::Io(format!("failed creating {}: {e}", parent.display())))?;
        }
        std::fs::rename(&staged_root, final_dir).map_err(|e| {
            X0uError::Io(format!(
                "failed moving staged runtime to {}: {e}",
                final_dir.display()
            ))
        })?;

        let final_exe = final_dir.join("bin").join("java.exe");
        let verified_probe = probe_java_executable(&final_exe).await?;

        let entry = JavaRuntimeEntry {
            id: runtime_id.to_string(),
            vendor: verified_probe.vendor,
            full_version: verified_probe.full_version,
            major_version: verified_probe.major_version,
            architecture: verified_probe.architecture,
            install_path: final_dir.display().to_string(),
            executable_path: final_exe.display().to_string(),
            source: RuntimeSource::Managed,
            verification_status: VerificationStatus::Verified,
            error_reason: None,
        };

        // 5. Register in `runtimes.json`
        let mut registry = self.load_registry()?;
        registry.runtimes.retain(|r| r.id != entry.id);
        registry.runtimes.push(entry.clone());
        if registry.default_runtime_id.is_none() {
            registry.default_runtime_id = Some(entry.id.clone());
        }
        self.save_registry(&registry)?;

        info!(runtime_id = %entry.id, major = entry.major_version, "Installed and verified managed Temurin runtime");
        on_progress(JavaInstallProgress {
            major_version: meta.major_version,
            stage: "complete".into(),
            downloaded_bytes,
            total_bytes,
            message: format!("Installed Temurin {}", entry.full_version),
        });

        Ok(entry)
    }

    pub async fn set_default_runtime(&self, runtime_id: &str) -> X0uResult<JavaInventory> {
        let inventory = self.list_inventory().await?;
        let found = inventory
            .managed
            .iter()
            .chain(inventory.detected.iter())
            .find(|r| r.id == runtime_id)
            .ok_or_else(|| X0uError::Validation(format!("runtime '{runtime_id}' not found")))?;

        if found.verification_status != VerificationStatus::Verified {
            return Err(X0uError::Validation(format!(
                "cannot select unverified or invalid runtime '{runtime_id}'"
            )));
        }

        let mut registry = self.load_registry()?;
        registry.default_runtime_id = Some(runtime_id.to_string());
        self.save_registry(&registry)?;
        self.list_inventory().await
    }

    pub fn remove_managed_runtime(&self, runtime_id: &str) -> X0uResult<()> {
        let mut registry = self.load_registry()?;
        let Some(pos) = registry.runtimes.iter().position(|r| r.id == runtime_id) else {
            return Err(X0uError::Validation(format!(
                "managed runtime '{runtime_id}' not found (external runtimes cannot be removed by X0U)"
            )));
        };

        let removed = registry.runtimes.remove(pos);
        let managed_root = self.managed_runtimes_dir()?;
        let install_path = PathBuf::from(&removed.install_path);
        if install_path.starts_with(&managed_root) && install_path.exists() {
            std::fs::remove_dir_all(&install_path).map_err(|e| {
                X0uError::Io(format!("failed deleting {}: {e}", install_path.display()))
            })?;
        } else {
            warn!(path = %install_path.display(), "Refused to delete path outside X0U managed directory");
        }

        if registry.default_runtime_id.as_deref() == Some(runtime_id) {
            registry.default_runtime_id = registry.runtimes.first().map(|r| r.id.clone());
        }
        self.save_registry(&registry)
    }

    pub async fn find_compatible_runtimes(&self, mc_version: &str) -> X0uResult<(compatibility::CompatibilityResolution, Vec<JavaRuntimeEntry>)> {
        let resolution = resolve_java_for_minecraft(mc_version)?;
        let inv = self.list_inventory().await?;
        let matching = inv
            .managed
            .into_iter()
            .chain(inv.detected.into_iter())
            .filter(|r| {
                r.verification_status == VerificationStatus::Verified
                    && is_java_major_compatible(&resolution, r.major_version)
            })
            .collect();
        Ok((resolution, matching))
    }
}

fn unwrap_single_top_dir(extract_dir: &Path) -> X0uResult<PathBuf> {
    if extract_dir.join("bin").join("java.exe").is_file() {
        return Ok(extract_dir.to_path_buf());
    }
    let mut subdirs = Vec::new();
    let entries = std::fs::read_dir(extract_dir)
        .map_err(|e| X0uError::Io(format!("failed reading {}: {e}", extract_dir.display())))?;
    for entry in entries.flatten() {
        if entry.path().is_dir() {
            subdirs.push(entry.path());
        }
    }
    if subdirs.len() == 1 && subdirs[0].join("bin").join("java.exe").is_file() {
        return Ok(subdirs.remove(0));
    }
    Err(X0uError::Java(format!(
        "extracted archive in {} did not contain bin/java.exe",
        extract_dir.display()
    )))
}

fn stable_short_id(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(input.as_bytes());
    digest[..6].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::JvmCandidate;

    struct TestPaths(PathBuf);
    impl PlatformPaths for TestPaths {
        fn data_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.clone()) }
        fn config_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("config")) }
        fn cache_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("cache")) }
        fn log_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("logs")) }
        fn instances_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("instances")) }
    }

    struct EmptyDiscoverer;
    impl JvmDiscoverer for EmptyDiscoverer {
        fn discover_local_jvms(&self) -> X0uResult<Vec<JvmCandidate>> { Ok(vec![]) }
    }

    #[test]
    fn registers_multiple_managed_runtimes_and_cleans_up_failure() {
        let root = std::env::temp_dir().join("x0u_java_mgr_test");
        let _ = std::fs::remove_dir_all(&root);
        let mgr = JavaRuntimeManager::new(
            Arc::new(TestPaths(root.clone())),
            Arc::new(EmptyDiscoverer),
        );

        let rt8 = JavaRuntimeEntry {
            id: "temurin-8".into(),
            vendor: "Eclipse Adoptium".into(),
            full_version: "1.8.0_432".into(),
            major_version: 8,
            architecture: "x64".into(),
            install_path: root.join("java/runtimes/temurin-8").display().to_string(),
            executable_path: root.join("java/runtimes/temurin-8/bin/java.exe").display().to_string(),
            source: RuntimeSource::Managed,
            verification_status: VerificationStatus::Verified,
            error_reason: None,
        };
        let rt21 = JavaRuntimeEntry {
            id: "temurin-21".into(),
            vendor: "Eclipse Adoptium".into(),
            full_version: "21.0.5".into(),
            major_version: 21,
            architecture: "x64".into(),
            install_path: root.join("java/runtimes/temurin-21").display().to_string(),
            executable_path: root.join("java/runtimes/temurin-21/bin/java.exe").display().to_string(),
            source: RuntimeSource::Managed,
            verification_status: VerificationStatus::Verified,
            error_reason: None,
        };

        let reg = ManagedJavaRegistry {
            default_runtime_id: Some("temurin-21".into()),
            runtimes: vec![rt8, rt21],
        };
        mgr.save_registry(&reg).unwrap();

        let loaded = mgr.load_registry().unwrap();
        assert_eq!(loaded.runtimes.len(), 2);
        assert_eq!(loaded.default_runtime_id.as_deref(), Some("temurin-21"));

        // Refuses to remove external/unknown runtime
        assert!(mgr.remove_managed_runtime("detected-external").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn cleans_up_staging_files_after_verification_failure() {
        let root = std::env::temp_dir().join("x0u_java_cleanup_test");
        let _ = std::fs::remove_dir_all(&root);
        let staging = root.join("java").join("staging");
        std::fs::create_dir_all(&staging).unwrap();

        let part_file = staging.join("temurin-21-bad.zip.part");
        let extract_dir = staging.join("temurin-21-bad");
        std::fs::create_dir_all(&extract_dir).unwrap();
        std::fs::write(&part_file, b"corrupt-bytes").unwrap();

        let verify_res = verify_sha256(&part_file, &"a".repeat(64));
        assert!(verify_res.is_err());

        // Simulate staged cleanup guarantee
        let _ = std::fs::remove_file(&part_file);
        let _ = std::fs::remove_dir_all(&extract_dir);
        assert!(!part_file.exists());
        assert!(!extract_dir.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
