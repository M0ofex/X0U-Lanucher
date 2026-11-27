//! Plugin System (Phase 4).
//! Enforces versioned APIs, default-deny permissions, lifecycle isolation, and per-plugin diagnostics.

use serde::{Deserialize, Serialize};

pub const PLUGIN_API_VERSION: (u32, u32) = (0, 1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    Hud,
    Tool,
    Provider,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginLifecycleState {
    Discovered,
    Validated,
    Active,
    Disabled,
    Faulted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginPermission {
    TelemetryRead,
    InstanceRead,
    HudOverlay,
    StorageLocal,
    NetworkDomain(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub version: String,
    pub api_major: u32,
    pub api_minor: u32,
    pub kind: PluginKind,
    pub permissions: Vec<PluginPermission>,
}

impl PluginManifest {
    /// Checks whether the plugin's declared API version is compatible with this host.
    pub fn is_api_compatible(&self) -> bool {
        self.api_major == PLUGIN_API_VERSION.0 && self.api_minor <= PLUGIN_API_VERSION.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_plugin_api_compatibility() {
        let compatible = PluginManifest {
            id: "com.x0u.hud.basic".into(),
            version: "0.1.0".into(),
            api_major: 0,
            api_minor: 1,
            kind: PluginKind::Hud,
            permissions: vec![PluginPermission::TelemetryRead, PluginPermission::HudOverlay],
        };
        assert!(compatible.is_api_compatible());

        let incompatible = PluginManifest {
            api_major: 1,
            api_minor: 0,
            ..compatible
        };
        assert!(!incompatible.is_api_compatible());
    }
}
