//! Quire MCP library: stdio Model Context Protocol server over `quire-core`.

use std::collections::{HashMap, HashSet};

use quire_core::sqlx::SqlitePool;
use quire_core::{get_application, VaultSnapshot};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::handler::server::ServerHandler;
use rmcp::model::CallToolResult;
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::serve_server;
use rmcp::transport::io::stdio;
use rmcp::{tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const SERVER_INSTRUCTIONS: &str =
    "The vault is the only source of facts; bullets cannot be rewritten; summaries and emails must not introduce numbers absent from the vault.";

#[derive(Clone)]
pub struct QuireMcpServer {
    pool: SqlitePool,
}

impl QuireMcpServer {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetVaultParams {
    /// Optional tag slugs to filter and score entries by
    #[serde(default)]
    pub tags: Option<Vec<String>>,

    /// Optional entry kinds to filter by (e.g. "experience", "project", "education", "certification")
    #[serde(default)]
    pub kinds: Option<Vec<String>>,

    /// Optional maximum number of entries to return
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetApplicationParams {
    /// The unique ID of the application
    pub application_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SubmitDraftParams {
    /// The unique ID of the application
    pub application_id: String,

    /// The selection JSON matching SPEC 7.1
    pub selection: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagSummary {
    pub slug: String,
    pub label: String,
    pub entry_count: i64,
}

#[tool_router]
impl QuireMcpServer {
    /// Get user profile, links, and all non-archived skills with ids and categories (MCP-5a).
    #[tool(
        name = "get_profile",
        description = "Get user profile, links, and all non-archived skills with ids and categories"
    )]
    pub async fn get_profile(&self) -> CallToolResult {
        let snapshot = match VaultSnapshot::load(&self.pool).await {
            Ok(s) => s,
            Err(err) => {
                return tool_error("DATABASE_ERROR", err.to_string(), json!({}));
            }
        };

        let profile = snapshot.profile.map(|p| {
            json!({
                "full_name": p.full_name,
                "email": p.email,
                "phone": p.phone,
                "location": p.location,
                "headline": p.headline,
            })
        });

        let links: Vec<_> = snapshot
            .links
            .iter()
            .map(|l| {
                json!({
                    "label": l.label,
                    "url": l.url,
                })
            })
            .collect();

        let skills: Vec<_> = snapshot
            .skills
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "category": s.category,
                })
            })
            .collect();

        CallToolResult::structured(json!({
            "profile": profile,
            "links": links,
            "skills": skills,
        }))
    }

    /// List all tags with entry counts, sorted by entry count descending (MCP-5b).
    #[tool(
        name = "list_tags",
        description = "List all tags with entry counts, sorted by entry count descending"
    )]
    pub async fn list_tags(&self) -> CallToolResult {
        let snapshot = match VaultSnapshot::load(&self.pool).await {
            Ok(s) => s,
            Err(err) => {
                return tool_error("DATABASE_ERROR", err.to_string(), json!({}));
            }
        };

        let mut summaries: Vec<TagSummary> = snapshot
            .tags
            .iter()
            .map(|tag| {
                let count = snapshot
                    .entries
                    .iter()
                    .filter(|e| {
                        e.tags.iter().any(|t| t.tag_id == tag.id)
                            || e.highlights
                                .iter()
                                .any(|h| h.tags.iter().any(|t| t.tag_id == tag.id))
                    })
                    .count();
                TagSummary {
                    slug: tag.slug.clone(),
                    label: tag.label.clone(),
                    entry_count: count as i64,
                }
            })
            .collect();

        summaries.sort_by(|a, b| {
            b.entry_count
                .cmp(&a.entry_count)
                .then_with(|| a.slug.cmp(&b.slug))
        });

        CallToolResult::structured(serde_json::to_value(&summaries).unwrap_or(json!([])))
    }

    /// Get career vault entries with their highlights, optionally filtered by tags or kinds, scored and sorted (MCP-5c, MCP-7, MCP-8).
    #[tool(
        name = "get_vault",
        description = "Get career vault entries with their highlights, optionally filtered by tags or kinds, scored and sorted"
    )]
    pub async fn get_vault(&self, params: Parameters<GetVaultParams>) -> CallToolResult {
        let params = params.0;
        let snapshot = match VaultSnapshot::load(&self.pool).await {
            Ok(s) => s,
            Err(err) => {
                return tool_error("DATABASE_ERROR", err.to_string(), json!({}));
            }
        };

        let tag_by_slug: HashMap<&str, &quire_core::Tag> =
            snapshot.tags.iter().map(|t| (t.slug.as_str(), t)).collect();
        let tag_by_id: HashMap<&str, &quire_core::Tag> =
            snapshot.tags.iter().map(|t| (t.id.as_str(), t)).collect();

        let mut unknown_tags = Vec::new();
        let mut requested_tag_ids = HashSet::new();

        if let Some(ref tags) = params.tags {
            for slug in tags {
                if let Some(t) = tag_by_slug.get(slug.as_str()) {
                    requested_tag_ids.insert(t.id.as_str());
                } else {
                    unknown_tags.push(slug.clone());
                }
            }
        }

        // Filter by kinds if specified
        let candidate_entries: Vec<&quire_core::EntryWithHighlights> = snapshot
            .entries
            .iter()
            .filter(|e| {
                if let Some(ref kinds) = params.kinds {
                    if !kinds.is_empty() {
                        return kinds
                            .iter()
                            .any(|k| k.eq_ignore_ascii_case(&e.entry.kind.to_string()));
                    }
                }
                true
            })
            .collect();

        // Calculate score for each entry per MCP-7
        let has_requested_tags = params.tags.as_ref().is_some_and(|t| !t.is_empty());
        let mut scored_entries: Vec<(i64, &quire_core::EntryWithHighlights)> = candidate_entries
            .into_iter()
            .map(|e| {
                let score = if has_requested_tags {
                    entry_score(e, &requested_tag_ids)
                } else {
                    0
                };
                (score, e)
            })
            .collect();

        // MCP-7: sort by score desc, then by date as in RESOLVE-2
        scored_entries.sort_by(|(score_a, ea), (score_b, eb)| {
            let is_curr_a = ea.entry.end_month.is_none() && ea.entry.start_month.is_some();
            let is_curr_b = eb.entry.end_month.is_none() && eb.entry.start_month.is_some();

            score_b
                .cmp(score_a)
                .then_with(|| (!is_curr_a).cmp(&(!is_curr_b)))
                .then_with(|| {
                    eb.entry
                        .end_month
                        .as_deref()
                        .cmp(&ea.entry.end_month.as_deref())
                })
                .then_with(|| {
                    eb.entry
                        .start_month
                        .as_deref()
                        .cmp(&ea.entry.start_month.as_deref())
                })
                .then_with(|| ea.entry.sort_order.cmp(&eb.entry.sort_order))
                .then_with(|| ea.entry.id.cmp(&eb.entry.id))
        });

        // Limit if specified
        if let Some(lim) = params.limit {
            scored_entries.truncate(lim);
        }

        let entries: Vec<_> = scored_entries
            .into_iter()
            .map(|(score, e)| {
                let tags: Vec<_> = e
                    .tags
                    .iter()
                    .filter_map(|et| {
                        tag_by_id.get(et.tag_id.as_str()).map(|t| {
                            json!({
                                "slug": t.slug,
                                "weight": et.weight,
                                "rationale": et.rationale,
                            })
                        })
                    })
                    .collect();

                let highlights: Vec<_> = e
                    .highlights
                    .iter()
                    .map(|h| {
                        let h_tags: Vec<_> = h
                            .tags
                            .iter()
                            .filter_map(|ht| {
                                tag_by_id.get(ht.tag_id.as_str()).map(|t| {
                                    json!({
                                        "slug": t.slug,
                                        "weight": ht.weight,
                                    })
                                })
                            })
                            .collect();

                        json!({
                            "id": h.highlight.id,
                            "body": h.highlight.body,
                            "tags": h_tags,
                        })
                    })
                    .collect();

                json!({
                    "id": e.entry.id,
                    "kind": e.entry.kind.to_string(),
                    "title": e.entry.title,
                    "organisation": e.entry.organisation,
                    "location": e.entry.location,
                    "url": e.entry.url,
                    "start": e.entry.start_month,
                    "end": e.entry.end_month,
                    "description": e.entry.description,
                    "score": score,
                    "tags": tags,
                    "highlights": highlights,
                })
            })
            .collect();

        CallToolResult::structured(json!({
            "entries": entries,
            "unknown_tags": unknown_tags,
        }))
    }

    /// Get job application details by application ID (MCP-5d).
    #[tool(
        name = "get_application",
        description = "Get job application details by application ID"
    )]
    pub async fn get_application(
        &self,
        params: Parameters<GetApplicationParams>,
    ) -> CallToolResult {
        let app_id = params.0.application_id.trim();
        if app_id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "application_id cannot be empty",
                json!({}),
            );
        }

        match get_application(&self.pool, app_id).await {
            Ok(Some(app)) => CallToolResult::structured(json!({
                "id": app.id,
                "company": app.company,
                "role": app.role,
                "source_url": app.source_url,
                "jd_text": app.jd_text,
                "status": app.status,
            })),
            Ok(None) => tool_error(
                "NOT_FOUND",
                format!("Application '{}' not found", app_id),
                json!({ "application_id": app_id }),
            ),
            Err(err) => tool_error("DATABASE_ERROR", err.to_string(), json!({})),
        }
    }

    /// Submit a CV draft and outreach email for a job application (MCP-6, MCP-9, MCP-10, MCP-11).
    #[tool(
        name = "submit_draft",
        description = "Submit a CV draft and outreach email for a job application"
    )]
    pub async fn submit_draft(&self, params: Parameters<SubmitDraftParams>) -> CallToolResult {
        let app_id = params.0.application_id.trim();
        if app_id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "application_id cannot be empty",
                json!({}),
            );
        }

        let selection = match quire_core::parse_selection_from_value(&params.0.selection) {
            Ok(s) => s,
            Err(errs) => {
                let first = &errs[0];
                return tool_error(
                    &first.code,
                    &first.message,
                    json!({ "path": first.path, "errors": errs }),
                );
            }
        };

        let input = quire_core::SubmitDraftInput {
            application_id: app_id.to_string(),
            selection,
            template_id: None,
            created_by: "mcp".to_string(),
            run_id: None,
        };

        match quire_core::submit_draft(&self.pool, input).await {
            Ok(res) => CallToolResult::structured(json!({
                "artifact_id": res.artifact.id,
                "version": res.artifact.version,
                "page_count": res.artifact.page_count,
                "warnings": res.warnings,
            })),
            Err(quire_core::PipelineError::Validation(errs)) => {
                let first = &errs[0];
                tool_error(
                    &first.code,
                    &first.message,
                    json!({ "path": first.path, "errors": errs }),
                )
            }
            Err(quire_core::PipelineError::Render(render_err)) => tool_error(
                "RENDER_ERROR",
                render_err.message,
                json!({ "diagnostics": render_err.diagnostics }),
            ),
            Err(quire_core::PipelineError::ApplicationNotFound(id)) => tool_error(
                "NOT_FOUND",
                format!("Application '{}' not found", id),
                json!({ "application_id": id }),
            ),
            Err(err) => tool_error("DATABASE_ERROR", err.to_string(), json!({})),
        }
    }
}

