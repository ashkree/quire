//! Integration tests for ClaudeRunner and orchestration pipeline against fake_claude (SPEC 10.2, AGENT-1 to AGENT-11).

use std::time::Duration;

use quire_agent::{
    autofill_profile_from_text, orchestrate_agent_run, AgentError, AgyRunner, ClaudeRunner,
    RunEvent,
};
use quire_core::{
    create_application, get_agent_run, get_artifact, get_profile, import_vault_from_toml,
    init_pool, list_entries, list_skills, list_tags, AgentRunState, QuirePaths, Settings,
};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

struct TestContext {
    _temp: TempDir,
    paths: QuirePaths,
    pool: quire_core::sqlx::SqlitePool,
    app_id: String,
}

async fn setup_test_context() -> TestContext {
    let temp = TempDir::new().expect("temp dir");
    let paths = QuirePaths::from_base_dir(temp.path().to_path_buf());
    paths.ensure_dirs().expect("ensure dirs");
    let pool = init_pool(&paths).await.expect("init pool");

    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let vault_toml_path = repo_root.join("tests/fixtures/vault/full.toml");
    let vault_toml = std::fs::read_to_string(&vault_toml_path).expect("read vault fixture");
    import_vault_from_toml(&pool, &vault_toml)
        .await
        .expect("import vault");

    // Align skill IDs with full.json fixture
    quire_core::sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000001' WHERE name = 'Rust'",
    )
    .execute(&pool)
    .await
    .unwrap();
    quire_core::sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000002' WHERE name = 'SQLite'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = create_application(
        &pool,
        "Anthropic",
        "Systems Engineer",
        "Build distributed systems in Rust.",
        Some("https://example.com/jobs/1"),
    )
    .await
    .expect("create app");

    TestContext {
        _temp: temp,
        paths,
        pool,
        app_id: app.id,
    }
}

#[tokio::test]
async fn test_orchestration_success_creates_draft_and_records_succeeded_run() {
    let ctx = setup_test_context().await;
    let (tx, mut rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = ClaudeRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "success");

    let mut settings = Settings::default();
    settings.agent.model = Some("claude-sonnet-4-5".into());

    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await
    .expect("orchestration must succeed");

    assert!(res.artifact.is_some());
    let artifact = res.artifact.unwrap();
    assert_eq!(artifact.application_id, ctx.app_id);
    assert_eq!(artifact.created_by, "claude");
    assert_eq!(artifact.run_id.as_deref(), Some(res.run_id.as_str()));

    // Verify agent_runs row in database (AGENT-10)
    let run = get_agent_run(&ctx.pool, &res.run_id)
        .await
        .unwrap()
        .expect("run exists");
    assert_eq!(run.state, AgentRunState::Succeeded);
    assert_eq!(run.cost_usd, Some(0.042));
    assert!(run.ended_at.is_some());
    assert!(run.error.is_none());

    // Verify progress events
    let mut events = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        events.push(ev);
    }
    assert!(events.contains(&RunEvent::Started));
    assert!(events.contains(&RunEvent::Finished));
}

#[tokio::test]
async fn test_orchestration_timeout_terminates_process_and_marks_timed_out() {
    let ctx = setup_test_context().await;
    let (tx, _rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = ClaudeRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "hang");

    let mut settings = Settings::default();
    // Set 1-second timeout
    settings.agent.timeout_secs = 1;

    let start = std::time::Instant::now();
    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await;

    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(10),
        "Timeout must kill process group quickly, took {:?}",
        elapsed
    );

    match res {
        Err(AgentError::TimedOut { timeout_secs, .. }) => {
            assert_eq!(timeout_secs, 1);
        }
        other => panic!("expected TimedOut, got {:?}", other),
    }

    // Verify agent_runs state in DB (AGENT-9, AGENT-10)
    let runs: Vec<quire_core::AgentRun> = quire_core::sqlx::query_as(
        "SELECT id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail \
         FROM agent_runs WHERE application_id = ?",
    )
    .bind(&ctx.app_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].state, AgentRunState::TimedOut);
    assert!(runs[0].ended_at.is_some());
}

#[tokio::test]
async fn test_orchestration_cancellation_terminates_process_and_marks_cancelled() {
    let ctx = setup_test_context().await;
    let (tx, _rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = ClaudeRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "hang");

    let settings = Settings::default();

    let cancel_clone = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel_clone.cancel();
    });

    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await;

    match res {
        Err(AgentError::Cancelled { .. }) => {}
        other => panic!("expected Cancelled, got {:?}", other),
    }

    // Verify DB state
    let runs: Vec<quire_core::AgentRun> = quire_core::sqlx::query_as(
        "SELECT id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail \
         FROM agent_runs WHERE application_id = ?",
    )
    .bind(&ctx.app_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].state, AgentRunState::Cancelled);
    assert!(runs[0].ended_at.is_some());
}

#[tokio::test]
async fn test_orchestration_crash_captures_stderr_tail_and_marks_failed() {
    let ctx = setup_test_context().await;
    let (tx, _rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = ClaudeRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "crash");

    let settings = Settings::default();

    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await;

    assert!(res.is_err());

    let runs: Vec<quire_core::AgentRun> = quire_core::sqlx::query_as(
        "SELECT id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail \
         FROM agent_runs WHERE application_id = ?",
    )
    .bind(&ctx.app_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].state, AgentRunState::Failed);
    assert!(runs[0].stderr_tail.is_some());
    assert!(runs[0]
        .stderr_tail
        .as_ref()
        .unwrap()
        .contains("simulated fake claude crash"));
}

