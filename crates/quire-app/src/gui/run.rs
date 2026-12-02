//! Agent run screen with live events streaming and cancellation (SPEC 12, GUI-3).

use dioxus::prelude::*;
use quire_agent::{orchestrate_agent_run, AnyRunner, RunEvent};
use quire_core::sqlx::SqlitePool;
use quire_core::{list_applications, ApplicationSummary, QuirePaths, Settings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

use crate::gui::{CreateMode, GuiContext, Tab};

/// Format elapsed seconds into `mm:ss` or `hh:mm:ss`.
pub fn format_elapsed(seconds: u64) -> String {
    let hrs = seconds / 3600;
    let mins = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hrs > 0 {
        format!("{:02}:{:02}:{:02}", hrs, mins, secs)
    } else {
        format!("{:02}:{:02}", mins, secs)
    }
}

/// Execution status of an agent run (GUI-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Idle,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
}

impl RunStatus {
    pub fn label(&self) -> &'static str {
        match self {
            RunStatus::Idle => "Idle",
            RunStatus::Running => "Running",
            RunStatus::Succeeded => "Succeeded",
            RunStatus::Failed => "Failed",
            RunStatus::Cancelled => "Cancelled",
            RunStatus::TimedOut => "Timed Out",
        }
    }
}

/// Logged event entry during a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventLogEntry {
    pub timestamp_secs: u64,
    pub description: String,
}

/// State tracking logic for the run screen.
#[derive(Debug, Clone, PartialEq)]
pub struct RunScreenState {
    pub status: RunStatus,
    pub elapsed_seconds: u64,
    pub events: Vec<EventLogEntry>,
    pub artifact_id: Option<String>,
    pub error_message: Option<String>,
    pub stderr_tail: Option<String>,
}

impl Default for RunScreenState {
    fn default() -> Self {
        Self::new()
    }
}

impl RunScreenState {
    pub fn new() -> Self {
        Self {
            status: RunStatus::Idle,
            elapsed_seconds: 0,
            events: Vec::new(),
            artifact_id: None,
            error_message: None,
            stderr_tail: None,
        }
    }

    pub fn start_run(&mut self) {
        self.status = RunStatus::Running;
        self.elapsed_seconds = 0;
        self.events.clear();
        self.artifact_id = None;
        self.error_message = None;
        self.stderr_tail = None;
        self.events.push(EventLogEntry {
            timestamp_secs: 0,
            description: "Run initiated".to_string(),
        });
    }

    pub fn record_event(&mut self, ev: RunEvent) {
        let desc = match ev {
            RunEvent::Started => "Agent process started".to_string(),
            RunEvent::ToolCalled { name } => format!("Tool invoked: {}", name),
            RunEvent::Message(msg) => msg,
            RunEvent::Finished => "Agent finished generation".to_string(),
        };
        self.events.push(EventLogEntry {
            timestamp_secs: self.elapsed_seconds,
            description: desc,
        });
    }

    pub fn tick_second(&mut self) {
        if self.status == RunStatus::Running {
            self.elapsed_seconds += 1;
        }
    }

    pub fn finish_success(&mut self, artifact_id: String) {
        self.status = RunStatus::Succeeded;
        self.artifact_id = Some(artifact_id);
    }

    pub fn finish_failure(&mut self, status: RunStatus, error: String, stderr: Option<String>) {
        self.status = status;
        self.error_message = Some(error);
        self.stderr_tail = stderr;
    }
}

