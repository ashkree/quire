//! Quire agent library: AgentRunner trait and Claude runner implementation (SPEC 10.1).

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Runner metadata returned by `AgentRunner::check` (SPEC 10.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerInfo {
    pub name: String,
    pub path: String,
    pub version: String,
}

/// Request parameters for an agent run (SPEC 10.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRequest {
    pub application_id: String,
    pub timeout: Duration,
    pub max_budget_usd: f64,
}

/// Outcome of a successful agent run (SPEC 10.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunOutcome {
    pub selection: serde_json::Value,
    pub cost_usd: Option<f64>,
    pub model: Option<String>,
}

/// Progress event emitted during an agent run (SPEC 10.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunEvent {
    Started,
    ToolCalled { name: String },
    Message(String),
    Finished,
}

pub mod agy;
pub mod autofill;
pub mod chat;
pub mod claude;
pub mod kit;
pub mod orchestration;
mod process;

pub use agy::*;
pub use autofill::*;
pub use chat::*;
pub use claude::*;
pub use kit::*;
pub use orchestration::*;

/// Polymorphic agent runner supporting both Claude Code (`claude`) and Antigravity (`agy`) (D-028).
#[derive(Debug, Clone)]
pub enum AnyRunner {
    Claude(ClaudeRunner),
    Agy(AgyRunner),
}

impl AnyRunner {
    /// Construct the configured runner (`"claude"` or `"agy"`) from settings and optional override.
    pub fn from_settings(
        paths: &quire_core::QuirePaths,
        settings: &quire_core::Settings,
        runner_override: Option<&str>,
    ) -> Self {
        let chosen = runner_override
            .unwrap_or(settings.agent.runner.as_str())
            .trim()
            .to_ascii_lowercase();

        if chosen == "agy" {
            let mut r = AgyRunner::new()
                .with_paths(paths.clone())
                .with_settings(settings.clone());
            if let Ok(cli_path) = std::env::var("QUIRE_AGY_PATH") {
                r = r.with_cli_path(cli_path);
            }
            AnyRunner::Agy(r)
        } else {
            let mut r = ClaudeRunner::new()
                .with_paths(paths.clone())
                .with_settings(settings.clone());
            if let Ok(cli_path) = std::env::var("QUIRE_CLAUDE_PATH") {
                r = r.with_cli_path(cli_path);
            }
            AnyRunner::Claude(r)
        }
    }
}

impl AgentRunner for AnyRunner {
    fn name(&self) -> &'static str {
        match self {
            AnyRunner::Claude(r) => r.name(),
            AnyRunner::Agy(r) => r.name(),
        }
    }

    async fn check(&self) -> Result<RunnerInfo, AgentError> {
        match self {
            AnyRunner::Claude(r) => r.check().await,
            AnyRunner::Agy(r) => r.check().await,
        }
    }

    async fn run(
        &self,
        req: RunRequest,
        events: tokio::sync::mpsc::Sender<RunEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> Result<RunOutcome, AgentError> {
        match self {
            AnyRunner::Claude(r) => r.run(req, events, cancel).await,
            AnyRunner::Agy(r) => r.run(req, events, cancel).await,
        }
    }
}

/// Errors that can occur during agent runner execution (SPEC 10.1).
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("CLI not found: {0}")]
    CliNotFound(String),

    #[error("Not logged in: {0}")]
    NotLoggedIn(String),

    #[error("Agent run timed out after {timeout_secs} seconds")]
    TimedOut {
        timeout_secs: u64,
        stderr_tail: Option<String>,
    },

    #[error("Agent run cancelled")]
    Cancelled { stderr_tail: Option<String> },

    #[error("Agent process failed with exit code {exit_code:?}: {stderr}")]
    ProcessFailed {
        exit_code: Option<i32>,
        stderr: String,
    },

    #[error("Failed to parse agent output: {0}")]
    ParseError(String),

    #[error("Missing structured output in agent response: {0}")]
    MissingStructuredOutput(String),

    #[error("Agent reported error: {0}")]
    AgentReportedError(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Core error: {0}")]
    Core(#[from] quire_core::CoreError),

    #[error("Pipeline error: {0}")]
    Pipeline(#[from] quire_core::PipelineError),

    #[error("{0}")]
    Other(String),
}

/// Interface for executing AI agent runs to produce selections (SPEC 10.1).
pub trait AgentRunner: Send + Sync {
    /// Identifier name of the runner (e.g. "claude").
    fn name(&self) -> &'static str;

    /// Fails fast if the CLI is missing or not logged in.
    fn check(&self) -> impl std::future::Future<Output = Result<RunnerInfo, AgentError>> + Send;

    /// Produces a selection for one application. Must honour `cancel`.
    fn run(
        &self,
        req: RunRequest,
        events: tokio::sync::mpsc::Sender<RunEvent>,
        cancel: tokio_util::sync::CancellationToken,
    ) -> impl std::future::Future<Output = Result<RunOutcome, AgentError>> + Send;
}
