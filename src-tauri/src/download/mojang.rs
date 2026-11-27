use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{X0uError, X0uResult};

pub const MOJANG_MANIFEST_V2_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionManifestV2 {
    pub latest: LatestVersions,
    pub versions: Vec<ManifestVersionEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatestVersions {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestVersionEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub release_time: String,
    pub sha1: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MojangVersionJson {
    pub id: String,
    pub main_class: String,
    pub assets: String,
    pub asset_index: AssetIndexRef,
    pub downloads: VersionDownloads,
    #[serde(default)]
    pub libraries: Vec<MojangLibrary>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetIndexRef {
    pub id: String,
    pub sha1: String,
    pub size: u64,
    pub total_size: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VersionDownloads {
    pub client: DownloadArtifact,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DownloadArtifact {
    pub path: Option<String>,
    pub sha1: String,
    pub size: u64,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MojangLibrary {
    pub name: String,
    pub downloads: Option<LibraryDownloads>,
    #[serde(default)]
    pub rules: Vec<LibraryRule>,
    pub natives: Option<HashMap<String, String>>,
    pub extract: Option<ExtractOptions>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibraryDownloads {
    pub artifact: Option<DownloadArtifact>,
    pub classifiers: Option<HashMap<String, DownloadArtifact>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibraryRule {
    pub action: String,
    pub os: Option<OsCondition>,
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OsCondition {
    pub name: Option<String>,
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtractOptions {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetIndexJson {
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct TargetEnvironment {
    pub os_name: &'static str,
    pub arch_aliases: &'static [&'static str],
    pub windows_arch_bits: &'static str,
}

impl TargetEnvironment {
    pub fn current_windows() -> Self {
        match std::env::consts::ARCH {
            "x86" => Self {
                os_name: "windows",
                arch_aliases: &["x86"],
                windows_arch_bits: "32",
            },
            "aarch64" => Self {
                os_name: "windows",
                arch_aliases: &["arm64", "aarch64"],
                windows_arch_bits: "64",
            },
            _ => Self {
                os_name: "windows",
                arch_aliases: &["x86_64", "amd64", "x64"],
                windows_arch_bits: "64",
            },
        }
    }
}

/// Evaluates Mojang library rules in their declared order.
/// - Empty rules => allowed.
/// - Non-empty rules => starts disallowed; each matching rule sets `allowed = (action == "allow")`.
/// - Rules with `features` conditions are treated as non-matching for standard launch/download.
pub fn evaluate_mojang_rules(rules: &[LibraryRule], env: &TargetEnvironment) -> bool {
    if rules.is_empty() {
        return true;
    }

    let mut allowed = false;
    for rule in rules {
        if let Some(features) = &rule.features {
            if !features.is_empty() {
                continue;
            }
        }

        let os_matches = match &rule.os {
            None => true,
            Some(os) => {
                let name_ok = os
                    .name
                    .as_deref()
                    .map_or(true, |n| n.eq_ignore_ascii_case(env.os_name));
                let arch_ok = os.arch.as_deref().map_or(true, |a| {
                    env.arch_aliases
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(a))
                });
                name_ok && arch_ok
            }
        };

        if os_matches {
            allowed = rule.action.eq_ignore_ascii_case("allow");
        }
    }

    allowed
}

/// Resolves a relative Mojang library/artifact path safely under `base_dir`.
pub fn resolve_safe_relative_path(base_dir: &Path, rel_path: &str) -> X0uResult<PathBuf> {
    if rel_path.is_empty() || rel_path.contains('\0') {
        return Err(X0uError::Integrity("artifact path is empty or contains NUL".into()));
    }
    let normalized = rel_path.replace('\\', "/");
    let mut clean = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(X0uError::Integrity(format!(
                    "artifact path '{rel_path}' attempts path traversal"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(X0uError::Integrity("artifact path resolved to empty".into()));
    }
    Ok(base_dir.join(clean))
}

/// Validates a 40-char SHA-1 hex asset hash and returns its `<2-char>/<hash>` relative object path.
pub fn asset_relative_path(hash: &str) -> X0uResult<String> {
    let clean = hash.trim().to_ascii_lowercase();
    if clean.len() != 40 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(X0uError::Integrity(format!(
            "invalid Mojang asset SHA-1 hash '{hash}'"
        )));
    }
    Ok(format!("{}/{}", &clean[..2], clean))
}

#[derive(Debug, Clone)]
pub struct ResolvedNativeArtifact {
    pub relative_path: String,
    pub url: String,
    pub sha1: String,
    pub size: u64,
    pub exclude_prefixes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedVersionPlan {
    pub version_id: String,
    pub client: DownloadArtifact,
    pub asset_index: AssetIndexRef,
    pub libraries: Vec<(String, DownloadArtifact)>,
    pub natives: Vec<ResolvedNativeArtifact>,
}

pub fn resolve_version_plan(
    version: &MojangVersionJson,
    env: &TargetEnvironment,
) -> X0uResult<ResolvedVersionPlan> {
    let mut libraries = Vec::new();
    let mut natives = Vec::new();

    for lib in &version.libraries {
        if !evaluate_mojang_rules(&lib.rules, env) {
            continue;
        }
        let Some(downloads) = &lib.downloads else {
            continue;
        };

        if let Some(artifact) = &downloads.artifact {
            let rel = artifact
                .path
                .clone()
                .ok_or_else(|| X0uError::Validation(format!("library '{}' missing path", lib.name)))?;
            libraries.push((rel, artifact.clone()));
        }

        if let (Some(native_map), Some(classifiers)) = (&lib.natives, &downloads.classifiers) {
            if let Some(classifier_tpl) = native_map.get(env.os_name) {
                let classifier_key = classifier_tpl.replace("${arch}", env.windows_arch_bits);
                if let Some(native_art) = classifiers.get(&classifier_key) {
                    let rel = native_art.path.clone().unwrap_or_else(|| {
                        format!(
                            "natives/{}-{}.jar",
                            lib.name.replace([':', '/'], "_"),
                            classifier_key
                        )
                    });
                    let exclude_prefixes = lib
                        .extract
                        .as_ref()
                        .map(|e| e.exclude.clone())
                        .unwrap_or_default();
                    natives.push(ResolvedNativeArtifact {
                        relative_path: rel,
                        url: native_art.url.clone(),
                        sha1: native_art.sha1.clone(),
                        size: native_art.size,
                        exclude_prefixes,
                    });
                }
            }
        }
    }

    Ok(ResolvedVersionPlan {
        version_id: version.id.clone(),
        client: version.downloads.client.clone(),
        asset_index: version.asset_index.clone(),
        libraries,
        natives,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_ordered_allow_disallow_windows_rules() {
        let env = TargetEnvironment {
            os_name: "windows",
            arch_aliases: &["x86_64", "amd64", "x64"],
            windows_arch_bits: "64",
        };

        // Allow all except Windows x86 (32-bit) -> should ALLOW on x64
        let rules = vec![
            LibraryRule {
                action: "allow".into(),
                os: None,
                features: None,
            },
            LibraryRule {
                action: "disallow".into(),
                os: Some(OsCondition {
                    name: Some("windows".into()),
                    arch: Some("x86".into()),
                }),
                features: None,
            },
        ];
        assert!(evaluate_mojang_rules(&rules, &env));

        // Disallow Windows -> should DISALLOW regardless of earlier allow
        let disallow_win = vec![
            LibraryRule {
                action: "allow".into(),
                os: None,
                features: None,
            },
            LibraryRule {
                action: "disallow".into(),
                os: Some(OsCondition {
                    name: Some("windows".into()),
                    arch: None,
                }),
                features: None,
            },
        ];
        assert!(!evaluate_mojang_rules(&disallow_win, &env));
    }

    #[test]
    fn parses_manifest_v2_and_version_plan_with_natives() {
        let manifest_json = r#"{
          "latest": { "release": "1.21.4", "snapshot": "24w46a" },
          "versions": [
            {
              "id": "1.21.4",
              "type": "release",
              "url": "https://piston-meta.mojang.com/v1/packages/abc/1.21.4.json",
              "releaseTime": "2024-12-03T10:12:57+00:00",
              "sha1": "0123456789abcdef0123456789abcdef01234567"
            }
          ]
        }"#;
        let manifest: VersionManifestV2 = serde_json::from_str(manifest_json).unwrap();
        assert_eq!(manifest.latest.release, "1.21.4");
        assert_eq!(manifest.versions.len(), 1);

        let version_json = r#"{
          "id": "1.20.4",
          "mainClass": "net.minecraft.client.main.Main",
          "assets": "12",
          "assetIndex": {
            "id": "12",
            "sha1": "0123456789abcdef0123456789abcdef01234567",
            "size": 1234,
            "totalSize": 5678,
            "url": "https://piston-meta.mojang.com/v1/packages/idx/12.json"
          },
          "downloads": {
            "client": {
              "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
              "size": 25000000,
              "url": "https://piston-data.mojang.com/v1/objects/aaa/client.jar"
            }
          },
          "libraries": [
            {
              "name": "org.lwjgl:lwjgl:3.3.2",
              "downloads": {
                "artifact": {
                  "path": "org/lwjgl/lwjgl/3.3.2/lwjgl-3.3.2.jar",
                  "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                  "size": 1000,
                  "url": "https://libraries.minecraft.net/org/lwjgl/lwjgl/3.3.2/lwjgl-3.3.2.jar"
                },
                "classifiers": {
                  "natives-windows": {
                    "path": "org/lwjgl/lwjgl/3.3.2/lwjgl-3.3.2-natives-windows.jar",
                    "sha1": "cccccccccccccccccccccccccccccccccccccccc",
                    "size": 2000,
                    "url": "https://libraries.minecraft.net/org/lwjgl/lwjgl/3.3.2/lwjgl-3.3.2-natives-windows.jar"
                  }
                }
              },
              "natives": { "windows": "natives-windows" },
              "extract": { "exclude": ["META-INF/"] },
              "rules": [{ "action": "allow", "os": { "name": "windows" } }]
            },
            {
              "name": "ca.weblite:java-objc-bridge:1.1",
              "downloads": {
                "artifact": {
                  "path": "ca/weblite/java-objc-bridge/1.1/java-objc-bridge-1.1.jar",
                  "sha1": "dddddddddddddddddddddddddddddddddddddddd",
                  "size": 500,
                  "url": "https://libraries.minecraft.net/ca/weblite/java-objc-bridge/1.1/java-objc-bridge-1.1.jar"
                }
              },
              "rules": [{ "action": "allow", "os": { "name": "osx" } }]
            }
          ]
        }"#;

        let parsed: MojangVersionJson = serde_json::from_str(version_json).unwrap();
        let plan = resolve_version_plan(&parsed, &TargetEnvironment::current_windows()).unwrap();
        assert_eq!(plan.libraries.len(), 1);
        assert_eq!(plan.natives.len(), 1);
        assert_eq!(plan.natives[0].exclude_prefixes, vec!["META-INF/"]);
    }

    #[test]
    fn rejects_unsafe_artifact_paths() {
        let base = Path::new("C:\\x0u\\minecraft\\libraries");
        assert!(resolve_safe_relative_path(base, "../evil.jar").is_err());
        assert!(resolve_safe_relative_path(base, "/abs/path.jar").is_err());
        assert!(asset_relative_path("not-a-sha1").is_err());
        assert_eq!(
            asset_relative_path("0123456789abcdef0123456789abcdef01234567").unwrap(),
            "01/0123456789abcdef0123456789abcdef01234567"
        );
    }
}
