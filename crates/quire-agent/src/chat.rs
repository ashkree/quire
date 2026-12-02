//! Built-in conversational career profile & tracker assistant backed by `claude` or `agy`
//! with `quire --mcp --allow-vault-writes` attached (D-032, INV-1, INV-6, INV-9).

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use quire_core::{QuirePaths, Settings};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

use crate::agy::strip_markdown_json_fence;
use crate::process::{
    build_mcp_config, resolve_configured_runner, resolve_quire_bin,
    run_command_with_cancel_and_timeout, stage_agy_workspace,
};
use crate::AgentError;

/// System prompt governing the built-in Chat assistant (D-032, INV-1, INV-2).
pub const CHAT_SYSTEM_PROMPT: &str = "\
You are Quire's built-in career assistant. You help the user maintain their career Profile (vault), \
track job applications, and generate CV drafts through Quire's MCP tools.

Available Quire MCP tools:
- Read tools: `get_profile`, `get_vault`, `list_tags`, `get_application`, `list_applications`, `list_templates`
- Profile/vault write tools: `upsert_profile`, `upsert_link`, `delete_link`, `upsert_skill`, `archive_skill`, \
`upsert_entry`, `archive_entry`, `upsert_highlight`, `archive_highlight`, `upsert_tag`, `set_entry_tags`, `set_highlight_tags`
- Application tracker & draft tools: `add_application`, `update_application_status`, `submit_draft`

Rules you must follow:
1. Always inspect existing profile, vault entries, skills, tags, or applications before creating new items so you update existing records instead of creating duplicates.
2. Never fabricate career facts, dates, organisations, or metrics not provided by the user. Preserve achievement bullets accurately.
3. Never claim to finalise a CV or artifact (INV-1). Finalising is always a user-only action in Draft Review.
4. Keep replies clear, friendly, and concise. Whenever you save, update, archive, or draft anything via MCP tools, end your reply with a short bullet summary of the exact changes made.";

/// All 21 Quire MCP tools allowed in interactive chat mode (`--allow-vault-writes`, D-031, D-032).
/// `finalise` does not exist on the MCP server (INV-1).
pub const CHAT_ALLOWED_TOOLS: &str = "\
mcp__quire__get_profile,\
mcp__quire__list_tags,\
mcp__quire__get_vault,\
mcp__quire__get_application,\
mcp__quire__submit_draft,\
mcp__quire__upsert_profile,\
mcp__quire__upsert_link,\
mcp__quire__delete_link,\
mcp__quire__upsert_skill,\
mcp__quire__archive_skill,\
mcp__quire__upsert_entry,\
mcp__quire__archive_entry,\
mcp__quire__upsert_highlight,\
mcp__quire__archive_highlight,\
mcp__quire__upsert_tag,\
mcp__quire__set_entry_tags,\
mcp__quire__set_highlight_tags,\
mcp__quire__list_applications,\
mcp__quire__add_application,\
mcp__quire__update_application_status,\
mcp__quire__list_templates";

const CHAT_MCP_ARGS: &[&str] = &["--mcp", "--allow-vault-writes"];

/// Role of a message in the in-memory chat session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    User,
    Assistant,
}

/// A single message in the session-scoped chat history (D-032).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    pub timestamp: String,
}

/// Assistant response returned by a completed chat turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatResponse {
    pub reply: String,
    pub runner_name: String,
}

/// Build the full single-turn prompt carrying conversation history and the new user message.
/// Passing history in the prompt keeps multi-turn context consistent across both `claude` and `agy`.
pub fn build_chat_prompt(history: &[ChatMessage], user_message: &str) -> String {
    let trimmed = user_message.trim();
    if history.is_empty() {
        return trimmed.to_string();
    }

    let mut out = String::from("Conversation history:\n");
    for msg in history {
        let speaker = match msg.role {
            ChatRole::User => "User",
            ChatRole::Assistant => "Assistant",
        };
        out.push_str(speaker);
        out.push_str(": ");
        out.push_str(msg.content.trim());
        out.push_str("\n\n");
    }
    out.push_str("Current user message:\nUser: ");
    out.push_str(trimmed);
    out.push_str(
        "\n\nRespond directly to the current user message, using Quire MCP tools as needed.",
    );
    out
}

