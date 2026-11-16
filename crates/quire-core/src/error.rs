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

    /// Database schema version found is newer than max supported version (DB-10).
    #[error("database schema version {found} is newer than max supported version {max_supported}; upgrade Quire to open this database (DB-10)")]
    NewerSchemaVersion { found: i64, max_supported: i64 },

    /// Underlying database error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    /// Migration error.
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),

    /// Underlying I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Convenience result alias for `quire-core`.
pub type Result<T, E = CoreError> = std::result::Result<T, E>;
