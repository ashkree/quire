//! Backend agent helpers for the 3-step Create Application Kit flow (INV-1, INV-9, AGENT-2, D-037).
//!
//! 1. [`extract_application_details`]: extracts structured application fields from a rough job note
//!    using the configured `claude` or `agy` runner (no MCP tools needed).
//! 2. [`select_kit_content`]: runs the configured runner with read-only `quire --mcp` to produce a
//!    validated [`Selection`] and warnings without rendering a PDF or inserting a draft artifact.
//! 3. [`tweak_kit_selection`]: refines an existing [`Selection`] according to a user instruction
//!    with read-only `quire --mcp`, validating the updated selection against the current vault.

use std::time::{Duration, Instant};

use quire_core::sqlx::SqlitePool;
use quire_core::{
    parse_selection_from_value, validate, QuirePaths, Selection, Settings, ValidationError,
    VaultSnapshot, Warning, SELECTION_SCHEMA_JSON,
};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

use crate::agy::{extract_structured_json, strip_markdown_json_fence};
use crate::claude::SYSTEM_PROMPT;
use crate::process::{
    build_mcp_config, resolve_configured_runner, resolve_quire_bin,
    run_command_with_cancel_and_timeout, stage_agy_workspace,
};
use crate::AgentError;

/// Read-only MCP arguments (no `--allow-vault-writes`).
const KIT_READONLY_MCP_ARGS: &[&str] = &["--mcp"];

/// Read-only MCP tools allowed during kit selection and tweaking (`submit_draft` excluded per INV-1).
const KIT_READONLY_ALLOWED_TOOLS: &str = "\
mcp__quire__get_profile,\
mcp__quire__list_tags,\
mcp__quire__get_vault,\
mcp__quire__get_application";

/// Structured application details extracted from a plain-text or rough job note.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedApplication {
    pub company: String,
    pub role: String,
    pub source_url: Option<String>,
    pub jd_text: String,
}

/// Strict JSON Schema (`additionalProperties: false`) matching [`ExtractedApplication`].
pub const APPLICATION_EXTRACT_SCHEMA_JSON: &str = r#"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "type": "object",
  "additionalProperties": false,
  "required": ["company", "role", "source_url", "jd_text"],
  "properties": {
    "company": { "type": "string" },
    "role": { "type": "string" },
    "source_url": { "type": ["string", "null"] },
    "jd_text": { "type": "string" }
  }
}"#;

/// Validated selection and non-fatal warnings produced by [`select_kit_content`] or
/// [`tweak_kit_selection`] before any PDF render or draft artifact insertion.
#[derive(Debug, Clone)]
pub struct KitSelectionResult {
    pub selection: Selection,
    pub warnings: Vec<Warning>,
    pub runner_name: String,
}

/// Deterministically trim extracted application fields, normalize blank `source_url` to `None`,
/// and fall back `jd_text` to `raw_note.trim()` if the model returned blank text.
pub fn sanitize_extracted_application(
    raw: ExtractedApplication,
    raw_note: &str,
) -> ExtractedApplication {
    let company = raw.company.trim().to_string();
    let role = raw.role.trim().to_string();
    let source_url = raw
        .source_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let jd_trimmed = raw.jd_text.trim();
    let jd_text = if jd_trimmed.is_empty() {
        raw_note.trim().to_string()
    } else {
        jd_trimmed.to_string()
    };

    ExtractedApplication {
        company,
        role,
        source_url,
        jd_text,
    }
}

/// Build the extraction prompt for converting a rough job note into [`ExtractedApplication`].
pub fn build_extract_application_prompt(raw_note: &str) -> String {
    let truncated: String = raw_note.trim().chars().take(50_000).collect();
    format!(
        "Extract the structured job application details from the following job posting or rough note into the required JSON schema.\n\
         - `company`: hiring company name (empty string if truly absent).\n\
         - `role`: target job title / role (empty string if truly absent).\n\
         - `source_url`: job posting URL if present, otherwise null.\n\
         - `jd_text`: clean job description text preserving all requirements, responsibilities, and qualifications.\n\n\
         --- BEGIN JOB NOTE ---\n{truncated}\n--- END JOB NOTE ---"
    )
}

/// Build the read-only selection prompt for [`select_kit_content`].
pub fn build_select_kit_prompt(app_id: &str) -> String {
    format!(
        "Call the read-only Quire MCP tools (`get_application` with application_id \"{app_id}\", \
         `get_profile`, `list_tags`, and `get_vault`) to inspect the job description and career vault.\n\
         Do NOT call `submit_draft` or any write tool, and never attempt to finalise artifacts (INV-1).\n\
         Select the most relevant entries, highlight IDs, and skill IDs, write a concise tailored summary \
         and outreach email, and optionally tailor the phrasing of selected highlights via \
         `entries[].highlight_overrides` (`{{ \"<highlight_id>\": \"<tailored bullet>\" }}`, 1-600 chars) \
         while keeping every bullet anchored to a real `highlight_id`, preserving factual accuracy, and \
         never introducing numbers absent from the vault (VAL-5, D-037). \
         Return ONLY the structured Selection JSON matching the required schema."
    )
}