#[component]
pub fn RunScreen() -> Element {
    let pool = use_context::<SqlitePool>();
    let paths = use_context::<QuirePaths>();
    let ctx = use_context::<GuiContext>();

    let initial_runner = use_hook(|| {
        Settings::load(&paths)
            .map(|s| s.agent.runner)
            .unwrap_or_else(|_| "claude".to_string())
    });

    let mut selected_app_id = use_signal(|| (ctx.selected_app_id)());
    let mut selected_runner = use_signal(|| initial_runner);
    let mut run_state = use_signal(RunScreenState::new);
    let mut cancel_token_sig = use_signal(|| None::<Arc<CancellationToken>>);

    // Load available applications
    let pool_for_apps = pool.clone();
    let apps_resource = use_resource(move || {
        let pool = pool_for_apps.clone();
        let _ = (ctx.refresh_trigger)();
        async move { list_applications(&pool).await }
    });

    let apps_list: Vec<ApplicationSummary> = {
        let apps = apps_resource.read();
        match &*apps {
            Some(Ok(list)) => list.clone(),
            _ => Vec::new(),
        }
    };

    // Derive effective application ID without mutating signal during render
    let effective_app_id = selected_app_id().or_else(|| apps_list.first().map(|a| a.id.clone()));

    let is_running = run_state.read().status == RunStatus::Running;
    let elapsed = run_state.read().elapsed_seconds;
    let status = run_state.read().status;

    rsx! {
        div { class: "run-screen-view",
            // Header configuration card
            div { class: "card run-config-card",
                h3 { class: "card-title", "Run Agent Tailoring" }
                p { class: "card-subtitle",
                    "Select an application and agent driver (Claude Code or Antigravity CLI) to analyze the job description and compose a tailored CV draft."
                }

                div { class: "run-controls-row",
                    div { class: "form-group app-selector-group",
                        label { "Target Application" }
                        select {
                            class: "input-field",
                            disabled: is_running,
                            value: effective_app_id.clone().unwrap_or_default(),
                            onchange: move |evt| {
                                selected_app_id.set(Some(evt.value()));
                            },
                            if apps_list.is_empty() {
                                option { value: "", "No applications available" }
                            }
                            for app in &apps_list {
                                option {
                                    key: "{app.id}",
                                    value: "{app.id}",
                                    "{app.company} — {app.role}"
                                }
                            }
                        }
                    }

                    div { class: "form-group", style: "min-width: 220px; margin-bottom: 0;",
                        label { "Agent Driver" }
                        select {
                            class: "input-field",
                            disabled: is_running,
                            value: "{selected_runner.read()}",
                            onchange: move |evt| {
                                selected_runner.set(evt.value());
                            },
                            option { value: "claude", "Claude Code (claude)" }
                            option { value: "agy", "Antigravity CLI (agy)" }
                        }
                    }

                    div { class: "run-buttons-group",
                        if !is_running {
                            button {
                                class: "btn btn-primary btn-start-run",
                                disabled: effective_app_id.is_none() || apps_list.is_empty(),
                                onclick: {
                                    let pool = pool.clone();
                                    let app_id_opt = effective_app_id.clone();
                                    move |_| {
                                        let Some(app_id) = app_id_opt.clone() else { return };
                                        let chosen_runner = selected_runner.read().clone();
                                        let token = Arc::new(CancellationToken::new());
                                        cancel_token_sig.set(Some(token.clone()));

                                        run_state.write().start_run();

                                        let is_active = Arc::new(AtomicBool::new(true));
                                        let is_active_ticker = is_active.clone();
                                        let ticker_token = token.clone();
                                        spawn(async move {
                                            while is_active_ticker.load(Ordering::SeqCst) {
                                                tokio::time::sleep(Duration::from_secs(1)).await;
                                                if ticker_token.is_cancelled() || !is_active_ticker.load(Ordering::SeqCst) {
                                                    break;
                                                }
                                                run_state.write().tick_second();
                                            }
                                        });

                                        let pool = pool.clone();
                                        let mut ctx = ctx;
                                        spawn(async move {
                                            let paths = match QuirePaths::resolve() {
                                                Ok(p) => p,
                                                Err(e) => {
                                                    is_active.store(false, Ordering::SeqCst);
                                                    run_state.write().finish_failure(
                                                        RunStatus::Failed,
                                                        format!("Failed to resolve paths: {}", e),
                                                        None,
                                                    );
                                                    return;
                                                }
                                            };
                                            let settings = Settings::load(&paths).unwrap_or_default();
                                            let runner = AnyRunner::from_settings(
                                                &paths,
                                                &settings,
                                                Some(&chosen_runner),
                                            );

                                            let (tx, mut rx) = tokio::sync::mpsc::channel(64);

                                            // Event receiver background task
                                            spawn(async move {
                                                while let Some(ev) = rx.recv().await {
                                                    run_state.write().record_event(ev);
                                                }
                                            });

                                            let result = orchestrate_agent_run(
                                                &runner,
                                                &pool,
                                                &paths,
                                                &settings,
                                                &app_id,
                                                tx,
                                                (*token).clone(),
                                            )
                                            .await;

                                            is_active.store(false, Ordering::SeqCst);

                                            match result {
                                                Ok(outcome) => {
                                                    if let Some(artifact) = outcome.artifact {
                                                        let art_id = artifact.id;
                                                        run_state.write().finish_success(art_id.clone());
                                                        ctx.selected_artifact_id.set(Some(art_id));
                                                        ctx.refresh_trigger += 1;
                                                        ctx.create_mode.set(CreateMode::DraftReview);
                                                        ctx.active_tab.set(Tab::Create);
                                                    } else {
                                                        run_state.write().finish_failure(
                                                            RunStatus::Failed,
                                                            "Run completed without producing an artifact".to_string(),
                                                            None,
                                                        );
                                                    }
                                                }
                                                Err(err) => {
                                                    let is_cancelled = token.is_cancelled();
                                                    let final_status = if is_cancelled {
                                                        RunStatus::Cancelled
                                                    } else {
                                                        RunStatus::Failed
                                                    };
                                                    run_state.write().finish_failure(
                                                        final_status,
                                                        err.to_string(),
                                                        None,
                                                    );
                                                }
                                            }
                                        });
                                    }
                                },
                                "Start Agent Run"
                            }
                        } else {
                            button {
                                class: "btn btn-danger btn-cancel-run",
                                onclick: move |_| {
                                    if let Some(token) = cancel_token_sig.read().as_ref() {
                                        token.cancel();
                                        run_state.write().status = RunStatus::Cancelled;
                                    }
                                },
                                "Cancel Run"
                            }
                        }
                    }
                }
            }

            // Status bar
            div { class: "run-status-bar",
                div { class: "status-indicator-col",
                    span { class: "status-label", "Status: " }
                    span {
                        class: match status {
                            RunStatus::Idle => "status-val text-muted",
                            RunStatus::Running => "status-val text-accent pulsing",
                            RunStatus::Succeeded => "status-val text-success",
                            RunStatus::Failed | RunStatus::Cancelled | RunStatus::TimedOut => "status-val text-danger",
                        },
                        "{status.label()}"
                    }
                }
                div { class: "elapsed-timer-col",
                    span { class: "timer-label", "Elapsed: " }
                    span { class: "timer-val font-mono", "{format_elapsed(elapsed)}" }
                }
            }

            // Outcome banners
            match status {
                RunStatus::Succeeded => {
                    let art_id = run_state.read().artifact_id.clone().unwrap_or_default();
                    rsx! {
                        div { class: "alert-banner alert-success outcome-banner",
                            div { class: "outcome-text",
                                strong { "Run Succeeded! " }
                                span { "Draft CV and outreach email generated." }
                            }
                            button {
                                class: "btn btn-primary btn-sm",
                                onclick: {
                                    let mut ctx = ctx;
                                    let art_id = art_id.clone();
                                    move |_| {
                                        ctx.selected_artifact_id.set(Some(art_id.clone()));
                                        ctx.create_mode.set(CreateMode::DraftReview);
                                        ctx.active_tab.set(Tab::Create);
                                    }
                                },
                                "Open in Draft Review ->"
                            }
                        }
                    }
                },
                RunStatus::Failed | RunStatus::Cancelled | RunStatus::TimedOut => {
                    let err_msg = run_state.read().error_message.clone().unwrap_or_else(|| "Unknown error occurred".to_string());
                    let stderr = run_state.read().stderr_tail.clone();
                    rsx! {
                        div { class: "alert-banner alert-danger outcome-banner",
                            div { class: "outcome-failure-content",
                                strong { "{status.label()}: " }
                                span { "{err_msg}" }
                                if let Some(stderr_txt) = stderr {
                                    pre { class: "stderr-console", "{stderr_txt}" }
                                }
                            }
                            button {
                                class: "btn btn-secondary btn-sm",
                                onclick: {
                                    move |_| {
                                        run_state.write().status = RunStatus::Idle;
                                    }
                                },
                                "Dismiss / Retry"
                            }
                        }
                    }
                },
                _ => rsx! {},
            }

            // Live event stream
            div { class: "card event-stream-card",
                h3 { class: "card-title", "Live Event Stream" }
                div { class: "console-log-container",
                    if run_state.read().events.is_empty() {
                        div { class: "empty-log-msg", "No events yet. Start a run to see progress here." }
                    } else {
                        for (idx, entry) in run_state.read().events.iter().enumerate() {
                            div { key: "{idx}", class: "console-line",
                                span { class: "console-time font-mono", "[+{format_elapsed(entry.timestamp_secs)}]" }
                                span { class: "console-desc", "{entry.description}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_elapsed() {
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(9), "00:09");
        assert_eq!(format_elapsed(59), "00:59");
        assert_eq!(format_elapsed(60), "01:00");
        assert_eq!(format_elapsed(125), "02:05");
        assert_eq!(format_elapsed(3599), "59:59");
        assert_eq!(format_elapsed(3600), "01:00:00");
        assert_eq!(format_elapsed(3665), "01:01:05");
    }

    #[test]
    fn test_run_screen_state_transitions() {
        let mut state = RunScreenState::new();
        assert_eq!(state.status, RunStatus::Idle);
        assert_eq!(state.elapsed_seconds, 0);
        assert!(state.events.is_empty());

        // Start run
        state.start_run();
        assert_eq!(state.status, RunStatus::Running);
        assert_eq!(state.events.len(), 1);
        assert_eq!(state.events[0].description, "Run initiated");

        // Tick seconds
        state.tick_second();
        state.tick_second();
        assert_eq!(state.elapsed_seconds, 2);

        // Record events
        state.record_event(RunEvent::Started);
        state.record_event(RunEvent::ToolCalled {
            name: "mcp__quire__get_vault".to_string(),
        });
        state.record_event(RunEvent::Message(
            "Composing tailored highlights".to_string(),
        ));
        state.record_event(RunEvent::Finished);

        assert_eq!(state.events.len(), 5);
        assert_eq!(state.events[1].description, "Agent process started");
        assert_eq!(
            state.events[2].description,
            "Tool invoked: mcp__quire__get_vault"
        );
        assert_eq!(state.events[3].description, "Composing tailored highlights");
        assert_eq!(state.events[4].description, "Agent finished generation");

        // Finish success
        state.finish_success("artifact-123".to_string());
        assert_eq!(state.status, RunStatus::Succeeded);
        assert_eq!(state.artifact_id.as_deref(), Some("artifact-123"));

        // Tick when not running does not increase elapsed
        state.tick_second();
        assert_eq!(state.elapsed_seconds, 2);

        // Failure transition
        state.finish_failure(
            RunStatus::TimedOut,
            "Operation timed out".to_string(),
            Some("stderr output".to_string()),
        );
        assert_eq!(state.status, RunStatus::TimedOut);
        assert_eq!(state.error_message.as_deref(), Some("Operation timed out"));
        assert_eq!(state.stderr_tail.as_deref(), Some("stderr output"));

        // Retry / restart resets fields
        state.start_run();
        assert_eq!(state.status, RunStatus::Running);
        assert_eq!(state.elapsed_seconds, 0);
        assert_eq!(state.events.len(), 1);
        assert!(state.error_message.is_none());
        assert!(state.stderr_tail.is_none());
    }

    #[test]
    fn test_run_status_labels() {
        assert_eq!(RunStatus::Idle.label(), "Idle");
        assert_eq!(RunStatus::Running.label(), "Running");
        assert_eq!(RunStatus::Succeeded.label(), "Succeeded");
        assert_eq!(RunStatus::Failed.label(), "Failed");
        assert_eq!(RunStatus::Cancelled.label(), "Cancelled");
        assert_eq!(RunStatus::TimedOut.label(), "Timed Out");
    }
}
