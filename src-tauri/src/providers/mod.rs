//! Independent Provider System (Phase 3).
//! Defines the unified `ProviderAdapter` contract and capability metadata.

use serde::{Deserialize, Serialize};

use crate::error::X0uResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCapabilities {
    pub supports_search: bool,
    pub supports_modpacks: bool,
    pub requires_api_key: bool,
    pub allows_direct_download: bool,
    pub attribution_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: String,
    pub display_name: String,
    pub capabilities: ProviderCapabilities,
}

/// Unified interface implemented by Modrinth, GitHub, Official, and future providers.
pub trait ProviderAdapter: Send + Sync {
    fn info(&self) -> ProviderInfo;
    fn health_check(&self) -> X0uResult<()>;
}