/// Build the read-only tweak prompt for [`tweak_kit_selection`].
pub fn build_tweak_kit_prompt(
    app_id: &str,
    current: &Selection,
    instruction: &str,
) -> Result<String, AgentError> {
    let current_json = serde_json::to_string_pretty(current)
        .map_err(|e| AgentError::Other(format!("Failed to serialize current selection: {e}")))?;

    Ok(format!(
        "You are refining an existing CV & outreach email selection for application_id \"{app_id}\".\n\
         Call the read-only Quire MCP tools (`get_application` with application_id \"{app_id}\", \
         `get_profile`, `list_tags`, and `get_vault`) as needed to verify valid IDs and vault facts.\n\
         Do NOT call `submit_draft` or any write tool, and never attempt to finalise artifacts (INV-1).\n\
         Apply ONLY the user's requested changes while keeping all untouched parts intact and all IDs valid in the vault. \
         You may optionally tailor phrasing of selected highlights via `entries[].highlight_overrides` \
         (`{{ \"<highlight_id>\": \"<tailored bullet>\" }}`, 1-600 chars) while keeping every bullet anchored to a real \
         `highlight_id`, preserving factual accuracy, and never introducing numbers absent from the vault (VAL-5, D-037). \
         Return ONLY the updated Selection JSON matching the required schema.\n\n\
         --- CURRENT SELECTION JSON ---\n{current_json}\n--- END CURRENT SELECTION JSON ---\n\n\
         --- USER TWEAK INSTRUCTION ---\n{}\n--- END USER TWEAK INSTRUCTION ---",
        instruction.trim()
    ))
}

