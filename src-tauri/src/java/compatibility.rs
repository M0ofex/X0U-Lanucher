use serde::{Deserialize, Serialize};

use crate::error::{X0uError, X0uResult};

/// Data-driven rule mapping a Minecraft version range to a required Java major version.
///
/// Sources:
/// - Mojang Minecraft 1.17 release notes (required Java 16).
/// - Mojang Minecraft 1.18–1.20.4 release notes (required Java 17).
/// - Mojang Minecraft 1.20.5+ release notes (required Java 21).
/// - Legacy Minecraft <= 1.16.5 (Java 8 baseline for vanilla & modded compatibility).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityRule {
    pub min_inclusive: Option<(u32, u32, u32)>,
    pub max_inclusive: Option<(u32, u32, u32)>,
    pub recommended_java_major: u32,
    pub min_java_major: u32,
    pub max_java_major: Option<u32>,
    pub rationale: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityResolution {
    pub minecraft_version: String,
    pub recommended_java_major: u32,
    pub min_java_major: u32,
    pub max_java_major: Option<u32>,
    pub rationale: String,
}

static COMPATIBILITY_RULES: &[CompatibilityRule] = &[
    CompatibilityRule {
        min_inclusive: None,
        max_inclusive: Some((1, 16, 5)),
        recommended_java_major: 8,
        min_java_major: 8,
        max_java_major: Some(8),
        rationale: "Minecraft 1.16.5 and older target Java 8 for vanilla & legacy mod compatibility.",
    },
    CompatibilityRule {
        min_inclusive: Some((1, 17, 0)),
        max_inclusive: Some((1, 17, 1)),
        recommended_java_major: 16,
        min_java_major: 16,
        max_java_major: Some(17),
        rationale: "Minecraft 1.17 requires Java 16+ (Mojang 1.17 release notes).",
    },
    CompatibilityRule {
        min_inclusive: Some((1, 18, 0)),
        max_inclusive: Some((1, 20, 4)),
        recommended_java_major: 17,
        min_java_major: 17,
        max_java_major: Some(21),
        rationale: "Minecraft 1.18 through 1.20.4 require Java 17 (Mojang 1.18 release notes).",
    },
    CompatibilityRule {
        min_inclusive: Some((1, 20, 5)),
        max_inclusive: None,
        recommended_java_major: 21,
        min_java_major: 21,
        max_java_major: None,
        rationale: "Minecraft 1.20.5 and newer require Java 21 (Mojang 1.20.5 release notes).",
    },
];

pub fn parse_mc_release_tuple(version: &str) -> X0uResult<(u32, u32, u32)> {
    let base = version.trim().split(['-', '+']).next().unwrap_or(version.trim());
    let mut parts = base.split('.');
    let major: u32 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| X0uError::Validation(format!("invalid Minecraft version '{version}'")))?;
    let minor: u32 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| X0uError::Validation(format!("invalid Minecraft version '{version}'")))?;
    let patch: u32 = parts
        .next()
        .map(|s| s.parse::<u32>())
        .transpose()
        .map_err(|_| X0uError::Validation(format!("invalid Minecraft patch in '{version}'")))?
        .unwrap_or(0);

    Ok((major, minor, patch))
}

pub fn resolve_java_for_minecraft(mc_version: &str) -> X0uResult<CompatibilityResolution> {
    let parsed = parse_mc_release_tuple(mc_version)?;
    for rule in COMPATIBILITY_RULES {
        let ge_min = rule.min_inclusive.map_or(true, |min| parsed >= min);
        let le_max = rule.max_inclusive.map_or(true, |max| parsed <= max);
        if ge_min && le_max {
            return Ok(CompatibilityResolution {
                minecraft_version: mc_version.trim().to_string(),
                recommended_java_major: rule.recommended_java_major,
                min_java_major: rule.min_java_major,
                max_java_major: rule.max_java_major,
                rationale: rule.rationale.to_string(),
            });
        }
    }

    Err(X0uError::Validation(format!(
        "no Java compatibility rule matched Minecraft version '{mc_version}'"
    )))
}

pub fn is_java_major_compatible(resolution: &CompatibilityResolution, java_major: u32) -> bool {
    if java_major < resolution.min_java_major {
        return false;
    }
    if let Some(max) = resolution.max_java_major {
        if java_major > max {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_documented_minecraft_java_targets() {
        assert_eq!(resolve_java_for_minecraft("1.12.2").unwrap().recommended_java_major, 8);
        assert_eq!(resolve_java_for_minecraft("1.16.5").unwrap().recommended_java_major, 8);
        assert_eq!(resolve_java_for_minecraft("1.17.1").unwrap().recommended_java_major, 16);
        assert_eq!(resolve_java_for_minecraft("1.18.2").unwrap().recommended_java_major, 17);
        assert_eq!(resolve_java_for_minecraft("1.20.4").unwrap().recommended_java_major, 17);
        assert_eq!(resolve_java_for_minecraft("1.20.5").unwrap().recommended_java_major, 21);
        assert_eq!(resolve_java_for_minecraft("1.21.4").unwrap().recommended_java_major, 21);
    }

    #[test]
    fn checks_java_major_bounds() {
        let res = resolve_java_for_minecraft("1.20.5").unwrap();
        assert!(!is_java_major_compatible(&res, 17));
        assert!(is_java_major_compatible(&res, 21));
    }
}