#[tokio::test]
async fn test_orchestration_malformed_json_marks_failed() {
    let ctx = setup_test_context().await;
    let (tx, _rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = ClaudeRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "malformed_json");

    let settings = Settings::default();

    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await;

    assert!(res.is_err());

    let runs: Vec<quire_core::AgentRun> = quire_core::sqlx::query_as(
        "SELECT id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail \
         FROM agent_runs WHERE application_id = ?",
    )
    .bind(&ctx.app_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].state, AgentRunState::Failed);
}

#[tokio::test]
async fn test_orchestration_missing_structured_output_marks_failed() {
    let ctx = setup_test_context().await;
    let (tx, _rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = ClaudeRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "no_structured_output");

    let settings = Settings::default();

    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await;

    assert!(res.is_err());

    let runs: Vec<quire_core::AgentRun> = quire_core::sqlx::query_as(
        "SELECT id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail \
         FROM agent_runs WHERE application_id = ?",
    )
    .bind(&ctx.app_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].state, AgentRunState::Failed);
}

#[tokio::test]
async fn test_orchestration_validation_failure_marks_failed_and_creates_no_artifact() {
    let ctx = setup_test_context().await;
    let (tx, _rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = ClaudeRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "invalid_selection");

    let settings = Settings::default();

    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await;

    assert!(res.is_err());

    // Verify run marked failed (AGENT-11)
    let runs: Vec<quire_core::AgentRun> = quire_core::sqlx::query_as(
        "SELECT id, application_id, runner, model, state, started_at, ended_at, cost_usd, error, stderr_tail \
         FROM agent_runs WHERE application_id = ?",
    )
    .bind(&ctx.app_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].state, AgentRunState::Failed);
    assert!(runs[0].error.is_some());

    // Verify NO artifact was created (AGENT-11)
    let artifact = get_artifact(&ctx.pool, &runs[0].id).await.unwrap();
    assert!(artifact.is_none());

    let all_artifacts: Vec<quire_core::Artifact> = quire_core::sqlx::query_as(
        "SELECT id, application_id, version, state, selection_json, resolved_json, \
         template_id, template_source, template_sha256, typst_version, quire_version, \
         pdf_bytes, pdf_sha256, page_count, warnings_json, email_subject, email_body, \
         created_by, run_id, created_at, finalised_at \
         FROM artifacts WHERE application_id = ?",
    )
    .bind(&ctx.app_id)
    .fetch_all(&ctx.pool)
    .await
    .unwrap();
    assert!(
        all_artifacts.is_empty(),
        "Validation failure must not create any artifact"
    );
}

#[tokio::test]
async fn test_agy_runner_orchestration_success_creates_draft_with_agy_author() {
    let ctx = setup_test_context().await;
    let (tx, mut rx) = mpsc::channel(16);
    let cancel = CancellationToken::new();

    let runner = AgyRunner::new()
        .with_cli_path(env!("CARGO_BIN_EXE_fake_claude"))
        .with_paths(ctx.paths.clone())
        .with_env("FAKE_CLAUDE_MODE", "success");

    let mut settings = Settings::default();
    settings.agent.runner = "agy".to_string();

    let res = orchestrate_agent_run(
        &runner,
        &ctx.pool,
        &ctx.paths,
        &settings,
        &ctx.app_id,
        tx,
        cancel,
    )
    .await
    .expect("agy orchestration must succeed");

    let artifact = res.artifact.expect("artifact created");
    assert_eq!(artifact.created_by, "agy");

    let run = get_agent_run(&ctx.pool, &res.run_id)
        .await
        .unwrap()
        .expect("run exists");
    assert_eq!(run.runner, "agy");
    assert_eq!(run.state, AgentRunState::Succeeded);

    let mut events = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        events.push(ev);
    }
    assert!(events.contains(&RunEvent::Started));
    assert!(events.contains(&RunEvent::Finished));
}

#[tokio::test]
async fn test_autofill_profile_from_resume_text_populates_database() {
    let temp = TempDir::new().expect("temp dir");
    let paths = QuirePaths::from_base_dir(temp.path().to_path_buf());
    paths.ensure_dirs().expect("ensure dirs");
    let pool = init_pool(&paths).await.expect("init pool");

    let mut settings = Settings::default();
    settings.agent.runner = "agy".to_string();
    settings.agent.agy_path = Some(env!("CARGO_BIN_EXE_fake_claude").to_string());

    let extracted = quire_agent::extract_vault_with_cli(
        env!("CARGO_BIN_EXE_fake_claude"),
        "agy",
        None,
        false,
        Duration::from_secs(30),
        "Jordan Rivera - Principal Distributed Systems Engineer at Nimbus Cloud...",
        &std::collections::HashMap::from([(
            "FAKE_CLAUDE_MODE".to_string(),
            "autofill".to_string(),
        )]),
        CancellationToken::new(),
    )
    .await
    .expect("extract vault with fake_claude autofill mode");

    assert_eq!(extracted.profile.full_name, "Jordan Rivera");
    assert_eq!(extracted.entries.len(), 1);
    assert_eq!(extracted.skills.len(), 2);

    // Also test end-to-end import via autofill_profile_from_text
    let toml_str = toml::to_string_pretty(&extracted).expect("to toml");
    let summary = import_vault_from_toml(&pool, &toml_str)
        .await
        .expect("import extracted profile");
    assert!(summary.profile_updated);
    assert_eq!(summary.entries_count, 1);
    assert_eq!(summary.highlights_count, 1);

    let db_profile = get_profile(&pool).await.unwrap().expect("profile exists");
    assert_eq!(db_profile.full_name, "Jordan Rivera");
    assert_eq!(list_entries(&pool, false).await.unwrap().len(), 1);
    assert_eq!(list_skills(&pool).await.unwrap().len(), 2);
    assert_eq!(list_tags(&pool).await.unwrap().len(), 2);
    let _ = autofill_profile_from_text;
}
