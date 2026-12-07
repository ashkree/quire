//! Quire MCP library: stdio Model Context Protocol server over `quire-core`.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use quire_core::sqlx::SqlitePool;
use quire_core::{get_application, CoreError, EntryKind, VaultSnapshot};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::handler::server::ServerHandler;
use rmcp::model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::{self, JsonSchema};
use rmcp::service::serve_server;
use rmcp::transport::io::stdio;
use rmcp::{tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const SERVER_INSTRUCTIONS: &str =
    "The vault is the only source of facts; every CV bullet must anchor to a stored highlight_id in entries[].highlight_ids and may optionally tailor phrasing via entries[].highlight_overrides (1-600 chars) while preserving factual accuracy; highlight_overrides, summaries, and emails must not introduce numbers absent from the vault (VAL-5); never attempt to finalise artifacts (INV-1).";

pub const WRITE_SERVER_INSTRUCTIONS: &str =
    "The vault is the only source of facts; every CV bullet must anchor to a stored highlight_id in entries[].highlight_ids and may optionally tailor phrasing via entries[].highlight_overrides (1-600 chars) while preserving factual accuracy; highlight_overrides, summaries, and emails must not introduce numbers absent from the vault (VAL-5). \
     Write mode (--allow-vault-writes) is enabled: you may manage the user's career profile (vault), log and update job applications in the tracker, list templates, and submit CV drafts. \
     Never fabricate facts or numbers not provided by the user, and never attempt to finalise artifacts (finalising is user-only, INV-1).";

#[derive(Clone)]
pub struct QuireMcpServer {
    pool: SqlitePool,
    allow_vault_writes: bool,
    tool_router: ToolRouter<Self>,
}

impl QuireMcpServer {
    pub fn new(pool: SqlitePool) -> Self {
        Self::with_options(pool, false)
    }

    pub fn with_options(pool: SqlitePool, allow_vault_writes: bool) -> Self {
        let tool_router = if allow_vault_writes {
            Self::read_router() + Self::write_router()
        } else {
            Self::read_router()
        };
        Self {
            pool,
            allow_vault_writes,
            tool_router,
        }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn allow_vault_writes(&self) -> bool {
        self.allow_vault_writes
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

// ---------------------------------------------------------------------------
// Write & Tracker Tool Parameter Structs (D-031)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpsertProfileParams {
    /// Full name (required, non-empty)
    pub full_name: String,
    /// Email address (required, non-empty)
    pub email: String,
    /// Optional phone number
    #[serde(default)]
    pub phone: Option<String>,
    /// Optional location (e.g. "San Francisco, CA")
    #[serde(default)]
    pub location: Option<String>,
    /// Optional professional headline
    #[serde(default)]
    pub headline: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpsertLinkParams {
    /// Optional existing link ID to update; omit to create a new link
    #[serde(default)]
    pub id: Option<String>,
    /// Display label for the link (e.g. "GitHub", "LinkedIn")
    pub label: String,
    /// Target URL
    pub url: String,
    /// Optional display sort order (default 0 on create, preserved on update if omitted)
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct IdParam {
    /// Unique ID of the item
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpsertSkillParams {
    /// Optional existing skill ID to update; omit to create a new skill
    #[serde(default)]
    pub id: Option<String>,
    /// Skill name (must be unique across skills)
    pub name: String,
    /// Optional category (e.g. "Languages", "Infrastructure")
    #[serde(default)]
    pub category: Option<String>,
    /// Optional display sort order (default 0 on create, preserved on update if omitted)
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpsertEntryParams {
    /// Optional existing entry ID to update; omit to create a new entry
    #[serde(default)]
    pub id: Option<String>,
    /// Entry kind: "experience", "project", "education", or "certification"
    pub kind: String,
    /// Role, project title, degree, or certification name (required, non-empty)
    pub title: String,
    /// Company, school, or issuing organisation (required for experience and education per DB-7)
    #[serde(default)]
    pub organisation: Option<String>,
    /// Optional location
    #[serde(default)]
    pub location: Option<String>,
    /// Optional URL
    #[serde(default)]
    pub url: Option<String>,
    /// Start month in YYYY-MM format (required for experience per DB-7)
    #[serde(default)]
    pub start_month: Option<String>,
    /// Optional end month in YYYY-MM format; must not be before start_month (DB-8); omit for current
    #[serde(default)]
    pub end_month: Option<String>,
    /// Optional brief summary/description of the entry
    #[serde(default, alias = "description")]
    pub summary: Option<String>,
    /// Optional display sort order (default 0 on create, preserved on update if omitted)
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpsertHighlightParams {
    /// Optional existing highlight ID to update; omit to create a new highlight
    #[serde(default)]
    pub id: Option<String>,
    /// ID of the parent entry this highlight belongs to
    pub entry_id: String,
    /// Exact verbatim bullet text (required, non-empty)
    pub body: String,
    /// Optional display sort order (default 0 on create, preserved on update if omitted)
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpsertTagParams {
    /// Tag name or slug; normalised to lowercase kebab-case per DB-9
    pub name: String,
    /// Optional display label (defaults to trimmed `name`)
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EntryTagInput {
    /// Tag slug or name (normalised per DB-9; auto-created if not yet in vault)
    #[serde(alias = "tag")]
    pub slug: String,
    /// Relevance weight from 1 to 10
    pub weight: i64,
    /// Optional rationale for why this tag applies to the entry
    #[serde(default)]
    pub rationale: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetEntryTagsParams {
    /// ID of the entry whose tags will be replaced
    pub entry_id: String,
    /// Complete list of tags to assign to this entry
    pub tags: Vec<EntryTagInput>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HighlightTagInput {
    /// Tag slug or name (normalised per DB-9; auto-created if not yet in vault)
    #[serde(alias = "tag")]
    pub slug: String,
    /// Relevance weight from 1 to 10
    pub weight: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetHighlightTagsParams {
    /// ID of the highlight whose tags will be replaced
    pub highlight_id: String,
    /// Complete list of tags to assign to this highlight
    pub tags: Vec<HighlightTagInput>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListApplicationsParams {
    /// Optional status filter: one of new, drafted, sent, interview, offer, rejected, withdrawn
    #[serde(default)]
    pub status: Option<String>,
    /// Optional maximum number of applications to return
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddApplicationParams {
    /// Company name (required, non-empty)
    pub company: String,
    /// Role / job title (required, non-empty)
    pub role: String,
    /// Job description text (truncated to 50,000 chars with warning per INTAKE-5)
    pub jd_text: String,
    /// Optional job posting URL (checked for duplicates with warning per INTAKE-6)
    #[serde(default)]
    pub source_url: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateApplicationStatusParams {
    /// The unique ID of the application
    pub application_id: String,
    /// New status: one of new, drafted, sent, interview, offer, rejected, withdrawn
    pub status: String,
}

#[tool_router(router = read_router)]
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
                    "id": l.id,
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

#[tool_router(router = write_router)]
impl QuireMcpServer {
    /// Create or update the user's career profile (D-031).
    #[tool(
        name = "upsert_profile",
        description = "Create or update the user's career profile (full_name, email, phone, location, headline)"
    )]
    pub async fn upsert_profile(&self, params: Parameters<UpsertProfileParams>) -> CallToolResult {
        let p = params.0;
        let input = quire_core::ProfileInput {
            full_name: p.full_name,
            email: p.email,
            phone: p.phone,
            location: p.location,
            headline: p.headline,
        };

        match quire_core::update_profile(&self.pool, &input).await {
            Ok(profile) => CallToolResult::structured(json!({
                "full_name": profile.full_name,
                "email": profile.email,
                "phone": profile.phone,
                "location": profile.location,
                "headline": profile.headline,
                "updated_at": profile.updated_at,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Create or update a profile link (D-031).
    #[tool(
        name = "upsert_link",
        description = "Create a new profile link or update an existing one when id is provided"
    )]
    pub async fn upsert_link(&self, params: Parameters<UpsertLinkParams>) -> CallToolResult {
        let p = params.0;
        let trimmed_id = p.id.as_deref().map(str::trim).filter(|s| !s.is_empty());

        let result = if let Some(id) = trimmed_id {
            let existing = match quire_core::get_profile_link(&self.pool, id).await {
                Ok(Some(link)) => link,
                Ok(None) => {
                    return tool_error(
                        "NOT_FOUND",
                        format!(
                            "Profile link '{}' not found. Call get_profile to list valid link ids, or omit id to create a new link.",
                            id
                        ),
                        json!({ "id": id }),
                    );
                }
                Err(err) => return core_err_to_tool_error(err),
            };
            let updated = quire_core::ProfileLink {
                id: existing.id,
                label: p.label,
                url: p.url,
                sort_order: p.sort_order.unwrap_or(existing.sort_order),
            };
            quire_core::update_profile_link(&self.pool, &updated).await
        } else {
            let new_link = quire_core::NewProfileLink {
                id: None,
                label: p.label,
                url: p.url,
                sort_order: p.sort_order,
            };
            quire_core::add_profile_link(&self.pool, &new_link).await
        };

        match result {
            Ok(link) => CallToolResult::structured(json!({
                "id": link.id,
                "label": link.label,
                "url": link.url,
                "sort_order": link.sort_order,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Delete a profile link by ID (D-031).
    #[tool(name = "delete_link", description = "Delete a profile link by ID")]
    pub async fn delete_link(&self, params: Parameters<IdParam>) -> CallToolResult {
        let id = params.0.id.trim();
        if id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "id cannot be empty; pass the link id returned by get_profile or upsert_link",
                json!({}),
            );
        }

        match quire_core::delete_profile_link(&self.pool, id).await {
            Ok(()) => CallToolResult::structured(json!({
                "deleted": true,
                "id": id,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Create or update a skill (D-031).
    #[tool(
        name = "upsert_skill",
        description = "Create a new skill or update an existing one when id is provided"
    )]
    pub async fn upsert_skill(&self, params: Parameters<UpsertSkillParams>) -> CallToolResult {
        let p = params.0;
        let trimmed_id = p.id.as_deref().map(str::trim).filter(|s| !s.is_empty());

        let result = if let Some(id) = trimmed_id {
            let existing = match quire_core::get_skill(&self.pool, id).await {
                Ok(Some(skill)) => skill,
                Ok(None) => {
                    return tool_error(
                        "NOT_FOUND",
                        format!(
                            "Skill '{}' not found. Call get_profile to list valid skill ids, or omit id to create a new skill.",
                            id
                        ),
                        json!({ "id": id }),
                    );
                }
                Err(err) => return core_err_to_tool_error(err),
            };
            let updated = quire_core::Skill {
                id: existing.id,
                name: p.name,
                category: p.category,
                sort_order: p.sort_order.unwrap_or(existing.sort_order),
            };
            quire_core::update_skill(&self.pool, &updated).await
        } else {
            quire_core::add_skill(
                &self.pool,
                &p.name,
                p.category.as_deref(),
                p.sort_order.unwrap_or(0),
            )
            .await
        };

        match result {
            Ok(skill) => CallToolResult::structured(json!({
                "id": skill.id,
                "name": skill.name,
                "category": skill.category,
                "sort_order": skill.sort_order,
            })),
            Err(CoreError::Database(db_err)) if db_err.to_string().contains("UNIQUE") => tool_error(
                "DUPLICATE",
                "A skill with that name already exists. Call get_profile to find its id and pass id to update it.",
                json!({}),
            ),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Archive (remove) a skill from the active vault by ID (D-031).
    #[tool(
        name = "archive_skill",
        description = "Remove a skill from the active vault by ID (existing frozen artifacts are unaffected)"
    )]
    pub async fn archive_skill(&self, params: Parameters<IdParam>) -> CallToolResult {
        let id = params.0.id.trim();
        if id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "id cannot be empty; pass the skill id returned by get_profile or upsert_skill",
                json!({}),
            );
        }

        match quire_core::delete_skill(&self.pool, id).await {
            Ok(()) => CallToolResult::structured(json!({
                "archived": true,
                "id": id,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Create or update a career vault entry, enforcing DB-7 and DB-8 (D-031).
    #[tool(
        name = "upsert_entry",
        description = "Create a new career vault entry or update an existing one when id is provided (validates DB-7 and DB-8)"
    )]
    pub async fn upsert_entry(&self, params: Parameters<UpsertEntryParams>) -> CallToolResult {
        let p = params.0;
        let kind = match EntryKind::from_str(p.kind.trim()) {
            Ok(k) => k,
            Err(err) => return core_err_to_tool_error(err),
        };

        let trimmed_id = p.id.as_deref().map(str::trim).filter(|s| !s.is_empty());

        let result = if let Some(id) = trimmed_id {
            let existing = match quire_core::get_entry(&self.pool, id).await {
                Ok(Some(entry)) => entry,
                Ok(None) => {
                    return tool_error(
                        "NOT_FOUND",
                        format!(
                            "Entry '{}' not found. Call get_vault to list valid entry ids, or omit id to create a new entry.",
                            id
                        ),
                        json!({ "id": id }),
                    );
                }
                Err(err) => return core_err_to_tool_error(err),
            };

            let updated = quire_core::Entry {
                id: existing.id,
                kind,
                title: p.title,
                organisation: p.organisation,
                location: p.location,
                url: p.url.or(existing.url),
                description: p.summary,
                start_month: p.start_month,
                end_month: p.end_month,
                sort_order: p.sort_order.unwrap_or(existing.sort_order),
                archived_at: existing.archived_at,
                updated_at: existing.updated_at,
            };
            quire_core::update_entry(&self.pool, &updated).await
        } else {
            let new_entry = quire_core::NewEntry {
                id: None,
                kind,
                title: p.title,
                organisation: p.organisation,
                location: p.location,
                url: p.url,
                description: p.summary,
                start_month: p.start_month,
                end_month: p.end_month,
                sort_order: p.sort_order,
                archived_at: None,
            };
            quire_core::create_entry(&self.pool, &new_entry).await
        };

        match result {
            Ok(entry) => CallToolResult::structured(json!({
                "id": entry.id,
                "kind": entry.kind.as_str(),
                "title": entry.title,
                "organisation": entry.organisation,
                "location": entry.location,
                "url": entry.url,
                "start_month": entry.start_month,
                "end_month": entry.end_month,
                "summary": entry.description,
                "description": entry.description,
                "sort_order": entry.sort_order,
                "updated_at": entry.updated_at,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Soft-delete (archive) a vault entry, respecting DB-6 (D-031).
    #[tool(
        name = "archive_entry",
        description = "Soft-delete (archive) a vault entry by ID so it is hidden from active CV generation while preserving artifact history (DB-6)"
    )]
    pub async fn archive_entry(&self, params: Parameters<IdParam>) -> CallToolResult {
        let id = params.0.id.trim();
        if id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "id cannot be empty; pass the entry id returned by get_vault or upsert_entry",
                json!({}),
            );
        }

        match quire_core::soft_delete_entry(&self.pool, id).await {
            Ok(()) => CallToolResult::structured(json!({
                "archived": true,
                "id": id,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Create or update a verbatim highlight belonging to an entry (D-031).
    #[tool(
        name = "upsert_highlight",
        description = "Create a new verbatim highlight on an entry or update an existing one when id is provided"
    )]
    pub async fn upsert_highlight(
        &self,
        params: Parameters<UpsertHighlightParams>,
    ) -> CallToolResult {
        let p = params.0;
        let entry_id = p.entry_id.trim();
        let trimmed_id = p.id.as_deref().map(str::trim).filter(|s| !s.is_empty());

        let result = if let Some(id) = trimmed_id {
            let existing = match quire_core::get_highlight(&self.pool, id).await {
                Ok(Some(hl)) => hl,
                Ok(None) => {
                    return tool_error(
                        "NOT_FOUND",
                        format!(
                            "Highlight '{}' not found. Call get_vault to list valid highlight ids, or omit id to create a new highlight.",
                            id
                        ),
                        json!({ "id": id }),
                    );
                }
                Err(err) => return core_err_to_tool_error(err),
            };
            if !entry_id.is_empty() && entry_id != existing.entry_id {
                return tool_error(
                    "INVALID_ARGUMENT",
                    format!(
                        "Highlight '{}' belongs to entry '{}', not '{}'. To move a highlight, archive it and create a new highlight under the target entry.",
                        existing.id, existing.entry_id, entry_id
                    ),
                    json!({ "id": existing.id, "expected_entry_id": existing.entry_id }),
                );
            }
            let updated = quire_core::Highlight {
                id: existing.id,
                entry_id: existing.entry_id,
                body: p.body,
                sort_order: p.sort_order.unwrap_or(existing.sort_order),
                archived_at: existing.archived_at,
                updated_at: existing.updated_at,
            };
            quire_core::update_highlight(&self.pool, &updated).await
        } else {
            if entry_id.is_empty() {
                return tool_error(
                    "INVALID_ARGUMENT",
                    "entry_id cannot be empty; pass the parent entry id returned by get_vault or upsert_entry",
                    json!({}),
                );
            }
            match quire_core::get_entry(&self.pool, entry_id).await {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return tool_error(
                        "NOT_FOUND",
                        format!(
                            "Parent entry '{}' not found. Create the entry first with upsert_entry or pass a valid entry_id from get_vault.",
                            entry_id
                        ),
                        json!({ "entry_id": entry_id }),
                    );
                }
                Err(err) => return core_err_to_tool_error(err),
            }
            let new_hl = quire_core::NewHighlight {
                id: None,
                entry_id: entry_id.to_string(),
                body: p.body,
                sort_order: p.sort_order,
                archived_at: None,
            };
            quire_core::create_highlight(&self.pool, &new_hl).await
        };

        match result {
            Ok(hl) => CallToolResult::structured(json!({
                "id": hl.id,
                "entry_id": hl.entry_id,
                "body": hl.body,
                "sort_order": hl.sort_order,
                "updated_at": hl.updated_at,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Soft-delete (archive) a highlight, respecting DB-6 (D-031).
    #[tool(
        name = "archive_highlight",
        description = "Soft-delete (archive) a highlight by ID so it is hidden from active CV generation while preserving artifact history (DB-6)"
    )]
    pub async fn archive_highlight(&self, params: Parameters<IdParam>) -> CallToolResult {
        let id = params.0.id.trim();
        if id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "id cannot be empty; pass the highlight id returned by get_vault or upsert_highlight",
                json!({}),
            );
        }

        match quire_core::soft_delete_highlight(&self.pool, id).await {
            Ok(()) => CallToolResult::structured(json!({
                "archived": true,
                "id": id,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Create or update a tag with DB-9 slug normalisation (D-031).
    #[tool(
        name = "upsert_tag",
        description = "Create or update a tag, normalising its slug to lowercase kebab-case per DB-9"
    )]
    pub async fn upsert_tag(&self, params: Parameters<UpsertTagParams>) -> CallToolResult {
        let p = params.0;
        match quire_core::upsert_tag(&self.pool, &p.name, p.label.as_deref()).await {
            Ok(tag) => CallToolResult::structured(json!({
                "id": tag.id,
                "slug": tag.slug,
                "label": tag.label,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Replace all tags on an entry with weights 1..=10 (D-031).
    #[tool(
        name = "set_entry_tags",
        description = "Replace all tags on an entry; each tag has slug (normalised per DB-9, auto-created if missing), weight (1..=10), and optional rationale"
    )]
    pub async fn set_entry_tags(&self, params: Parameters<SetEntryTagsParams>) -> CallToolResult {
        let p = params.0;
        let entry_id = p.entry_id.trim();
        if entry_id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "entry_id cannot be empty; pass a valid entry id from get_vault or upsert_entry",
                json!({}),
            );
        }

        match quire_core::get_entry(&self.pool, entry_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return tool_error(
                    "NOT_FOUND",
                    format!(
                        "Entry '{}' not found. Call get_vault to list valid entry ids.",
                        entry_id
                    ),
                    json!({ "entry_id": entry_id }),
                );
            }
            Err(err) => return core_err_to_tool_error(err),
        }

        // Validate weights and resolve/create tags before replacing
        let mut resolved_tags = Vec::with_capacity(p.tags.len());
        let mut slug_by_id = HashMap::new();
        for item in &p.tags {
            if !(1..=10).contains(&item.weight) {
                return tool_error(
                    "INVALID_ARGUMENT",
                    format!(
                        "Tag weight for '{}' must be between 1 and 10, got {}. Send an integer from 1 to 10.",
                        item.slug, item.weight
                    ),
                    json!({ "slug": item.slug, "weight": item.weight }),
                );
            }
            let tag = match resolve_or_create_tag(&self.pool, &item.slug).await {
                Ok(t) => t,
                Err(err) => return core_err_to_tool_error(err),
            };
            slug_by_id.insert(tag.id.clone(), tag.slug.clone());
            resolved_tags.push((tag.id, item.weight, item.rationale.clone()));
        }

        match quire_core::replace_entry_tags(&self.pool, entry_id, &resolved_tags).await {
            Ok(saved) => {
                let tags_json: Vec<_> = saved
                    .into_iter()
                    .map(|et| {
                        let slug = slug_by_id.get(&et.tag_id).cloned().unwrap_or_default();
                        json!({
                            "tag_id": et.tag_id,
                            "slug": slug,
                            "weight": et.weight,
                            "rationale": et.rationale,
                        })
                    })
                    .collect();
                CallToolResult::structured(json!({
                    "entry_id": entry_id,
                    "tags": tags_json,
                }))
            }
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Replace all tags on a highlight with weights 1..=10 (D-031).
    #[tool(
        name = "set_highlight_tags",
        description = "Replace all tags on a highlight; each tag has slug (normalised per DB-9, auto-created if missing) and weight (1..=10)"
    )]
    pub async fn set_highlight_tags(
        &self,
        params: Parameters<SetHighlightTagsParams>,
    ) -> CallToolResult {
        let p = params.0;
        let highlight_id = p.highlight_id.trim();
        if highlight_id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "highlight_id cannot be empty; pass a valid highlight id from get_vault or upsert_highlight",
                json!({}),
            );
        }

        match quire_core::get_highlight(&self.pool, highlight_id).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                return tool_error(
                    "NOT_FOUND",
                    format!(
                        "Highlight '{}' not found. Call get_vault to list valid highlight ids.",
                        highlight_id
                    ),
                    json!({ "highlight_id": highlight_id }),
                );
            }
            Err(err) => return core_err_to_tool_error(err),
        }

        let mut resolved_tags = Vec::with_capacity(p.tags.len());
        let mut slug_by_id = HashMap::new();
        for item in &p.tags {
            if !(1..=10).contains(&item.weight) {
                return tool_error(
                    "INVALID_ARGUMENT",
                    format!(
                        "Tag weight for '{}' must be between 1 and 10, got {}. Send an integer from 1 to 10.",
                        item.slug, item.weight
                    ),
                    json!({ "slug": item.slug, "weight": item.weight }),
                );
            }
            let tag = match resolve_or_create_tag(&self.pool, &item.slug).await {
                Ok(t) => t,
                Err(err) => return core_err_to_tool_error(err),
            };
            slug_by_id.insert(tag.id.clone(), tag.slug.clone());
            resolved_tags.push((tag.id, item.weight));
        }

        match quire_core::replace_highlight_tags(&self.pool, highlight_id, &resolved_tags).await {
            Ok(saved) => {
                let tags_json: Vec<_> = saved
                    .into_iter()
                    .map(|ht| {
                        let slug = slug_by_id.get(&ht.tag_id).cloned().unwrap_or_default();
                        json!({
                            "tag_id": ht.tag_id,
                            "slug": slug,
                            "weight": ht.weight,
                        })
                    })
                    .collect();
                CallToolResult::structured(json!({
                    "highlight_id": highlight_id,
                    "tags": tags_json,
                }))
            }
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// List job applications with optional status filter and limit (D-031).
    #[tool(
        name = "list_applications",
        description = "List job applications in the tracker, optionally filtered by status and capped by limit"
    )]
    pub async fn list_applications(
        &self,
        params: Parameters<ListApplicationsParams>,
    ) -> CallToolResult {
        let p = params.0;
        let status_filter = p.status.as_deref().map(str::trim).filter(|s| !s.is_empty());

        if let Some(status) = status_filter {
            if !quire_core::is_valid_status(status) {
                return tool_error(
                    "INVALID_ARGUMENT",
                    format!(
                        "Invalid status filter '{}'. Expected one of: {}",
                        status,
                        quire_core::VALID_STATUSES.join(", ")
                    ),
                    json!({ "status": status, "valid_statuses": quire_core::VALID_STATUSES }),
                );
            }
        }

        let mut apps = match quire_core::list_applications(&self.pool).await {
            Ok(list) => list,
            Err(err) => return core_err_to_tool_error(err),
        };

        if let Some(status) = status_filter {
            apps.retain(|a| a.status == status);
        }
        if let Some(limit) = p.limit {
            apps.truncate(limit);
        }

        let items: Vec<_> = apps
            .into_iter()
            .map(|a| {
                json!({
                    "id": a.id,
                    "company": a.company,
                    "role": a.role,
                    "status": a.status,
                    "source_url": a.source_url,
                    "latest_artifact_state": a.latest_artifact_state,
                    "created_at": a.created_at,
                    "updated_at": a.updated_at,
                })
            })
            .collect();

        CallToolResult::structured(json!({
            "applications": items,
        }))
    }

    /// Add a new job application to the tracker, enforcing INTAKE-5 and INTAKE-6 warnings (D-031).
    #[tool(
        name = "add_application",
        description = "Add a new job application to the tracker (returns INTAKE-5 truncation and INTAKE-6 duplicate-URL warnings)"
    )]
    pub async fn add_application(
        &self,
        params: Parameters<AddApplicationParams>,
    ) -> CallToolResult {
        let p = params.0;
        match quire_core::intake_application(
            &self.pool,
            &p.company,
            &p.role,
            &p.jd_text,
            p.source_url.as_deref(),
        )
        .await
        {
            Ok(res) => CallToolResult::structured(json!({
                "application": {
                    "id": res.application.id,
                    "company": res.application.company,
                    "role": res.application.role,
                    "status": res.application.status.as_str(),
                    "source_url": res.application.source_url,
                    "created_at": res.application.created_at,
                    "updated_at": res.application.updated_at,
                },
                "warnings": res.warnings,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// Update an application's tracker status (D-031).
    #[tool(
        name = "update_application_status",
        description = "Update an application's status (new, drafted, sent, interview, offer, rejected, withdrawn)"
    )]
    pub async fn update_application_status(
        &self,
        params: Parameters<UpdateApplicationStatusParams>,
    ) -> CallToolResult {
        let p = params.0;
        let app_id = p.application_id.trim();
        if app_id.is_empty() {
            return tool_error(
                "INVALID_ARGUMENT",
                "application_id cannot be empty; pass an application id from list_applications or add_application",
                json!({}),
            );
        }
        let status = p.status.trim();

        match quire_core::update_application_status(&self.pool, app_id, status).await {
            Ok(app) => CallToolResult::structured(json!({
                "id": app.id,
                "company": app.company,
                "role": app.role,
                "status": app.status.as_str(),
                "updated_at": app.updated_at,
            })),
            Err(err) => core_err_to_tool_error(err),
        }
    }

    /// List available CV templates (D-031).
    #[tool(
        name = "list_templates",
        description = "List available CV templates with id, name, page_target, and is_default"
    )]
    pub async fn list_templates(&self) -> CallToolResult {
        match quire_core::list_templates(&self.pool).await {
            Ok(templates) => {
                let items: Vec<_> = templates
                    .into_iter()
                    .map(|t| {
                        json!({
                            "id": t.id,
                            "name": t.name,
                            "page_target": t.page_target,
                            "is_default": t.is_default,
                        })
                    })
                    .collect();
                CallToolResult::structured(json!({
                    "templates": items,
                }))
            }
            Err(err) => core_err_to_tool_error(err),
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for QuireMcpServer {
    fn get_info(&self) -> ServerConfig {
        let instructions = if self.allow_vault_writes {
            WRITE_SERVER_INSTRUCTIONS
        } else {
            SERVER_INSTRUCTIONS
        };
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("quire", env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions)
    }
}

/// Run the Quire MCP server over stdio.
pub async fn run_stdio_server(pool: SqlitePool, allow_vault_writes: bool) -> anyhow::Result<()> {
    let server = QuireMcpServer::with_options(pool, allow_vault_writes);
    let service = serve_server(server, stdio()).await?;
    service.waiting().await?;
    Ok(())
}

async fn resolve_or_create_tag(
    pool: &SqlitePool,
    slug_or_name: &str,
) -> Result<quire_core::Tag, CoreError> {
    if let Some(existing) = quire_core::get_tag_by_slug(pool, slug_or_name).await? {
        return Ok(existing);
    }
    quire_core::upsert_tag(pool, slug_or_name, None).await
}

fn core_err_to_tool_error(err: CoreError) -> CallToolResult {
    match err {
        CoreError::Validation(msg) => tool_error("INVALID_ARGUMENT", msg, json!({})),
        CoreError::NotFound(msg) => tool_error("NOT_FOUND", msg, json!({})),
        CoreError::ReferencedByArtifact(msg) => {
            tool_error("REFERENCED_BY_ARTIFACT", msg, json!({}))
        }
        other => tool_error("DATABASE_ERROR", other.to_string(), json!({})),
    }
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

    #[tokio::test]
    async fn test_write_mode_info_and_tool_gating() {
        let pool = SqlitePool::connect_lazy("sqlite::memory:").unwrap();

        // Default mode: only 5 tools, default instructions, no write tools, no finalise
        let read_server = QuireMcpServer::new(pool.clone());
        assert!(!read_server.allow_vault_writes());
        assert_eq!(
            read_server.get_info().instructions.as_deref(),
            Some(SERVER_INSTRUCTIONS)
        );
        let read_names: Vec<String> = read_server
            .tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        assert_eq!(read_names.len(), 5);
        assert!(!read_names.contains(&"upsert_profile".to_string()));
        assert!(!read_names.contains(&"add_application".to_string()));
        assert!(!read_names.contains(&"finalise".to_string()));

        // Write mode: 21 tools, write instructions, NEVER finalise (INV-1)
        let write_server = QuireMcpServer::with_options(pool, true);
        assert!(write_server.allow_vault_writes());
        assert_eq!(
            write_server.get_info().instructions.as_deref(),
            Some(WRITE_SERVER_INSTRUCTIONS)
        );
        let write_names: Vec<String> = write_server
            .tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        assert_eq!(write_names.len(), 21);
        for expected in [
            "get_profile",
            "list_tags",
            "get_vault",
            "get_application",
            "submit_draft",
            "upsert_profile",
            "upsert_link",
            "delete_link",
            "upsert_skill",
            "archive_skill",
            "upsert_entry",
            "archive_entry",
            "upsert_highlight",
            "archive_highlight",
            "upsert_tag",
            "set_entry_tags",
            "set_highlight_tags",
            "list_applications",
            "add_application",
            "update_application_status",
            "list_templates",
        ] {
            assert!(
                write_names.contains(&expected.to_string()),
                "missing expected tool: {expected}"
            );
        }
        assert!(
            !write_names.iter().any(|n| n.contains("finalis")),
            "INV-1: finalise tool must never exist"
        );
    }

    #[tokio::test]
    async fn test_profile_link_and_skill_write_tools() {
        let (_dir, pool, _app) = setup_test_db().await;
        let server = QuireMcpServer::with_options(pool, true);

        // upsert_profile passing
        let res = server
            .upsert_profile(Parameters(UpsertProfileParams {
                full_name: "Jordan Lee".into(),
                email: "jordan@example.com".into(),
                phone: Some("+1-555-0100".into()),
                location: Some("Seattle, WA".into()),
                headline: Some("Principal Rust Engineer".into()),
            }))
            .await;
        assert_eq!(res.is_error, Some(false));
        let p = res.structured_content.unwrap();
        assert_eq!(p["full_name"], "Jordan Lee");

        // upsert_profile failing (empty full_name)
        let bad = server
            .upsert_profile(Parameters(UpsertProfileParams {
                full_name: "  ".into(),
                email: "jordan@example.com".into(),
                phone: None,
                location: None,
                headline: None,
            }))
            .await;
        assert_eq!(bad.is_error, Some(true));
        assert_eq!(bad.structured_content.unwrap()["code"], "INVALID_ARGUMENT");

        // upsert_link create, update, delete
        let created_link = server
            .upsert_link(Parameters(UpsertLinkParams {
                id: None,
                label: "Blog".into(),
                url: "https://jordan.dev".into(),
                sort_order: Some(3),
            }))
            .await;
        assert_eq!(created_link.is_error, Some(false));
        let link_id = created_link.structured_content.unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let updated_link = server
            .upsert_link(Parameters(UpsertLinkParams {
                id: Some(link_id.clone()),
                label: "Tech Blog".into(),
                url: "https://blog.jordan.dev".into(),
                sort_order: None,
            }))
            .await;
        assert_eq!(updated_link.is_error, Some(false));
        let ul = updated_link.structured_content.unwrap();
        assert_eq!(ul["label"], "Tech Blog");
        assert_eq!(ul["sort_order"], 3);

        let del_link = server
            .delete_link(Parameters(IdParam {
                id: link_id.clone(),
            }))
            .await;
        assert_eq!(del_link.is_error, Some(false));

        let del_again = server
            .delete_link(Parameters(IdParam { id: link_id }))
            .await;
        assert_eq!(del_again.is_error, Some(true));
        assert_eq!(del_again.structured_content.unwrap()["code"], "NOT_FOUND");

        // upsert_skill create, duplicate failing, update, archive
        let created_skill = server
            .upsert_skill(Parameters(UpsertSkillParams {
                id: None,
                name: "WebAssembly".into(),
                category: Some("Runtimes".into()),
                sort_order: Some(5),
            }))
            .await;
        assert_eq!(created_skill.is_error, Some(false));
        let skill_id = created_skill.structured_content.unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let dup_skill = server
            .upsert_skill(Parameters(UpsertSkillParams {
                id: None,
                name: "WebAssembly".into(),
                category: None,
                sort_order: None,
            }))
            .await;
        assert_eq!(dup_skill.is_error, Some(true));
        assert_eq!(dup_skill.structured_content.unwrap()["code"], "DUPLICATE");

        let upd_skill = server
            .upsert_skill(Parameters(UpsertSkillParams {
                id: Some(skill_id.clone()),
                name: "Wasm".into(),
                category: Some("Systems".into()),
                sort_order: None,
            }))
            .await;
        assert_eq!(upd_skill.is_error, Some(false));
        assert_eq!(upd_skill.structured_content.unwrap()["name"], "Wasm");

        let arch_skill = server
            .archive_skill(Parameters(IdParam { id: skill_id }))
            .await;
        assert_eq!(arch_skill.is_error, Some(false));
    }

    #[tokio::test]
    async fn test_entry_highlight_and_tag_write_tools() {
        let (_dir, pool, _app) = setup_test_db().await;
        let server = QuireMcpServer::with_options(pool.clone(), true);

        // DB-7 failing: experience without organisation
        let bad_db7 = server
            .upsert_entry(Parameters(UpsertEntryParams {
                id: None,
                kind: "experience".into(),
                title: "Staff Engineer".into(),
                organisation: None,
                location: None,
                url: None,
                start_month: Some("2024-01".into()),
                end_month: None,
                summary: None,
                sort_order: None,
            }))
            .await;
        assert_eq!(bad_db7.is_error, Some(true));
        assert_eq!(
            bad_db7.structured_content.unwrap()["code"],
            "INVALID_ARGUMENT"
        );

        // DB-8 failing: end_month before start_month
        let bad_db8 = server
            .upsert_entry(Parameters(UpsertEntryParams {
                id: None,
                kind: "experience".into(),
                title: "Staff Engineer".into(),
                organisation: Some("Globex".into()),
                location: None,
                url: None,
                start_month: Some("2025-05".into()),
                end_month: Some("2024-01".into()),
                summary: None,
                sort_order: None,
            }))
            .await;
        assert_eq!(bad_db8.is_error, Some(true));
        assert_eq!(
            bad_db8.structured_content.unwrap()["code"],
            "INVALID_ARGUMENT"
        );

        // Passing create & update entry
        let created = server
            .upsert_entry(Parameters(UpsertEntryParams {
                id: None,
                kind: "experience".into(),
                title: "Staff Engineer".into(),
                organisation: Some("Globex".into()),
                location: Some("Remote".into()),
                url: None,
                start_month: Some("2024-01".into()),
                end_month: Some("2025-06".into()),
                summary: Some("Led storage engine work".into()),
                sort_order: Some(1),
            }))
            .await;
        assert_eq!(created.is_error, Some(false));
        let entry_id = created.structured_content.unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        // upsert_highlight create & update
        let created_hl = server
            .upsert_highlight(Parameters(UpsertHighlightParams {
                id: None,
                entry_id: entry_id.clone(),
                body: "Reduced p99 latency by 45% across 120 nodes".into(),
                sort_order: Some(0),
            }))
            .await;
        assert_eq!(created_hl.is_error, Some(false));
        let hl_id = created_hl.structured_content.unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        // upsert_tag (DB-9)
        let tag_res = server
            .upsert_tag(Parameters(UpsertTagParams {
                name: "Storage Engines!".into(),
                label: None,
            }))
            .await;
        assert_eq!(tag_res.is_error, Some(false));
        assert_eq!(
            tag_res.structured_content.unwrap()["slug"],
            "storage-engines"
        );

        // set_entry_tags & set_highlight_tags
        let set_et = server
            .set_entry_tags(Parameters(SetEntryTagsParams {
                entry_id: entry_id.clone(),
                tags: vec![EntryTagInput {
                    slug: "Storage Engines".into(),
                    weight: 9,
                    rationale: Some("Primary focus".into()),
                }],
            }))
            .await;
        assert_eq!(set_et.is_error, Some(false));

        // Out of range weight fails
        let bad_weight = server
            .set_highlight_tags(Parameters(SetHighlightTagsParams {
                highlight_id: hl_id.clone(),
                tags: vec![HighlightTagInput {
                    slug: "storage-engines".into(),
                    weight: 0,
                }],
            }))
            .await;
        assert_eq!(bad_weight.is_error, Some(true));
        assert_eq!(
            bad_weight.structured_content.unwrap()["code"],
            "INVALID_ARGUMENT"
        );

        let set_ht = server
            .set_highlight_tags(Parameters(SetHighlightTagsParams {
                highlight_id: hl_id.clone(),
                tags: vec![HighlightTagInput {
                    slug: "storage-engines".into(),
                    weight: 8,
                }],
            }))
            .await;
        assert_eq!(set_ht.is_error, Some(false));

        // archive_highlight and archive_entry soft-delete (DB-6)
        let arch_hl = server
            .archive_highlight(Parameters(IdParam { id: hl_id.clone() }))
            .await;
        assert_eq!(arch_hl.is_error, Some(false));
        let db_hl = quire_core::get_highlight(&pool, &hl_id)
            .await
            .unwrap()
            .expect("highlight row still exists (DB-6)");
        assert!(db_hl.archived_at.is_some());

        let arch_entry = server
            .archive_entry(Parameters(IdParam {
                id: entry_id.clone(),
            }))
            .await;
        assert_eq!(arch_entry.is_error, Some(false));
        let db_entry = quire_core::get_entry(&pool, &entry_id)
            .await
            .unwrap()
            .expect("entry row still exists (DB-6)");
        assert!(db_entry.archived_at.is_some());
    }

    #[tokio::test]
    async fn test_tracker_and_template_tools() {
        let (_dir, pool, app) = setup_test_db().await;
        let server = QuireMcpServer::with_options(pool, true);

        // list_templates returns seeded default template
        let tmpls = server.list_templates().await;
        assert_eq!(tmpls.is_error, Some(false));
        let t_list = tmpls.structured_content.unwrap()["templates"]
            .as_array()
            .unwrap()
            .clone();
        assert!(!t_list.is_empty());
        assert!(t_list.iter().any(|t| t["is_default"] == true));

        // add_application with INTAKE-5 truncation + INTAKE-6 duplicate URL warnings
        let long_jd = "x".repeat(quire_core::MAX_JD_CHARS + 50);
        let added = server
            .add_application(Parameters(AddApplicationParams {
                company: "Initech".into(),
                role: "Rust Lead".into(),
                jd_text: long_jd,
                source_url: Some("https://example.com/jobs/1".into()), // duplicates setup_test_db app
            }))
            .await;
        assert_eq!(added.is_error, Some(false));
        let added_json = added.structured_content.unwrap();
        let new_app_id = added_json["application"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let warnings = added_json["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 2, "expected INTAKE-5 and INTAKE-6 warnings");

        // update_application_status passing & failing
        let upd = server
            .update_application_status(Parameters(UpdateApplicationStatusParams {
                application_id: new_app_id.clone(),
                status: "interview".into(),
            }))
            .await;
        assert_eq!(upd.is_error, Some(false));
        assert_eq!(upd.structured_content.unwrap()["status"], "interview");

        let bad_status = server
            .update_application_status(Parameters(UpdateApplicationStatusParams {
                application_id: app.id.clone(),
                status: "invalid_status".into(),
            }))
            .await;
        assert_eq!(bad_status.is_error, Some(true));
        assert_eq!(
            bad_status.structured_content.unwrap()["code"],
            "INVALID_ARGUMENT"
        );

        // list_applications with status filter and limit
        let filtered = server
            .list_applications(Parameters(ListApplicationsParams {
                status: Some("interview".into()),
                limit: Some(5),
            }))
            .await;
        assert_eq!(filtered.is_error, Some(false));
        let apps = filtered.structured_content.unwrap()["applications"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0]["id"], new_app_id);

        // list_applications with invalid status fails
        let bad_filter = server
            .list_applications(Parameters(ListApplicationsParams {
                status: Some("nope".into()),
                limit: None,
            }))
            .await;
        assert_eq!(bad_filter.is_error, Some(true));
        assert_eq!(
            bad_filter.structured_content.unwrap()["code"],
            "INVALID_ARGUMENT"
        );
    }
}
