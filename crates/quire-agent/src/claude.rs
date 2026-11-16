//! Claude runner implementing AgentRunner for Claude Code CLI (SPEC 10.2, AGENT-1 to AGENT-11).

use std::path::PathBuf;

use quire_core::{QuirePaths, Settings, SELECTION_SCHEMA_JSON};
use tempfile::TempDir;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::{AgentError, AgentRunner, RunEvent, RunOutcome, RunRequest, RunnerInfo};

/// System prompt embedded from `assets/prompts/system.md`.
pub const SYSTEM_PROMPT: &str = include_str!("../../../assets/prompts/system.md");

/// Truncate a string to its last 4 KB (4,096 bytes), preserving UTF-8 character boundaries (AGENT-9).
pub fn tail_4kb(s: &str) -> String {
    let bytes = s.as_bytes();
    if bytes.len() <= 4096 {
        s.to_string()
    } else {
        let mut idx = bytes.len() - 4096;
        while idx < bytes.len() && !s.is_char_boundary(idx) {
            idx += 1;
        }
        s[idx..].to_string()
    }
}

/// Agent runner implementation that drives the `claude` CLI (SPEC 10.2).
#[derive(Debug, Clone, Default)]
pub struct ClaudeRunner {
    /// Explicit path to `claude` binary (overrides settings resolution).
    pub cli_path: Option<String>,
    /// Explicit path to `quire` binary for MCP config (overrides `current_exe()`).
    pub quire_bin_path: Option<PathBuf>,
    /// Quire filesystem paths.
    pub paths: Option<QuirePaths>,
    /// Quire application settings.
    pub settings: Option<Settings>,
    /// Environment variables to pass to the spawned process.
    pub env_vars: std::collections::HashMap<String, String>,
}

impl ClaudeRunner {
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

    /// Resolve `claude` CLI binary path per AGENT-1:
    /// Check `self.cli_path`, then `settings.agent.claude_path`, then run `$SHELL -lc 'command -v claude'`
    /// and save the discovered path to `settings.toml`.
    pub fn resolve_cli_path(&self) -> Result<String, AgentError> {
        if let Some(ref path) = self.cli_path {
            return Ok(path.clone());
        }

        if let Some(ref settings) = self.settings {
            if let Some(ref path) = settings.agent.claude_path {
                return Ok(path.clone());
            }
        }

        // AGENT-1: Run user's login shell once to resolve claude
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let output = std::process::Command::new(shell)
            .args(["-lc", "command -v claude"])
            .output();

        match output {
            Ok(out) if out.status.success() => {
                let resolved = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !resolved.is_empty() {
                    // Try to save to settings.toml if settings and paths available
                    if let (Some(s), Some(p)) = (&self.settings, &self.paths) {
                        let mut updated = s.clone();
                        updated.agent.claude_path = Some(resolved.clone());
                        let _ = updated.save(p);
                    }
                    Ok(resolved)
                } else {
                    Err(AgentError::CliNotFound(
                        "Login shell command 'command -v claude' returned empty path. Please install Claude Code or configure agent.claude_path in settings.toml.".into(),
                    ))
                }
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                Err(AgentError::CliNotFound(format!(
                    "Failed to find 'claude' CLI binary via login shell: {}. Please install Claude Code or configure agent.claude_path in settings.toml.",
                    stderr.trim()
                )))
            }
            Err(e) => Err(AgentError::CliNotFound(format!(
                "Failed to spawn login shell to find 'claude': {}",
                e
            ))),
        }
    }
}

impl AgentRunner for ClaudeRunner {
    fn name(&self) -> &'static str {
        "claude"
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

