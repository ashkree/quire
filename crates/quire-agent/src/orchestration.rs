//! Agent orchestration pipeline coordinating runner execution, DB tracking, and draft submission (SPEC 10.2, AGENT-10, AGENT-11).

use std::time::Duration;

use quire_core::sqlx::SqlitePool;
use quire_core::{
    get_agent_run, get_application, insert_agent_run, new_id, now_rfc3339,
    parse_selection_from_str, submit_draft, update_agent_run, AgentRun, AgentRunState, Artifact,
    PipelineError, QuirePaths, Settings, SubmitDraftInput, Warning,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::{claude::tail_4kb, AgentError, AgentRunner, RunEvent, RunRequest};

/// Result of executing the agent orchestration pipeline.
#[derive(Debug, Clone)]
pub struct OrchestrationResult {
    pub run_id: String,
    pub run: AgentRun,
    pub artifact: Option<Artifact>,
    pub warnings: Vec<Warning>,
}

/// Orchestrate an agent run for a target application:
/// 1. Insert `agent_runs` row with `state = 'running'` (AGENT-10).
/// 2. Run the agent runner with timeout and cancellation.
/// 3. Update `agent_runs` row with outcome, cost, and stderr tail (AGENT-9, AGENT-10).
/// 4. On success, run selection through draft pipeline with `created_by = "claude"` and `run_id` set (AGENT-11).
/// 5. On validation error, mark run `failed` and create no artifact (AGENT-11).
pub async fn orchestrate_agent_run<R: AgentRunner>(
    runner: &R,
    pool: &SqlitePool,
    _paths: &QuirePaths,
    settings: &Settings,
    application_id: &str,
    events: mpsc::Sender<RunEvent>,
    cancel: CancellationToken,
) -> Result<OrchestrationResult, AgentError> {
    // 1. Verify application exists
    let _app = get_application(pool, application_id)
        .await?
        .ok_or_else(|| AgentError::Other(format!("application '{application_id}' not found")))?;

    // 2. Insert initial running record in agent_runs table (AGENT-10)
    let run_id = new_id();
    let started_at = now_rfc3339();
    let model = settings.agent.model.clone();

    insert_agent_run(
        pool,
        &run_id,
        application_id,
        runner.name(),
        model.as_deref(),
        &started_at,
    )
    .await?;

    let req = RunRequest {
        application_id: application_id.to_string(),
        timeout: Duration::from_secs(settings.agent.timeout_secs),
        max_budget_usd: settings.agent.max_budget_usd,
    };

    // 3. Execute runner
    let run_res = runner.run(req, events, cancel).await;

    // 4. Handle runner outcome
    match run_res {
        Err(AgentError::TimedOut {
            timeout_secs,
            stderr_tail,
        }) => {
            let ended_at = now_rfc3339();
            let err_msg = format!("timed out after {timeout_secs}s");
            update_agent_run(
                pool,
                &run_id,
                AgentRunState::TimedOut,
                &ended_at,
                None,
                Some(&err_msg),
                stderr_tail.as_deref(),
            )
            .await?;
            let run = get_agent_run(pool, &run_id)
                .await?
                .expect("agent_run must exist");
            Err(AgentError::TimedOut {
                timeout_secs,
                stderr_tail: run.stderr_tail,
            })
        }
        Err(AgentError::Cancelled { stderr_tail }) => {
            let ended_at = now_rfc3339();
            update_agent_run(
                pool,
                &run_id,
                AgentRunState::Cancelled,
                &ended_at,
                None,
                Some("cancelled by user"),
                stderr_tail.as_deref(),
            )
            .await?;
            let run = get_agent_run(pool, &run_id)
                .await?
                .expect("agent_run must exist");
            Err(AgentError::Cancelled {
                stderr_tail: run.stderr_tail,
            })
        }
        Err(AgentError::ProcessFailed { exit_code, stderr }) => {
            let ended_at = now_rfc3339();
            let tail = tail_4kb(&stderr);
            let err_msg = format!("process exited with code {:?}", exit_code);
            update_agent_run(
                pool,
                &run_id,
                AgentRunState::Failed,
                &ended_at,
                None,
                Some(&err_msg),
                Some(&tail),
            )
            .await?;
            Err(AgentError::ProcessFailed { exit_code, stderr })
        }
        Err(err) => {
            let ended_at = now_rfc3339();
            let err_msg = err.to_string();
            update_agent_run(
                pool,
                &run_id,
                AgentRunState::Failed,
                &ended_at,
                None,
                Some(&err_msg),
                None,
            )
            .await?;
            Err(err)
        }
        Ok(outcome) => {
            // 5. Parse selection from structured_output
            let sel_str = serde_json::to_string(&outcome.selection)
                .map_err(|e| AgentError::ParseError(e.to_string()))?;

            let selection = match parse_selection_from_str(&sel_str) {
                Ok(s) => s,
                Err(val_errs) => {
                    let ended_at = now_rfc3339();
                    let err_msg = serde_json::to_string(&val_errs).unwrap_or_default();
                    update_agent_run(
                        pool,
                        &run_id,
                        AgentRunState::Failed,
                        &ended_at,
                        outcome.cost_usd,
                        Some(&err_msg),
                        None,
                    )
                    .await?;
                    return Err(AgentError::Other(format!(
                        "Selection schema validation failed: {}",
                        err_msg
                    )));
                }
            };

            // 6. Submit draft via pipeline (AGENT-11, D-028)
            let draft_res = submit_draft(
                pool,
                SubmitDraftInput {
                    application_id: application_id.to_string(),
                    selection,
                    template_id: None,
                    created_by: runner.name().to_string(),
                    run_id: Some(run_id.clone()),
                },
            )
            .await;

            match draft_res {
                Ok(res) => {
                    let ended_at = now_rfc3339();
                    update_agent_run(
                        pool,
                        &run_id,
                        AgentRunState::Succeeded,
                        &ended_at,
                        outcome.cost_usd,
                        None,
                        None,
                    )
                    .await?;

                    let run = get_agent_run(pool, &run_id)
                        .await?
                        .expect("agent_run must exist");
                    Ok(OrchestrationResult {
                        run_id,
                        run,
                        artifact: Some(res.artifact),
                        warnings: res.warnings,
                    })
                }
                Err(PipelineError::Validation(val_errs)) => {
                    // Business validation failed: mark run failed, create no artifact (AGENT-11)
                    let ended_at = now_rfc3339();
                    let err_msg = serde_json::to_string(&val_errs).unwrap_or_default();
                    update_agent_run(
                        pool,
                        &run_id,
                        AgentRunState::Failed,
                        &ended_at,
                        outcome.cost_usd,
                        Some(&err_msg),
                        None,
                    )
                    .await?;
                    Err(AgentError::Other(format!(
                        "Selection business validation failed: {}",
                        err_msg
                    )))
                }
                Err(other_pipe_err) => {
                    let ended_at = now_rfc3339();
                    let err_msg = other_pipe_err.to_string();
                    update_agent_run(
                        pool,
                        &run_id,
                        AgentRunState::Failed,
                        &ended_at,
                        outcome.cost_usd,
                        Some(&err_msg),
                        None,
                    )
                    .await?;
                    Err(AgentError::Pipeline(other_pipe_err))
                }
            }
        }
    }
}
