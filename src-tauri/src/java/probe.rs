use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::error::{X0uError, X0uResult};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaProbeResult {
    pub full_version: String,
    pub major_version: u32,
    pub vendor: String,
    pub architecture: String,
    pub runtime_name: String,
}

/// Executes `<java_exe> -version` safely (no shell interpolation, strict timeout) and parses metadata.
pub async fn probe_java_executable(java_exe: &Path) -> X0uResult<JavaProbeResult> {
    if !java_exe.is_file() {
        return Err(X0uError::Java(format!(
            "java executable does not exist: {}",
            java_exe.display()
        )));
    }

    let mut cmd = Command::new(java_exe);
    cmd.arg("-version");
    #[cfg(target_os = "windows")]
    {
        // Prevent console window flash when probing from GUI.
        cmd.creation_flags(0x0800_0000);
    }

    let output = tokio::time::timeout(PROBE_TIMEOUT, cmd.output())
        .await
        .map_err(|_| {
            X0uError::Java(format!(
                "timed out after {}s probing {}",
                PROBE_TIMEOUT.as_secs(),
                java_exe.display()
            ))
        })?
        .map_err(|e| {
            X0uError::Java(format!("failed to execute {}: {e}", java_exe.display()))
        })?;

    if !output.status.success() {
        return Err(X0uError::Java(format!(
            "{} exited with non-zero status {}",
            java_exe.display(),
            output.status
        )));
    }

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    parse_java_version_output(&combined)
}

/// Parses `java -version` output across OpenJDK/Temurin, Java 8 (`1.8.0_x`), Oracle, Microsoft, and Azul.
pub fn parse_java_version_output(output: &str) -> X0uResult<JavaProbeResult> {
    let full_version = extract_quoted_version(output).ok_or_else(|| {
        X0uError::Java("could not find quoted Java version in -version output".into())
    })?;
    let major_version = parse_major_version(&full_version)?;

    let lower = output.to_ascii_lowercase();
    let vendor = if lower.contains("temurin") || lower.contains("adoptium") {
        "Eclipse Adoptium"
    } else if lower.contains("microsoft") {
        "Microsoft"
    } else if lower.contains("zulu") || lower.contains("azul") {
        "Azul"
    } else if lower.contains("corretto") || lower.contains("amazon") {
        "Amazon"
    } else if lower.contains("liberica") || lower.contains("bellsoft") {
        "BellSoft"
    } else if lower.contains("openjdk") {
        "OpenJDK"
    } else if lower.contains("java(tm)") || lower.contains("oracle") {
        "Oracle"
    } else {
        "Unknown"
    }
    .to_string();

    let architecture = if lower.contains("aarch64") || lower.contains("arm64") {
        "aarch64"
    } else if lower.contains("64-bit") || lower.contains("amd64") || lower.contains("x86_64") {
        "x64"
    } else if lower.contains("x86") || lower.contains("32-bit") {
        "x86"
    } else {
        "unknown"
    }
    .to_string();

    let runtime_name = output
        .lines()
        .nth(1)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Java Runtime")
        .to_string();

    Ok(JavaProbeResult {
        full_version,
        major_version,
        vendor,
        architecture,
        runtime_name,
    })
}

fn extract_quoted_version(output: &str) -> Option<String> {
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("version") {
            if let Some(start) = line.find('"') {
                let rest = &line[start + 1..];
                if let Some(end) = rest.find('"') {
                    return Some(rest[..end].trim().to_string());
                }
            }
        }
    }
    None
}

pub fn parse_major_version(version_str: &str) -> X0uResult<u32> {
    let clean = version_str
        .split(['+', '-', '_'])
        .next()
        .unwrap_or(version_str)
        .trim();
    let mut parts = clean.split('.');
    let first: u32 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .ok_or_else(|| X0uError::Java(format!("invalid Java version string '{version_str}'")))?;

    if first == 1 {
        let second: u32 = parts
            .next()
            .and_then(|p| p.parse().ok())
            .ok_or_else(|| X0uError::Java(format!("invalid legacy Java version '{version_str}'")))?;
        Ok(second)
    } else {
        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_temurin_java_21_output() {
        let sample = r#"openjdk version "21.0.5" 2024-10-15 LTS
OpenJDK Runtime Environment Temurin-21.0.5+11 (build 21.0.5+11-LTS)
OpenJDK 64-Bit Server VM Temurin-21.0.5+11 (build 21.0.5+11-LTS, mixed mode, sharing)"#;

        let parsed = parse_java_version_output(sample).expect("should parse Temurin 21");
        assert_eq!(parsed.full_version, "21.0.5");
        assert_eq!(parsed.major_version, 21);
        assert_eq!(parsed.vendor, "Eclipse Adoptium");
        assert_eq!(parsed.architecture, "x64");
    }

    #[test]
    fn parses_legacy_java_8_output() {
        let sample = r#"openjdk version "1.8.0_432"
OpenJDK Runtime Environment (Temurin)(build 1.8.0_432-b06)
OpenJDK 64-Bit Server VM (Temurin)(build 25.432-b06, mixed mode)"#;

        let parsed = parse_java_version_output(sample).expect("should parse Java 8");
        assert_eq!(parsed.full_version, "1.8.0_432");
        assert_eq!(parsed.major_version, 8);
        assert_eq!(parsed.vendor, "Eclipse Adoptium");
    }

    #[tokio::test]
    async fn handles_missing_java_executable_gracefully() {
        let missing = Path::new("C:\\nonexistent_x0u_path\\bin\\java.exe");
        let res = probe_java_executable(missing).await;
        assert!(res.is_err());
    }
}