        // Resolve absolute path to quire binary for inline MCP server config (AGENT-4)
        let quire_bin = match &self.quire_bin_path {
            Some(p) => p.clone(),
            None => std::env::var("QUIRE_BINARY_PATH")
                .map(PathBuf::from)
                .unwrap_or_else(|_| {
                    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("quire"))
                }),
        };

        // AGENT-3 & AGENT-4: Inline MCP config
        let mcp_config = serde_json::json!({
            "mcpServers": {
                "quire": {
                    "command": quire_bin.to_string_lossy(),
                    "args": ["--mcp"]
                }
            }
        });
        let mcp_config_json = serde_json::to_string(&mcp_config)
            .map_err(|e| AgentError::Other(format!("Failed to serialize MCP config: {}", e)))?;

        // AGENT-6: Task prompt contains only the application id and instruction to call get_application
        let task_prompt = format!(
            "Please call get_application with application_id \"{}\", inspect the candidate vault and profile, and return a tailored selection matching the schema.",
            req.application_id
        );

        let mut cmd = tokio::process::Command::new(&cli_path);
        cmd.current_dir(temp_dir.path());
        cmd.arg("-p").arg(&task_prompt);
        cmd.arg("--mcp-config").arg(&mcp_config_json);
        cmd.arg("--strict-mcp-config");
        // AGENT-5: submit_draft is deliberately excluded from allowedTools
        cmd.arg("--allowedTools").arg(
            "mcp__quire__get_profile,mcp__quire__list_tags,mcp__quire__get_vault,mcp__quire__get_application",
        );
        cmd.arg("--permission-mode").arg("dontAsk");
        cmd.arg("--append-system-prompt").arg(SYSTEM_PROMPT);
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema").arg(SELECTION_SCHEMA_JSON);
        cmd.arg("--max-budget-usd")
            .arg(format!("{:.2}", req.max_budget_usd));

        // AGENT-7: Optional settings flags
        if let Some(ref s) = self.settings {
            if s.agent.use_bare {
                cmd.arg("--bare");
            }
            if let Some(ref m) = s.agent.model {
                cmd.arg("--model").arg(m);
            }
        }

        // Pass QUIRE_DATA_DIR to child process if set
        if let Ok(dir) = std::env::var("QUIRE_DATA_DIR") {
            cmd.env("QUIRE_DATA_DIR", dir);
        }

        // Forward custom env vars (e.g. FAKE_CLAUDE_MODE for tests)
        for (k, v) in &self.env_vars {
            cmd.env(k, v);
        }

        // AGENT-9: Spawn in a new process group on Unix so child tree can be killed cleanly
        #[cfg(unix)]
        cmd.process_group(0);

        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());

        let mut child = cmd.spawn().map_err(AgentError::Io)?;

        // Send started progress event
        let _ = events.send(RunEvent::Started).await;

        // Drain stdout and stderr in background tasks to prevent pipe buffer deadlocks
        let stdout_pipe = child.stdout.take().expect("stdout piped");
        let stderr_pipe = child.stderr.take().expect("stderr piped");

        let stdout_handle = tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut pipe = stdout_pipe;
            let _ = pipe.read_to_end(&mut buf).await;
            buf
        });

        let stderr_handle = tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut pipe = stderr_pipe;
            let _ = pipe.read_to_end(&mut buf).await;
            buf
        });

        // Await with timeout (AGENT-9) and cancellation
        let child_res = tokio::select! {
            _ = cancel.cancelled() => {
                #[cfg(unix)]
                if let Some(pid) = child.id() {
                    let _ = std::process::Command::new("kill").args(["-9", &format!("-{pid}")]).output();
                }
                let _ = child.kill().await;
                let stderr_bytes = stderr_handle.await.unwrap_or_default();
                let tail = tail_4kb(&String::from_utf8_lossy(&stderr_bytes));
                return Err(AgentError::Cancelled { stderr_tail: Some(tail) });
            }
            _ = tokio::time::sleep(req.timeout) => {
                #[cfg(unix)]
                if let Some(pid) = child.id() {
                    let _ = std::process::Command::new("kill").args(["-9", &format!("-{pid}")]).output();
                }
                let _ = child.kill().await;
                let stderr_bytes = stderr_handle.await.unwrap_or_default();
                let tail = tail_4kb(&String::from_utf8_lossy(&stderr_bytes));
                return Err(AgentError::TimedOut {
                    timeout_secs: req.timeout.as_secs(),
                    stderr_tail: Some(tail),
                });
            }
            status = child.wait() => status,
        };

        let status = child_res.map_err(AgentError::Io)?;
        let stdout_bytes = stdout_handle.await.unwrap_or_default();
        let stderr_bytes = stderr_handle.await.unwrap_or_default();
        let stderr_str = String::from_utf8_lossy(&stderr_bytes).to_string();

        if !status.success() {
            return Err(AgentError::ProcessFailed {
                exit_code: status.code(),
                stderr: stderr_str,
            });
        }

        // AGENT-8: Result handling: parse stdout as JSON
        let val: serde_json::Value = serde_json::from_slice(&stdout_bytes).map_err(|e| {
            AgentError::ParseError(format!(
                "Failed to parse Claude stdout as JSON: {} (stdout was: {})",
                e,
                String::from_utf8_lossy(&stdout_bytes)
            ))
        })?;

        if val["is_error"].as_bool().unwrap_or(false) {
            let err_msg = val["error"]
                .as_str()
                .or_else(|| val["result"].as_str())
                .unwrap_or("Claude reported an error");
            return Err(AgentError::AgentReportedError(err_msg.to_string()));
        }

        let structured_output = val.get("structured_output").cloned().ok_or_else(|| {
            AgentError::MissingStructuredOutput(
                "Claude response JSON does not contain 'structured_output'".to_string(),
            )
        })?;

        let cost_usd = val["total_cost_usd"].as_f64();
        let model = val["model"].as_str().map(String::from);

        let _ = events.send(RunEvent::Finished).await;

        Ok(RunOutcome {
            selection: structured_output,
            cost_usd,
            model,
        })
    }
}
