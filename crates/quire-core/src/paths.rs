use std::path::PathBuf;

use crate::error::CoreError;

/// Resolved paths for Quire data, configuration, database, exports, and logs.
///
/// Quire uses platform-standard directories by default (ARCH-4, ARCH-5) or a single
/// directory override when `QUIRE_DATA_DIR` is set (ARCH-6). Paths are never
/// relative to the current working directory (ARCH-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuirePaths {
    /// Directory for application data files, SQLite database, and exports (ARCH-4).
    pub data_dir: PathBuf,
    /// Directory for configuration files such as settings.toml (ARCH-5).
    pub config_dir: PathBuf,
    /// Path to the SQLite database file (`quire.db`).
    pub db_path: PathBuf,
    /// Directory for exported PDF documents (`exports/`).
    pub exports_dir: PathBuf,
    /// Path to application settings (`settings.toml`).
    pub settings_path: PathBuf,
    /// Path to application execution log (`quire.log`).
    pub log_path: PathBuf,
}

impl QuirePaths {
    /// Construct paths from distinct data and config directories.
    pub fn from_dirs(data_dir: impl Into<PathBuf>, config_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        let config_dir = config_dir.into();
        let db_path = data_dir.join("quire.db");
        let exports_dir = data_dir.join("exports");
        let settings_path = config_dir.join("settings.toml");
        let log_path = data_dir.join("quire.log");

        Self {
            data_dir,
            config_dir,
            db_path,
            exports_dir,
            settings_path,
            log_path,
        }
    }

    /// Construct paths using a single base directory for both data and configuration (ARCH-6).
    pub fn from_base_dir(base_dir: impl Into<PathBuf>) -> Self {
        let base_dir = base_dir.into();
        Self::from_dirs(base_dir.clone(), base_dir)
    }

    /// Resolve paths from the environment (`QUIRE_DATA_DIR`) or platform defaults.
    ///
    /// - When `QUIRE_DATA_DIR` is set, uses that directory for both data and configuration (ARCH-6).
    /// - When `QUIRE_DATA_DIR` is unset, resolves platform data and config directories via
    ///   `directories::ProjectDirs::from("", "", "quire")` (ARCH-4, ARCH-5).
    /// - Never resolves or writes relative to CWD (ARCH-7).
    pub fn resolve() -> Result<Self, CoreError> {
        Self::resolve_internal(std::env::var_os("QUIRE_DATA_DIR"))
    }

    /// Internal resolution helper allowing explicit environment value injection.
    fn resolve_internal(env_override: Option<std::ffi::OsString>) -> Result<Self, CoreError> {
        // ARCH-6: Environment variable overrides both data and config directories
        if let Some(val) = env_override {
            let path = PathBuf::from(val);
            if !path.as_os_str().is_empty() {
                // ARCH-7: Reject relative paths (including "." or relative directory names)
                if !path.is_absolute() {
                    return Err(CoreError::NonAbsolutePath(path));
                }
                return Ok(Self::from_base_dir(path));
            }
        }

        // ARCH-4, ARCH-5: Fall back to platform-standard directories via `directories` crate
        let project_dirs = directories::ProjectDirs::from("", "", "quire")
            .ok_or(CoreError::ProjectDirsNotFound)?;

        let data_dir = project_dirs.data_dir().to_path_buf(); // ARCH-4
        let config_dir = project_dirs.config_dir().to_path_buf(); // ARCH-5

        // ARCH-7: Verify platform directories are absolute
        if !data_dir.is_absolute() {
            return Err(CoreError::NonAbsolutePath(data_dir));
        }
        if !config_dir.is_absolute() {
            return Err(CoreError::NonAbsolutePath(config_dir));
        }

        Ok(Self::from_dirs(data_dir, config_dir))
    }

