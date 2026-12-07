//! Tauri v2 IPC command handlers wrapping `quire-core` and `quire-agent` (D-035, INV-1, INV-6).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use quire_agent::{
    autofill_profile_from_text, extract_application_details, run_chat_turn as agent_run_chat_turn,
    select_kit_content as agent_select_kit_content,
    tweak_kit_selection as agent_tweak_kit_selection, AgentRunner, AgyRunner, ChatMessage,
    ChatResponse, ClaudeRunner, ExtractedApplication,
};
use quire_core::sqlx::SqlitePool;
use quire_core::{
    add_profile_link, add_skill, create_application as core_create_application, create_entry,
    create_highlight, data_version, delete_profile_link, delete_skill as core_delete_skill,
    delete_tag as core_delete_tag, embedded_fonts, export_artifact_pdf as core_export_artifact_pdf,
    export_vault_to_toml, fetch_url_text, finalise_artifact_with_export, get_artifact,
    get_default_template, get_entry, get_highlight, get_profile, get_profile_link, get_skill,
    get_template, import_vault_from_toml, list_all_highlights, list_artifacts_for_application,
    list_entries, list_profile_links, list_skills, list_tags,
    list_templates as core_list_templates, new_id, now_rfc3339, render_preview, resolve,
    set_default_template as core_set_default_template, soft_delete_entry, soft_delete_highlight,
    submit_draft, update_application_status as core_update_application_status, update_entry,
    update_highlight, update_profile, update_profile_link, update_skill, update_template,
    upsert_tag as core_upsert_tag, validate, validate_template, Application, ApplicationStatus,
    Artifact, ArtifactState, Entry, Highlight, ImportSummary, NewEntry, NewHighlight,
    NewProfileLink, NewSkill, NewTag, Profile, ProfileInput, ProfileLink, QuirePaths, ResolvedCv,
    Selection, Settings, Skill, SubmitDraftInput, Tag, Template, VaultSnapshot, Warning,
    DEFAULT_TEMPLATE,
};
use serde::{Deserialize, Serialize};
use tauri::State;
use tokio_util::sync::CancellationToken;

use super::normalize_runner;

/// Managed Tauri state shared across all IPC commands.
pub struct AppState {
    pub pool: SqlitePool,
    pub paths: QuirePaths,
    active_runs: Arc<Mutex<HashMap<String, (u64, CancellationToken)>>>,
    wip_lock: Arc<Mutex<()>>,
    next_run_seq: AtomicU64,
}

impl AppState {
    pub fn new(pool: SqlitePool, paths: QuirePaths) -> Self {
        Self {
            pool,
            paths,
            active_runs: Arc::new(Mutex::new(HashMap::new())),
            wip_lock: Arc::new(Mutex::new(())),
            next_run_seq: AtomicU64::new(1),
        }
    }

    /// Register a fresh cancellation token under `key`, cancelling any prior in-flight run with the same key.
    fn register_cancel(&self, key: &str) -> (u64, CancellationToken) {
        let seq = self.next_run_seq.fetch_add(1, Ordering::Relaxed);
        let token = CancellationToken::new();
        if let Ok(mut map) = self.active_runs.lock() {
            if let Some((_, prev)) = map.insert(key.to_string(), (seq, token.clone())) {
                prev.cancel();
            }
        }
        (seq, token)
    }

    /// Remove the cancellation token for `key` if it still matches `seq`.
    fn clear_cancel(&self, key: &str, seq: u64) {
        if let Ok(mut map) = self.active_runs.lock() {
            if map
                .get(key)
                .is_some_and(|(stored_seq, _)| *stored_seq == seq)
            {
                map.remove(key);
            }
        }
    }

    /// Cancel an active run by key, returning `true` if a running task was signalled.
    fn cancel(&self, key: &str) -> bool {
        if let Ok(mut map) = self.active_runs.lock() {
            if let Some((_, token)) = map.remove(key) {
                token.cancel();
                return true;
            }
        }
        false
    }
}

