//! Pure, panic-free 3D capture core for Pixel 9 / Android bundles and Blender export.
#![forbid(unsafe_code)]

use thiserror::Error;

/// Unified error type returned across `scan-core` (zero panics across inputs).
#[derive(Debug, Error)]
pub enum ScanError {
    /// Invalid or malformed input data.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// Numeric overflow, non-finite coordinate, or out-of-bounds dimension.
    #[error("bounds error: {0}")]
    Bounds(String),
    /// Path traversal or unsafe archive entry rejected.
    #[error("unsafe path: {0}")]
    UnsafePath(String),
    /// Compression or decompression failure.
    #[error("codec error: {0}")]
    Codec(String),
    /// Serialization or JSON schema error.
    #[error("serialization error: {0}")]
    Serialization(String),
    /// I/O error reading or writing bundle files.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Alias for fallible `scan-core` operations.
pub type Result<T> = std::result::Result<T, ScanError>;

pub mod coverage;
pub mod f16;
pub mod glb;
pub mod layout;
pub mod math;
pub mod models;
pub mod obj;
pub mod ply;
pub mod safe_zip;
pub mod sample_bundle;
pub mod tsdf;
