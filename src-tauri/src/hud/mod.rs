//! Extensible HUD Bridge (Phase 4).
//! Defines rendering & telemetry contracts without coupling HUD UI to core or borderless-only mode.

use serde::{Deserialize, Serialize};

use crate::platform::OverlaySurfaceMode;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HudTelemetrySnapshot {
    pub timestamp_ms: u64,
    pub rss_bytes: u64,
    pub cpu_percent: f32,
}

pub trait HudRenderSurface: Send + Sync {
    fn surface_mode(&self) -> OverlaySurfaceMode;
}
