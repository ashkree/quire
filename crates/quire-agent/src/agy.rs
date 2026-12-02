//! Antigravity (`agy`) runner implementing `AgentRunner` (D-028, superseding D-008).

use std::collections::HashMap;
use std::path::PathBuf;

use quire_core::{QuirePaths, Settings, SELECTION_SCHEMA_JSON};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::claude::SYSTEM_PROMPT;
use crate::process::{resolve_quire_bin, run_command_with_cancel_and_timeout, stage_agy_workspace};
use crate::{AgentError, AgentRunner, RunEvent, RunOutcome, RunRequest, RunnerInfo};

/// Extract structured JSON output from an agent CLI JSON response envelope or direct schema payload.
pub fn extract_structured_json(
    val: &serde_json::Value,
    runner_label: &str,
) -> Result<serde_json::Value, AgentError> {
    if val
        .get("is_error")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let err_msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .or_else(|| val.get("result").and_then(|v| v.as_str()))
            .or_else(|| val.get("message").and_then(|v| v.as_str()))
            .unwrap_or("Agent reported an error");
        return Err(AgentError::AgentReportedError(err_msg.to_string()));
    }

    if let Some(structured) = val.get("structured_output") {
        if !structured.is_null() {
            return Ok(structured.clone());
        }
    }

    for field in ["response", "result", "output", "content"] {
        if let Some(candidate) = val.get(field) {
            if candidate.is_object() {
                return Ok(candidate.clone());
            }
            if let Some(s) = candidate.as_str() {
                let trimmed = strip_markdown_json_fence(s);
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) {
                    if parsed.is_object() {
                        return Ok(parsed);
                    }
                }
            }
        }
    }

    // Direct schema object output (when CLI prints the schema-validated object directly)
    if let Some(obj) = val.as_object() {
        let is_selection = obj.contains_key("summary") && obj.contains_key("entries");
        let is_vault = obj.contains_key("profile") && obj.contains_key("entries");
        let is_extracted_app =
            obj.contains_key("company") && obj.contains_key("role") && obj.contains_key("jd_text");
        if is_selection || is_vault || is_extracted_app {
            return Ok(val.clone());
        }
    }

    Err(AgentError::MissingStructuredOutput(format!(
        "{runner_label} response JSON does not contain 'structured_output'"
    )))
}

/// Strip optional ```json ... ``` markdown fences around JSON strings.
pub fn strip_markdown_json_fence(s: &str) -> &str {
    let trimmed = s.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim_end_matches("```").trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim_end_matches("```").trim()
    } else {
        trimmed
    }
}

/// Agent runner implementation that drives the Antigravity (`agy`) CLI (D-028).
#[derive(Debug, Clone, Default)]
pub struct AgyRunner {
    /// Explicit path to `agy` binary (overrides settings resolution).
    pub cli_path: Option<String>,
    /// Explicit path to `quire` binary for MCP config (overrides `current_exe()`).
    pub quire_bin_path: Option<PathBuf>,
    /// Quire filesystem paths.
    pub paths: Option<QuirePaths>,
    /// Quire application settings.
    pub settings: Option<Settings>,
    /// Environment variables to pass to the spawned process.
    pub env_vars: HashMap<String, String>,
}

impl AgyRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_cli_path(mut self, path: impl Into<String>) -> Self {
        self.cli_path = Some(path.into());
        self
    }

    pub fn with_quire_bin(mut self, path: impl Into<PathBuf>) -> Self {
        self.quire_bin_path = Some(path.into());
        self
    }

    pub fn with_paths(mut self, paths: QuirePaths) -> Self {
        self.paths = Some(paths);
        self
    }

    pub fn with_settings(mut self, settings: Settings) -> Self {
        self.settings = Some(settings);
        self
    }

    pub fn with_env(mut self, key: impl Into<String>, val: impl Into<String>) -> Self {
        self.env_vars.insert(key.into(), val.into());
        self
    }

    /// Resolve `agy` CLI binary path:
    /// Check `self.cli_path`, then `QUIRE_AGY_PATH`, then `settings.agent.agy_path`,
    /// then run `$SHELL -lc 'command -v agy'` and save the discovered path to `settings.toml`.
    pub fn resolve_cli_path(&self) -> Result<String, AgentError> {
        if let Some(ref path) = self.cli_path {
            return Ok(path.clone());
        }

        if let Ok(env_path) = std::env::var("QUIRE_AGY_PATH") {
            let trimmed = env_path.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }

        if let Some(ref settings) = self.settings {
            if let Some(ref path) = settings.agent.agy_path {
                if !path.trim().is_empty() {
                    return Ok(path.clone());
                }
            }
        }

        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let output = std::process::Command::new(shell)
            .args(["-lc", "command -v agy"])
            .output();

        match output {
            Ok(out) if out.status.success() => {
                let resolved = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !resolved.is_empty() {
                    if let (Some(s), Some(p)) = (&self.settings, &self.paths) {
                        let mut updated = s.clone();
                        updated.agent.agy_path = Some(resolved.clone());
                        let _ = updated.save(p);
                    }
                    Ok(resolved)
                } else {
                    Err(AgentError::CliNotFound(
                        "Login shell command 'command -v agy' returned empty path. Please install Antigravity CLI (agy) or configure agent.agy_path in settings.toml.".into(),
                    ))
                }
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                Err(AgentError::CliNotFound(format!(
                    "Failed to find 'agy' CLI binary via login shell: {}. Please install Antigravity CLI (agy) or configure agent.agy_path in settings.toml.",
                    stderr.trim()
                )))
            }
            Err(e) => Err(AgentError::CliNotFound(format!(
                "Failed to spawn login shell to find 'agy': {}",
                e
            ))),
        }
    }

    /// Stage workspace `AGENTS.md` and `.agents/plugins/quire/mcp_config.json` inside `temp_dir`
    /// so `agy` discovers Quire's MCP server and system instructions without altering global user configs.
    fn stage_workspace_customizations(
        &self,
        temp_dir: &std::path::Path,
        quire_bin: &std::path::Path,
    ) -> Result<(), AgentError> {
        let data_dir = if std::env::var("QUIRE_DATA_DIR").is_ok() {
            None
        } else {
            self.paths.as_ref().map(|p| p.data_dir.as_path())
        };
        stage_agy_workspace(temp_dir, quire_bin, SYSTEM_PROMPT, &["--mcp"], data_dir)
    }
}