/// Extract the plain assistant reply text from agent stdout, handling both JSON envelopes
/// (`result`, `response`, `content`, `message`, `output`) and raw text fallback.
pub fn extract_chat_reply(stdout: &str) -> Result<String, AgentError> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Err(AgentError::ParseError(
            "Agent returned an empty response.".to_string(),
        ));
    }

    let cleaned = strip_markdown_json_fence(trimmed);
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(cleaned) {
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

        if let Some(s) = val.as_str() {
            let s = s.trim();
            if !s.is_empty() {
                return Ok(s.to_string());
            }
        }

        for field in ["result", "response", "content", "message", "output"] {
            if let Some(candidate) = val.get(field) {
                if let Some(text) = extract_text_from_json_value(candidate) {
                    return Ok(text);
                }
            }
        }

        return Err(AgentError::ParseError(
            "Agent JSON response did not contain a readable text reply.".to_string(),
        ));
    }

    // Plain-text stdout fallback
    Ok(trimmed.to_string())
}

fn extract_text_from_json_value(val: &serde_json::Value) -> Option<String> {
    if let Some(s) = val.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }

    if let Some(arr) = val.as_array() {
        let parts: Vec<&str> = arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .or_else(|| item.get("text").and_then(|v| v.as_str()))
                    .or_else(|| item.get("content").and_then(|v| v.as_str()))
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !parts.is_empty() {
            return Some(parts.join("\n"));
        }
    }

    if let Some(obj) = val.as_object() {
        for nested in ["text", "content", "result", "response"] {
            if let Some(inner) = obj.get(nested) {
                if let Some(text) = extract_text_from_json_value(inner) {
                    return Some(text);
                }
            }
        }
    }

    None
}

