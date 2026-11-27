//! File Integrity Verification (Phase 1).
//! Enforces SHA-1/SHA-256 verification, atomic writes, and zip-slip path validation.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HashAlgorithm {
    Sha1,
    Sha256,
}
