//! Transactional draft generation pipeline (SPEC 9.1, MCP-9, MCP-10, VAL-6).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::db::DEFAULT_TEMPLATE;
use crate::error::CoreError;
use crate::models::{new_id, now_rfc3339, Artifact, ArtifactState};
use crate::render::{render, RenderError, Warning};
use crate::repo::{get_application, get_default_template, get_template};
use crate::resolve::resolve;
use crate::selection::{Selection, ValidationError};
use crate::snapshot::VaultSnapshot;
use crate::validate::validate;

pub const TYPST_VERSION: &str = "0.15.1";
pub const QUIRE_VERSION: &str = env!("CARGO_PKG_VERSION");

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let hash_bytes = hasher.finalize();
    hash_bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Input parameters for submitting a CV draft.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitDraftInput {
    pub application_id: String,
    pub selection: Selection,
    pub template_id: Option<String>,
    pub created_by: String,
    pub run_id: Option<String>,
}

/// Output result of submitting a draft.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitDraftResult {
    pub artifact: Artifact,
    pub warnings: Vec<Warning>,
    pub reused_existing: bool,
}

/// Errors that can occur during draft pipeline execution.
#[derive(Debug, thiserror::Error)]
pub enum PipelineError {
    #[error("application not found: '{0}'")]
    ApplicationNotFound(String),

    #[error("validation error: {0:?}")]
    Validation(Vec<ValidationError>),