// ---------------------------------------------------------------------------
// IPC DTOs matching `ui/src/lib/types.ts`
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct VaultBundle {
    pub profile: Option<Profile>,
    pub links: Vec<ProfileLink>,
    pub entries: Vec<Entry>,
    pub highlights: Vec<Highlight>,
    pub skills: Vec<Skill>,
    pub tags: Vec<Tag>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewApplicationInput {
    pub company: String,
    pub role: String,
    pub source_url: Option<String>,
    pub jd_text: String,
    pub status: Option<ApplicationStatus>,
}

/// Artifact metadata without `pdf_bytes` to keep IPC payloads lightweight.
#[derive(Debug, Clone, Serialize)]
pub struct ArtifactDto {
    pub id: String,
    pub application_id: String,
    pub version: i64,
    pub state: ArtifactState,
    pub selection_json: String,
    pub resolved_json: String,
    pub template_id: Option<String>,
    pub template_source: String,
    pub template_sha256: String,
    pub typst_version: String,
    pub quire_version: String,
    pub pdf_sha256: String,
    pub page_count: i64,
    pub warnings_json: String,
    pub email_subject: Option<String>,
    pub email_body: Option<String>,
    pub created_by: String,
    pub run_id: Option<String>,
    pub created_at: String,
    pub finalised_at: Option<String>,
}

impl From<Artifact> for ArtifactDto {
    fn from(a: Artifact) -> Self {
        Self {
            id: a.id,
            application_id: a.application_id,
            version: a.version,
            state: a.state,
            selection_json: a.selection_json,
            resolved_json: a.resolved_json,
            template_id: a.template_id,
            template_source: a.template_source,
            template_sha256: a.template_sha256,
            typst_version: a.typst_version,
            quire_version: a.quire_version,
            pdf_sha256: a.pdf_sha256,
            page_count: a.page_count,
            warnings_json: a.warnings_json,
            email_subject: a.email_subject,
            email_body: a.email_body,
            created_by: a.created_by,
            run_id: a.run_id,
            created_at: a.created_at,
            finalised_at: a.finalised_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct KitSelectionDto {
    pub selection: Selection,
    pub warnings: Vec<Warning>,
    pub runner_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub data_dir: String,
    pub config_dir: String,
    pub checks: Vec<DoctorCheck>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportSummaryDto {
    pub profile_updated: bool,
    pub links_count: usize,
    pub tags_count: usize,
    pub skills_count: usize,
    pub entries_count: usize,
    pub highlights_count: usize,
}

impl From<ImportSummary> for ImportSummaryDto {
    fn from(s: ImportSummary) -> Self {
        Self {
            profile_updated: s.profile_updated,
            links_count: s.links_count,
            tags_count: s.tags_count,
            skills_count: s.skills_count,
            entries_count: s.entries_count,
            highlights_count: s.highlights_count,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewResultDto {
    pub page_previews: Vec<String>,
    pub page_count: u32,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FinaliseDto {
    pub artifact: ArtifactDto,
    pub exported_path: Option<String>,
    pub export_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunnerHealthDto {
    pub runner: String,
    pub available: bool,
    pub resolved_path: Option<String>,
    pub version: Option<String>,
    pub mcp_installed: bool,
    pub rate_limited: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunnersStatusDto {
    pub claude: RunnerHealthDto,
    pub agy: RunnerHealthDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunnerUsageDto {
    pub runner: String,
    pub runs_today: u64,
    pub runs_7d: u64,
    pub runs_total: u64,
    pub cost_today_usd: f64,
    pub cost_7d_usd: f64,
    pub cost_total_usd: f64,
    pub max_budget_usd: f64,
    pub last_run_at: Option<String>,
    pub last_state: Option<String>,
    pub last_error: Option<String>,
    pub is_rate_limited: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunnersUsageDto {
    pub claude: RunnerUsageDto,
    pub agy: RunnerUsageDto,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallMcpResultDto {
    pub runner: String,
    pub summary: String,
    pub config_path: Option<String>,
}

/// Work-in-progress Application Kit saved from the 3-step Create flow (task #30).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WipKitDto {
    pub id: String,
    pub application_id: Option<String>,
    pub step: u8,
    pub company: String,
    pub role: String,
    pub source_url: String,
    pub jd_text: String,
    pub template_id: Option<String>,
    pub selection: Option<serde_json::Value>,
    pub updated_at: String,
}

// ---------------------------------------------------------------------------
// Vault & Profile Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn get_vault(state: State<'_, AppState>) -> Result<VaultBundle, String> {
    let profile = get_profile(&state.pool).await.map_err(|e| e.to_string())?;
    let links = list_profile_links(&state.pool)
        .await
        .map_err(|e| e.to_string())?;
    let entries = list_entries(&state.pool, true)
        .await
        .map_err(|e| e.to_string())?;
    let highlights = list_all_highlights(&state.pool, true)
        .await
        .map_err(|e| e.to_string())?;
    let skills = list_skills(&state.pool).await.map_err(|e| e.to_string())?;
    let tags = list_tags(&state.pool).await.map_err(|e| e.to_string())?;

    Ok(VaultBundle {
        profile,
        links,
        entries,
        highlights,
        skills,
        tags,
    })
}

#[tauri::command]
pub async fn save_profile(
    state: State<'_, AppState>,
    input: ProfileInput,
) -> Result<Profile, String> {
    update_profile(&state.pool, &input)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn upsert_link(
    state: State<'_, AppState>,
    input: NewProfileLink,
) -> Result<ProfileLink, String> {
    if let Some(ref id) = input.id {
        if let Some(existing) = get_profile_link(&state.pool, id)
            .await
            .map_err(|e| e.to_string())?
        {
            let updated = ProfileLink {
                id: existing.id,
                label: input.label,
                url: input.url,
                sort_order: input.sort_order.unwrap_or(existing.sort_order),
            };
            return update_profile_link(&state.pool, &updated)
                .await
                .map_err(|e| e.to_string());
        }
    }
    add_profile_link(&state.pool, &input)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_link(state: State<'_, AppState>, id: String) -> Result<(), String> {
    delete_profile_link(&state.pool, &id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn upsert_entry(state: State<'_, AppState>, input: NewEntry) -> Result<Entry, String> {
    if let Some(ref id) = input.id {
        if let Some(existing) = get_entry(&state.pool, id)
            .await
            .map_err(|e| e.to_string())?
        {
            let updated = Entry {
                id: existing.id,
                kind: input.kind,
                title: input.title,
                organisation: input.organisation,
                location: input.location,
                url: input.url,
                description: input.description,
                start_month: input.start_month,
                end_month: input.end_month,
                sort_order: input.sort_order.unwrap_or(existing.sort_order),
                archived_at: input.archived_at.or(existing.archived_at),
                updated_at: existing.updated_at,
            };
            return update_entry(&state.pool, &updated)
                .await
                .map_err(|e| e.to_string());
        }
    }
    create_entry(&state.pool, &input)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn archive_entry(state: State<'_, AppState>, id: String) -> Result<(), String> {
    soft_delete_entry(&state.pool, &id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn upsert_highlight(
    state: State<'_, AppState>,
    input: NewHighlight,
) -> Result<Highlight, String> {
    if let Some(ref id) = input.id {
        if let Some(existing) = get_highlight(&state.pool, id)
            .await
            .map_err(|e| e.to_string())?
        {
            let updated = Highlight {
                id: existing.id,
                entry_id: input.entry_id,
                body: input.body,
                sort_order: input.sort_order.unwrap_or(existing.sort_order),
                archived_at: input.archived_at.or(existing.archived_at),
                updated_at: existing.updated_at,
            };
            return update_highlight(&state.pool, &updated)
                .await
                .map_err(|e| e.to_string());
        }
    }
    create_highlight(&state.pool, &input)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn archive_highlight(state: State<'_, AppState>, id: String) -> Result<(), String> {
    soft_delete_highlight(&state.pool, &id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn upsert_skill(state: State<'_, AppState>, input: NewSkill) -> Result<Skill, String> {
    if let Some(ref id) = input.id {
        if let Some(existing) = get_skill(&state.pool, id)
            .await
            .map_err(|e| e.to_string())?
        {
            let updated = Skill {
                id: existing.id,
                name: input.name,
                category: input.category,
                sort_order: input.sort_order.unwrap_or(existing.sort_order),
            };
            return update_skill(&state.pool, &updated)
                .await
                .map_err(|e| e.to_string());
        }
    }
    add_skill(
        &state.pool,
        &input.name,
        input.category.as_deref(),
        input.sort_order.unwrap_or(0),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_skill(state: State<'_, AppState>, id: String) -> Result<(), String> {
    core_delete_skill(&state.pool, &id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn upsert_tag(state: State<'_, AppState>, input: NewTag) -> Result<Tag, String> {
    let raw_slug = if input.slug.trim().is_empty() {
        input.label.as_str()
    } else {
        input.slug.as_str()
    };
    core_upsert_tag(&state.pool, raw_slug, Some(&input.label))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_tag(state: State<'_, AppState>, id: String) -> Result<(), String> {
    core_delete_tag(&state.pool, &id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_vault_toml(
    state: State<'_, AppState>,
    toml_str: String,
) -> Result<ImportSummaryDto, String> {
    import_vault_from_toml(&state.pool, &toml_str)
        .await
        .map(ImportSummaryDto::from)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_vault_toml(state: State<'_, AppState>) -> Result<String, String> {
    export_vault_to_toml(&state.pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn autofill_profile(
    state: State<'_, AppState>,
    resume_text: String,
) -> Result<ImportSummaryDto, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let (seq, cancel) = state.register_cancel("autofill");
    let res = autofill_profile_from_text(
        &state.pool,
        &state.paths,
        &settings,
        None,
        &resume_text,
        cancel,
    )
    .await;
    state.clear_cancel("autofill", seq);
    res.map(ImportSummaryDto::from).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Applications & Artifacts Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn list_applications(state: State<'_, AppState>) -> Result<Vec<Application>, String> {
    sqlx::query_as::<_, Application>(
        "SELECT id, company, role, source_url, jd_text, jd_fetched_at, status, created_at, updated_at \
         FROM applications ORDER BY updated_at DESC, created_at DESC",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_application(
    state: State<'_, AppState>,
    input: NewApplicationInput,
) -> Result<Application, String> {
    let app = core_create_application(
        &state.pool,
        &input.company,
        &input.role,
        &input.jd_text,
        input.source_url.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;

    if let Some(status) = input.status {
        if status != ApplicationStatus::New {
            return core_update_application_status(&state.pool, &app.id, status.as_str())
                .await
                .map_err(|e| e.to_string());
        }
    }

    Ok(app)
}

#[tauri::command]
pub async fn update_application_status(
    state: State<'_, AppState>,
    id: String,
    status: ApplicationStatus,
) -> Result<Application, String> {
    core_update_application_status(&state.pool, &id, status.as_str())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn fetch_job_url(state: State<'_, AppState>, url: String) -> Result<String, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    fetch_url_text(&url, settings.intake.use_jina)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_artifacts(
    state: State<'_, AppState>,
    application_id: Option<String>,
) -> Result<Vec<ArtifactDto>, String> {
    let artifacts = match application_id {
        Some(app_id) if !app_id.trim().is_empty() => {
            list_artifacts_for_application(&state.pool, &app_id)
                .await
                .map_err(|e| e.to_string())?
        }
        _ => sqlx::query_as::<_, Artifact>(
            "SELECT id, application_id, version, state, selection_json, resolved_json, \
             template_id, template_source, template_sha256, typst_version, quire_version, \
             pdf_bytes, pdf_sha256, page_count, warnings_json, email_subject, email_body, \
             created_by, run_id, created_at, finalised_at \
             FROM artifacts ORDER BY created_at DESC, version DESC",
        )
        .fetch_all(&state.pool)
        .await
        .map_err(|e| e.to_string())?,
    };

    Ok(artifacts.into_iter().map(ArtifactDto::from).collect())
}

// ---------------------------------------------------------------------------
// Templates Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn list_templates(state: State<'_, AppState>) -> Result<Vec<Template>, String> {
    core_list_templates(&state.pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_template(
    state: State<'_, AppState>,
    id: String,
    typst_source: String,
    page_target: i64,
) -> Result<Template, String> {
    // RENDER-3: Validate template compiles before saving.
    validate_template(&typst_source).map_err(|e| e.to_string())?;
    update_template(&state.pool, &id, page_target, &typst_source)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_default_template(state: State<'_, AppState>, id: String) -> Result<(), String> {
    core_set_default_template(&state.pool, &id)
        .await
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Settings & Driver Switcher Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    Settings::load(&state.paths).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_settings(
    state: State<'_, AppState>,
    mut settings: Settings,
) -> Result<Settings, String> {
    // Preserve raw_doc and unknown keys from disk (SET-1).
    let mut existing = Settings::load(&state.paths).unwrap_or_default();
    settings.agent.runner = normalize_runner(&settings.agent.runner).to_string();
    existing.agent = settings.agent;
    existing.intake = settings.intake;
    existing.export = settings.export;
    existing.save(&state.paths).map_err(|e| e.to_string())?;
    Ok(existing)
}

#[tauri::command]
pub async fn set_active_runner(
    state: State<'_, AppState>,
    runner: String,
) -> Result<Settings, String> {
    let normalized = normalize_runner(&runner).to_string();
    let mut settings = Settings::load(&state.paths).unwrap_or_default();
    settings.agent.runner = normalized;
    settings.save(&state.paths).map_err(|e| e.to_string())?;
    Ok(settings)
}

// ---------------------------------------------------------------------------
// 3-Step Kit Flow, Deterministic Render/Finalise & Chat Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn extract_application(
    state: State<'_, AppState>,
    raw_note: String,
) -> Result<ExtractedApplication, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let (seq, cancel) = state.register_cancel("extract_application");
    let res = extract_application_details(&raw_note, &settings, &state.paths, cancel).await;
    state.clear_cancel("extract_application", seq);
    res.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn select_kit_content(
    state: State<'_, AppState>,
    application_id: String,
) -> Result<KitSelectionDto, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let (seq, cancel) = state.register_cancel("select_kit_content");
    let res = agent_select_kit_content(
        &state.pool,
        &application_id,
        &settings,
        &state.paths,
        cancel,
    )
    .await;
    state.clear_cancel("select_kit_content", seq);
    res.map(|r| KitSelectionDto {
        selection: r.selection,
        warnings: r.warnings,
        runner_name: r.runner_name,
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tweak_kit_selection(
    state: State<'_, AppState>,
    application_id: String,
    current: Selection,
    instruction: String,
) -> Result<KitSelectionDto, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let (seq, cancel) = state.register_cancel("tweak_kit_selection");
    let res = agent_tweak_kit_selection(
        &state.pool,
        &application_id,
        &current,
        &instruction,
        &settings,
        &state.paths,
        cancel,
    )
    .await;
    state.clear_cancel("tweak_kit_selection", seq);
    res.map(|r| KitSelectionDto {
        selection: r.selection,
        warnings: r.warnings,
        runner_name: r.runner_name,
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn preview_selection(
    state: State<'_, AppState>,
    selection: Selection,
    template_id: Option<String>,
) -> Result<PreviewResultDto, String> {
    let (template_source, page_target) = match template_id {
        Some(ref id) if !id.trim().is_empty() => {
            let tmpl = get_template(&state.pool, id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Template '{id}' not found"))?;
            (tmpl.typst_source, tmpl.page_target)
        }
        _ => match get_default_template(&state.pool)
            .await
            .map_err(|e| e.to_string())?
        {
            Some(tmpl) => (tmpl.typst_source, tmpl.page_target),
            None => (DEFAULT_TEMPLATE.to_string(), 1),
        },
    };

    let snapshot = VaultSnapshot::load(&state.pool)
        .await
        .map_err(|e| e.to_string())?;
    let mut warnings = validate(&selection, &snapshot).map_err(|errs| {
        errs.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })?;

    let resolved_cv = resolve(&selection, &snapshot);

    // Offload CPU-bound Typst preview rendering onto a blocking thread (GUI-8).
    let png_pages =
        tokio::task::spawn_blocking(move || render_preview(&template_source, &resolved_cv))
            .await
            .map_err(|e| format!("Preview task failed: {e}"))?
            .map_err(|e| e.to_string())?;

    let page_count = png_pages.len() as u32;
    if page_count > page_target as u32 {
        warnings.push(Warning {
            code: "OVER_PAGE_TARGET".to_string(),
            message: format!(
                "Rendered CV has {page_count} pages, exceeding template page target of {page_target}"
            ),
        });
    }

    let page_previews = png_pages.iter().map(|b| png_data_uri(b)).collect();
    Ok(PreviewResultDto {
        page_previews,
        page_count,
        warnings,
    })
}

#[tauri::command]
pub async fn save_draft(
    state: State<'_, AppState>,
    application_id: String,
    selection: Selection,
    template_id: Option<String>,
) -> Result<ArtifactDto, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let created_by = normalize_runner(&settings.agent.runner).to_string();
    let res = submit_draft(
        &state.pool,
        SubmitDraftInput {
            application_id,
            selection,
            template_id,
            created_by,
            run_id: None,
        },
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(ArtifactDto::from(res.artifact))
}

#[tauri::command]
pub async fn render_artifact_preview(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<Vec<String>, String> {
    let artifact = get_artifact(&state.pool, &artifact_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Artifact '{artifact_id}' not found"))?;

    let resolved: ResolvedCv = serde_json::from_str(&artifact.resolved_json)
        .map_err(|e| format!("Failed to parse artifact resolved_json: {e}"))?;
    let template_source = artifact.template_source;

    let png_pages =
        tokio::task::spawn_blocking(move || render_preview(&template_source, &resolved))
            .await
            .map_err(|e| format!("Preview task failed: {e}"))?
            .map_err(|e| e.to_string())?;

    Ok(png_pages.iter().map(|b| png_data_uri(b)).collect())
}

/// User-triggered finalisation of a draft artifact (INV-1: never exposed to agents).
#[tauri::command]
pub async fn finalise_artifact(
    state: State<'_, AppState>,
    artifact_id: String,
) -> Result<FinaliseDto, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let export_dir = settings.export_dir(&state.paths);
    let filename_template = settings.export.filename.clone();

    let res = finalise_artifact_with_export(
        &state.pool,
        &artifact_id,
        Some(&export_dir),
        Some(&filename_template),
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(FinaliseDto {
        artifact: ArtifactDto::from(res.artifact),
        exported_path: res.exported_path.map(|p| p.display().to_string()),
        export_warning: res.export_warning,
    })
}

#[tauri::command]
pub async fn export_artifact_pdf(
    state: State<'_, AppState>,
    artifact_id: String,
    out_path: String,
) -> Result<usize, String> {
    let dest = PathBuf::from(&out_path);
    core_export_artifact_pdf(&state.pool, &artifact_id, &dest)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn run_chat_turn(
    state: State<'_, AppState>,
    history: Vec<ChatMessage>,
    message: String,
) -> Result<ChatResponse, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let (seq, cancel) = state.register_cancel("chat");
    let res = agent_run_chat_turn(&history, &message, &settings, &state.paths, cancel).await;
    state.clear_cancel("chat", seq);
    res.map_err(|e| e.to_string())
}

const MAX_PDF_UPLOAD_BYTES: usize = 15 * 1024 * 1024;
const MAX_EXTRACTED_PDF_CHARS: usize = 50_000;
const PDF_TRUNCATION_NOTICE: &str = "\n\n[Truncated at 50,000 characters]";

#[tauri::command]
pub async fn extract_pdf_text(bytes: Vec<u8>) -> Result<String, String> {
    let byte_len = bytes.len();
    if byte_len == 0 {
        return Err("PDF file is empty.".to_string());
    }
    if byte_len > MAX_PDF_UPLOAD_BYTES {
        return Err(format!(
            "PDF file exceeds the 15 MB upload limit ({:.1} MB).",
            byte_len as f64 / (1024.0 * 1024.0)
        ));
    }

    let raw_text = tokio::task::spawn_blocking(move || pdf_extract::extract_text_from_mem(&bytes))
        .await
        .map_err(|e| format!("PDF extraction task failed: {e}"))?
        .map_err(|e| format!("Could not extract text from PDF: {e}"))?;

    let trimmed = raw_text.trim();
    let total_chars = trimmed.chars().count();
    let (output, truncated) = if total_chars > MAX_EXTRACTED_PDF_CHARS {
        let keep_chars =
            MAX_EXTRACTED_PDF_CHARS.saturating_sub(PDF_TRUNCATION_NOTICE.chars().count());
        let cut_byte = trimmed
            .char_indices()
            .nth(keep_chars)
            .map(|(idx, _)| idx)
            .unwrap_or(trimmed.len());
        (
            format!("{}{}", &trimmed[..cut_byte], PDF_TRUNCATION_NOTICE),
            true,
        )
    } else {
        (trimmed.to_string(), false)
    };

    // Never log extracted file contents; log only byte size and character count.
    tracing::debug!(
        pdf_bytes = byte_len,
        extracted_chars = output.chars().count(),
        truncated,
        "Extracted text from uploaded PDF"
    );

    Ok(output)
}

#[tauri::command]
pub async fn cancel_run(state: State<'_, AppState>, key: String) -> Result<bool, String> {
    Ok(state.cancel(&key))
}

// ---------------------------------------------------------------------------
// Work-in-Progress (WIP) Application Kits (task #30)
// ---------------------------------------------------------------------------

const WIP_KITS_FILENAME: &str = "wip_kits.json";

fn wip_kits_path(data_dir: &Path) -> PathBuf {
    data_dir.join(WIP_KITS_FILENAME)
}

fn read_wip_kits_sync(path: &Path) -> Result<Vec<WipKitDto>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read WIP kits storage: {e}"))?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut kits: Vec<WipKitDto> =
        serde_json::from_str(&raw).map_err(|e| format!("Failed to parse WIP kits storage: {e}"))?;
    kits.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(kits)
}

fn write_wip_kits_atomic_sync(path: &Path, kits: &[WipKitDto]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create data directory for WIP kits: {e}"))?;
    }
    let payload = serde_json::to_string_pretty(kits)
        .map_err(|e| format!("Failed to serialize WIP kits: {e}"))?;

    let tmp_name = format!("wip_kits.{}.tmp", new_id());
    let tmp_path = path
        .parent()
        .map(|p| p.join(&tmp_name))
        .unwrap_or_else(|| PathBuf::from(&tmp_name));

    std::fs::write(&tmp_path, payload.as_bytes())
        .map_err(|e| format!("Failed to write temporary WIP kits file: {e}"))?;

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("Failed to persist WIP kits storage: {err}"));
    }

    Ok(())
}

#[tauri::command]
pub async fn list_wip_kits(state: State<'_, AppState>) -> Result<Vec<WipKitDto>, String> {
    let path = wip_kits_path(&state.paths.data_dir);
    let lock = Arc::clone(&state.wip_lock);
    let kits = tokio::task::spawn_blocking(move || {
        let _guard = lock
            .lock()
            .map_err(|_| "WIP kits lock poisoned".to_string())?;
        read_wip_kits_sync(&path)
    })
    .await
    .map_err(|e| format!("List WIP kits task failed: {e}"))??;

    tracing::debug!(wip_count = kits.len(), "Listed WIP application kits");
    Ok(kits)
}

#[tauri::command]
pub async fn save_wip_kit(
    state: State<'_, AppState>,
    mut kit: WipKitDto,
) -> Result<WipKitDto, String> {
    if kit.id.trim().is_empty() {
        kit.id = new_id();
    } else {
        kit.id = kit.id.trim().to_string();
    }
    kit.step = kit.step.clamp(1, 3);
    kit.updated_at = now_rfc3339();

    let path = wip_kits_path(&state.paths.data_dir);
    let lock = Arc::clone(&state.wip_lock);
    let saved = kit.clone();
    let total_wips = tokio::task::spawn_blocking(move || -> Result<usize, String> {
        let _guard = lock
            .lock()
            .map_err(|_| "WIP kits lock poisoned".to_string())?;
        let mut kits = read_wip_kits_sync(&path)?;
        if let Some(existing) = kits.iter_mut().find(|k| k.id == kit.id) {
            *existing = kit;
        } else {
            kits.push(kit);
        }
        kits.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        write_wip_kits_atomic_sync(&path, &kits)?;
        Ok(kits.len())
    })
    .await
    .map_err(|e| format!("Save WIP kit task failed: {e}"))??;

    // Never log JD, company, role, or selection text; log only IDs and counts.
    tracing::debug!(
        wip_id = %saved.id,
        step = saved.step,
        has_selection = saved.selection.is_some(),
        total_wips,
        "Saved WIP application kit"
    );

    Ok(saved)
}

#[tauri::command]
pub async fn delete_wip_kit(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let target_id = id.trim().to_string();
    if target_id.is_empty() {
        return Ok(false);
    }

    let path = wip_kits_path(&state.paths.data_dir);
    let lock = Arc::clone(&state.wip_lock);
    let id_for_task = target_id.clone();
    let removed = tokio::task::spawn_blocking(move || -> Result<bool, String> {
        let _guard = lock
            .lock()
            .map_err(|_| "WIP kits lock poisoned".to_string())?;
        let mut kits = read_wip_kits_sync(&path)?;
        let before = kits.len();
        kits.retain(|k| k.id != id_for_task);
        let removed = kits.len() < before;
        if removed {
            write_wip_kits_atomic_sync(&path, &kits)?;
        }
        Ok(removed)
    })
    .await
    .map_err(|e| format!("Delete WIP kit task failed: {e}"))??;

    tracing::debug!(wip_id = %target_id, removed, "Deleted WIP application kit");
    Ok(removed)
}

// ---------------------------------------------------------------------------
// Diagnostics Command
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn run_doctor(state: State<'_, AppState>) -> Result<DoctorReport, String> {
    let mut checks = Vec::new();

    // 1. SQLite Vault & data_version
    match data_version(&state.pool).await {
        Ok(v) => checks.push(DoctorCheck {
            name: "SQLite Vault".to_string(),
            ok: true,
            detail: format!(
                "Connected (data_version {v}) at {}",
                state.paths.db_path.display()
            ),
        }),
        Err(e) => checks.push(DoctorCheck {
            name: "SQLite Vault".to_string(),
            ok: false,
            detail: format!("Database query failed: {e}"),
        }),
    }

    // 2. Embedded fonts (INV-7, RENDER-4)
    let fonts = embedded_fonts();
    let fonts_ok = fonts.iter().all(|f| !f.is_empty());
    checks.push(DoctorCheck {
        name: "Embedded Fonts".to_string(),
        ok: fonts_ok,
        detail: if fonts_ok {
            "4 Noto Sans variants embedded (Regular, Bold, Italic, BoldItalic)".to_string()
        } else {
            "Missing embedded font bytes".to_string()
        },
    });

    // 3. Default Typst template (RENDER-3)
    match validate_template(DEFAULT_TEMPLATE) {
        Ok(()) => checks.push(DoctorCheck {
            name: "Embedded Typst".to_string(),
            ok: true,
            detail: "Default template compiles cleanly".to_string(),
        }),
        Err(e) => checks.push(DoctorCheck {
            name: "Embedded Typst".to_string(),
            ok: false,
            detail: format!("Default template compile error: {e}"),
        }),
    }

    // 4. Configured agent runner(s) (AGENT-1, D-028)
    let settings = Settings::load(&state.paths).unwrap_or_default();

    let mut claude_runner = ClaudeRunner::new()
        .with_paths(state.paths.clone())
        .with_settings(settings.clone());
    if let Ok(cli_path) = std::env::var("QUIRE_CLAUDE_PATH") {
        claude_runner = claude_runner.with_cli_path(cli_path);
    }
    match claude_runner.check().await {
        Ok(info) => checks.push(DoctorCheck {
            name: "Claude CLI".to_string(),
            ok: true,
            detail: format!("Found {} ({}) at {}", info.name, info.version, info.path),
        }),
        Err(e) => checks.push(DoctorCheck {
            name: "Claude CLI".to_string(),
            ok: false,
            detail: e.to_string(),
        }),
    }

    if settings.agent.runner == "agy" || std::env::var("QUIRE_AGY_PATH").is_ok() {
        let mut agy_runner = AgyRunner::new()
            .with_paths(state.paths.clone())
            .with_settings(settings.clone());
        if let Ok(cli_path) = std::env::var("QUIRE_AGY_PATH") {
            agy_runner = agy_runner.with_cli_path(cli_path);
        }
        match agy_runner.check().await {
            Ok(info) => checks.push(DoctorCheck {
                name: "Antigravity CLI (agy)".to_string(),
                ok: true,
                detail: format!("Found {} ({}) at {}", info.name, info.version, info.path),
            }),
            Err(e) => checks.push(DoctorCheck {
                name: "Antigravity CLI (agy)".to_string(),
                ok: false,
                detail: e.to_string(),
            }),
        }
    }

    let ok = checks.iter().all(|c| c.ok);

    Ok(DoctorReport {
        ok,
        data_dir: state.paths.data_dir.display().to_string(),
        config_dir: state.paths.config_dir.display().to_string(),
        checks,
    })
}

// ---------------------------------------------------------------------------
// Runner Status, Usage & Setup Commands (task #23)
// ---------------------------------------------------------------------------

const RUNNER_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);

struct LatestRunRow {
    started_at: String,
    state: String,
    error: Option<String>,
    stderr_tail: Option<String>,
}

fn looks_like_rate_limit(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "rate limit",
        "rate_limit",
        "ratelimit",
        "quota",
        "429",
        "capacity",
        "overloaded",
        "limit reached",
        "temporarily unavailable",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

fn is_latest_run_rate_limited(state: &str, error: Option<&str>, stderr_tail: Option<&str>) -> bool {
    if matches!(state, "succeeded" | "running" | "cancelled") {
        return false;
    }
    error.is_some_and(looks_like_rate_limit) || stderr_tail.is_some_and(looks_like_rate_limit)
}

fn concise_first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    if line.len() > 240 {
        let mut end = 240;
        while end > 0 && !line.is_char_boundary(end) {
            end -= 1;
        }
        Some(format!("{}...", &line[..end]))
    } else {
        Some(line.to_string())
    }
}

async fn fetch_latest_run(pool: &SqlitePool, runner: &str) -> Result<Option<LatestRunRow>, String> {
    let row = sqlx::query_as::<_, (String, String, Option<String>, Option<String>)>(
        "SELECT started_at, state, error, stderr_tail \
         FROM agent_runs \
         WHERE lower(runner) = ? \
         ORDER BY started_at DESC, id DESC \
         LIMIT 1",
    )
    .bind(runner)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("Failed to query latest run for '{runner}': {e}"))?;

    Ok(
        row.map(|(started_at, state, error, stderr_tail)| LatestRunRow {
            started_at,
            state,
            error,
            stderr_tail,
        }),
    )
}

async fn probe_runner_health(
    pool: &SqlitePool,
    paths: &QuirePaths,
    settings: &Settings,
    runner: &'static str,
) -> Result<RunnerHealthDto, String> {
    let mut normalized_settings = settings.clone();
    if normalized_settings
        .agent
        .claude_path
        .as_deref()
        .is_some_and(|p| p.trim().is_empty())
    {
        normalized_settings.agent.claude_path = None;
    }
    if normalized_settings
        .agent
        .agy_path
        .as_deref()
        .is_some_and(|p| p.trim().is_empty())
    {
        normalized_settings.agent.agy_path = None;
    }

    let paths_owned = paths.clone();
    let resolve_res = tokio::time::timeout(
        RUNNER_PROBE_TIMEOUT,
        tokio::task::spawn_blocking(move || match runner {
            "agy" => {
                let mut r = AgyRunner::new()
                    .with_paths(paths_owned)
                    .with_settings(normalized_settings);
                if let Ok(cli_path) = std::env::var("QUIRE_AGY_PATH") {
                    if !cli_path.trim().is_empty() {
                        r = r.with_cli_path(cli_path);
                    }
                }
                r.resolve_cli_path()
            }
            _ => {
                let mut r = ClaudeRunner::new()
                    .with_paths(paths_owned)
                    .with_settings(normalized_settings);
                if let Ok(cli_path) = std::env::var("QUIRE_CLAUDE_PATH") {
                    if !cli_path.trim().is_empty() {
                        r = r.with_cli_path(cli_path);
                    }
                }
                r.resolve_cli_path()
            }
        }),
    )
    .await;

    let (mut available, mut resolved_path, mut version, mut error) = (false, None, None, None);

    match resolve_res {
        Ok(Ok(Ok(cli_path))) => {
            resolved_path = Some(cli_path.clone());
            let mut cmd = tokio::process::Command::new(&cli_path);
            cmd.arg("--version").kill_on_drop(true);
            match tokio::time::timeout(RUNNER_PROBE_TIMEOUT, cmd.output()).await {
                Ok(Ok(output)) if output.status.success() => {
                    available = true;
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    version = concise_first_line(&stdout).or_else(|| concise_first_line(&stderr));
                }
                Ok(Ok(output)) => {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let detail = concise_first_line(&stderr)
                        .unwrap_or_else(|| format!("exited with {:?}", output.status.code()));
                    error = Some(format!("'{cli_path} --version' failed: {detail}"));
                }
                Ok(Err(e)) => {
                    error = Some(format!("Failed to execute '{cli_path} --version': {e}"));
                }
                Err(_) => {
                    error = Some(format!(
                        "Timed out waiting for '{runner} --version' ({}s)",
                        RUNNER_PROBE_TIMEOUT.as_secs()
                    ));
                }
            }
        }
        Ok(Ok(Err(e))) => {
            error = concise_first_line(&e.to_string()).or_else(|| Some(e.to_string()));
        }
        Ok(Err(join_err)) => {
            error = Some(format!("Runner probe task failed: {join_err}"));
        }
        Err(_) => {
            error = Some(format!(
                "Timed out locating '{runner}' binary ({}s)",
                RUNNER_PROBE_TIMEOUT.as_secs()
            ));
        }
    }

    let mcp_installed = crate::is_mcp_installed_for_runner(runner);
    let latest_run = fetch_latest_run(pool, runner).await?;
    let rate_limited = latest_run.as_ref().is_some_and(|r| {
        is_latest_run_rate_limited(&r.state, r.error.as_deref(), r.stderr_tail.as_deref())
    });

    if error.is_none() && rate_limited {
        error = latest_run
            .as_ref()
            .and_then(|r| r.error.as_deref())
            .and_then(concise_first_line)
            .or_else(|| Some("Rate limit or quota reached on latest run".to_string()));
    }

    Ok(RunnerHealthDto {
        runner: runner.to_string(),
        available,
        resolved_path,
        version,
        mcp_installed,
        rate_limited,
        error,
    })
}

async fn query_runner_usage(
    pool: &SqlitePool,
    runner: &'static str,
    max_budget_usd: f64,
) -> Result<RunnerUsageDto, String> {
    let (runs_today, runs_7d, runs_total, cost_today_usd, cost_7d_usd, cost_total_usd) =
        sqlx::query_as::<_, (i64, i64, i64, f64, f64, f64)>(
            "SELECT \
                 COALESCE(SUM(CASE WHEN substr(started_at, 1, 10) = date('now') THEN 1 ELSE 0 END), 0), \
                 COALESCE(SUM(CASE WHEN julianday(started_at) >= julianday('now', '-7 days') THEN 1 ELSE 0 END), 0), \
                 COUNT(*), \
                 COALESCE(SUM(CASE WHEN substr(started_at, 1, 10) = date('now') THEN COALESCE(cost_usd, 0.0) ELSE 0.0 END), 0.0), \
                 COALESCE(SUM(CASE WHEN julianday(started_at) >= julianday('now', '-7 days') THEN COALESCE(cost_usd, 0.0) ELSE 0.0 END), 0.0), \
                 COALESCE(SUM(COALESCE(cost_usd, 0.0)), 0.0) \
             FROM agent_runs \
             WHERE lower(runner) = ?",
        )
        .bind(runner)
        .fetch_one(pool)
        .await
        .map_err(|e| format!("Failed to query runner usage stats for '{runner}': {e}"))?;

    let latest = fetch_latest_run(pool, runner).await?;
    let is_rate_limited = latest.as_ref().is_some_and(|r| {
        is_latest_run_rate_limited(&r.state, r.error.as_deref(), r.stderr_tail.as_deref())
    });

    Ok(RunnerUsageDto {
        runner: runner.to_string(),
        runs_today: runs_today.max(0) as u64,
        runs_7d: runs_7d.max(0) as u64,
        runs_total: runs_total.max(0) as u64,
        cost_today_usd,
        cost_7d_usd,
        cost_total_usd,
        max_budget_usd,
        last_run_at: latest.as_ref().map(|r| r.started_at.clone()),
        last_state: latest.as_ref().map(|r| r.state.clone()),
        last_error: latest
            .as_ref()
            .and_then(|r| r.error.as_deref())
            .and_then(concise_first_line),
        is_rate_limited,
    })
}

#[tauri::command]
pub async fn check_runners_status(state: State<'_, AppState>) -> Result<RunnersStatusDto, String> {
    let settings = Settings::load(&state.paths).unwrap_or_default();
    let (claude_res, agy_res) = tokio::join!(
        probe_runner_health(&state.pool, &state.paths, &settings, "claude"),
        probe_runner_health(&state.pool, &state.paths, &settings, "agy"),
    );

    let claude = claude_res?;
    let agy = agy_res?;

    tracing::debug!(
        claude_available = claude.available,
        claude_mcp = claude.mcp_installed,
        claude_rate_limited = claude.rate_limited,
        agy_available = agy.available,
        agy_mcp = agy.mcp_installed,
        agy_rate_limited = agy.rate_limited,
        "Checked runner status"
    );

    Ok(RunnersStatusDto { claude, agy })
}

#[tauri::command]
pub async fn get_runner_usage_stats(state: State<'_, AppState>) -> Result<RunnersUsageDto, String> {
    let max_budget_usd = Settings::load(&state.paths)
        .unwrap_or_default()
        .agent
        .max_budget_usd;

    let (claude_res, agy_res) = tokio::join!(
        query_runner_usage(&state.pool, "claude", max_budget_usd),
        query_runner_usage(&state.pool, "agy", max_budget_usd),
    );

    let claude = claude_res?;
    let agy = agy_res?;

    tracing::debug!(
        claude_runs_total = claude.runs_total,
        agy_runs_total = agy.runs_total,
        "Fetched runner usage stats"
    );

    Ok(RunnersUsageDto { claude, agy })
}

#[tauri::command]
pub async fn install_mcp_for_runner(runner: String) -> Result<InstallMcpResultDto, String> {
    let normalized = runner.trim().to_ascii_lowercase();
    let target_for_task = normalized.clone();

    let (exe_str, results) =
        tokio::task::spawn_blocking(move || crate::install_mcp_for_target(&target_for_task))
            .await
            .map_err(|e| format!("MCP installation task failed: {e}"))?
            .map_err(|(_code, msg)| msg)?;

    let summary = results
        .iter()
        .map(|item| crate::format_install_outcome(&item.outcome, &exe_str))
        .collect::<Vec<_>>()
        .join("\n");

    let config_path = match results.as_slice() {
        [] => None,
        [single] => Some(single.path.display().to_string()),
        many => Some(
            many.iter()
                .map(|item| item.path.display().to_string())
                .collect::<Vec<_>>()
                .join(", "),
        ),
    };

    tracing::info!(
        runner = %normalized,
        targets_updated = results.len(),
        "Installed Quire MCP configuration via GUI"
    );

    Ok(InstallMcpResultDto {
        runner: normalized,
        summary,
        config_path,
    })
}

// ---------------------------------------------------------------------------
// Helpers (RENDER-7 PNG Data-URI encoding without extra dependencies)
// ---------------------------------------------------------------------------

const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encode bytes as standard Base64.
pub fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(BASE64_TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64_TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(BASE64_TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Format PNG bytes into a base64 Data-URI for rendering in an `<img>` tag (RENDER-7).
pub fn png_data_uri(png_bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", encode_base64(png_bytes))
}
