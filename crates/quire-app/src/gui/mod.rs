//! Tauri v2 desktop shell and background SQLite live-sync watcher (SPEC 12, ARCH-2, NFR-3, D-035).

pub mod commands;
pub mod log_rotator;

use std::process::ExitCode;
use std::time::Duration;

use quire_core::sqlx::SqlitePool;
use quire_core::{get_data_version, init_pool, CoreError, QuirePaths, Settings};
use tauri::Emitter;

pub use commands::AppState;
pub use log_rotator::{init_gui_logging, RotatingLogFile, RotatingLogWriter, FIVE_MB};

/// Normalise an agent runner identifier to `"claude"` or `"agy"`.
pub fn normalize_runner(runner: &str) -> &'static str {
    if runner.trim().eq_ignore_ascii_case("agy") {
        "agy"
    } else {
        "claude"
    }
}

/// Persist the selected agent runner to `settings.toml` while preserving all other settings and unknown keys (SET-1).
pub fn persist_active_runner(paths: &QuirePaths, runner: &str) {
    let normalized = normalize_runner(runner).to_string();
    let mut settings = Settings::load(paths).unwrap_or_default();
    if settings.agent.runner == normalized {
        return;
    }
    settings.agent.runner = normalized;
    if let Err(err) = settings.save(paths) {
        tracing::warn!("Failed to persist active agent runner: {}", err);
    }
}

/// Tracks SQLite `PRAGMA data_version` and detects commits from external processes (ARCH-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataVersionWatcher {
    last_version: i64,
}

impl DataVersionWatcher {
    pub fn new(initial_version: i64) -> Self {
        Self {
            last_version: initial_version,
        }
    }

    pub fn last_version(&self) -> i64 {
        self.last_version
    }

    pub fn check_version(&mut self, current: i64) -> bool {
        if current != self.last_version {
            self.last_version = current;
            true
        } else {
            false
        }
    }

    /// Poll `PRAGMA data_version` once from the database pool (ARCH-2).
    pub async fn poll_step(&mut self, pool: &SqlitePool) -> Result<bool, CoreError> {
        let current = get_data_version(pool).await?;
        Ok(self.check_version(current))
    }
}

