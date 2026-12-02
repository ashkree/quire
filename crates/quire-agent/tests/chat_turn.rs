//! Integration tests for `quire-agent::chat` against the `fake_claude` binary (D-032).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use quire_agent::{run_chat_turn, run_chat_turn_with_cli, AgentError, ChatMessage, ChatRole};
use quire_core::{QuirePaths, Settings};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

fn fake_claude_bin() -> String {
    env!("CARGO_BIN_EXE_fake_claude").to_string()
}

#[tokio::test]
async fn test_run_chat_turn_succeeds_with_claude_and_agy() {
    let dir = TempDir::new().expect("tempdir");
    let paths = QuirePaths::from_base_dir(dir.path());

    let mut settings = Settings::default();
    settings.agent.runner = "claude".to_string();
    settings.agent.claude_path = Some(fake_claude_bin());
    settings.agent.agy_path = Some(fake_claude_bin());
    settings.agent.timeout_secs = 10;

    let history = vec![ChatMessage {
        role: ChatRole::User,
        content: "Hi".to_string(),
        timestamp: "2026-12-02T10:00:00Z".to_string(),
    }];

    let mut env_vars = HashMap::new();
    env_vars.insert("FAKE_CLAUDE_MODE".to_string(), "chat_reply".to_string());
    env_vars.insert(
        "FAKE_CLAUDE_CHAT_REPLY".to_string(),
        "Saved your Rust skill.".to_string(),
    );

    // Claude runner
    let resp = run_chat_turn_with_cli(
        &fake_claude_bin(),
        "claude",
        &PathBuf::from("quire"),
        &history,
        "Add Rust to my skills",
        &settings,
        &paths,
        &env_vars,
        CancellationToken::new(),
    )
    .await
    .expect("claude chat turn should succeed");
    assert_eq!(resp.runner_name, "claude");
    assert_eq!(resp.reply, "Saved your Rust skill.");

    // AGY runner with raw text fallback
    env_vars.insert("FAKE_CLAUDE_MODE".to_string(), "chat_raw".to_string());
    env_vars.insert(
        "FAKE_CLAUDE_CHAT_REPLY".to_string(),
        "Logged application for Stripe.".to_string(),
    );
    let resp_agy = run_chat_turn_with_cli(
        &fake_claude_bin(),
        "agy",
        &PathBuf::from("quire"),
        &history,
        "Log Stripe application",
        &settings,
        &paths,
        &env_vars,
        CancellationToken::new(),
    )
    .await
    .expect("agy chat turn should succeed");
    assert_eq!(resp_agy.runner_name, "agy");
    assert_eq!(resp_agy.reply, "Logged application for Stripe.");
}

#[tokio::test]
async fn test_run_chat_turn_cancellation() {
    let dir = TempDir::new().expect("tempdir");
    let paths = QuirePaths::from_base_dir(dir.path());
    let mut settings = Settings::default();
    settings.agent.timeout_secs = 30;

    let mut env_vars = HashMap::new();
    env_vars.insert("FAKE_CLAUDE_MODE".to_string(), "hang".to_string());

    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        cancel_trigger.cancel();
    });

    let res = run_chat_turn_with_cli(
        &fake_claude_bin(),
        "claude",
        &PathBuf::from("quire"),
        &[],
        "Hang please",
        &settings,
        &paths,
        &env_vars,
        cancel,
    )
    .await;

    assert!(
        matches!(res, Err(AgentError::Cancelled { .. })),
        "expected Cancelled, got {res:?}"
    );
}

#[tokio::test]
async fn test_run_chat_turn_handles_crash_and_agent_error() {
    let dir = TempDir::new().expect("tempdir");
    let paths = QuirePaths::from_base_dir(dir.path());
    let mut settings = Settings::default();
    settings.agent.timeout_secs = 10;

    // Process crash
    let mut crash_env = HashMap::new();
    crash_env.insert("FAKE_CLAUDE_MODE".to_string(), "crash".to_string());
    let crash_res = run_chat_turn_with_cli(
        &fake_claude_bin(),
        "claude",
        &PathBuf::from("quire"),
        &[],
        "Trigger crash",
        &settings,
        &paths,
        &crash_env,
        CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(
            crash_res,
            Err(AgentError::ProcessFailed {
                exit_code: Some(1),
                ..
            })
        ),
        "expected ProcessFailed(1), got {crash_res:?}"
    );

    // Agent reported is_error=true
    let mut err_env = HashMap::new();
    err_env.insert("FAKE_CLAUDE_MODE".to_string(), "is_error".to_string());
    let err_res = run_chat_turn_with_cli(
        &fake_claude_bin(),
        "claude",
        &PathBuf::from("quire"),
        &[],
        "Trigger error",
        &settings,
        &paths,
        &err_env,
        CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(err_res, Err(AgentError::AgentReportedError(_))),
        "expected AgentReportedError, got {err_res:?}"
    );
}

#[tokio::test]
async fn test_run_chat_turn_top_level_missing_cli_returns_error() {
    let dir = TempDir::new().expect("tempdir");
    let paths = QuirePaths::from_base_dir(dir.path());
    let mut settings = Settings::default();
    settings.agent.runner = "claude".to_string();
    settings.agent.claude_path = Some("/nonexistent/path/to/claude-binary".to_string());

    let res = run_chat_turn(&[], "Hello", &settings, &paths, CancellationToken::new()).await;
    assert!(matches!(res, Err(AgentError::Io(_))));
}