fn format_validation_errors(errs: &[ValidationError]) -> String {
    errs.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Extract structured application details (`company`, `role`, `source_url`, `jd_text`) from a
/// plain-text or rough job note using the configured `claude` or `agy` runner (AGENT-2, INV-9).
pub async fn extract_application_details(
    raw_note: &str,
    settings: &Settings,
    paths: &QuirePaths,
    cancel: CancellationToken,
) -> Result<ExtractedApplication, AgentError> {
    if raw_note.trim().is_empty() {
        return Err(AgentError::Other("Job note cannot be empty.".to_string()));
    }

    let (cli_path, runner_name) = resolve_configured_runner(paths, settings, None)?;
    let input_chars = raw_note.chars().count();
    let started = Instant::now();

    // Never log raw_note or extracted text; log only runner metadata and input length.
    tracing::info!(
        runner = runner_name,
        input_chars,
        "Starting application detail extraction"
    );

    // AGENT-2: Execute in an isolated empty TempDir (deleted on drop). No MCP needed.
    let temp_dir = TempDir::new().map_err(AgentError::Io)?;
    let prompt = build_extract_application_prompt(raw_note);

    let mut cmd = tokio::process::Command::new(&cli_path);
    cmd.current_dir(temp_dir.path());
    cmd.arg("-p").arg(&prompt);

    if runner_name == "agy" {
        cmd.arg("--dangerously-skip-permissions");
        cmd.arg("--disable-slash-commands");
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema")
            .arg(APPLICATION_EXTRACT_SCHEMA_JSON);
    } else {
        cmd.arg("--permission-mode").arg("dontAsk");
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema")
            .arg(APPLICATION_EXTRACT_SCHEMA_JSON);
        cmd.arg("--max-budget-usd")
            .arg(format!("{:.2}", settings.agent.max_budget_usd));
        if settings.agent.use_bare {
            cmd.arg("--bare");
        }
    }

    if let Some(ref m) = settings.agent.model {
        if !m.trim().is_empty() {
            cmd.arg("--model").arg(m);
        }
    }

    let timeout = Duration::from_secs(settings.agent.timeout_secs);
    let output = run_command_with_cancel_and_timeout(cmd, timeout, cancel, None::<fn()>).await?;

    let stdout_text = String::from_utf8_lossy(&output.stdout);
    let cleaned_stdout = strip_markdown_json_fence(&stdout_text);
    let val: serde_json::Value = serde_json::from_str(cleaned_stdout).map_err(|e| {
        AgentError::ParseError(format!(
            "Failed to parse {runner_name} extraction output as JSON: {e}"
        ))
    })?;

    let structured = extract_structured_json(&val, runner_name)?;
    let raw_app: ExtractedApplication = serde_json::from_value(structured).map_err(|e| {
        AgentError::ParseError(format!(
            "Extracted application JSON did not match ExtractedApplication schema: {e}"
        ))
    })?;

    let sanitized = sanitize_extracted_application(raw_app, raw_note);

    tracing::info!(
        runner = runner_name,
        input_chars,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Completed application detail extraction"
    );

    Ok(sanitized)
}

/// Shared read-only MCP selection runner used by [`select_kit_content`] and [`tweak_kit_selection`].
async fn run_readonly_selection_turn(
    pool: &SqlitePool,
    app_id: &str,
    prompt: &str,
    operation: &'static str,
    settings: &Settings,
    paths: &QuirePaths,
    cancel: CancellationToken,
) -> Result<KitSelectionResult, AgentError> {
    let (cli_path, runner_name) = resolve_configured_runner(paths, settings, None)?;
    let quire_bin = resolve_quire_bin(None);
    let started = Instant::now();

    tracing::info!(
        runner = runner_name,
        application_id = app_id,
        operation,
        "Starting read-only kit selection run"
    );

    // AGENT-2: Execute in an isolated empty TempDir (deleted on drop).
    let temp_dir = TempDir::new().map_err(AgentError::Io)?;

    let mut cmd = tokio::process::Command::new(&cli_path);
    cmd.current_dir(temp_dir.path());
    cmd.arg("-p").arg(prompt);

    if runner_name == "agy" {
        stage_agy_workspace(
            temp_dir.path(),
            &quire_bin,
            SYSTEM_PROMPT,
            KIT_READONLY_MCP_ARGS,
            Some(&paths.data_dir),
        )?;
        cmd.arg("--dangerously-skip-permissions");
        cmd.arg("--disable-slash-commands");
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema").arg(SELECTION_SCHEMA_JSON);
    } else {
        let mcp_config = build_mcp_config(&quire_bin, KIT_READONLY_MCP_ARGS, Some(&paths.data_dir));
        let mcp_config_json = serde_json::to_string(&mcp_config)
            .map_err(|e| AgentError::Other(format!("Failed to serialize MCP config: {e}")))?;

        cmd.arg("--mcp-config").arg(&mcp_config_json);
        cmd.arg("--strict-mcp-config");
        cmd.arg("--allowedTools").arg(KIT_READONLY_ALLOWED_TOOLS);
        cmd.arg("--permission-mode").arg("dontAsk");
        cmd.arg("--append-system-prompt").arg(SYSTEM_PROMPT);
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema").arg(SELECTION_SCHEMA_JSON);
        cmd.arg("--max-budget-usd")
            .arg(format!("{:.2}", settings.agent.max_budget_usd));
        if settings.agent.use_bare {
            cmd.arg("--bare");
        }
    }

    if let Some(ref m) = settings.agent.model {
        if !m.trim().is_empty() {
            cmd.arg("--model").arg(m);
        }
    }

    // Ensure spawned read-only MCP child targets the active Quire data directory.
    cmd.env("QUIRE_DATA_DIR", &paths.data_dir);

    let timeout = Duration::from_secs(settings.agent.timeout_secs);
    let output = run_command_with_cancel_and_timeout(cmd, timeout, cancel, None::<fn()>).await?;

    let stdout_text = String::from_utf8_lossy(&output.stdout);
    let cleaned_stdout = strip_markdown_json_fence(&stdout_text);
    let val: serde_json::Value = serde_json::from_str(cleaned_stdout).map_err(|e| {
        AgentError::ParseError(format!(
            "Failed to parse {runner_name} kit selection output as JSON: {e}"
        ))
    })?;

    let structured = extract_structured_json(&val, runner_name)?;
    let selection = parse_selection_from_value(&structured).map_err(|errs| {
        AgentError::ParseError(format!(
            "Selection schema validation failed: {}",
            format_validation_errors(&errs)
        ))
    })?;

    let snapshot = VaultSnapshot::load(pool).await?;
    let warnings = validate(&selection, &snapshot).map_err(|errs| {
        AgentError::Other(format!(
            "Selection validation failed: {}",
            format_validation_errors(&errs)
        ))
    })?;

    tracing::info!(
        runner = runner_name,
        application_id = app_id,
        operation,
        warning_count = warnings.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Completed read-only kit selection run"
    );

    Ok(KitSelectionResult {
        selection,
        warnings,
        runner_name: runner_name.to_string(),
    })
}

/// Run the configured agent with read-only `quire --mcp` to produce a validated [`Selection`] and
/// warnings for `app_id`, without rendering a PDF or inserting a draft artifact (INV-1, AGENT-2, D-037).
pub async fn select_kit_content(
    pool: &SqlitePool,
    app_id: &str,
    settings: &Settings,
    paths: &QuirePaths,
    cancel: CancellationToken,
) -> Result<KitSelectionResult, AgentError> {
    let trimmed_id = app_id.trim();
    if trimmed_id.is_empty() {
        return Err(AgentError::Other(
            "Application ID cannot be empty.".to_string(),
        ));
    }

    let prompt = build_select_kit_prompt(trimmed_id);
    run_readonly_selection_turn(
        pool,
        trimmed_id,
        &prompt,
        "select_kit_content",
        settings,
        paths,
        cancel,
    )
    .await
}

/// Refine an existing [`Selection`] using the user's tweak `instruction` via read-only `quire --mcp`,
/// returning a newly validated [`Selection`] and warnings without rendering or inserting a draft (INV-1, D-037).
pub async fn tweak_kit_selection(
    pool: &SqlitePool,
    app_id: &str,
    current: &Selection,
    instruction: &str,
    settings: &Settings,
    paths: &QuirePaths,
    cancel: CancellationToken,
) -> Result<KitSelectionResult, AgentError> {
    let trimmed_id = app_id.trim();
    if trimmed_id.is_empty() {
        return Err(AgentError::Other(
            "Application ID cannot be empty.".to_string(),
        ));
    }
    if instruction.trim().is_empty() {
        return Err(AgentError::Other(
            "Tweak instruction cannot be empty.".to_string(),
        ));
    }

    let prompt = build_tweak_kit_prompt(trimmed_id, current, instruction)?;
    run_readonly_selection_turn(
        pool,
        trimmed_id,
        &prompt,
        "tweak_kit_selection",
        settings,
        paths,
        cancel,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use quire_core::{SelectionEmail, SelectionEntry};

    #[test]
    fn test_application_extract_schema_is_valid_json() {
        let parsed: serde_json::Value = serde_json::from_str(APPLICATION_EXTRACT_SCHEMA_JSON)
            .expect("APPLICATION_EXTRACT_SCHEMA_JSON must be valid JSON");
        assert_eq!(parsed["type"], "object");
        assert_eq!(parsed["additionalProperties"], false);
        let required = parsed["required"]
            .as_array()
            .expect("required must be an array");
        let keys: Vec<&str> = required.iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(keys, vec!["company", "role", "source_url", "jd_text"]);
    }

    #[test]
    fn test_sanitize_extracted_application_trims_and_fallbacks() {
        let raw = ExtractedApplication {
            company: "  Acme Corp \n".to_string(),
            role: "\tSenior Rust Engineer  ".to_string(),
            source_url: Some("   ".to_string()),
            jd_text: "  \n ".to_string(),
        };
        let sanitized =
            sanitize_extracted_application(raw, "  Build distributed systems in Rust. ");
        assert_eq!(sanitized.company, "Acme Corp");
        assert_eq!(sanitized.role, "Senior Rust Engineer");
        assert_eq!(sanitized.source_url, None);
        assert_eq!(sanitized.jd_text, "Build distributed systems in Rust.");

        let raw_with_url = ExtractedApplication {
            company: "Acme".to_string(),
            role: "Staff Engineer".to_string(),
            source_url: Some(" https://jobs.example.com/123 ".to_string()),
            jd_text: "  Clean JD body  ".to_string(),
        };
        let sanitized_url = sanitize_extracted_application(raw_with_url, "original note");
        assert_eq!(
            sanitized_url.source_url.as_deref(),
            Some("https://jobs.example.com/123")
        );
        assert_eq!(sanitized_url.jd_text, "Clean JD body");
    }

    #[test]
    fn test_build_select_kit_prompt_includes_app_id_and_readonly_rules() {
        let prompt = build_select_kit_prompt("app-123");
        assert!(prompt.contains("app-123"));
        assert!(prompt.contains("get_application"));
        assert!(prompt.contains("get_profile"));
        assert!(prompt.contains("list_tags"));
        assert!(prompt.contains("get_vault"));
        assert!(prompt.contains("Do NOT call `submit_draft`"));
    }

    #[test]
    fn test_build_tweak_kit_prompt_embeds_selection_and_instruction() {
        let current = Selection {
            summary: "Systems engineer focused on Rust.".to_string(),
            entries: vec![SelectionEntry {
                entry_id: "ent-1".to_string(),
                highlight_ids: vec!["hl-1".to_string()],
                ..Default::default()
            }],
            skill_ids: vec!["sk-1".to_string()],
            email: SelectionEmail {
                subject: "Rust role inquiry".to_string(),
                body: "Hello team, I would love to discuss the role.".to_string(),
            },
        };
        let prompt = build_tweak_kit_prompt(
            "app-456",
            &current,
            "  Focus more on Rust and shorten email ",
        )
        .expect("prompt builds cleanly");
        assert!(prompt.contains("app-456"));
        assert!(prompt.contains("ent-1"));
        assert!(prompt.contains("hl-1"));
        assert!(prompt.contains("Focus more on Rust and shorten email"));
        assert!(prompt.contains("Do NOT call `submit_draft`"));
    }
}