    #[error("render error: {0}")]
    Render(#[from] RenderError),

    #[error("template not found: '{0}'")]
    TemplateNotFound(String),

    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("core error: {0}")]
    Core(#[from] CoreError),
}

/// Execute the shared draft pipeline (SPEC 9.1, MCP-9, MCP-10, VAL-6).
///
/// If an identical selection already exists as the latest draft for this application,
/// it is returned without incrementing the version or inserting a new row (MCP-10).
/// Otherwise, validation (VAL-1 to VAL-5, VAL-7), resolve, render, VAL-6, and database
/// insertion are executed atomically in a single transaction. On render error,
/// diagnostics are returned and nothing is inserted into the database.
pub async fn submit_draft(
    pool: &SqlitePool,
    input: SubmitDraftInput,
) -> Result<SubmitDraftResult, PipelineError> {
    // 1. Verify application exists
    let app = get_application(pool, &input.application_id)
        .await
        .map_err(PipelineError::Core)?
        .ok_or_else(|| PipelineError::ApplicationNotFound(input.application_id.clone()))?;

    // 2. MCP-10: Check if latest draft has identical selection
    let latest_draft = sqlx::query_as::<_, Artifact>(
        "SELECT id, application_id, version, state, selection_json, resolved_json, \
         template_id, template_source, template_sha256, typst_version, quire_version, \
         pdf_bytes, pdf_sha256, page_count, warnings_json, email_subject, email_body, \
         created_by, run_id, created_at, finalised_at \
         FROM artifacts WHERE application_id = ? AND state = 'draft' ORDER BY version DESC LIMIT 1",
    )
    .bind(&app.id)
    .fetch_optional(pool)
    .await
    .map_err(PipelineError::Database)?;

    if let Some(draft) = latest_draft {
        if let Ok(existing_sel) = serde_json::from_str::<Selection>(&draft.selection_json) {
            if existing_sel == input.selection {
                let warnings: Vec<Warning> =
                    serde_json::from_str(&draft.warnings_json).unwrap_or_default();
                return Ok(SubmitDraftResult {
                    artifact: draft,
                    warnings,
                    reused_existing: true,
                });
            }
        }
    }

    // 3. Load vault snapshot
    let snapshot = VaultSnapshot::load(pool)
        .await
        .map_err(PipelineError::Core)?;

    // 4. Validate selection against snapshot (VAL-1 to VAL-5, VAL-7)
    let mut warnings = validate(&input.selection, &snapshot).map_err(PipelineError::Validation)?;

    // 5. Resolve selection against snapshot (RESOLVE-1 to RESOLVE-6)
    let resolved = resolve(&input.selection, &snapshot);

    // 6. Determine template
    let (template_id, template_source, page_target) = if let Some(ref tid) = input.template_id {
        let tmpl = get_template(pool, tid)
            .await
            .map_err(PipelineError::Core)?
            .ok_or_else(|| PipelineError::TemplateNotFound(tid.clone()))?;
        (Some(tmpl.id), tmpl.typst_source, tmpl.page_target)
    } else if let Some(default_tmpl) = get_default_template(pool)
        .await
        .map_err(PipelineError::Core)?
    {
        (
            Some(default_tmpl.id),
            default_tmpl.typst_source,
            default_tmpl.page_target,
        )
    } else {
        (None, DEFAULT_TEMPLATE.to_string(), 1)
    };

    // 7. Render PDF with embedded Typst
    let render_output = render(&template_source, &resolved)?;
    warnings.extend(render_output.warnings);

    // 8. VAL-6: Check if page count exceeds template target
    if render_output.page_count > page_target as u32 {
        warnings.push(Warning {
            code: "OVER_PAGE_TARGET".to_string(),
            message: format!(
                "Rendered CV has {} pages, exceeding template page target of {}",
                render_output.page_count, page_target
            ),
        });
    }

    // 9. Atomically determine next version and insert draft artifact
    let mut tx = pool.begin().await.map_err(PipelineError::Database)?;

    let next_version: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) + 1 FROM artifacts WHERE application_id = ?",
    )
    .bind(&app.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(PipelineError::Database)?;

    let artifact_id = new_id();
    let created_at = now_rfc3339();
    let template_sha256 = sha256_hex(template_source.as_bytes());
    let pdf_sha256 = sha256_hex(&render_output.pdf);
    let resolved_json = serde_json::to_string(&resolved)
        .map_err(|e| PipelineError::Core(CoreError::Validation(e.to_string())))?;
    let selection_json = serde_json::to_string(&input.selection)
        .map_err(|e| PipelineError::Core(CoreError::Validation(e.to_string())))?;
    let warnings_json = serde_json::to_string(&warnings)
        .map_err(|e| PipelineError::Core(CoreError::Validation(e.to_string())))?;

    sqlx::query(
        "INSERT INTO artifacts (
            id, application_id, version, state,
            selection_json, resolved_json,
            template_id, template_source, template_sha256,
            typst_version, quire_version,
            pdf_bytes, pdf_sha256, page_count,
            warnings_json, email_subject, email_body,
            created_by, run_id, created_at, finalised_at
        ) VALUES (
            ?, ?, ?, 'draft',
            ?, ?,
            ?, ?, ?,
            ?, ?,
            ?, ?, ?,
            ?, ?, ?,
            ?, ?, ?, NULL
        )",
    )
    .bind(&artifact_id)
    .bind(&app.id)
    .bind(next_version)
    .bind(&selection_json)
    .bind(&resolved_json)
    .bind(&template_id)
    .bind(&template_source)
    .bind(&template_sha256)
    .bind(TYPST_VERSION)
    .bind(QUIRE_VERSION)
    .bind(&render_output.pdf)
    .bind(&pdf_sha256)
    .bind(render_output.page_count as i64)
    .bind(&warnings_json)
    .bind(&input.selection.email.subject)
    .bind(&input.selection.email.body)
    .bind(&input.created_by)
    .bind(&input.run_id)
    .bind(&created_at)
    .execute(&mut *tx)
    .await
    .map_err(PipelineError::Database)?;

    tx.commit().await.map_err(PipelineError::Database)?;

    let artifact = Artifact {
        id: artifact_id,
        application_id: app.id,
        version: next_version,
        state: ArtifactState::Draft,
        selection_json,
        resolved_json,
        template_id,
        template_source,
        template_sha256,
        typst_version: TYPST_VERSION.to_string(),
        quire_version: QUIRE_VERSION.to_string(),
        pdf_bytes: render_output.pdf,
        pdf_sha256,
        page_count: render_output.page_count as i64,
        warnings_json,
        email_subject: Some(input.selection.email.subject),
        email_body: Some(input.selection.email.body),
        created_by: input.created_by,
        run_id: input.run_id,
        created_at,
        finalised_at: None,
    };

    Ok(SubmitDraftResult {
        artifact,
        warnings,
        reused_existing: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use crate::models::Application;
    use crate::paths::QuirePaths;
    use crate::repo::create_application;
    use crate::selection::parse_selection_from_str;
    use crate::vault_toml::import_vault_from_toml;
    use tempfile::tempdir;

    async fn setup_test_db() -> (sqlx::SqlitePool, Application) {
        let dir = tempdir().expect("tempdir");
        std::env::set_var("QUIRE_DATA_DIR", dir.path());
        let paths = QuirePaths::resolve().expect("paths");
        let pool = init_pool(&paths).await.expect("pool");

        let vault_toml = include_str!("../../../tests/fixtures/vault/full.toml");
        import_vault_from_toml(&pool, vault_toml)
            .await
            .expect("import");

        // Align skill IDs with selection fixture
        sqlx::query(
            "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000001' WHERE name = 'Rust'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000002' WHERE name = 'SQLite'",
        )
        .execute(&pool)
        .await
        .unwrap();

        let app = create_application(
            &pool,
            "Acme Corp",
            "Distributed Systems Engineer",
            "Job description text for testing",
            Some("https://example.com/job/1"),
        )
        .await
        .expect("application");

        (pool, app)
    }

    #[tokio::test]
    async fn test_pipeline_valid_selection_creates_version_1_draft() {
        let (pool, app) = setup_test_db().await;
        let sel_str = include_str!("../../../tests/fixtures/selection/full.json");
        let selection = parse_selection_from_str(sel_str).unwrap();

        let res = submit_draft(
            &pool,
            SubmitDraftInput {
                application_id: app.id.clone(),
                selection,
                template_id: None,
                created_by: "test".to_string(),
                run_id: None,
            },
        )
        .await
        .expect("submit_draft must succeed");

        assert_eq!(res.artifact.version, 1);
        assert_eq!(res.artifact.state, ArtifactState::Draft);
        assert_eq!(res.artifact.application_id, app.id);
        assert_eq!(res.artifact.page_count, 1);
        assert!(!res.reused_existing);
        assert!(!res.artifact.pdf_bytes.is_empty());
    }

    #[tokio::test]
    async fn test_pipeline_mcp_10_identical_resubmission_returns_existing_draft() {
        let (pool, app) = setup_test_db().await;
        let sel_str = include_str!("../../../tests/fixtures/selection/full.json");
        let selection = parse_selection_from_str(sel_str).unwrap();

        // First submission -> version 1
        let first_res = submit_draft(
            &pool,
            SubmitDraftInput {
                application_id: app.id.clone(),
                selection: selection.clone(),
                template_id: None,
                created_by: "test".to_string(),
                run_id: None,
            },
        )
        .await
        .expect("first submit_draft must succeed");
        assert_eq!(first_res.artifact.version, 1);
        assert!(!first_res.reused_existing);

        // Identical resubmission -> returns same artifact, no version increment
        let second_res = submit_draft(
            &pool,
            SubmitDraftInput {
                application_id: app.id.clone(),
                selection,
                template_id: None,
                created_by: "test".to_string(),
                run_id: None,
            },
        )
        .await
        .expect("second submit_draft must succeed");
        assert_eq!(second_res.artifact.id, first_res.artifact.id);
        assert_eq!(second_res.artifact.version, 1);
        assert!(second_res.reused_existing);

        // Verify artifacts count in DB is still 1
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM artifacts WHERE application_id = ?")
                .bind(&app.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn test_pipeline_render_error_inserts_nothing() {
        let (pool, app) = setup_test_db().await;
        let sel_str = include_str!("../../../tests/fixtures/selection/full.json");
        let selection = parse_selection_from_str(sel_str).unwrap();

        // Create an invalid template that will fail Typst compilation
        let invalid_tmpl_id = "tmpl-broken";
        sqlx::query(
            "INSERT INTO templates (id, name, typst_source, page_target, is_default, updated_at) \
             VALUES (?, 'Broken Template', '#panic(\"broken template intentional error\")', 1, 0, '2026-01-01T00:00:00Z')",
        )
        .bind(invalid_tmpl_id)
        .execute(&pool)
        .await
        .expect("insert invalid template");

        let res = submit_draft(
            &pool,
            SubmitDraftInput {
                application_id: app.id.clone(),
                selection,
                template_id: Some(invalid_tmpl_id.to_string()),
                created_by: "test".to_string(),
                run_id: None,
            },
        )
        .await;

        assert!(res.is_err());
        match res.unwrap_err() {
            PipelineError::Render(err) => {
                assert!(
                    err.diagnostics
                        .iter()
                        .any(|d| d.message.contains("broken template intentional error"))
                        || err.message.contains("broken template intentional error")
                );
            }
            other => panic!("Expected PipelineError::Render, got {:?}", other),
        }

        // Verify nothing was inserted in artifacts table
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM artifacts WHERE application_id = ?")
                .bind(&app.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 0, "No artifact row must be inserted on render error");
    }

    #[tokio::test]
    async fn test_pipeline_val_6_over_page_target_warning() {
        let (pool, app) = setup_test_db().await;
        let sel_str = include_str!("../../../tests/fixtures/selection/full.json");
        let selection = parse_selection_from_str(sel_str).unwrap();

        // Create a template with page_target = 1, but appends a #pagebreak() to render 2 pages
        let multi_page_source = format!("{}\n#pagebreak()\n= Additional Page", DEFAULT_TEMPLATE);
        let tmpl_id = "tmpl-target-overflow";
        sqlx::query(
            "INSERT INTO templates (id, name, typst_source, page_target, is_default, updated_at) \
             VALUES (?, 'Multi Page Template', ?, 1, 0, '2026-01-01T00:00:00Z')",
        )
        .bind(tmpl_id)
        .bind(&multi_page_source)
        .execute(&pool)
        .await
        .expect("insert multi-page template");

        let res = submit_draft(
            &pool,
            SubmitDraftInput {
                application_id: app.id.clone(),
                selection,
                template_id: Some(tmpl_id.to_string()),
                created_by: "test".to_string(),
                run_id: None,
            },
        )
        .await
        .expect("submit_draft succeeds with warning");

        assert_eq!(res.artifact.page_count, 2);
        assert!(
            res.warnings.iter().any(|w| w.code == "OVER_PAGE_TARGET"),
            "Expected OVER_PAGE_TARGET warning, got: {:?}",
            res.warnings
        );
    }
}
