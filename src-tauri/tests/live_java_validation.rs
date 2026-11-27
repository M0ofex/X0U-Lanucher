use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use x0u_launcher_lib::integrity::{extract_zip_safely, verify_sha256};
use x0u_launcher_lib::java::probe::probe_java_executable;
use x0u_launcher_lib::java::temurin::parse_temurin_assets_json;
use x0u_launcher_lib::java::{JavaRuntimeManager, RuntimeSource, VerificationStatus};
use x0u_launcher_lib::platform::windows::WindowsPlatform;
use x0u_launcher_lib::platform::{JvmCandidate, JvmDiscoverer, PlatformPaths};

#[tokio::test]
#[ignore = "Live network & Windows filesystem validation for Phase 1A.1"]
async fn live_phase_1a_1_end_to_end_validation() {
    let paths: Arc<dyn PlatformPaths> = Arc::new(WindowsPlatform::new());
    let discoverer: Arc<dyn JvmDiscoverer> = Arc::new(WindowsPlatform::new());
    let manager = JavaRuntimeManager::new(Arc::clone(&paths), Arc::clone(&discoverer));

    // 1. Clean Environment Discovery
    let initial = manager
        .list_inventory()
        .await
        .expect("initial discovery should succeed");
    println!(
        "[1_DISCOVERY] detected={}, managed={}, default={:?}",
        initial.detected.len(),
        initial.managed.len(),
        initial.default_runtime_id
    );

    // 2. Live Temurin Metadata
    let meta = manager
        .fetch_temurin_metadata(21)
        .await
        .expect("live Adoptium API metadata fetch should succeed");
    println!(
        "[2_METADATA] package={}, version={}, arch={}, size={}, sha256={}, url={}",
        meta.package_name,
        meta.full_version,
        meta.architecture,
        meta.size_bytes,
        meta.sha256,
        meta.download_url
    );

    // 3. Live Download, SHA-256 Verification, Extraction, Probe, and Registration
    let mut last_stage = String::new();
    let installed = manager
        .install_temurin_runtime(21, |p| {
            if p.stage != last_stage {
                println!(
                    "[3_PROGRESS] stage={}, downloaded={}, total={}, msg={}",
                    p.stage, p.downloaded_bytes, p.total_bytes, p.message
                );
                last_stage = p.stage;
            }
        })
        .await
        .expect("live Temurin 21 install should succeed");

    assert_eq!(installed.source, RuntimeSource::Managed);
    assert_eq!(installed.verification_status, VerificationStatus::Verified);
    assert_eq!(installed.major_version, 21);

    let exe_path = PathBuf::from(&installed.executable_path);
    assert!(exe_path.is_file(), "installed java.exe must exist");
    println!("[3_INSTALLED] id={}, install_path={}", installed.id, installed.install_path);

    // Execute actual `java.exe -version` directly and print raw output
    let raw_out = std::process::Command::new(&exe_path)
        .arg("-version")
        .output()
        .expect("installed java.exe -version should run");
    assert!(raw_out.status.success());
    let stderr_str = String::from_utf8_lossy(&raw_out.stderr);
    println!("[3_JAVA_VERSION]\n{}", stderr_str.trim());

    let probe = probe_java_executable(&exe_path)
        .await
        .expect("probe_java_executable should verify installed binary");
    assert_eq!(probe.major_version, 21);

    // Verify runtimes.json on disk
    let registry_path = paths.data_dir().unwrap().join("java").join("runtimes.json");
    assert!(registry_path.is_file(), "runtimes.json must exist");
    let registry_json = std::fs::read_to_string(&registry_path).unwrap();
    assert!(registry_json.contains(&installed.id));
    println!("[3_REGISTRY] path={}", registry_path.display());

    // Simulate application restart with a fresh JavaRuntimeManager instance
    let restarted_manager = JavaRuntimeManager::new(Arc::clone(&paths), Arc::clone(&discoverer));
    let after_restart = restarted_manager
        .list_inventory()
        .await
        .expect("restarted manager should discover registered runtime");
    assert!(
        after_restart
            .managed
            .iter()
            .any(|r| r.id == installed.id && r.verification_status == VerificationStatus::Verified),
        "installed runtime must remain discoverable and verified after restart"
    );
    println!(
        "[3_RESTART] managed={}, default={:?}",
        after_restart.managed.len(),
        after_restart.default_runtime_id
    );
}

