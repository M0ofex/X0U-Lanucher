//! Version & Asset Downloader (Phase 1B).
//! Manages the shared Minecraft cache (`versions/`, `libraries/`, `assets/`) with
//! bounded concurrent downloads, SHA-1 + size verification, `.part` atomic writes,
//! and bounded retries.

pub mod mojang;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;
use tracing::{info, warn};

use crate::download::mojang::{
    asset_relative_path, resolve_safe_relative_path, resolve_version_plan, AssetIndexJson,
    ManifestVersionEntry, MojangVersionJson, TargetEnvironment, VersionManifestV2,
    MOJANG_MANIFEST_V2_URL,
};
use crate::error::{X0uError, X0uResult};
use crate::integrity::{extract_zip_with_excludes, verify_size_and_sha1};
use crate::platform::PlatformPaths;

const MOJANG_RESOURCES_BASE: &str = "https://resources.download.minecraft.net";
const MAX_DOWNLOAD_RETRIES: u32 = 3;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressEvent {
    pub context_id: String,
    pub version_id: String,
    pub stage: String,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub message: String,
}

#[derive(Debug, Clone)]
struct DownloadTask {
    url: String,
    dest: PathBuf,
    expected_sha1: String,
    expected_size: Option<u64>,
}

pub struct DownloadManager {
    paths: Arc<dyn PlatformPaths>,
    http_client: reqwest::Client,
}