impl AgentRunner for AgyRunner {
    fn name(&self) -> &'static str {
        "agy"
    }

    async fn check(&self) -> Result<RunnerInfo, AgentError> {
        let cli_path = self.resolve_cli_path()?;
        let output = std::process::Command::new(&cli_path)
            .arg("--version")
            .output()
            .map_err(|e| {
                AgentError::CliNotFound(format!(
                    "Failed to execute '{} --version': {}",
                    cli_path, e
                ))
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(AgentError::CliNotFound(format!(
                "'{} --version' exited with code {:?}: {}",
                cli_path,
                output.status.code(),
                stderr.trim()
            )));
        }

        let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(RunnerInfo {
            name: self.name().to_string(),
            path: cli_path,
            version,
        })
    }

    async fn run(
        &self,
        req: RunRequest,
        events: mpsc::Sender<RunEvent>,
        cancel: CancellationToken,
    ) -> Result<RunOutcome, AgentError> {
        let cli_path = self.resolve_cli_path()?;

        // AGENT-2: Execute each run in a new, empty temporary directory, deleted afterwards
        let temp_dir = TempDir::new().map_err(AgentError::Io)?;

        let quire_bin = resolve_quire_bin(self.quire_bin_path.as_ref());

        self.stage_workspace_customizations(temp_dir.path(), &quire_bin)?;

        // AGENT-6: Task prompt contains only the application id and instructions to use Quire MCP read tools
        let task_prompt = format!(
            "Please call the Quire MCP read tools (get_application with application_id \"{}\", get_profile, list_tags, and get_vault), do NOT call submit_draft, and return a tailored selection JSON matching the schema.",
            req.application_id
        );

        let mut cmd = tokio::process::Command::new(&cli_path);
        cmd.current_dir(temp_dir.path());
        cmd.arg("-p").arg(&task_prompt);
        cmd.arg("--dangerously-skip-permissions");
        cmd.arg("--disable-slash-commands");
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema").arg(SELECTION_SCHEMA_JSON);

        if let Some(ref s) = self.settings {
            if let Some(ref m) = s.agent.model {
                if !m.trim().is_empty() {
                    cmd.arg("--model").arg(m);
                }
            }
        }

        if let Ok(dir) = std::env::var("QUIRE_DATA_DIR") {
            cmd.env("QUIRE_DATA_DIR", dir);
        }

        for (k, v) in &self.env_vars {
            cmd.env(k, v);
        }

        let events_started = events.clone();
        let output = run_command_with_cancel_and_timeout(
            cmd,
            req.timeout,
            cancel,
            Some(move || {
                let _ = events_started.try_send(RunEvent::Started);
            }),
        )
        .await?;
        let stdout_bytes = output.stdout;

        let stdout_text = String::from_utf8_lossy(&stdout_bytes);
        let cleaned_stdout = strip_markdown_json_fence(&stdout_text);
        let val: serde_json::Value = serde_json::from_str(cleaned_stdout).map_err(|e| {
            AgentError::ParseError(format!(
                "Failed to parse agy stdout as JSON: {} (stdout was: {})",
                e, stdout_text
            ))
        })?;

        let structured_output = extract_structured_json(&val, "agy")?;
        let cost_usd = val.get("total_cost_usd").and_then(|v| v.as_f64());
        let model = val.get("model").and_then(|v| v.as_str()).map(String::from);

        let _ = events.send(RunEvent::Finished).await;

        Ok(RunOutcome {
            selection: structured_output,
            cost_usd,
            model,
        })
    }
}
