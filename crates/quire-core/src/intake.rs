//! Intake module for capturing job applications (SPEC 13, INTAKE-1, INTAKE-5, INTAKE-6).

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::error::CoreError;
use crate::models::{new_id, now_rfc3339, Application};

pub const MAX_JD_CHARS: usize = 50_000;

/// Output summary for listing applications (SPEC 11, CLI-2).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApplicationSummary {
    pub id: String,
    pub company: String,
    pub role: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    pub latest_artifact_state: String, // "draft", "final", or "none"
    #[serde(default)]
    pub artifact_state: String, // alias for latest_artifact_state
    pub created_at: String,
    pub updated_at: String,
}

/// Result of adding an application via intake.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntakeResult {
    pub application: Application,
    pub warnings: Vec<String>,
}

/// Process job description text and check for duplicates (INTAKE-5, INTAKE-6).
pub async fn intake_application(
    pool: &SqlitePool,
    company: &str,
    role: &str,
    jd_text: &str,
    source_url: Option<&str>,
) -> Result<IntakeResult, CoreError> {
    let company_trimmed = company.trim();
    if company_trimmed.is_empty() {
        return Err(CoreError::Validation("company cannot be empty".into()));
    }
    let role_trimmed = role.trim();
    if role_trimmed.is_empty() {
        return Err(CoreError::Validation("role cannot be empty".into()));
    }

    let mut warnings = Vec::new();

    // INTAKE-5: Truncate job description text over 50,000 characters
    let effective_jd = if jd_text.chars().count() > MAX_JD_CHARS {
        warnings.push(format!(
            "Job description text exceeds {MAX_JD_CHARS} characters and was truncated to {MAX_JD_CHARS} characters."
        ));
        jd_text.chars().take(MAX_JD_CHARS).collect::<String>()
    } else {
        jd_text.to_string()
    };

    // INTAKE-6: Duplicate source_url warning
    if let Some(url) = source_url {
        let trimmed_url = url.trim();
        if !trimmed_url.is_empty() {
            let existing: Option<(String,)> =
                sqlx::query_as("SELECT id FROM applications WHERE source_url = ? LIMIT 1")
                    .bind(trimmed_url)
                    .fetch_optional(pool)
                    .await
                    .map_err(CoreError::Database)?;

            if let Some((existing_id,)) = existing {
                warnings.push(format!(
                    "An application with source_url '{trimmed_url}' already exists (id: {existing_id})."
                ));
            }
        }
    }

    let id = new_id();
    let now = now_rfc3339();
    let clean_url = source_url.map(str::trim).filter(|s| !s.is_empty());

    sqlx::query(
        "INSERT INTO applications (id, company, role, source_url, jd_text, jd_fetched_at, status, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, NULL, 'new', ?, ?)",
    )
    .bind(&id)
    .bind(company_trimmed)
    .bind(role_trimmed)
    .bind(clean_url)
    .bind(&effective_jd)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(CoreError::Database)?;

    let app = crate::repo::get_application(pool, &id)
        .await?
        .ok_or_else(|| CoreError::NotFound(format!("application '{id}'")))?;

    Ok(IntakeResult {
        application: app,
        warnings,
    })
}

/// List all applications with their latest artifact state (SPEC 11, CLI-2).
pub async fn list_applications(pool: &SqlitePool) -> Result<Vec<ApplicationSummary>, CoreError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: String,
        company: String,
        role: String,
        status: String,
        source_url: Option<String>,
        latest_artifact_state: Option<String>,
        created_at: String,
        updated_at: String,
    }

    let rows: Vec<Row> = sqlx::query_as(
        "SELECT \
             a.id, a.company, a.role, a.status, a.source_url, a.created_at, a.updated_at, \
             (SELECT art.state FROM artifacts art WHERE art.application_id = a.id ORDER BY art.version DESC LIMIT 1) AS latest_artifact_state \
         FROM applications a \
         ORDER BY a.created_at DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)?;

    let summaries = rows
        .into_iter()
        .map(|r| {
            let state = r
                .latest_artifact_state
                .unwrap_or_else(|| "none".to_string());
            ApplicationSummary {
                id: r.id,
                company: r.company,
                role: r.role,
                status: r.status,
                source_url: r.source_url,
                latest_artifact_state: state.clone(),
                artifact_state: state,
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect();

    Ok(summaries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use crate::paths::QuirePaths;
    use tempfile::TempDir;

    async fn setup_test_pool() -> (SqlitePool, TempDir) {
        let temp = TempDir::new().unwrap();
        let paths = QuirePaths::from_base_dir(temp.path().to_path_buf());
        paths.ensure_dirs().unwrap();
        let pool = init_pool(&paths).await.unwrap();
        (pool, temp)
    }

    #[tokio::test]
    async fn test_intake_5_truncation_warning_at_50000_chars() {
        let (pool, _temp) = setup_test_pool().await;

        let long_jd = "A".repeat(50_005);
        let res = intake_application(&pool, "Acme", "Engineer", &long_jd, None)
            .await
            .expect("intake must succeed");

        assert_eq!(res.application.company, "Acme");
        assert_eq!(res.application.jd_text.chars().count(), 50_000);
        assert_eq!(res.warnings.len(), 1);
        assert!(res.warnings[0].contains("exceeds 50000 characters"));
    }

    #[tokio::test]
    async fn test_intake_6_duplicate_source_url_warning() {
        let (pool, _temp) = setup_test_pool().await;

        let url = "https://example.com/jobs/123";
        let res1 = intake_application(&pool, "Company A", "Dev 1", "JD text", Some(url))
            .await
            .expect("first intake must succeed");
        assert!(res1.warnings.is_empty());

        let res2 = intake_application(&pool, "Company B", "Dev 2", "JD text 2", Some(url))
            .await
            .expect("second intake must succeed even with duplicate url");
        assert_eq!(res2.warnings.len(), 1);
        assert!(res2.warnings[0].contains("already exists"));
        assert!(res2.warnings[0].contains(&res1.application.id));

        // Both applications exist in database
        let list = list_applications(&pool).await.unwrap();
        assert_eq!(list.len(), 2);
    }

    #[tokio::test]
    async fn test_list_applications_artifact_states() {
        let (pool, _temp) = setup_test_pool().await;

        let res1 = intake_application(&pool, "Company 1", "Role 1", "JD", None)
            .await
            .unwrap();
        let list1 = list_applications(&pool).await.unwrap();
        assert_eq!(list1.len(), 1);
        assert_eq!(list1[0].latest_artifact_state, "none");
        assert_eq!(list1[0].artifact_state, "none");

        // Insert dummy draft artifact
        let artifact_id = crate::models::new_id();
        let now = crate::models::now_rfc3339();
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
                ?, ?, 1, 'draft',
                '{}', '{}',
                NULL, '', '',
                '0.15.1', '0.1.0',
                X'00', 'sha', 1,
                '[]', NULL, NULL,
                'user', NULL, ?, NULL
            )",
        )
        .bind(&artifact_id)
        .bind(&res1.application.id)
        .bind(&now)
        .execute(&pool)
        .await
        .unwrap();

        let list2 = list_applications(&pool).await.unwrap();
        assert_eq!(list2[0].latest_artifact_state, "draft");

        // Finalise artifact
        sqlx::query("UPDATE artifacts SET state = 'final', finalised_at = ? WHERE id = ?")
            .bind(&now)
            .bind(&artifact_id)
            .execute(&pool)
            .await
            .unwrap();

        let list3 = list_applications(&pool).await.unwrap();
        assert_eq!(list3[0].latest_artifact_state, "final");
    }
}
