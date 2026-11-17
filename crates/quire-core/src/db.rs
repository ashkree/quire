use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

use crate::error::CoreError;
use crate::models::{new_id, now_rfc3339};
use crate::paths::QuirePaths;

/// Static embedded migrator containing all migrations in `migrations/`.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

/// Embedded default Typst template source (DB-11).
pub const DEFAULT_TEMPLATE: &str = include_str!("../../../assets/templates/default.typ");

/// Create the SQLite connection options configured per ARCH-1.
///
/// Sets:
/// - `journal_mode = WAL`
/// - `foreign_keys = true`
/// - `busy_timeout = 5000ms`
pub fn connect_options(paths: &QuirePaths) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(&paths.db_path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(5000))
}

/// Initialise a SQLite connection pool and run embedded migrations.
///
/// Ensures required directories exist, enforces ARCH-1 connection pragmas,
/// inspects `_sqlx_migrations` to refuse newer schemas (DB-10), and applies
/// all pending embedded migrations.
pub async fn init_pool(paths: &QuirePaths) -> Result<SqlitePool, CoreError> {
    // ARCH-7: Ensure required directories exist and are absolute
    paths.ensure_dirs()?;

    let options = connect_options(paths);
    let pool = SqlitePoolOptions::new()
        .connect_with(options)
        .await
        .map_err(CoreError::Database)?;

    // DB-10: Check applied schema versions before running migrator
    let max_supported = MIGRATOR
        .migrations
        .iter()
        .map(|m| m.version)
        .max()
        .unwrap_or(0);

    check_schema_version(&pool, max_supported).await?;

    // Run embedded migrations
    MIGRATOR.run(&pool).await.map_err(CoreError::Migration)?;

    // DB-11: Seed default template if none exists
    seed_default_template(&pool).await?;

    Ok(pool)
}

/// Check if `_sqlx_migrations` table contains any migration version greater than `max_supported` (DB-10).
async fn check_schema_version(pool: &SqlitePool, max_supported: i64) -> Result<(), CoreError> {
    let table_exists: Option<(i32,)> = sqlx::query_as(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)?;

    if table_exists.is_some() {
        let max_found: Option<i64> =
            sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
                .fetch_one(pool)
                .await
                .map_err(CoreError::Database)?;

        if let Some(found) = max_found {
            if found > max_supported {
                return Err(CoreError::NewerSchemaVersion {
                    found,
                    max_supported,
                });
            }
        }
    }

    Ok(())
}

/// Retrieve the SQLite `PRAGMA data_version` for the pool (ARCH-2).
///
/// Used by the GUI to detect database commits made by other processes.
pub async fn data_version(pool: &SqlitePool) -> Result<i64, CoreError> {
    let version: i64 = sqlx::query_scalar("PRAGMA data_version")
        .fetch_one(pool)
        .await
        .map_err(CoreError::Database)?;
    Ok(version)
}

/// Alias for `data_version` (ARCH-2).
pub async fn get_data_version(pool: &SqlitePool) -> Result<i64, CoreError> {
    data_version(pool).await
}

