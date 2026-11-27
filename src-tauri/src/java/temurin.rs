use serde::{Deserialize, Serialize};

use crate::error::{X0uError, X0uResult};

const ADOPTIUM_API_BASE: &str = "https://api.adoptium.net/v3";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemurinPackageMetadata {
    pub major_version: u32,
    pub full_version: String,
    pub architecture: String,
    pub package_name: String,
    pub download_url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Deserialize)]
struct AdoptiumAssetEntry {
    binary: Option<AdoptiumBinary>,
    version: Option<AdoptiumVersion>,
}

#[derive(Debug, Deserialize)]
struct AdoptiumBinary {
    architecture: String,
    image_type: String,
    os: String,
    package: AdoptiumPackage,
}

#[derive(Debug, Deserialize)]
struct AdoptiumPackage {
    name: String,
    link: String,
    checksum: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct AdoptiumVersion {
    major: u32,
    semver: String,
}

pub fn windows_adoptium_arch() -> X0uResult<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("x64"),
        "aarch64" => Ok("aarch64"),
        "x86" => Ok("x86"),
        other => Err(X0uError::Platform(format!(
            "unsupported Windows architecture '{other}' for Adoptium Temurin"
        ))),
    }
}

/// Parses Adoptium `/v3/assets/latest/{major}/hotspot` JSON into a verified `TemurinPackageMetadata`.
pub fn parse_temurin_assets_json(json_str: &str, expected_arch: &str) -> X0uResult<TemurinPackageMetadata> {
    let entries: Vec<AdoptiumAssetEntry> = serde_json::from_str(json_str)
        .map_err(|e| X0uError::Network(format!("invalid Adoptium metadata JSON: {e}")))?;

    for entry in entries {
        let (Some(bin), Some(ver)) = (entry.binary, entry.version) else {
            continue;
        };
        if bin.os.eq_ignore_ascii_case("windows")
            && bin.image_type.eq_ignore_ascii_case("jdk")
            && bin.architecture.eq_ignore_ascii_case(expected_arch)
            && bin.package.name.ends_with(".zip")
        {
            return Ok(TemurinPackageMetadata {
                major_version: ver.major,
                full_version: ver.semver,
                architecture: bin.architecture,
                package_name: bin.package.name,
                download_url: bin.package.link,
                sha256: bin.package.checksum,
                size_bytes: bin.package.size,
            });
        }
    }

    Err(X0uError::Java(format!(
        "no Windows ZIP JDK asset found in Adoptium metadata for arch '{expected_arch}'"
    )))
}

/// Fetches the latest Eclipse Adoptium Temurin JDK metadata for Windows.
pub async fn fetch_latest_temurin_jdk(
    client: &reqwest::Client,
    major_version: u32,
) -> X0uResult<TemurinPackageMetadata> {
    let arch = windows_adoptium_arch()?;
    let url = format!(
        "{ADOPTIUM_API_BASE}/assets/latest/{major_version}/hotspot?architecture={arch}&image_type=jdk&os=windows&vendor=eclipse"
    );

    let response = client
        .get(&url)
        .header("User-Agent", "X0U-Launcher/0.1")
        .send()
        .await
        .map_err(|e| X0uError::Network(format!("Adoptium API request failed: {e}")))?;

    if !response.status().is_success() {
        return Err(X0uError::Network(format!(
            "Adoptium API returned HTTP {} for Java {major_version}",
            response.status()
        )));
    }

    let body = response
        .text()
        .await
        .map_err(|e| X0uError::Network(format!("failed reading Adoptium response body: {e}")))?;

    parse_temurin_assets_json(&body, arch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mock_adoptium_metadata_json() {
        let mock_json = r#"[
          {
            "binary": {
              "architecture": "x64",
              "image_type": "jdk",
              "os": "windows",
              "package": {
                "name": "OpenJDK21U-jdk_x64_windows_hotspot_21.0.5_11.zip",
                "link": "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.5%2B11/OpenJDK21U-jdk_x64_windows_hotspot_21.0.5_11.zip",
                "checksum": "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2",
                "size": 204857600
              }
            },
            "version": {
              "major": 21,
              "semver": "21.0.5+11"
            }
          }
        ]"#;

        let parsed = parse_temurin_assets_json(mock_json, "x64").expect("should parse valid asset");
        assert_eq!(parsed.major_version, 21);
        assert_eq!(parsed.full_version, "21.0.5+11");
        assert_eq!(parsed.architecture, "x64");
        assert_eq!(parsed.size_bytes, 204857600);
    }

    #[test]
    fn rejects_metadata_without_matching_windows_zip() {
        let mock_json = r#"[{"binary": {"architecture": "x64", "image_type": "jdk", "os": "linux", "package": {"name": "jdk.tar.gz", "link": "https://example.com", "checksum": "00", "size": 10}}, "version": {"major": 21, "semver": "21.0.5+11"}}]"#;
        assert!(parse_temurin_assets_json(mock_json, "x64").is_err());
    }
}