#[tool_handler(
    name = "quire",
    instructions = "The vault is the only source of facts; bullets cannot be rewritten; summaries and emails must not introduce numbers absent from the vault."
)]
impl ServerHandler for QuireMcpServer {}

/// Run the Quire MCP server over stdio.
pub async fn run_stdio_server(pool: SqlitePool) -> anyhow::Result<()> {
    let server = QuireMcpServer::new(pool);
    let service = serve_server(server, stdio()).await?;
    service.waiting().await?;
    Ok(())
}

/// Helper to create a standardized tool error result per MCP-3.
/// Returns `isError: true` and structured JSON `{ "code", "message", "details" }`.
pub fn tool_error(
    code: impl Into<String>,
    message: impl Into<String>,
    details: serde_json::Value,
) -> CallToolResult {
    let payload = serde_json::json!({
        "code": code.into(),
        "message": message.into(),
        "details": details,
    });
    CallToolResult::structured_error(payload)
}

/// MCP-7: an entry's score is its highest entry-tag weight among the requested tags.
/// Highlight tags do not count; they describe a bullet, not the entry.
fn entry_score(e: &quire_core::EntryWithHighlights, requested_tag_ids: &HashSet<&str>) -> i64 {
    e.tags
        .iter()
        .filter(|et| requested_tag_ids.contains(et.tag_id.as_str()))
        .map(|et| et.weight)
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    async fn setup_test_db() -> (TempDir, SqlitePool, quire_core::Application) {
        let dir = TempDir::new().expect("tempdir");
        let paths = quire_core::QuirePaths::from_base_dir(dir.path());
        let pool = quire_core::init_pool(&paths).await.expect("init pool");

        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let toml_str = std::fs::read_to_string(repo_root.join("tests/fixtures/vault/full.toml"))
            .expect("read full.toml");
        quire_core::import_vault_from_toml(&pool, &toml_str)
            .await
            .expect("import vault");

        let app = quire_core::create_application(
            &pool,
            "Acme Cloud",
            "Distributed Systems Engineer",
            "Role description...",
            Some("https://example.com/jobs/1"),
        )
        .await
        .expect("create app");

        (dir, pool, app)
    }

    #[tokio::test]
    async fn test_server_info_and_instructions() {
        let pool = SqlitePool::connect_lazy("sqlite::memory:").unwrap();
        let server = QuireMcpServer::new(pool);
        let info = server.get_info();
        assert_eq!(info.server_info.name, "quire");
        assert_eq!(info.server_info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.instructions.as_deref(), Some(SERVER_INSTRUCTIONS));
    }

    #[test]
    fn test_tool_error_format() {
        let err = tool_error(
            "UNKNOWN_ID",
            "Item not found",
            serde_json::json!({ "id": "123" }),
        );
        assert_eq!(err.is_error, Some(true));
        let structured = err.structured_content.expect("structured content");
        assert_eq!(structured["code"], "UNKNOWN_ID");
        assert_eq!(structured["message"], "Item not found");
        assert_eq!(structured["details"]["id"], "123");
    }

    #[tokio::test]
    async fn test_get_profile() {
        let (_dir, pool, _app) = setup_test_db().await;
        let server = QuireMcpServer::new(pool);

        let res = server.get_profile().await;
        assert_eq!(res.is_error, Some(false));
        let structured = res.structured_content.expect("content");
        assert_eq!(structured["profile"]["full_name"], "Alex Mercer");
        assert_eq!(
            structured["profile"]["headline"],
            "Distributed Systems Engineer"
        );
        assert!(structured["links"].as_array().unwrap().len() >= 2);
        assert!(structured["skills"].as_array().unwrap().len() >= 2);
    }

    #[tokio::test]
    async fn test_list_tags() {
        let (_dir, pool, _app) = setup_test_db().await;
        let server = QuireMcpServer::new(pool);

        let res = server.list_tags().await;
        assert_eq!(res.is_error, Some(false));
        let structured = res.structured_content.expect("content");
        let list = structured.as_array().expect("array of tags");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["slug"], "distributed-systems");
        assert_eq!(list[0]["entry_count"], 2);
        assert_eq!(list[1]["slug"], "rust");
        assert_eq!(list[1]["entry_count"], 1);
    }

    // MCP-7: a highlight tag weighing more than the entry tag must not raise the score.
    #[tokio::test]
    async fn test_get_vault_score_ignores_highlight_tag_weights() {
        let (_dir, pool, _app) = setup_test_db().await;
        quire_core::sqlx::query(
            "UPDATE highlight_tags SET weight = 10 WHERE highlight_id IN ( \
               SELECT h.id FROM highlights h JOIN entries e ON e.id = h.entry_id \
               WHERE e.title = 'B.S. in Computer Science')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let server = QuireMcpServer::new(pool);

        let res = server
            .get_vault(Parameters(GetVaultParams {
                tags: Some(vec!["distributed-systems".to_string()]),
                kinds: None,
                limit: None,
            }))
            .await;
        let s = res.structured_content.expect("content");
        let entries = s["entries"].as_array().unwrap();
        assert_eq!(entries[0]["title"], "Senior Systems Engineer");
        assert_eq!(entries[0]["score"], 9);
        assert_eq!(entries[1]["title"], "B.S. in Computer Science");
        assert_eq!(entries[1]["score"], 7);
    }

    #[tokio::test]
    async fn test_get_vault_all_and_tags_scoring_and_limit() {
        let (_dir, pool, _app) = setup_test_db().await;
        let server = QuireMcpServer::new(pool);

        // 1. No arguments: returns all non-archived entries (MCP-7)
        let res_all = server
            .get_vault(Parameters(GetVaultParams::default()))
            .await;
        assert_eq!(res_all.is_error, Some(false));
        let s_all = res_all.structured_content.expect("content");
        let entries_all = s_all["entries"].as_array().unwrap();
        assert_eq!(entries_all.len(), 2);
        assert_eq!(s_all["unknown_tags"].as_array().unwrap().len(), 0);

        // 2. Filter & score with tags, including an unknown tag (MCP-7, MCP-8)
        let res_tags = server
            .get_vault(Parameters(GetVaultParams {
                tags: Some(vec![
                    "distributed-systems".to_string(),
                    "unknown-slug".to_string(),
                ]),
                kinds: None,
                limit: None,
            }))
            .await;
        assert_eq!(res_tags.is_error, Some(false));
        let s_tags = res_tags.structured_content.expect("content");
        assert_eq!(
            s_tags["unknown_tags"].as_array().unwrap(),
            &[serde_json::Value::String("unknown-slug".to_string())]
        );
        let entries_tags = s_tags["entries"].as_array().unwrap();
        assert_eq!(entries_tags.len(), 2);
        // Senior Systems Engineer: weight 9
        assert_eq!(entries_tags[0]["title"], "Senior Systems Engineer");
        assert_eq!(entries_tags[0]["score"], 9);
        // UC Berkeley: weight 7
        assert_eq!(entries_tags[1]["title"], "B.S. in Computer Science");
        assert_eq!(entries_tags[1]["score"], 7);

        // 3. Filter with kinds
        let res_kinds = server
            .get_vault(Parameters(GetVaultParams {
                tags: None,
                kinds: Some(vec!["education".to_string()]),
                limit: None,
            }))
            .await;
        let s_kinds = res_kinds.structured_content.expect("content");
        let entries_kinds = s_kinds["entries"].as_array().unwrap();
        assert_eq!(entries_kinds.len(), 1);
        assert_eq!(entries_kinds[0]["kind"], "education");

        // 4. Limit caps the number of entries (MCP-7)
        let res_limit = server
            .get_vault(Parameters(GetVaultParams {
                tags: None,
                kinds: None,
                limit: Some(1),
            }))
            .await;
        let s_limit = res_limit.structured_content.expect("content");
        let entries_limit = s_limit["entries"].as_array().unwrap();
        assert_eq!(entries_limit.len(), 1);
    }

    #[tokio::test]
    async fn test_get_application() {
        let (_dir, pool, app) = setup_test_db().await;
        let server = QuireMcpServer::new(pool);

        // Success
        let res_ok = server
            .get_application(Parameters(GetApplicationParams {
                application_id: app.id.clone(),
            }))
            .await;
        assert_eq!(res_ok.is_error, Some(false));
        let s_ok = res_ok.structured_content.expect("content");
        assert_eq!(s_ok["id"], app.id);
        assert_eq!(s_ok["company"], "Acme Cloud");
        assert_eq!(s_ok["role"], "Distributed Systems Engineer");
        assert_eq!(s_ok["source_url"], "https://example.com/jobs/1");
        assert_eq!(s_ok["status"], "new");

        // Not found
        let res_not_found = server
            .get_application(Parameters(GetApplicationParams {
                application_id: "01930000-0000-7000-8000-000000000000".to_string(),
            }))
            .await;
        assert_eq!(res_not_found.is_error, Some(true));
        let s_err = res_not_found.structured_content.expect("content");
        assert_eq!(s_err["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn test_submit_draft_success_and_errors() {
        let (_dir, pool, app) = setup_test_db().await;
        let server = QuireMcpServer::new(pool.clone());

        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let sel_str = std::fs::read_to_string(repo_root.join("tests/fixtures/selection/full.json"))
            .expect("read full.json");
        let mut sel_val: serde_json::Value = serde_json::from_str(&sel_str).unwrap();

        // Update skill_ids to match DB
        let db_skills = quire_core::list_skills(&pool).await.unwrap();
        let db_skill_ids: Vec<serde_json::Value> = db_skills
            .iter()
            .map(|s| serde_json::Value::String(s.id.clone()))
            .collect();
        sel_val["skill_ids"] = serde_json::Value::Array(db_skill_ids);

        // 1. Success (MCP-6, MCP-9)
        let res_ok = server
            .submit_draft(Parameters(SubmitDraftParams {
                application_id: app.id.clone(),
                selection: sel_val.clone(),
            }))
            .await;
        assert_eq!(res_ok.is_error, Some(false));
        let s_ok = res_ok.structured_content.expect("content");
        assert_eq!(s_ok["version"], 1);
        assert_eq!(s_ok["page_count"], 1);
        assert!(s_ok["artifact_id"].is_string());

        // 2. Idempotent duplicate returns same draft without incrementing version (MCP-10)
        let res_dupe = server
            .submit_draft(Parameters(SubmitDraftParams {
                application_id: app.id.clone(),
                selection: sel_val.clone(),
            }))
            .await;
        assert_eq!(res_dupe.is_error, Some(false));
        let s_dupe = res_dupe.structured_content.expect("content");
        assert_eq!(s_dupe["version"], 1);
        assert_eq!(s_dupe["artifact_id"], s_ok["artifact_id"]);

        // 3. SCHEMA error (VAL-1)
        let mut bad_schema_val = sel_val.clone();
        bad_schema_val["unexpected_property"] = serde_json::json!("disallowed");
        let res_schema = server
            .submit_draft(Parameters(SubmitDraftParams {
                application_id: app.id.clone(),
                selection: bad_schema_val,
            }))
            .await;
        assert_eq!(res_schema.is_error, Some(true));
        let s_schema = res_schema.structured_content.expect("content");
        assert_eq!(s_schema["code"], "SCHEMA");

        // 4. UNKNOWN_ID error (VAL-2)
        let mut bad_id_val = sel_val.clone();
        bad_id_val["skill_ids"] = serde_json::json!(["01930000-0000-7000-8000-000000000000"]);
        let res_unknown = server
            .submit_draft(Parameters(SubmitDraftParams {
                application_id: app.id.clone(),
                selection: bad_id_val,
            }))
            .await;
        assert_eq!(res_unknown.is_error, Some(true));
        let s_unknown = res_unknown.structured_content.expect("content");
        assert_eq!(s_unknown["code"], "UNKNOWN_ID");

        // 5. WRONG_ENTRY error (VAL-3)
        let mut bad_entry_val = sel_val.clone();
        // Move highlight from experience to education entry without duplicating it
        let hl_id = bad_entry_val["entries"][0]["highlight_ids"][0].clone();
        bad_entry_val["entries"][0]["highlight_ids"] = serde_json::json!([]);
        bad_entry_val["entries"][1]["highlight_ids"] = serde_json::json!([hl_id]);
        let res_wrong = server
            .submit_draft(Parameters(SubmitDraftParams {
                application_id: app.id.clone(),
                selection: bad_entry_val,
            }))
            .await;
        assert_eq!(res_wrong.is_error, Some(true));
        let s_wrong = res_wrong.structured_content.expect("content");
        assert_eq!(s_wrong["code"], "WRONG_ENTRY");

        // 6. DUPLICATE_ID error (VAL-4)
        let mut bad_dupe_val = sel_val.clone();
        let first_skill = sel_val["skill_ids"][0].clone();
        bad_dupe_val["skill_ids"] = serde_json::json!([first_skill.clone(), first_skill]);
        let res_dupe_id = server
            .submit_draft(Parameters(SubmitDraftParams {
                application_id: app.id.clone(),
                selection: bad_dupe_val,
            }))
            .await;
        assert_eq!(res_dupe_id.is_error, Some(true));
        let s_dupe_id = res_dupe_id.structured_content.expect("content");
        assert_eq!(s_dupe_id["code"], "DUPLICATE_ID");

        // 7. Render error (MCP-9)
        quire_core::sqlx::query(
            "UPDATE templates SET typst_source = '#panic(\"render error\")' WHERE is_default = 1",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut diff_summary_val = sel_val.clone();
        diff_summary_val["summary"] =
            serde_json::json!("A different summary to avoid MCP-10 cache.");
        let res_render = server
            .submit_draft(Parameters(SubmitDraftParams {
                application_id: app.id.clone(),
                selection: diff_summary_val,
            }))
            .await;
        assert_eq!(res_render.is_error, Some(true));
        let s_render = res_render.structured_content.expect("content");
        assert_eq!(s_render["code"], "RENDER_ERROR");
    }
}