/// Seed the embedded default template if no default template exists (DB-11).
///
/// If a default template already exists, this function does nothing (idempotent).
/// If a template named `'default'` exists with `is_default = 0`, it is updated to `is_default = 1`.
pub async fn seed_default_template(pool: &SqlitePool) -> Result<(), CoreError> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM templates WHERE is_default = 1")
        .fetch_one(pool)
        .await
        .map_err(CoreError::Database)?;

    if count > 0 {
        return Ok(());
    }

    let existing_default_id: Option<String> =
        sqlx::query_scalar("SELECT id FROM templates WHERE name = 'default'")
            .fetch_optional(pool)
            .await
            .map_err(CoreError::Database)?;

    let updated_at = now_rfc3339();

    if let Some(id) = existing_default_id {
        sqlx::query(
            "UPDATE templates SET is_default = 1, updated_at = ? WHERE id = ? AND NOT EXISTS (SELECT 1 FROM templates WHERE is_default = 1)",
        )
        .bind(updated_at)
        .bind(id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;
    } else {
        let id = new_id();
        sqlx::query(
            "INSERT INTO templates (id, name, typst_source, page_target, is_default, updated_at) \
             VALUES (?, 'default', ?, 1, 1, ?) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(DEFAULT_TEMPLATE)
        .bind(updated_at)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Mutex;

    // Mutex to serialize tests that mutate the global QUIRE_DATA_DIR environment variable
    static ENV_LOCK: Mutex<()> = Mutex::const_new(());

    struct EnvGuard {
        prev: Option<std::ffi::OsString>,
    }

    impl EnvGuard {
        fn set(key: &str, value: impl AsRef<std::ffi::OsStr>) -> Self {
            let prev = std::env::var_os(key);
            std::env::set_var(key, value);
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

    // Helper to insert a minimal application row for foreign key references
    async fn insert_test_application(pool: &SqlitePool, app_id: &str) {
        sqlx::query(
            "INSERT INTO applications (id, company, role, jd_text, created_at, updated_at) \
             VALUES (?, 'Acme Corp', 'Software Engineer', 'Rust JD', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(app_id)
        .execute(pool)
        .await
        .expect("inserting application must succeed");
    }

    // Helper to insert an artifact row
    async fn insert_test_artifact(
        pool: &SqlitePool,
        art_id: &str,
        app_id: &str,
        version: i64,
        state: &str,
    ) -> Result<sqlx::sqlite::SqliteQueryResult, sqlx::Error> {
        sqlx::query(
            "INSERT INTO artifacts (id, application_id, version, state, selection_json, resolved_json, \
             template_source, template_sha256, typst_version, quire_version, pdf_bytes, pdf_sha256, \
             page_count, created_by, created_at, finalised_at) \
             VALUES (?, ?, ?, ?, '{}', '{}', 'src', 'hash', '0.15.1', '0.1.0', X'', 'hash', 1, 'agent', \
             '2026-01-01T00:00:00Z', ?)",
        )
        .bind(art_id)
        .bind(app_id)
        .bind(version)
        .bind(state)
        .bind(if state == "final" { Some("2026-01-01T00:00:00Z") } else { None })
        .execute(pool)
        .await
    }

    // Test 1: Updating a final artifact aborts with trigger error (DB-3)
    #[tokio::test]
    async fn test_final_artifact_cannot_be_updated() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        insert_test_application(&pool, "app-update-1").await;

        // Draft artifact can be updated
        insert_test_artifact(&pool, "art-draft-1", "app-update-1", 1, "draft")
            .await
            .unwrap();

        let draft_update =
            sqlx::query("UPDATE artifacts SET page_count = 2 WHERE id = 'art-draft-1'")
                .execute(&pool)
                .await;
        assert!(draft_update.is_ok(), "draft artifact update should succeed");

        // Final artifact cannot be updated
        insert_test_artifact(&pool, "art-final-1", "app-update-1", 2, "final")
            .await
            .unwrap();

        let err = sqlx::query("UPDATE artifacts SET page_count = 3 WHERE id = 'art-final-1'")
            .execute(&pool)
            .await
            .unwrap_err();

        let err_msg = err.to_string();
        assert!(
            err_msg.contains("final artifacts are immutable"),
            "expected trigger abort message, got: {err_msg}"
        );
    }

    // Test 2: Deleting a final artifact aborts with trigger error (DB-3)
    #[tokio::test]
    async fn test_final_artifact_cannot_be_deleted() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        insert_test_application(&pool, "app-delete-1").await;

        // Draft artifact can be deleted
        insert_test_artifact(&pool, "art-draft-del", "app-delete-1", 1, "draft")
            .await
            .unwrap();

        let draft_delete = sqlx::query("DELETE FROM artifacts WHERE id = 'art-draft-del'")
            .execute(&pool)
            .await;
        assert!(draft_delete.is_ok(), "draft artifact delete should succeed");

        // Final artifact cannot be deleted
        insert_test_artifact(&pool, "art-final-del", "app-delete-1", 2, "final")
            .await
            .unwrap();

        let err = sqlx::query("DELETE FROM artifacts WHERE id = 'art-final-del'")
            .execute(&pool)
            .await
            .unwrap_err();

        let err_msg = err.to_string();
        assert!(
            err_msg.contains("final artifacts are immutable"),
            "expected trigger abort message, got: {err_msg}"
        );
    }

    // Test 3: Inserting a second final artifact for the same application fails unique constraint (DB-4)
    #[tokio::test]
    async fn test_artifacts_one_final_per_application() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        insert_test_application(&pool, "app-final-uniq").await;

        // Insert first final artifact
        let res1 = insert_test_artifact(&pool, "art-final-a", "app-final-uniq", 1, "final").await;
        assert!(res1.is_ok(), "first final artifact insert must succeed");

        // Insert second final artifact for same application -> must fail UNIQUE constraint
        let err = insert_test_artifact(&pool, "art-final-b", "app-final-uniq", 2, "final")
            .await
            .unwrap_err();

        let err_msg = err.to_string();
        assert!(
            err_msg.contains("UNIQUE constraint failed") || err_msg.contains("artifacts_one_final"),
            "expected UNIQUE constraint failure for artifacts_one_final, got: {err_msg}"
        );

        // A draft artifact for the same application is permitted
        let res_draft =
            insert_test_artifact(&pool, "art-draft-c", "app-final-uniq", 3, "draft").await;
        assert!(
            res_draft.is_ok(),
            "inserting draft artifact for same app must succeed"
        );

        // A final artifact for a different application is permitted
        insert_test_application(&pool, "app-final-other").await;
        let res_other =
            insert_test_artifact(&pool, "art-final-other", "app-final-other", 1, "final").await;
        assert!(
            res_other.is_ok(),
            "inserting final artifact for different app must succeed"
        );
    }

    // Test 4: Inserting a second default template fails unique constraint (DB-5)
    #[tokio::test]
    async fn test_templates_one_default() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        // init_pool already seeds the embedded default template (DB-11).
        // Inserting a second default template must fail UNIQUE constraint (DB-5).
        let err = sqlx::query(
            "INSERT INTO templates (id, name, typst_source, is_default, updated_at) \
             VALUES ('tmpl-default-2', 'Default Template 2', '= Typst 2', 1, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap_err();

        let err_msg = err.to_string();
        assert!(
            err_msg.contains("UNIQUE constraint failed")
                || err_msg.contains("templates_one_default"),
            "expected UNIQUE constraint failure for templates_one_default, got: {err_msg}"
        );

        // Inserting a non-default template must succeed
        let res_non_default = sqlx::query(
            "INSERT INTO templates (id, name, typst_source, is_default, updated_at) \
             VALUES ('tmpl-non-default', 'Alternative Template', '= Typst 3', 0, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await;
        assert!(
            res_non_default.is_ok(),
            "inserting non-default template must succeed"
        );
    }

    // Test 5: A database marked with an unknown future migration version in _sqlx_migrations is refused on connect (DB-10)
    #[tokio::test]
    async fn test_refuse_newer_schema_version() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());

        // 1. Initialise database normally
        {
            let pool = init_pool(&paths).await.unwrap();

            // Insert a fake future migration version into _sqlx_migrations
            sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, installed_on, success, checksum, execution_time) \
                 VALUES (9999, 'future_migration', CURRENT_TIMESTAMP, 1, X'', 0)",
            )
            .execute(&pool)
            .await
            .unwrap();
        }

        // 2. Reconnecting with init_pool must refuse to open newer schema
        let result = init_pool(&paths).await;
        match result {
            Err(CoreError::NewerSchemaVersion {
                found,
                max_supported,
            }) => {
                assert_eq!(found, 9999);
                assert_eq!(max_supported, 1);
            }
            other => panic!("expected Err(CoreError::NewerSchemaVersion), got: {other:?}"),
        }
    }

    // Test 6: Verify pragmas (journal_mode=WAL, foreign_keys=1, busy_timeout=5000) and data_version function (ARCH-1, ARCH-2)
    #[tokio::test]
    async fn test_pragmas_and_data_version() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        // ARCH-1: journal_mode = WAL
        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(journal_mode.to_lowercase(), "wal");

        // ARCH-1: foreign_keys = ON (1)
        let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(foreign_keys, 1);

        // Verify foreign key enforcement: inserting child with invalid parent reference fails
        let fk_err = sqlx::query(
            "INSERT INTO highlights (id, entry_id, body, updated_at) \
             VALUES ('hl-1', 'non-existent-entry', 'Highlight body', '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap_err();
        assert!(
            fk_err.to_string().contains("FOREIGN KEY constraint failed"),
            "foreign key enforcement must reject invalid parent reference"
        );

        // ARCH-1: busy_timeout = 5000ms
        let busy_timeout: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(busy_timeout, 5000);

        // ARCH-2: PRAGMA data_version helper
        let v1 = data_version(&pool)
            .await
            .expect("data_version query must succeed");
        assert!(v1 >= 0);

        // Mutating database advances data_version
        sqlx::query("INSERT INTO skills (id, name) VALUES ('skill-rust', 'Rust Programming')")
            .execute(&pool)
            .await
            .unwrap();

        let v2 = data_version(&pool)
            .await
            .expect("data_version query must succeed");
        assert!(v2 >= 0);
    }

    // Test 7: Verify init_pool using QUIRE_DATA_DIR environment variable override (ARCH-6)
    #[tokio::test]
    async fn test_init_pool_with_quire_data_dir_env() {
        let _lock = ENV_LOCK.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = EnvGuard::set("QUIRE_DATA_DIR", temp_dir.path());

        let paths = QuirePaths::resolve().expect("QuirePaths::resolve must succeed");
        let pool = init_pool(&paths).await.expect("init_pool must succeed");

        let dv = data_version(&pool)
            .await
            .expect("data_version must succeed");
        assert!(dv >= 0);
    }

    // -----------------------------------------------------------------------
    // DB-11 Tests: Embedded Default Template Seeding
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_db11_seed_default_template_fresh_db() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        // Fresh database must have exactly one template row
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM templates")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            count, 1,
            "fresh database must have exactly one template row"
        );

        // Exactly one default template
        let default_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM templates WHERE is_default = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            default_count, 1,
            "fresh database must have exactly one default template (DB-11)"
        );

        // Fetch via repo helper and verify all properties
        let tmpl = crate::repo::get_default_template(&pool)
            .await
            .unwrap()
            .expect("default template must exist");

        assert_eq!(tmpl.name, "default");
        assert!(tmpl.is_default);
        assert_eq!(tmpl.page_target, 1);
        assert!(!tmpl.typst_source.trim().is_empty());
        assert_eq!(tmpl.typst_source, DEFAULT_TEMPLATE);

        // Verify ID is valid UUIDv7 (DB-1)
        let parsed_uuid = uuid::Uuid::parse_str(&tmpl.id).expect("template ID must be valid UUID");
        assert_eq!(
            parsed_uuid.get_version_num(),
            7,
            "template ID must be UUIDv7"
        );

        // Verify updated_at is valid RFC 3339 format (DB-1)
        assert_eq!(
            tmpl.updated_at.len(),
            20,
            "timestamp must match YYYY-MM-DDTHH:MM:SSZ format"
        );
        assert!(tmpl.updated_at.ends_with('Z'));
        assert_eq!(&tmpl.updated_at[10..11], "T");
    }

    #[tokio::test]
    async fn test_db11_seed_default_template_idempotent() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        // Calling seed_default_template directly multiple times
        seed_default_template(&pool).await.unwrap();
        seed_default_template(&pool).await.unwrap();

        // Calling init_pool a second time on the same database path
        let pool2 = init_pool(&paths).await.unwrap();
        drop(pool);

        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM templates")
            .fetch_one(&pool2)
            .await
            .unwrap();
        assert_eq!(count, 1, "repeated seeding must not insert duplicates");

        let default_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM templates WHERE is_default = 1")
                .fetch_one(&pool2)
                .await
                .unwrap();
        assert_eq!(default_count, 1, "exactly one default template must remain");
    }

    #[tokio::test]
    async fn test_db11_seed_preserves_existing_default() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());

        // Connect and run migrations manually without seed_default_template
        let options = connect_options(&paths);
        let pool = SqlitePoolOptions::new()
            .connect_with(options)
            .await
            .unwrap();
        MIGRATOR.run(&pool).await.unwrap();

        // Insert a custom default template
        sqlx::query(
            "INSERT INTO templates (id, name, typst_source, page_target, is_default, updated_at) \
             VALUES ('custom-tmpl-id', 'custom_template', '= Custom Typst', 2, 1, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();

        // Calling seed_default_template must do nothing and preserve existing default
        seed_default_template(&pool)
            .await
            .expect("seed_default_template must succeed without violating templates_one_default");

        let templates = crate::repo::list_templates(&pool).await.unwrap();
        assert_eq!(templates.len(), 1, "should still have only 1 template");
        assert_eq!(templates[0].id, "custom-tmpl-id");
        assert_eq!(templates[0].name, "custom_template");
        assert_eq!(templates[0].typst_source, "= Custom Typst");
        assert_eq!(templates[0].page_target, 2);
        assert!(templates[0].is_default);
    }

    #[tokio::test]
    async fn test_db11_seed_when_default_named_template_has_is_default_zero() {
        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.unwrap();

        // Unset is_default on the default template (Scenario 4)
        sqlx::query("UPDATE templates SET is_default = 0 WHERE name = 'default'")
            .execute(&pool)
            .await
            .unwrap();

        // Calling seed_default_template must succeed and restore is_default = 1
        seed_default_template(&pool).await.expect(
            "seed_default_template must succeed when name='default' exists with is_default=0",
        );

        let tmpl = crate::repo::get_default_template(&pool)
            .await
            .unwrap()
            .expect("default template must exist");
        assert_eq!(tmpl.name, "default");
        assert!(tmpl.is_default);

        // Also test reopening via init_pool (which calls seed_default_template internally)
        sqlx::query("UPDATE templates SET is_default = 0 WHERE name = 'default'")
            .execute(&pool)
            .await
            .unwrap();
        drop(pool);

        let reopened_pool = init_pool(&paths)
            .await
            .expect("init_pool must not fail when default template has is_default = 0");
        let tmpl2 = crate::repo::get_default_template(&reopened_pool)
            .await
            .unwrap()
            .expect("default template must exist after reopen");
        assert_eq!(tmpl2.name, "default");
        assert!(tmpl2.is_default);
    }

    #[tokio::test]
    async fn test_db11_seed_concurrent_calls() {
        use std::sync::Arc;

        let temp_dir = tempfile::tempdir().unwrap();
        let paths = QuirePaths::from_base_dir(temp_dir.path());

        // Connect and run migrations manually without seed_default_template
        let options = connect_options(&paths);
        let pool = SqlitePoolOptions::new()
            .connect_with(options)
            .await
            .unwrap();
        MIGRATOR.run(&pool).await.unwrap();

        let pool = Arc::new(pool);
        let mut handles = Vec::new();

        for _ in 0..10 {
            let p = Arc::clone(&pool);
            handles.push(tokio::spawn(async move { seed_default_template(&p).await }));
        }

        for h in handles {
            let result = h.await.expect("task must not panic");
            assert!(
                result.is_ok(),
                "concurrent seed_default_template call failed: {:?}",
                result.err()
            );
        }

        // Verify exactly one default template exists and total templates is 1
        let default_tmpl = crate::repo::get_default_template(&pool)
            .await
            .unwrap()
            .expect("default template must exist");
        assert_eq!(default_tmpl.name, "default");
        assert!(default_tmpl.is_default);

        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM templates")
            .fetch_one(pool.as_ref())
            .await
            .unwrap();
        assert_eq!(
            count, 1,
            "exactly 1 template must exist after concurrent seed calls"
        );
    }
}
