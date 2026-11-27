//! Performance Optimization Engine & Profiles (Phase 2).
//! Provides measurable telemetry baselines, JVM profile synthesis, and resource monitoring.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkMetric {
    pub name: String,
    pub unit: String,
    pub value: f64,
}
