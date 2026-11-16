use std::path::PathBuf;
use thiserror::Error;

/// Core error type for `quire-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Failed to determine platform project directories (ARCH-4, ARCH-5).
    #[error("failed to determine platform directories (ARCH-4/ARCH-5)")]
    ProjectDirsNotFound,

    /// Path is not absolute (ARCH-7).
    #[error("path is not absolute: '{0}' (ARCH-7)")]
    NonAbsolutePath(PathBuf),

    /// Failed to create a required directory on the filesystem.
    #[error("failed to create directory '{path}': {source}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Underlying I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Convenience result alias for `quire-core`.
pub type Result<T, E = CoreError> = std::result::Result<T, E>;