/// Execute a single chat turn using an explicit CLI path and runner name (`"claude"` or `"agy"`).
/// Uses an isolated `TempDir` workspace (`AGENT-2`) with `quire --mcp --allow-vault-writes` attached.
#[allow(clippy::too_many_arguments)]
pub async fn run_chat_turn_with_cli(
    cli_path: &str,
    runner_name: &str,
    quire_bin: &Path,
    history: &[ChatMessage],
    user_message: &str,
    settings: &Settings,
    paths: &QuirePaths,
    env_vars: &HashMap<String, String>,
    cancel: CancellationToken,
) -> Result<ChatResponse, AgentError> {
    if user_message.trim().is_empty() {
        return Err(AgentError::Other("Message cannot be empty.".to_string()));
    }

    let started = Instant::now();
    // Log only metadata, never conversation or vault text (AGENTS.md).
    tracing::info!(
        runner = runner_name,
        history_len = history.len(),
        "Starting chat turn"
    );

    // AGENT-2: Execute each turn in a fresh isolated temporary directory, deleted on drop.
    let temp_dir = TempDir::new().map_err(AgentError::Io)?;
    let prompt = build_chat_prompt(history, user_message);

    let mut cmd = tokio::process::Command::new(cli_path);
    cmd.current_dir(temp_dir.path());
    cmd.arg("-p").arg(&prompt);

    if runner_name == "agy" {
        stage_agy_workspace(
            temp_dir.path(),
            quire_bin,
            CHAT_SYSTEM_PROMPT,
            CHAT_MCP_ARGS,
            Some(&paths.data_dir),
        )?;
        cmd.arg("--dangerously-skip-permissions");
        cmd.arg("--disable-slash-commands");
        cmd.arg("--output-format").arg("json");
    } else {
        let mcp_config = build_mcp_config(quire_bin, CHAT_MCP_ARGS, Some(&paths.data_dir));
        let mcp_config_json = serde_json::to_string(&mcp_config)
            .map_err(|e| AgentError::Other(format!("Failed to serialize MCP config: {e}")))?;

        cmd.arg("--mcp-config").arg(&mcp_config_json);
        cmd.arg("--strict-mcp-config");
        cmd.arg("--allowedTools").arg(CHAT_ALLOWED_TOOLS);
        cmd.arg("--permission-mode").arg("dontAsk");
        cmd.arg("--append-system-prompt").arg(CHAT_SYSTEM_PROMPT);
        cmd.arg("--output-format").arg("json");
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

    // Ensure spawned MCP child targets the active Quire data directory
    cmd.env("QUIRE_DATA_DIR", &paths.data_dir);

    for (k, v) in env_vars {
        cmd.env(k, v);
    }

    let timeout = Duration::from_secs(settings.agent.timeout_secs);
    let output = run_command_with_cancel_and_timeout(cmd, timeout, cancel, None::<fn()>).await?;

    let stdout_text = String::from_utf8_lossy(&output.stdout);
    let reply = extract_chat_reply(&stdout_text)?;

    tracing::info!(
        runner = runner_name,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Completed chat turn"
    );

    Ok(ChatResponse {
        reply,
        runner_name: runner_name.to_string(),
    })
}

/// Run one conversational chat turn using the configured agent runner (`claude` or `agy`)
/// with `quire --mcp --allow-vault-writes` attached (D-032, INV-1, INV-9).
pub async fn run_chat_turn(
    history: &[ChatMessage],
    user_message: &str,
    settings: &Settings,
    paths: &QuirePaths,
    cancel: CancellationToken,
) -> Result<ChatResponse, AgentError> {
    if user_message.trim().is_empty() {
        return Err(AgentError::Other("Message cannot be empty.".to_string()));
    }

    let (cli_path, runner_name) = resolve_configured_runner(paths, settings, None)?;
    let quire_bin = resolve_quire_bin(None);

    run_chat_turn_with_cli(
        &cli_path,
        runner_name,
        &quire_bin,
        history,
        user_message,
        settings,
        paths,
        &HashMap::new(),
        cancel,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_chat_prompt_empty_history() {
        let prompt = build_chat_prompt(&[], "  Add my role at Acme Corp  ");
        assert_eq!(prompt, "Add my role at Acme Corp");
    }

    #[test]
    fn test_build_chat_prompt_with_history() {
        let history = vec![
            ChatMessage {
                role: ChatRole::User,
                content: "Hi, I worked at Acme as Staff Engineer.".to_string(),
                timestamp: "2026-01-01T00:00:00Z".to_string(),
            },
            ChatMessage {
                role: ChatRole::Assistant,
                content: "Saved your Staff Engineer role at Acme.".to_string(),
                timestamp: "2026-01-01T00:00:05Z".to_string(),
            },
        ];

        let prompt = build_chat_prompt(&history, "Add a highlight about reducing latency by 30%.");
        assert!(prompt.contains("Conversation history:"));
        assert!(prompt.contains("User: Hi, I worked at Acme as Staff Engineer."));
        assert!(prompt.contains("Assistant: Saved your Staff Engineer role at Acme."));
        assert!(prompt.contains(
            "Current user message:\nUser: Add a highlight about reducing latency by 30%."
        ));
    }

    #[test]
    fn test_extract_chat_reply_json_envelopes() {
        // Claude-style result field
        let claude_json = r#"{"is_error": false, "result": "Added your role at Acme."}"#;
        assert_eq!(
            extract_chat_reply(claude_json).expect("must extract result"),
            "Added your role at Acme."
        );

        // AGY-style response field
        let agy_json = r#"{"response": "Updated your skills list."}"#;
        assert_eq!(
            extract_chat_reply(agy_json).expect("must extract response"),
            "Updated your skills list."
        );

        // Content array of text blocks
        let content_blocks = r#"{"content": [{"type": "text", "text": "Line 1"}, {"type": "text", "text": "Line 2"}]}"#;
        assert_eq!(
            extract_chat_reply(content_blocks).expect("must extract content blocks"),
            "Line 1\nLine 2"
        );

        // Nested message object
        let nested_msg = r#"{"message": {"content": "Logged application for Stripe."}}"#;
        assert_eq!(
            extract_chat_reply(nested_msg).expect("must extract nested message"),
            "Logged application for Stripe."
        );
    }

    #[test]
    fn test_extract_chat_reply_raw_text_fallback() {
        let raw = "I added your Rust skill and updated your profile headline.";
        assert_eq!(
            extract_chat_reply(raw).expect("must fallback to raw text"),
            raw
        );
    }

    #[test]
    fn test_extract_chat_reply_errors() {
        assert!(matches!(
            extract_chat_reply("   \n  "),
            Err(AgentError::ParseError(_))
        ));

        let err_json = r#"{"is_error": true, "error": "rate limit exceeded"}"#;
        match extract_chat_reply(err_json) {
            Err(AgentError::AgentReportedError(msg)) => assert_eq!(msg, "rate limit exceeded"),
            other => panic!("expected AgentReportedError, got {other:?}"),
        }

        let empty_envelope = r#"{"is_error": false}"#;
        assert!(matches!(
            extract_chat_reply(empty_envelope),
            Err(AgentError::ParseError(_))
        ));
    }

    #[tokio::test]
    async fn test_run_chat_turn_rejects_empty_input() {
        let dir = TempDir::new().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());
        let settings = Settings::default();
        let res = run_chat_turn(&[], "   ", &settings, &paths, CancellationToken::new()).await;
        assert!(matches!(res, Err(AgentError::Other(_))));
    }
}