/// Launches the Tauri v2 desktop application embedding `ui/dist` (SPEC 12, NFR-3, D-035).
pub fn launch_gui(paths: QuirePaths) -> ExitCode {
    // Prevent WebKitGTK DMA-BUF rendering freezes on Linux compositors before GTK initializes.
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }

    // Configure GUI logging to stderr AND <data_dir>/quire.log (ERR-3).
    if let Err(err) = init_gui_logging(&paths.data_dir) {
        eprintln!("Warning: could not initialize file logger: {}", err);
    }

    tracing::info!("Starting Quire Tauri v2 GUI");

    let pool = match tauri::async_runtime::block_on(init_pool(&paths)) {
        Ok(pool) => pool,
        Err(err) => {
            tracing::error!("Database initialization failed: {}", err);
            eprintln!("Database initialization failed: {}", err);
            return ExitCode::from(2);
        }
    };

    let poll_pool = pool.clone();

    let builder = tauri::Builder::default()
        .manage(AppState::new(pool, paths))
        .setup(move |app| {
            let app_handle = app.handle().clone();
            let pool_for_poller = poll_pool.clone();

            // ARCH-2: 1-second background polling loop checking PRAGMA data_version.
            tauri::async_runtime::spawn(async move {
                let initial = get_data_version(&pool_for_poller).await.unwrap_or(0);
                let mut watcher = DataVersionWatcher::new(initial);

                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if let Ok(true) = watcher.poll_step(&pool_for_poller).await {
                        let version = watcher.last_version();
                        if let Err(err) = app_handle.emit("db-changed", version) {
                            tracing::debug!("Failed to emit db-changed event: {}", err);
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_vault,
            commands::save_profile,
            commands::upsert_link,
            commands::delete_link,
            commands::upsert_entry,
            commands::archive_entry,
            commands::upsert_highlight,
            commands::archive_highlight,
            commands::upsert_skill,
            commands::delete_skill,
            commands::upsert_tag,
            commands::delete_tag,
            commands::import_vault_toml,
            commands::export_vault_toml,
            commands::autofill_profile,
            commands::list_applications,
            commands::create_application,
            commands::update_application_status,
            commands::fetch_job_url,
            commands::list_artifacts,
            commands::list_templates,
            commands::save_template,
            commands::set_default_template,
            commands::get_settings,
            commands::save_settings,
            commands::set_active_runner,
            commands::extract_application,
            commands::select_kit_content,
            commands::tweak_kit_selection,
            commands::preview_selection,
            commands::save_draft,
            commands::render_artifact_preview,
            commands::finalise_artifact,
            commands::export_artifact_pdf,
            commands::run_chat_turn,
            commands::extract_pdf_text,
            commands::cancel_run,
            commands::run_doctor,
            commands::check_runners_status,
            commands::get_runner_usage_stats,
            commands::install_mcp_for_runner,
        ]);

    if let Err(err) = builder.run(tauri::generate_context!()) {
        tracing::error!("Error while running Quire Tauri application: {}", err);
        eprintln!("Error while running Quire Tauri application: {}", err);
        return ExitCode::from(2);
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use quire_core::init_pool;
    use tempfile::tempdir;

    #[test]
    fn test_data_version_watcher_state_detection() {
        let mut watcher = DataVersionWatcher::new(1);
        assert_eq!(watcher.last_version(), 1);

        assert!(!watcher.check_version(1));
        assert_eq!(watcher.last_version(), 1);

        assert!(watcher.check_version(2));
        assert_eq!(watcher.last_version(), 2);

        assert!(!watcher.check_version(2));
    }

    #[tokio::test]
    async fn test_data_version_watcher_with_sqlite_commits() {
        let dir = tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());

        let pool = init_pool(&paths).await.expect("init pool");
        let initial_v = get_data_version(&pool).await.expect("initial v");
        let mut watcher = DataVersionWatcher::new(initial_v);

        let changed = watcher.poll_step(&pool).await.expect("poll step");
        assert!(!changed, "should not report change when nothing committed");

        let external_pool = init_pool(&paths).await.expect("external pool");
        let rows_affected = sqlx::query(
            "INSERT INTO tags (id, slug, label) VALUES ('test-tag', 'test-slug', 'Test Tag')",
        )
        .execute(&external_pool)
        .await
        .expect("insert from external pool")
        .rows_affected();
        assert_eq!(rows_affected, 1);

        let changed = watcher
            .poll_step(&pool)
            .await
            .expect("poll step after update");
        assert!(
            changed,
            "should detect version change after external commit"
        );

        let changed_again = watcher.poll_step(&pool).await.expect("poll step again");
        assert!(!changed_again, "should be false after version caught up");
    }

    #[test]
    fn test_normalize_runner_and_persist_preserves_unknown_keys() {
        assert_eq!(normalize_runner("claude"), "claude");
        assert_eq!(normalize_runner("agy"), "agy");
        assert_eq!(normalize_runner(" AGY "), "agy");
        assert_eq!(normalize_runner("other"), "claude");

        let dir = tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());
        std::fs::create_dir_all(&paths.config_dir).expect("config dir");
        std::fs::write(
            &paths.settings_path,
            "[agent]\nrunner = \"claude\"\ncustom_key = \"keep\"\n",
        )
        .expect("write settings");

        persist_active_runner(&paths, "agy");

        let reloaded = Settings::load(&paths).expect("load settings");
        assert_eq!(reloaded.agent.runner, "agy");
        let raw = std::fs::read_to_string(&paths.settings_path).expect("read settings");
        assert!(raw.contains("custom_key = \"keep\""));
    }
}