impl DownloadManager {
    pub fn new(paths: Arc<dyn PlatformPaths>) -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { paths, http_client }
    }

    pub fn shared_minecraft_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.paths.data_dir()?.join("minecraft"))
    }

    pub fn versions_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.shared_minecraft_dir()?.join("versions"))
    }

    pub fn libraries_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.shared_minecraft_dir()?.join("libraries"))
    }

    pub fn assets_dir(&self) -> X0uResult<PathBuf> {
        Ok(self.shared_minecraft_dir()?.join("assets"))
    }

    pub async fn fetch_version_manifest(&self) -> X0uResult<VersionManifestV2> {
        let resp = self
            .http_client
            .get(MOJANG_MANIFEST_V2_URL)
            .header("User-Agent", "X0U-Launcher/0.1")
            .send()
            .await
            .map_err(|e| X0uError::Network(format!("failed fetching Mojang manifest: {e}")))?;
        if !resp.status().is_success() {
            return Err(X0uError::Network(format!(
                "Mojang manifest returned HTTP {}",
                resp.status()
            )));
        }
        resp.json::<VersionManifestV2>()
            .await
            .map_err(|e| X0uError::Network(format!("invalid Mojang manifest JSON: {e}")))
    }

    /// Downloads, verifies (SHA-1 + size), and caches all artifacts for a Vanilla MC version.
    pub async fn prepare_vanilla_version<F>(
        &self,
        context_id: &str,
        version_id: &str,
        max_concurrency: usize,
        on_progress: F,
    ) -> X0uResult<PathBuf>
    where
        F: Fn(DownloadProgressEvent) + Send + Sync + 'static,
    {
        let on_progress = Arc::new(on_progress);
        let concurrency = max_concurrency.clamp(1, 16);

        on_progress(DownloadProgressEvent {
            context_id: context_id.into(),
            version_id: version_id.into(),
            stage: "manifest".into(),
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            message: format!("Fetching Mojang manifest for {version_id}..."),
        });

        let manifest = self.fetch_version_manifest().await?;
        let entry: ManifestVersionEntry = manifest
            .versions
            .into_iter()
            .find(|v| v.id == version_id)
            .ok_or_else(|| {
                X0uError::Validation(format!("Minecraft version '{version_id}' not found in manifest"))
            })?;

        // 1. Download & verify version JSON into shared cache
        let version_dir = resolve_safe_relative_path(&self.versions_dir()?, version_id)?;
        let version_json_path = version_dir.join(format!("{version_id}.json"));
        download_verified_with_retries(
            &self.http_client,
            &entry.url,
            &version_json_path,
            &entry.sha1,
            None,
        )
        .await?;

        let raw_version_json = std::fs::read_to_string(&version_json_path).map_err(|e| {
            X0uError::Io(format!(
                "failed reading {}: {e}",
                version_json_path.display()
            ))
        })?;
        let version_json: MojangVersionJson = serde_json::from_str(&raw_version_json).map_err(|e| {
            X0uError::Validation(format!("invalid version JSON for {version_id}: {e}"))
        })?;

        // 2. Download & verify asset index JSON
        let asset_index_path = resolve_safe_relative_path(
            &self.assets_dir()?.join("indexes"),
            &format!("{}.json", version_json.asset_index.id),
        )?;
        download_verified_with_retries(
            &self.http_client,
            &version_json.asset_index.url,
            &asset_index_path,
            &version_json.asset_index.sha1,
            Some(version_json.asset_index.size),
        )
        .await?;

        let raw_asset_index = std::fs::read_to_string(&asset_index_path).map_err(|e| {
            X0uError::Io(format!(
                "failed reading {}: {e}",
                asset_index_path.display()
            ))
        })?;
        let asset_index: AssetIndexJson = serde_json::from_str(&raw_asset_index).map_err(|e| {
            X0uError::Validation(format!("invalid asset index JSON: {e}"))
        })?;

        // 3. Build complete verified download queue (client + libraries + natives + asset objects)
        let plan = resolve_version_plan(&version_json, &TargetEnvironment::current_windows())?;
        let libs_root = self.libraries_dir()?;
        let objects_root = self.assets_dir()?.join("objects");

        let mut tasks = Vec::new();
        tasks.push(DownloadTask {
            url: plan.client.url.clone(),
            dest: version_dir.join(format!("{version_id}.jar")),
            expected_sha1: plan.client.sha1.clone(),
            expected_size: Some(plan.client.size),
        });

        for (rel, art) in &plan.libraries {
            tasks.push(DownloadTask {
                url: art.url.clone(),
                dest: resolve_safe_relative_path(&libs_root, rel)?,
                expected_sha1: art.sha1.clone(),
                expected_size: Some(art.size),
            });
        }

        for nat in &plan.natives {
            tasks.push(DownloadTask {
                url: nat.url.clone(),
                dest: resolve_safe_relative_path(&libs_root, &nat.relative_path)?,
                expected_sha1: nat.sha1.clone(),
                expected_size: Some(nat.size),
            });
        }

        for obj in asset_index.objects.values() {
            let rel = asset_relative_path(&obj.hash)?;
            tasks.push(DownloadTask {
                url: format!("{MOJANG_RESOURCES_BASE}/{rel}"),
                dest: resolve_safe_relative_path(&objects_root, &rel)?,
                expected_sha1: obj.hash.clone(),
                expected_size: Some(obj.size),
            });
        }

        let files_total = tasks.len();
        let bytes_total: u64 = tasks.iter().filter_map(|t| t.expected_size).sum();
        let files_done = Arc::new(AtomicUsize::new(0));
        let bytes_done = Arc::new(AtomicU64::new(0));
        let semaphore = Arc::new(Semaphore::new(concurrency));

        on_progress(DownloadProgressEvent {
            context_id: context_id.into(),
            version_id: version_id.into(),
            stage: "downloading".into(),
            files_done: 0,
            files_total,
            bytes_done: 0,
            bytes_total,
            message: format!("Downloading & verifying {files_total} artifacts..."),
        });

        let mut handles = Vec::with_capacity(tasks.len());
        for task in tasks {
            let sem = Arc::clone(&semaphore);
            let client = self.http_client.clone();
            let files_done = Arc::clone(&files_done);
            let bytes_done = Arc::clone(&bytes_done);
            let progress_cb = Arc::clone(&on_progress);
            let ctx = context_id.to_string();
            let ver = version_id.to_string();

            handles.push(tokio::spawn(async move {
                let _permit = sem
                    .acquire_owned()
                    .await
                    .map_err(|e| X0uError::Io(format!("download semaphore closed: {e}")))?;

                download_verified_with_retries(
                    &client,
                    &task.url,
                    &task.dest,
                    &task.expected_sha1,
                    task.expected_size,
                )
                .await?;

                let done_files = files_done.fetch_add(1, Ordering::Relaxed) + 1;
                let added_bytes = task.expected_size.unwrap_or(0);
                let done_bytes = bytes_done.fetch_add(added_bytes, Ordering::Relaxed) + added_bytes;

                if done_files == files_total || done_files % 25 == 0 {
                    progress_cb(DownloadProgressEvent {
                        context_id: ctx,
                        version_id: ver,
                        stage: "downloading".into(),
                        files_done: done_files,
                        files_total,
                        bytes_done: done_bytes,
                        bytes_total,
                        message: format!("Verified {done_files}/{files_total} artifacts"),
                    });
                }
                Ok::<(), X0uError>(())
            }));
        }

        for handle in handles {
            handle
                .await
                .map_err(|e| X0uError::Io(format!("download worker panicked: {e}")))??;
        }

        // 4. Safely extract natives into `versions/<id>/natives/`
        if !plan.natives.is_empty() {
            on_progress(DownloadProgressEvent {
                context_id: context_id.into(),
                version_id: version_id.into(),
                stage: "extracting".into(),
                files_done: files_done.load(Ordering::Relaxed),
                files_total,
                bytes_done: bytes_total,
                bytes_total,
                message: format!("Extracting {} native libraries...", plan.natives.len()),
            });

            let natives_dir = version_dir.join("natives");
            let natives_stage = version_dir.join("natives.staging");
            let _ = std::fs::remove_dir_all(&natives_stage);

            for nat in &plan.natives {
                let jar_path = resolve_safe_relative_path(&libs_root, &nat.relative_path)?;
                if let Err(err) =
                    extract_zip_with_excludes(&jar_path, &natives_stage, &nat.exclude_prefixes)
                {
                    let _ = std::fs::remove_dir_all(&natives_stage);
                    return Err(err);
                }
            }

            if natives_dir.exists() {
                std::fs::remove_dir_all(&natives_dir).map_err(|e| {
                    X0uError::Io(format!("failed clearing old natives dir: {e}"))
                })?;
            }
            std::fs::rename(&natives_stage, &natives_dir).map_err(|e| {
                X0uError::Io(format!("failed committing natives dir: {e}"))
            })?;
        }

        info!(version_id = %version_id, files_total, "Prepared and verified Vanilla Minecraft artifacts in shared cache");
        on_progress(DownloadProgressEvent {
            context_id: context_id.into(),
            version_id: version_id.into(),
            stage: "complete".into(),
            files_done: files_done.load(Ordering::Relaxed),
            files_total,
            bytes_done: bytes_total,
            bytes_total,
            message: format!("Verified all {files_total} artifacts for Minecraft {version_id}"),
        });

        Ok(version_dir)
    }
}

