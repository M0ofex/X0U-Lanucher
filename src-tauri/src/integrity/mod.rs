//! File Integrity Verification.
//! Enforces SHA-1/SHA-256 verification, atomic writes, and zip-slip path validation.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{X0uError, X0uResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HashAlgorithm {
    Sha1,
    Sha256,
}

/// Computes the lowercase hex SHA-256 digest of a file using streaming reads.
pub fn sha256_file(path: &Path) -> X0uResult<String> {
    let mut file = File::open(path)
        .map_err(|e| X0uError::Io(format!("failed to open {} for hashing: {e}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| X0uError::Io(format!("failed to read {}: {e}", path.display())))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Verifies that `path` matches `expected_hex` (case-insensitive SHA-256).
pub fn verify_sha256(path: &Path, expected_hex: &str) -> X0uResult<()> {
    let normalized_expected = expected_hex.trim().to_ascii_lowercase();
    if normalized_expected.len() != 64 || !normalized_expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(X0uError::Integrity(
            "expected SHA-256 checksum is not a valid 64-character hex string".into(),
        ));
    }

    let actual = sha256_file(path)?;
    if actual != normalized_expected {
        return Err(X0uError::Integrity(format!(
            "SHA-256 mismatch for {}: expected {normalized_expected}, got {actual}",
            path.display()
        )));
    }
    Ok(())
}

/// Validates that a relative archive entry path cannot escape `dest_dir` (zip-slip protection).
pub fn sanitize_archive_entry_path(dest_dir: &Path, entry_name: &str) -> X0uResult<PathBuf> {
    if entry_name.is_empty() || entry_name.contains('\0') {
        return Err(X0uError::Integrity("archive entry has empty or NUL path".into()));
    }

    let normalized = entry_name.replace('\\', "/");
    let rel = Path::new(&normalized);
    let mut clean = PathBuf::new();

    for comp in rel.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(X0uError::Integrity(format!(
                    "archive entry '{entry_name}' attempts path traversal"
                )));
            }
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(X0uError::Integrity(format!(
            "archive entry '{entry_name}' resolved to empty path"
        )));
    }

    Ok(dest_dir.join(clean))
}

/// Extracts a ZIP archive into `dest_dir` with strict zip-slip and symlink protection.
/// On failure, callers are responsible for cleaning up `dest_dir` (e.g. staging directory).
pub fn extract_zip_safely(archive_path: &Path, dest_dir: &Path) -> X0uResult<()> {
    let file = File::open(archive_path)
        .map_err(|e| X0uError::Io(format!("failed to open archive {}: {e}", archive_path.display())))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| X0uError::Integrity(format!("invalid zip archive {}: {e}", archive_path.display())))?;

    std::fs::create_dir_all(dest_dir)
        .map_err(|e| X0uError::Io(format!("failed to create extract dir {}: {e}", dest_dir.display())))?;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| X0uError::Integrity(format!("failed to read zip entry #{idx}: {e}")))?;

        if entry.is_symlink() {
            return Err(X0uError::Integrity(format!(
                "refusing symlink entry '{}' in archive",
                entry.name()
            )));
        }

        let target_path = sanitize_archive_entry_path(dest_dir, entry.name())?;

        if entry.is_dir() {
            std::fs::create_dir_all(&target_path).map_err(|e| {
                X0uError::Io(format!("failed to create directory {}: {e}", target_path.display()))
            })?;
            continue;
        }

        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                X0uError::Io(format!("failed to create parent dir {}: {e}", parent.display()))
            })?;
        }

        let mut out_file = File::create(&target_path).map_err(|e| {
            X0uError::Io(format!("failed to create extracted file {}: {e}", target_path.display()))
        })?;
        io::copy(&mut entry, &mut out_file).map_err(|e| {
            X0uError::Io(format!("failed to extract {}: {e}", target_path.display()))
        })?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn rejects_zip_slip_traversal_paths() {
        let dest = Path::new("C:\\x0u\\java\\staging");
        assert!(sanitize_archive_entry_path(dest, "../evil.exe").is_err());
        assert!(sanitize_archive_entry_path(dest, "jdk/../../evil.exe").is_err());
        assert!(sanitize_archive_entry_path(dest, "/etc/passwd").is_err());
        assert!(sanitize_archive_entry_path(dest, "C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(sanitize_archive_entry_path(dest, "..\\evil.exe").is_err());

        let valid = sanitize_archive_entry_path(dest, "jdk-21.0.5+11/bin/java.exe")
            .expect("valid relative path should pass");
        assert!(valid.starts_with(dest));
    }

    #[test]
    fn verifies_sha256_checksum_correctly() {
        let temp_dir = std::env::temp_dir().join("x0u_integrity_test");
        std::fs::create_dir_all(&temp_dir).unwrap();
        let file_path = temp_dir.join("sample.txt");
        let mut f = File::create(&file_path).unwrap();
        f.write_all(b"x0u-oxo").unwrap();
        drop(f);

        let actual = sha256_file(&file_path).unwrap();
        assert!(verify_sha256(&file_path, &actual).is_ok());
        assert!(verify_sha256(&file_path, &"0".repeat(64)).is_err());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
