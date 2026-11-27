//! Minecraft Instance Manager (Phase 1B).
//! Owns isolated instance directories, `instance.json` metadata, explicit lifecycle
//! states, and safe deletion separated from shared Mojang cache and Java runtimes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tracing::info;

use crate::download::{DownloadManager, DownloadProgressEvent};
use crate::error::{X0uError, X0uResult};
use crate::platform::PlatformPaths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModLoaderKind {
    Vanilla,
    Fabric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceLifecycleState {
    Created,
    Downloading,
    Verifying,
    Prepared,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecord {
    pub id: String,
    pub name: String,
    pub minecraft_version: String,
    pub mod_loader: ModLoaderKind,
    pub java_runtime_id: Option<String>,
    pub memory_mb: u32,
    pub state: InstanceLifecycleState,
    pub last_error: Option<String>,
    pub created_at_epoch_s: u64,
    pub instance_dir: String,
    pub game_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceStateEvent {
    pub instance_id: String,
    pub state: InstanceLifecycleState,
    pub last_error: Option<String>,
}

pub struct InstanceManager {
    paths: Arc<dyn PlatformPaths>,
    downloader: Arc<DownloadManager>,
}

impl InstanceManager {
    pub fn new(paths: Arc<dyn PlatformPaths>, downloader: Arc<DownloadManager>) -> Self {
        Self { paths, downloader }
    }

    fn validate_instance_id(id: &str) -> X0uResult<()> {
        if id.is_empty()
            || id.contains('/')
            || id.contains('\\')
            || id.contains("..")
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(X0uError::Validation(format!(
                "invalid instance id '{id}'"
            )));
        }
        Ok(())
    }

    fn instance_dir(&self, id: &str) -> X0uResult<PathBuf> {
        Self::validate_instance_id(id)?;
        Ok(self.paths.instances_dir()?.join(id))
    }

    fn manifest_path(&self, id: &str) -> X0uResult<PathBuf> {
        Ok(self.instance_dir(id)?.join("instance.json"))
    }

    fn save_record(&self, record: &InstanceRecord) -> X0uResult<()> {
        let path = self.manifest_path(&record.id)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                X0uError::Io(format!("failed creating {}: {e}", parent.display()))
            })?;
        }
        let tmp_path = path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(record)
            .map_err(|e| X0uError::Io(format!("failed serializing instance.json: {e}")))?;
        std::fs::write(&tmp_path, serialized)
            .map_err(|e| X0uError::Io(format!("failed writing {}: {e}", tmp_path.display())))?;
        std::fs::rename(&tmp_path, &path)
            .map_err(|e| X0uError::Io(format!("failed committing {}: {e}", path.display())))?;
        Ok(())
    }

    pub fn get_instance(&self, id: &str) -> X0uResult<InstanceRecord> {
        let path = self.manifest_path(id)?;
        if !path.is_file() {
            return Err(X0uError::Validation(format!("instance '{id}' not found")));
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| X0uError::Io(format!("failed reading {}: {e}", path.display())))?;
        serde_json::from_str(&raw)
            .map_err(|e| X0uError::Validation(format!("corrupt {}: {e}", path.display())))
    }

    pub fn list_instances(&self) -> X0uResult<Vec<InstanceRecord>> {
        let root = self.paths.instances_dir()?;
        if !root.is_dir() {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        let entries = std::fs::read_dir(&root)
            .map_err(|e| X0uError::Io(format!("failed reading {}: {e}", root.display())))?;
        for entry in entries.flatten() {
            let manifest = entry.path().join("instance.json");
            if manifest.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&manifest) {
                    if let Ok(rec) = serde_json::from_str::<InstanceRecord>(&raw) {
                        out.push(rec);
                    }
                }
            }
        }
        out.sort_by(|a, b| b.created_at_epoch_s.cmp(&a.created_at_epoch_s));
        Ok(out)
    }

    pub fn create_instance(
        &self,
        name: &str,
        minecraft_version: &str,
        java_runtime_id: Option<String>,
        memory_mb: u32,
    ) -> X0uResult<InstanceRecord> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err(X0uError::Validation("instance name cannot be empty".into()));
        }
        let trimmed_mc = minecraft_version.trim();
        if trimmed_mc.is_empty() {
            return Err(X0uError::Validation(
                "minecraft version cannot be empty".into(),
            ));
        }
        if memory_mb < 512 {
            return Err(X0uError::Validation(
                "instance memoryMb must be at least 512 MB".into(),
            ));
        }

        let base_slug = slugify(trimmed_name);
        let instances_root = self.paths.instances_dir()?;
        std::fs::create_dir_all(&instances_root).map_err(|e| {
            X0uError::Io(format!("failed creating {}: {e}", instances_root.display()))
        })?;

        let mut id = base_slug.clone();
        let mut suffix = 2u32;
        while instances_root.join(&id).exists() {
            id = format!("{base_slug}-{suffix}");
            suffix += 1;
        }

        let inst_dir = self.instance_dir(&id)?;
        let game_dir = inst_dir.join("game");
        std::fs::create_dir_all(&game_dir)
            .map_err(|e| X0uError::Io(format!("failed creating {}: {e}", game_dir.display())))?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let record = InstanceRecord {
            id,
            name: trimmed_name.to_string(),
            minecraft_version: trimmed_mc.to_string(),
            mod_loader: ModLoaderKind::Vanilla,
            java_runtime_id,
            memory_mb,
            state: InstanceLifecycleState::Created,
            last_error: None,
            created_at_epoch_s: now,
            instance_dir: inst_dir.display().to_string(),
            game_dir: game_dir.display().to_string(),
        };

        self.save_record(&record)?;
        info!(instance_id = %record.id, mc = %record.minecraft_version, "Created isolated Minecraft instance");
        Ok(record)
    }

    /// Downloads and verifies all Vanilla Minecraft artifacts for an instance, updating
    /// explicit lifecycle states (`downloading` -> `verifying` -> `prepared` | `failed`).
    pub async fn prepare_instance<FS, FP>(
        &self,
        instance_id: &str,
        max_concurrency: usize,
        on_state: FS,
        on_progress: FP,
    ) -> X0uResult<InstanceRecord>
    where
        FS: Fn(InstanceStateEvent) + Send + Sync + 'static,
        FP: Fn(DownloadProgressEvent) + Send + Sync + 'static,
    {
        let mut record = self.get_instance(instance_id)?;
        record.state = InstanceLifecycleState::Downloading;
        record.last_error = None;
        self.save_record(&record)?;
        on_state(InstanceStateEvent {
            instance_id: record.id.clone(),
            state: InstanceLifecycleState::Downloading,
            last_error: None,
        });

        let on_state = Arc::new(on_state);
        let state_cb = Arc::clone(&on_state);
        let inst_id_for_progress = record.id.clone();

        let res = self
            .downloader
            .prepare_vanilla_version(
                &record.id,
                &record.minecraft_version,
                max_concurrency,
                move |ev| {
                    if ev.stage == "verifying" || ev.stage == "extracting" {
                        state_cb(InstanceStateEvent {
                            instance_id: inst_id_for_progress.clone(),
                            state: InstanceLifecycleState::Verifying,
                            last_error: None,
                        });
                    }
                    on_progress(ev);
                },
            )
            .await;

        match res {
            Ok(_) => {
                record.state = InstanceLifecycleState::Prepared;
                record.last_error = None;
                self.save_record(&record)?;
                on_state(InstanceStateEvent {
                    instance_id: record.id.clone(),
                    state: InstanceLifecycleState::Prepared,
                    last_error: None,
                });
                Ok(record)
            }
            Err(err) => {
                record.state = InstanceLifecycleState::Failed;
                record.last_error = Some(err.to_string());
                let _ = self.save_record(&record);
                on_state(InstanceStateEvent {
                    instance_id: record.id.clone(),
                    state: InstanceLifecycleState::Failed,
                    last_error: record.last_error.clone(),
                });
                Err(err)
            }
        }
    }

    /// Safely deletes ONLY the target instance directory. Shared cache and Java runtimes
    /// are never touched.
    pub fn delete_instance(&self, instance_id: &str) -> X0uResult<()> {
        let inst_dir = self.instance_dir(instance_id)?;
        let instances_root = self.paths.instances_dir()?;
        if !inst_dir.starts_with(&instances_root) {
            return Err(X0uError::Integrity(
                "refused to delete directory outside X0U instances root".into(),
            ));
        }
        if !inst_dir.exists() {
            return Err(X0uError::Validation(format!(
                "instance '{instance_id}' does not exist"
            )));
        }
        std::fs::remove_dir_all(&inst_dir).map_err(|e| {
            X0uError::Io(format!(
                "failed deleting instance directory {}: {e}",
                inst_dir.display()
            ))
        })?;
        info!(instance_id = %instance_id, "Deleted isolated instance directory");
        Ok(())
    }
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "instance".into()
    } else {
        trimmed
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
        fn instances_dir(&self) -> X0uResult<PathBuf> { Ok(self.0.join("data").join("instances")) }
    }

    #[test]
    fn creates_lists_and_deletes_instance_without_touching_shared_cache_or_java() {
        let root = std::env::temp_dir().join("x0u_instance_mgr_test");
        let _ = std::fs::remove_dir_all(&root);

        let paths = Arc::new(TestPaths(root.clone()));
        let shared_cache_marker = paths.data_dir().unwrap().join("minecraft/versions/1.21.4/1.21.4.jar");
        let java_marker = paths.data_dir().unwrap().join("java/runtimes/temurin-21/bin/java.exe");
        std::fs::create_dir_all(shared_cache_marker.parent().unwrap()).unwrap();
        std::fs::create_dir_all(java_marker.parent().unwrap()).unwrap();
        std::fs::write(&shared_cache_marker, b"cache").unwrap();
        std::fs::write(&java_marker, b"java").unwrap();

        let dl = Arc::new(DownloadManager::new(Arc::clone(&paths) as Arc<dyn PlatformPaths>));
        let mgr = InstanceManager::new(Arc::clone(&paths) as Arc<dyn PlatformPaths>, dl);

        let a = mgr.create_instance("Survival World", "1.21.4", None, 2048).unwrap();
        let b = mgr.create_instance("Survival World", "1.21.4", None, 2048).unwrap();
        assert_eq!(a.id, "survival-world");
        assert_eq!(b.id, "survival-world-2");
        assert_eq!(a.state, InstanceLifecycleState::Created);

        let all = mgr.list_instances().unwrap();
        assert_eq!(all.len(), 2);

        mgr.delete_instance(&a.id).unwrap();
        assert!(!PathBuf::from(&a.instance_dir).exists());
        assert!(PathBuf::from(&b.instance_dir).exists());
        assert!(shared_cache_marker.is_file());
        assert!(java_marker.is_file());

        // Traversal ID must be rejected
        assert!(mgr.delete_instance("../minecraft").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