    /// Ensure that `data_dir`, `config_dir`, and `exports_dir` exist on disk.
    pub fn ensure_dirs(&self) -> Result<(), CoreError> {
        // ARCH-7: Verify that paths are absolute to prevent reading from or writing to CWD
        if !self.data_dir.is_absolute() {
            return Err(CoreError::NonAbsolutePath(self.data_dir.clone()));
        }
        if !self.config_dir.is_absolute() {
            return Err(CoreError::NonAbsolutePath(self.config_dir.clone()));
        }
        if !self.exports_dir.is_absolute() {
            return Err(CoreError::NonAbsolutePath(self.exports_dir.clone()));
        }

        std::fs::create_dir_all(&self.data_dir).map_err(|source| CoreError::CreateDir {
            path: self.data_dir.clone(),
            source,
        })?;
        std::fs::create_dir_all(&self.config_dir).map_err(|source| CoreError::CreateDir {
            path: self.config_dir.clone(),
            source,
        })?;
        std::fs::create_dir_all(&self.exports_dir).map_err(|source| CoreError::CreateDir {
            path: self.exports_dir.clone(),
            source,
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;

    // Mutex to serialize tests that access or mutate process-wide environment variables.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct EnvGuard {
        prev: Option<std::ffi::OsString>,
    }

    impl EnvGuard {
        fn set(key: &str, value: impl AsRef<std::ffi::OsStr>) -> Self {
            let prev = std::env::var_os(key);
            std::env::set_var(key, value);
            Self { prev }
        }

        fn unset(key: &str) -> Self {
            let prev = std::env::var_os(key);
            std::env::remove_var(key);
            Self { prev }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.prev {
                Some(prev) => std::env::set_var("QUIRE_DATA_DIR", prev),
                None => std::env::remove_var("QUIRE_DATA_DIR"),
            }
        }
    }

    #[test]
    fn test_resolve_with_quire_data_dir_override() {
        let _lock = ENV_LOCK.lock().unwrap();
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = EnvGuard::set("QUIRE_DATA_DIR", temp_dir.path());

        let paths =
            QuirePaths::resolve().expect("resolving paths with QUIRE_DATA_DIR should succeed");

        // ARCH-6: All paths rooted in QUIRE_DATA_DIR
        assert_eq!(paths.data_dir, temp_dir.path());
        assert_eq!(paths.config_dir, temp_dir.path());
        assert_eq!(paths.db_path, temp_dir.path().join("quire.db"));
        assert_eq!(paths.exports_dir, temp_dir.path().join("exports"));
        assert_eq!(paths.settings_path, temp_dir.path().join("settings.toml"));
        assert_eq!(paths.log_path, temp_dir.path().join("quire.log"));

        assert!(paths.db_path.starts_with(temp_dir.path()));
        assert!(paths.exports_dir.starts_with(temp_dir.path()));
        assert!(paths.settings_path.starts_with(temp_dir.path()));
        assert!(paths.log_path.starts_with(temp_dir.path()));
    }

    #[test]
    fn test_resolve_fallback_when_quire_data_dir_unset() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _guard = EnvGuard::unset("QUIRE_DATA_DIR");

        let paths =
            QuirePaths::resolve().expect("resolving paths without QUIRE_DATA_DIR should succeed");

        // ARCH-4, ARCH-5: platform-standard directories
        let project_dirs = directories::ProjectDirs::from("", "", "quire")
            .expect("platform project directories must be determinable");

        assert_eq!(paths.data_dir, project_dirs.data_dir());
        assert_eq!(paths.config_dir, project_dirs.config_dir());
        assert_eq!(paths.db_path, project_dirs.data_dir().join("quire.db"));
        assert_eq!(paths.exports_dir, project_dirs.data_dir().join("exports"));
        assert_eq!(
            paths.settings_path,
            project_dirs.config_dir().join("settings.toml")
        );
        assert_eq!(paths.log_path, project_dirs.data_dir().join("quire.log"));

        // ARCH-7: None of the paths should be relative
        assert!(paths.data_dir.is_absolute());
        assert!(paths.config_dir.is_absolute());
        assert!(paths.db_path.is_absolute());
        assert!(paths.exports_dir.is_absolute());
        assert!(paths.settings_path.is_absolute());
        assert!(paths.log_path.is_absolute());
    }

    #[test]
    fn test_resolve_fallback_when_quire_data_dir_empty() {
        let _lock = ENV_LOCK.lock().unwrap();
        let prev = std::env::var_os("QUIRE_DATA_DIR");
        std::env::set_var("QUIRE_DATA_DIR", "");

        let paths = QuirePaths::resolve()
            .expect("resolving paths with empty QUIRE_DATA_DIR should fall back");

        let project_dirs = directories::ProjectDirs::from("", "", "quire")
            .expect("platform project directories must be determinable");
        assert_eq!(paths.data_dir, project_dirs.data_dir());
        assert_eq!(paths.config_dir, project_dirs.config_dir());

        match prev {
            Some(val) => std::env::set_var("QUIRE_DATA_DIR", val),
            None => std::env::remove_var("QUIRE_DATA_DIR"),
        }
    }

    #[test]
    fn test_ensure_dirs_creates_required_directories() {
        let temp_dir = tempfile::tempdir().unwrap();
        let base_dir = temp_dir.path().join("nested_root");

        let paths = QuirePaths::from_base_dir(&base_dir);

        // Precondition: directories do not exist yet
        assert!(!paths.data_dir.exists());
        assert!(!paths.config_dir.exists());
        assert!(!paths.exports_dir.exists());

        // Ensure directories are created
        paths.ensure_dirs().expect("ensure_dirs should succeed");

        assert!(paths.data_dir.is_dir());
        assert!(paths.config_dir.is_dir());
        assert!(paths.exports_dir.is_dir());

        // Idempotency check: calling again must succeed
        paths
            .ensure_dirs()
            .expect("subsequent ensure_dirs call should succeed");
    }

    #[test]
    fn test_ensure_dirs_with_distinct_data_and_config() {
        let temp_dir = tempfile::tempdir().unwrap();
        let data = temp_dir.path().join("custom_data");
        let config = temp_dir.path().join("custom_config");

        let paths = QuirePaths::from_dirs(&data, &config);

        paths
            .ensure_dirs()
            .expect("ensure_dirs should succeed for distinct paths");

        assert!(data.is_dir());
        assert!(config.is_dir());
        assert!(data.join("exports").is_dir());
    }

    #[test]
    fn test_ensure_dirs_failure_when_blocked_by_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let blocker_file = temp_dir.path().join("not_a_dir");
        fs::write(&blocker_file, b"content").unwrap();

        // Attempt to create exports_dir underneath a regular file
        let invalid_data_dir = blocker_file.join("sub");
        let paths = QuirePaths::from_base_dir(invalid_data_dir);

        let result = paths.ensure_dirs();
        assert!(result.is_err());
        match result.unwrap_err() {
            CoreError::CreateDir { path, .. } => {
                assert!(path.starts_with(&blocker_file));
            }
            err => panic!("expected CoreError::CreateDir, got {:?}", err),
        }
    }