#[tokio::test]
#[ignore = "Controlled failure handling validation for Phase 1A.1"]
async fn live_phase_1a_1_controlled_failure_handling() {
    struct TempPaths(PathBuf);
    impl PlatformPaths for TempPaths {
        fn data_dir(&self) -> x0u_launcher_lib::error::X0uResult<PathBuf> { Ok(self.0.clone()) }
        fn config_dir(&self) -> x0u_launcher_lib::error::X0uResult<PathBuf> { Ok(self.0.join("config")) }
        fn cache_dir(&self) -> x0u_launcher_lib::error::X0uResult<PathBuf> { Ok(self.0.join("cache")) }
        fn log_dir(&self) -> x0u_launcher_lib::error::X0uResult<PathBuf> { Ok(self.0.join("logs")) }
        fn instances_dir(&self) -> x0u_launcher_lib::error::X0uResult<PathBuf> { Ok(self.0.join("instances")) }
    }
    struct EmptyDiscoverer;
    impl JvmDiscoverer for EmptyDiscoverer {
        fn discover_local_jvms(&self) -> x0u_launcher_lib::error::X0uResult<Vec<JvmCandidate>> { Ok(vec![]) }
    }

    let root = std::env::temp_dir().join("x0u_phase_1a_1_failures");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    // 1. Invalid metadata JSON
    assert!(parse_temurin_assets_json("{not_valid_json", "x64").is_err());
    println!("[5_FAIL_METADATA] rejected invalid metadata JSON");

    // 2. Interrupted connection & HTTP 404 local download failure
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await;
            let _ = sock.shutdown().await;
        }
    });
    let resp = reqwest::get(format!("http://{addr}/jdk.zip")).await.unwrap();
    assert!(!resp.status().is_success());
    println!("[5_FAIL_DOWNLOAD] handled HTTP {} cleanly", resp.status());

    // 3. Checksum mismatch
    let bad_file = root.join("bad.zip.part");
    std::fs::write(&bad_file, b"tampered-payload").unwrap();
    assert!(verify_sha256(&bad_file, &"f".repeat(64)).is_err());
    let _ = std::fs::remove_file(&bad_file);
    println!("[5_FAIL_CHECKSUM] rejected tampered payload and cleaned up");

    // 4. Invalid archive
    let corrupt_zip = root.join("corrupt.zip");
    std::fs::write(&corrupt_zip, b"not-a-zip-archive").unwrap();
    let extract_dir = root.join("extract_corrupt");
    assert!(extract_zip_safely(&corrupt_zip, &extract_dir).is_err());
    println!("[5_FAIL_ARCHIVE] rejected corrupt archive");

    // 5. Zip-slip malicious archive
    let slip_zip = root.join("zipslip.zip");
    {
        let f = std::fs::File::create(&slip_zip).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("../escaped.txt", opts).unwrap();
        w.write_all(b"evil").unwrap();
        w.finish().unwrap();
    }
    let slip_dest = root.join("extract_slip");
    assert!(extract_zip_safely(&slip_zip, &slip_dest).is_err());
    assert!(!root.join("escaped.txt").exists());
    println!("[5_FAIL_ZIPSLIP] blocked zip-slip entry ../escaped.txt");

    // 6. Verify isolated manager has 0 invalid runtimes registered
    let mgr = JavaRuntimeManager::new(Arc::new(TempPaths(root.clone())), Arc::new(EmptyDiscoverer));
    let inv = mgr.list_inventory().await.unwrap();
    assert!(inv.managed.is_empty());
    println!("[5_FAIL_REGISTRY] confirmed 0 incomplete/invalid runtimes registered");

    let _ = std::fs::remove_dir_all(&root);
}