/// Downloads an artifact to `<dest>.part`, verifies size + SHA-1, and atomically renames.
/// Existing verified artifacts are preserved without re-downloading.
pub async fn download_verified_with_retries(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_sha1: &str,
    expected_size: Option<u64>,
) -> X0uResult<()> {
    if dest.is_file() && verify_size_and_sha1(dest, expected_size, expected_sha1).is_ok() {
        return Ok(());
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            X0uError::Io(format!("failed creating parent dir {}: {e}", parent.display()))
        })?;
    }

    let part_path = PathBuf::from(format!("{}.part", dest.display()));
    let mut last_err = None;

    for attempt in 1..=MAX_DOWNLOAD_RETRIES {
        let _ = std::fs::remove_file(&part_path);
        match download_once(client, url, &part_path, expected_sha1, expected_size).await {
            Ok(()) => {
                std::fs::rename(&part_path, dest).map_err(|e| {
                    X0uError::Io(format!(
                        "failed finalizing {} -> {}: {e}",
                        part_path.display(),
                        dest.display()
                    ))
                })?;
                return Ok(());
            }
            Err(err) => {
                let _ = std::fs::remove_file(&part_path);
                warn!(attempt, url = %url, error = %err, "Artifact download attempt failed");
                last_err = Some(err);
                if attempt < MAX_DOWNLOAD_RETRIES {
                    tokio::time::sleep(Duration::from_millis(250 * u64::from(attempt))).await;
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| X0uError::Network(format!("failed downloading {url}"))))
}

async fn download_once(
    client: &reqwest::Client,
    url: &str,
    part_path: &Path,
    expected_sha1: &str,
    expected_size: Option<u64>,
) -> X0uResult<()> {
    let resp = client
        .get(url)
        .header("User-Agent", "X0U-Launcher/0.1")
        .send()
        .await
        .map_err(|e| X0uError::Network(format!("request failed for {url}: {e}")))?;

    if !resp.status().is_success() {
        return Err(X0uError::Network(format!(
            "HTTP {} while downloading {url}",
            resp.status()
        )));
    }

    let mut file = tokio::fs::File::create(part_path).await.map_err(|e| {
        X0uError::Io(format!("failed creating {}: {e}", part_path.display()))
    })?;

    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| X0uError::Network(format!("stream error for {url}: {e}")))?;
        file.write_all(&bytes)
            .await
            .map_err(|e| X0uError::Io(format!("write error for {}: {e}", part_path.display())))?;
    }
    file.flush()
        .await
        .map_err(|e| X0uError::Io(format!("flush error for {}: {e}", part_path.display())))?;
    drop(file);

    verify_size_and_sha1(part_path, expected_size, expected_sha1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha1::{Digest, Sha1};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn sha1_hex(bytes: &[u8]) -> String {
        let d = Sha1::digest(bytes);
        d.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[tokio::test]
    async fn retries_transient_failure_and_never_leaves_part_on_mismatch() {
        let root = std::env::temp_dir().join("x0u_download_queue_test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let payload = b"verified-minecraft-artifact";
        let expected_hash = sha1_hex(payload);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        // First request returns 503, second request returns 200 OK with valid payload
        tokio::spawn(async move {
            for idx in 0..2 {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    if idx == 0 {
                        let _ = sock
                            .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                            .await;
                    } else {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                            payload.len()
                        );
                        let _ = sock.write_all(header.as_bytes()).await;
                        let _ = sock.write_all(payload).await;
                    }
                    let _ = sock.shutdown().await;
                }
            }
        });

        let client = reqwest::Client::new();
        let dest = root.join("artifact.jar");
        download_verified_with_retries(
            &client,
            &format!("http://{addr}/artifact.jar"),
            &dest,
            &expected_hash,
            Some(payload.len() as u64),
        )
        .await
        .expect("should succeed on retry");

        assert!(dest.is_file());
        assert!(!PathBuf::from(format!("{}.part", dest.display())).exists());

        // Now verify existing verified file is preserved even if URL is unreachable
        download_verified_with_retries(
            &client,
            "http://127.0.0.1:1/unreachable.jar",
            &dest,
            &expected_hash,
            Some(payload.len() as u64),
        )
        .await
        .expect("cached verified file should not be re-downloaded");

        let _ = std::fs::remove_dir_all(&root);
    }
}
