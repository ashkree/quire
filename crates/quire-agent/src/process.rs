//! Shared process execution, binary resolution, and MCP workspace staging helpers
//! used across Claude, Antigravity (`agy`), auto-fill, and chat runners.

use std::path::{Path, PathBuf};
use std::time::Duration;

use quire_core::{QuirePaths, Settings};
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

use crate::claude::tail_4kb;
use crate::{AgentError, AgyRunner, ClaudeRunner};

/// Collected output of a successfully exited child process.
pub(crate) struct ProcessOutput {
    pub stdout: Vec<u8>,
    #[allow(dead_code)]
    pub stderr: Vec<u8>,
}

/// Resolve the `quire` binary path for MCP server spawning (`AGENT-4`).
pub(crate) fn resolve_quire_bin(override_path: Option<&PathBuf>) -> PathBuf {
    match override_path {
        Some(p) => p.clone(),
        None => std::env::var("QUIRE_BINARY_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::current_exe().unwrap_or_else(|_| PathBuf::from("quire"))),
    }
}

/// Resolve the configured CLI binary path and canonical runner name (`"claude"` or `"agy"`).
pub(crate) fn resolve_configured_runner(
    paths: &QuirePaths,
    settings: &Settings,
    runner_override: Option<&str>,
) -> Result<(String, &'static str), AgentError> {
    let runner_kind = runner_override
        .unwrap_or(settings.agent.runner.as_str())
        .trim()
        .to_ascii_lowercase();

    if runner_kind == "agy" {
        let mut r = AgyRunner::new()
            .with_paths(paths.clone())
            .with_settings(settings.clone());
        if let Ok(p) = std::env::var("QUIRE_AGY_PATH") {
            if !p.trim().is_empty() {
                r = r.with_cli_path(p);
            }
        }
        Ok((r.resolve_cli_path()?, "agy"))
    } else {
        let mut r = ClaudeRunner::new()
            .with_paths(paths.clone())
            .with_settings(settings.clone());
        if let Ok(p) = std::env::var("QUIRE_CLAUDE_PATH") {
            if !p.trim().is_empty() {
                r = r.with_cli_path(p);
            }
        }
        Ok((r.resolve_cli_path()?, "claude"))
    }
}

/// Build the MCP server configuration JSON object for `quire` (`AGENT-3`, `AGENT-4`).
pub(crate) fn build_mcp_config(
    quire_bin: &Path,
    mcp_args: &[&str],
    data_dir: Option<&Path>,
) -> serde_json::Value {
    let mut env_map = serde_json::Map::new();
    if let Some(dir) = data_dir {
        env_map.insert(
            "QUIRE_DATA_DIR".to_string(),
            serde_json::Value::String(dir.to_string_lossy().to_string()),
        );
    } else if let Ok(dir) = std::env::var("QUIRE_DATA_DIR") {
        env_map.insert("QUIRE_DATA_DIR".to_string(), serde_json::Value::String(dir));
    }

    if env_map.is_empty() {
        serde_json::json!({
            "mcpServers": {
                "quire": {
                    "command": quire_bin.to_string_lossy(),
                    "args": mcp_args,
                }
            }
        })
    } else {
        serde_json::json!({
            "mcpServers": {
                "quire": {
                    "command": quire_bin.to_string_lossy(),
                    "args": mcp_args,
                    "env": env_map,
                }
            }
        })
    }
}

/// Stage workspace `AGENTS.md` and `.agents/plugins/quire/mcp_config.json` inside `temp_dir`
/// so `agy` discovers Quire's MCP server and system instructions without altering global configs.
pub(crate) fn stage_agy_workspace(
    temp_dir: &Path,
    quire_bin: &Path,
    system_prompt: &str,
    mcp_args: &[&str],
    data_dir: Option<&Path>,
) -> Result<(), AgentError> {
    std::fs::write(temp_dir.join("AGENTS.md"), system_prompt).map_err(AgentError::Io)?;

    let plugin_dir = temp_dir.join(".agents").join("plugins").join("quire");
    std::fs::create_dir_all(&plugin_dir).map_err(AgentError::Io)?;

    std::fs::write(plugin_dir.join("plugin.json"), r#"{"name": "quire"}"#)
        .map_err(AgentError::Io)?;

    let mcp_config = build_mcp_config(quire_bin, mcp_args, data_dir);
    let mcp_json = serde_json::to_string_pretty(&mcp_config)
        .map_err(|e| AgentError::Other(format!("Failed to serialize MCP config: {e}")))?;

    std::fs::write(plugin_dir.join("mcp_config.json"), &mcp_json).map_err(AgentError::Io)?;
    std::fs::write(temp_dir.join(".agents").join("mcp_config.json"), &mcp_json)
        .map_err(AgentError::Io)?;

    Ok(())
}

/// Spawn `cmd` in its own process group, drain stdout/stderr concurrently, and await completion
/// with cancellation and timeout enforcement (`AGENT-9`).
pub(crate) async fn run_command_with_cancel_and_timeout(
    mut cmd: tokio::process::Command,
    timeout: Duration,
    cancel: CancellationToken,
    on_spawned: Option<impl FnOnce()>,
) -> Result<ProcessOutput, AgentError> {
    // AGENT-9: Spawn in a new process group on Unix so child tree can be killed cleanly
    #[cfg(unix)]
    cmd.process_group(0);

    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let mut child = cmd.spawn().map_err(AgentError::Io)?;

    if let Some(cb) = on_spawned {
        cb();
    }

    // Drain stdout and stderr in background tasks to prevent pipe buffer deadlocks.
    // stdout and stderr were explicitly configured with Stdio::piped() above.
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

    let child_res = tokio::select! {
        _ = cancel.cancelled() => {
            kill_child_tree(&mut child).await;
            let stderr_bytes = stderr_handle.await.unwrap_or_default();
            let tail = tail_4kb(&String::from_utf8_lossy(&stderr_bytes));
            return Err(AgentError::Cancelled { stderr_tail: Some(tail) });
        }
        _ = tokio::time::sleep(timeout) => {
            kill_child_tree(&mut child).await;
            let stderr_bytes = stderr_handle.await.unwrap_or_default();
            let tail = tail_4kb(&String::from_utf8_lossy(&stderr_bytes));
            return Err(AgentError::TimedOut {
                timeout_secs: timeout.as_secs(),
                stderr_tail: Some(tail),
            });
        }
        status = child.wait() => status,
    };

    let status = child_res.map_err(AgentError::Io)?;
    let stdout = stdout_handle.await.unwrap_or_default();
    let stderr = stderr_handle.await.unwrap_or_default();

    if !status.success() {
        return Err(AgentError::ProcessFailed {
            exit_code: status.code(),
            stderr: String::from_utf8_lossy(&stderr).to_string(),
        });
    }

    Ok(ProcessOutput { stdout, stderr })
}

async fn kill_child_tree(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        let _ = std::process::Command::new("kill")
            .args(["-9", &format!("-{pid}")])
            .output();
    }
    let _ = child.kill().await;
}