    #[test]
    fn test_from_base_dir_and_from_dirs_paths_structure() {
        let base = PathBuf::from("/quire_test_root");
        let paths = QuirePaths::from_base_dir(&base);

        assert_eq!(paths.data_dir, base);
        assert_eq!(paths.config_dir, base);
        assert_eq!(paths.db_path, base.join("quire.db"));
        assert_eq!(paths.exports_dir, base.join("exports"));
        assert_eq!(paths.settings_path, base.join("settings.toml"));
        assert_eq!(paths.log_path, base.join("quire.log"));
    }

    #[test]
    fn test_relative_quire_data_dir_rejected_per_arch_7() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _guard = EnvGuard::set("QUIRE_DATA_DIR", "my_relative_dir");

        let result = QuirePaths::resolve();
        match result {
            Err(CoreError::NonAbsolutePath(p)) => {
                assert_eq!(p, PathBuf::from("my_relative_dir"));
            }
            other => panic!("expected Err(CoreError::NonAbsolutePath), got {:?}", other),
        }
    }

    #[test]
    fn test_dot_relative_quire_data_dir_rejected() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _guard = EnvGuard::set("QUIRE_DATA_DIR", ".");

        let result = QuirePaths::resolve();
        match result {
            Err(CoreError::NonAbsolutePath(p)) => {
                assert_eq!(p, PathBuf::from("."));
            }
            other => panic!("expected Err(CoreError::NonAbsolutePath), got {:?}", other),
        }
    }

    #[test]
    fn test_whitespace_relative_quire_data_dir_rejected() {
        let _lock = ENV_LOCK.lock().unwrap();
        let _guard = EnvGuard::set("QUIRE_DATA_DIR", "   ");

        let result = QuirePaths::resolve();
        match result {
            Err(CoreError::NonAbsolutePath(p)) => {
                assert_eq!(p, PathBuf::from("   "));
            }
            other => panic!("expected Err(CoreError::NonAbsolutePath), got {:?}", other),
        }
    }

    #[test]
    fn test_ensure_dirs_rejects_relative_paths() {
        let paths = QuirePaths::from_base_dir("relative_dir");
        let result = paths.ensure_dirs();
        match result {
            Err(CoreError::NonAbsolutePath(p)) => {
                assert_eq!(p, PathBuf::from("relative_dir"));
            }
            other => panic!("expected Err(CoreError::NonAbsolutePath), got {:?}", other),
        }
    }
}
