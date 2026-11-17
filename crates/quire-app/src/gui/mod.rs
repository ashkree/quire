pub mod applications;
pub mod history;
pub mod log_rotator;
pub mod review;
pub mod run;
pub mod settings;
pub mod templates;
pub mod vault;

use std::process::ExitCode;
use std::time::Duration;

use dioxus::desktop::{Config, WindowBuilder};
use dioxus::prelude::*;
use quire_core::sqlx::SqlitePool;
use quire_core::{get_data_version, init_pool, CoreError, QuirePaths};

pub use log_rotator::{init_gui_logging, RotatingLogFile, RotatingLogWriter, FIVE_MB};

/// Navigation tabs for the GUI shell (SPEC 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Vault,
    Applications,
    Run,
    DraftReview,
    History,
    Templates,
    Settings,
}

impl Tab {
    pub fn label(&self) -> &'static str {
        match self {
            Tab::Vault => "Vault",
            Tab::Applications => "Applications",
            Tab::Run => "Run",
            Tab::DraftReview => "Draft Review",
            Tab::History => "History",
            Tab::Templates => "Templates",
            Tab::Settings => "Settings",
        }
    }
}

/// Shared non-blocking GUI context (GUI-8).
#[derive(Clone, Copy)]
pub struct GuiContext {
    pub active_tab: Signal<Tab>,
    pub refresh_trigger: Signal<u64>,
    pub selected_app_id: Signal<Option<String>>,
    pub selected_artifact_id: Signal<Option<String>>,
}

/// Tracks SQLite `PRAGMA data_version` and detects commits from external processes (ARCH-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataVersionWatcher {
    last_version: i64,
}

impl DataVersionWatcher {
    pub fn new(initial_version: i64) -> Self {
        Self {
            last_version: initial_version,
        }
    }

    pub fn last_version(&self) -> i64 {
        self.last_version
    }

    pub fn check_version(&mut self, current: i64) -> bool {
        if current != self.last_version {
            self.last_version = current;
            true
        } else {
            false
        }
    }

    /// Poll `PRAGMA data_version` once from the database pool (ARCH-2).
    pub async fn poll_step(&mut self, pool: &SqlitePool) -> Result<bool, CoreError> {
        let current = get_data_version(pool).await?;
        Ok(self.check_version(current))
    }
}

/// Launches the Dioxus desktop application (SPEC 12).
pub fn run_gui() -> ExitCode {
    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Error resolving Quire paths: {}", err);
            return ExitCode::from(2);
        }
    };

    // Configure GUI logging to stderr AND <data_dir>/quire.log (ERR-3)
    if let Err(err) = init_gui_logging(&paths.data_dir) {
        eprintln!("Warning: could not initialize file logger: {}", err);
    }

    tracing::info!("Starting Quire GUI");

    let cfg = Config::new().with_window(
        WindowBuilder::new()
            .with_title("Quire — Career Vault & CV Generator")
            .with_inner_size(dioxus::desktop::LogicalSize::new(1200.0, 800.0)),
    );

    dioxus::LaunchBuilder::desktop().with_cfg(cfg).launch(App);

    ExitCode::SUCCESS
}

#[component]
pub fn App() -> Element {
    let paths = use_hook(|| {
        QuirePaths::resolve().unwrap_or_else(|_| QuirePaths::from_base_dir("/tmp/quire-fallback"))
    });

    let paths_for_pool = paths.clone();
    let pool_resource = use_resource(move || {
        let paths = paths_for_pool.clone();
        async move { init_pool(&paths).await }
    });

    let mut active_tab = use_signal(|| Tab::Applications);
    let mut refresh_trigger = use_signal(|| 0u64);
    let selected_app_id = use_signal(|| None::<String>);
    let selected_artifact_id = use_signal(|| None::<String>);

    let ctx = GuiContext {
        active_tab,
        refresh_trigger,
        selected_app_id,
        selected_artifact_id,
    };
    use_context_provider(|| ctx);
    use_context_provider(|| paths.clone());

    // ARCH-2: 1-second background polling loop checking PRAGMA data_version (GUI-8)
    use_future(move || async move {
        // Wait until pool is ready
        let pool = loop {
            if let Some(Ok(p)) = pool_resource.read().as_ref() {
                break p.clone();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };

        let initial = get_data_version(&pool).await.unwrap_or(0);
        let mut watcher = DataVersionWatcher::new(initial);

        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if let Ok(changed) = watcher.poll_step(&pool).await {
                if changed {
                    refresh_trigger += 1;
                }
            }
        }
    });

    let pool_state = pool_resource.read();

    rsx! {
        style { "{GUI_STYLES}" }
        div { class: "app-shell",
            aside { class: "sidebar",
                div { class: "brand",
                    h1 { "Quire" }
                    span { class: "brand-tag", "v{env!(\"CARGO_PKG_VERSION\")}" }
                }
                nav { class: "nav-links",
                    for tab in [
                        Tab::Vault,
                        Tab::Applications,
                        Tab::Run,
                        Tab::DraftReview,
                        Tab::History,
                        Tab::Templates,
                        Tab::Settings,
                    ] {
                        button {
                            key: "{tab.label()}",
                            class: if active_tab() == tab { "nav-item active" } else { "nav-item" },
                            onclick: move |_| {
                                active_tab.set(tab);
                            },
                            "{tab.label()}"
                        }
                    }
                }
                div { class: "sidebar-footer",
                    div { class: "sync-indicator",
                        span { class: "dot" }
                        span { "Sync active (1s)" }
                    }
                }
            }

            main { class: "main-content",
                match &*pool_state {
                    None => rsx! {
                        div { class: "loading-view",
                            div { class: "spinner" }
                            p { "Initializing database..." }
                        }
                    },
                    Some(Err(err)) => rsx! {
                        div { class: "error-card",
                            h3 { "Database Initialization Failed" }
                            p { "{err}" }
                        }
                    },
                    Some(Ok(pool)) => {
                        use_context_provider(|| pool.clone());
                        rsx! {
                            header { class: "content-header",
                                h2 { "{active_tab().label()}" }
                            }
                            div { class: "screen-container",
                                match active_tab() {
                                    Tab::Vault => rsx! {
                                        vault::VaultScreen {}
                                    },
                                    Tab::Applications => rsx! {
                                        applications::ApplicationsScreen {}
                                    },
                                    Tab::Run => rsx! {
                                        run::RunScreen {}
                                    },
                                    Tab::DraftReview => rsx! {
                                        review::DraftReviewScreen {}
                                    },
                                    Tab::History => rsx! {
                                        history::HistoryScreen {}
                                    },
                                    Tab::Templates => rsx! {
                                        templates::TemplatesScreen {}
                                    },
                                    Tab::Settings => rsx! {
                                        settings::SettingsScreen {}
                                    },
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

pub const GUI_STYLES: &str = r#"
:root {
    --bg-primary: #12141a;
    --bg-secondary: #1a1d26;
    --bg-tertiary: #232734;
    --border-color: #2e3446;
    --text-primary: #f0f2f8;
    --text-secondary: #9da5bc;
    --text-muted: #6b7280;
    --accent: #4f80ff;
    --accent-hover: #3b6cd8;
    --success: #22c55e;
    --warning: #f59e0b;
    --danger: #ef4444;
    --radius: 8px;
    --font-sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
}

* {
    box-sizing: border-box;
    margin: 0;
    padding: 0;
}

body, html {
    height: 100%;
    font-family: var(--font-sans);
    background-color: var(--bg-primary);
    color: var(--text-primary);
    overflow: hidden;
}

.app-shell {
    display: flex;
    height: 100vh;
    width: 100vw;
}

.sidebar {
    width: 240px;
    background-color: var(--bg-secondary);
    border-right: 1px solid var(--border-color);
    display: flex;
    flex-direction: column;
    padding: 20px 14px;
    user-select: none;
}

.brand {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin-bottom: 28px;
    padding-left: 10px;
}

.brand h1 {
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.5px;
    color: var(--text-primary);
}

.brand-tag {
    font-size: 11px;
    color: var(--text-muted);
}

.nav-links {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex: 1;
}

.nav-item {
    display: flex;
    align-items: center;
    padding: 10px 14px;
    border-radius: var(--radius);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 14px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: all 0.15s ease;
}

.nav-item:hover {
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
}

.nav-item.active {
    background-color: var(--accent);
    color: #ffffff;
    font-weight: 600;
}

.sidebar-footer {
    padding-top: 14px;
    border-top: 1px solid var(--border-color);
}

.sync-indicator {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-muted);
    padding-left: 8px;
}

.sync-indicator .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background-color: var(--success);
    display: inline-block;
}

.main-content {
    flex: 1;
    display: flex;
    flex-direction: column;
    background-color: var(--bg-primary);
    overflow-y: auto;
}

.content-header {
    padding: 20px 32px;
    border-bottom: 1px solid var(--border-color);
    background-color: var(--bg-secondary);
}

.content-header h2 {
    font-size: 20px;
    font-weight: 600;
}

.screen-container {
    padding: 32px;
    flex: 1;
}

.placeholder-screen {
    background-color: var(--bg-secondary);
    border: 1px dashed var(--border-color);
    border-radius: var(--radius);
    padding: 48px;
    text-align: center;
    color: var(--text-muted);
    font-size: 16px;
}

.error-card {
    margin: 32px;
    background-color: #3b181a;
    border: 1px solid var(--danger);
    border-radius: var(--radius);
    padding: 24px;
}

.error-card h3 {
    color: #fca5a5;
    margin-bottom: 8px;
}

.loading-view {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100%;
    gap: 16px;
    color: var(--text-secondary);
}

.spinner {
    width: 32px;
    height: 32px;
    border: 3px solid var(--border-color);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 1s linear infinite;
}

@keyframes spin {
    to { transform: rotate(360deg); }
}

/* Common UI Elements & Review Styles */
.btn {
    padding: 8px 16px;
    border-radius: var(--radius);
    border: 1px solid transparent;
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: all 0.15s ease;
    text-decoration: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
}
.btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
}
.btn-primary {
    background-color: var(--accent);
    color: #ffffff;
}
.btn-primary:hover:not(:disabled) {
    background-color: var(--accent-hover);
}
.btn-secondary {
    background-color: var(--bg-tertiary);
    border-color: var(--border-color);
    color: var(--text-primary);
}
.btn-secondary:hover:not(:disabled) {
    background-color: #2c3242;
}
.btn-danger {
    background-color: var(--danger);
    color: #ffffff;
}
.btn-danger:hover:not(:disabled) {
    background-color: #dc2626;
}
.btn-sm {
    padding: 6px 12px;
    font-size: 12px;
}

.badge {
    padding: 3px 8px;
    border-radius: 4px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
}
.badge.draft {
    background-color: #854d0e;
    color: #fef08a;
}
.badge.final {
    background-color: #14532d;
    color: #86efac;
}

.alert-banner {
    padding: 12px 16px;
    border-radius: var(--radius);
    margin-bottom: 20px;
    font-size: 13px;
}
.alert-info {
    background-color: #1e293b;
    border: 1px solid #334155;
    color: #93c5fd;
}
.alert-success {
    background-color: #064e3b;
    border: 1px solid #047857;
    color: #a7f3d0;
}
.alert-danger {
    background-color: #450a0a;
    border: 1px solid #991b1b;
    color: #fecaca;
}

.review-layout {
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.review-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding-bottom: 16px;
    border-bottom: 1px solid var(--border-color);
}
.badges-row {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 6px;
}
.meta-text {
    font-size: 12px;
    color: var(--text-muted);
}
.immutable-label {
    font-size: 12px;
    color: var(--success);
    font-weight: 600;
    padding: 6px 12px;
    background-color: #052e16;
    border: 1px solid #14532d;
    border-radius: var(--radius);
}

.review-columns {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 24px;
    align-items: start;
}
.section-title {
    font-size: 16px;
    font-weight: 600;
    margin-bottom: 12px;
}
.page-preview-wrapper {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 16px;
    margin-bottom: 20px;
}
.page-number-tag {
    font-size: 12px;
    color: var(--text-secondary);
    margin-bottom: 8px;
    font-weight: 500;
}
.cv-page-image {
    width: 100%;
    height: auto;
    border-radius: 4px;
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.4);
    display: block;
}

.card {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 20px;
    margin-bottom: 20px;
}
.card-title {
    font-size: 15px;
    font-weight: 600;
    margin-bottom: 14px;
}
.card-header-flex {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 14px;
}
.text-warning {
    color: var(--warning);
}
.warning-item {
    display: flex;
    gap: 12px;
    padding: 12px 0;
    border-bottom: 1px solid var(--border-color);
}
.warning-item:last-child {
    border-bottom: none;
}
.warning-badge {
    padding: 3px 6px;
    background-color: #78350f;
    color: #fde68a;
    font-size: 10px;
    font-weight: 700;
    border-radius: 4px;
    height: fit-content;
}
.warning-content strong {
    font-size: 13px;
    color: var(--text-primary);
}
.warning-message {
    font-size: 12px;
    color: var(--text-secondary);
    margin: 4px 0;
}
.warning-explanation {
    font-size: 11px;
    color: var(--text-muted);
    font-style: italic;
}

.form-group {
    margin-bottom: 16px;
}
.label-with-copy {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 6px;
}
.label-with-copy label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
}
.copy-btn {
    background: transparent;
    border: none;
    color: var(--accent);
    font-size: 11px;
    cursor: pointer;
    font-weight: 500;
}
.copy-btn:hover {
    text-decoration: underline;
}
.input-field, .textarea-field {
    width: 100%;
    padding: 10px 12px;
    background-color: var(--bg-tertiary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
}
.text-readonly {
    background-color: #171a23;
    color: #cbd5e1;
}
.email-body-area {
    resize: vertical;
    line-height: 1.5;
}

/* Modal Confirmation Dialog */
.modal-backdrop {
    position: fixed;
    top: 0;
    left: 0;
    width: 100vw;
    height: 100vh;
    background-color: rgba(0, 0, 0, 0.7);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
}
.modal-dialog {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    width: 480px;
    max-width: 90vw;
    padding: 24px;
    box-shadow: 0 10px 25px rgba(0, 0, 0, 0.5);
}
.modal-title {
    font-size: 18px;
    font-weight: 600;
    margin-bottom: 16px;
    color: var(--text-primary);
}
.modal-body {
    font-size: 13px;
    line-height: 1.6;
    color: var(--text-secondary);
    margin-bottom: 24px;
}
.warning-lead {
    color: var(--danger);
    font-weight: 600;
    margin-bottom: 8px;
}
.modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 12px;
}

/* Run Screen Styles */
.run-screen-view {
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.card-subtitle {
    font-size: 13px;
    color: var(--text-secondary);
    margin-bottom: 18px;
    line-height: 1.5;
}
.run-controls-row {
    display: flex;
    gap: 20px;
    align-items: flex-end;
}
.app-selector-group {
    flex: 1;
    margin-bottom: 0;
}
.run-buttons-group {
    display: flex;
    gap: 12px;
}
.run-status-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 14px 20px;
}
.status-indicator-col, .elapsed-timer-col {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
}
.status-label, .timer-label {
    color: var(--text-muted);
}
.status-val {
    font-weight: 600;
}
.timer-val {
    font-weight: 700;
    font-size: 16px;
    color: var(--text-primary);
}
.font-mono {
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
}
.text-accent {
    color: var(--accent);
}
.text-success {
    color: var(--success);
}
.text-danger {
    color: var(--danger);
}
.pulsing {
    animation: pulse 1.5s infinite;
}
@keyframes pulse {
    0% { opacity: 1; }
    50% { opacity: 0.5; }
    100% { opacity: 1; }
}
.outcome-banner {
    display: flex;
    justify-content: space-between;
    align-items: center;
}
.outcome-failure-content {
    display: flex;
    flex-direction: column;
    gap: 8px;
}
.stderr-console {
    background-color: #0f1117;
    border: 1px solid #7f1d1d;
    border-radius: 4px;
    padding: 10px;
    font-family: ui-monospace, SFMono-Regular, monospace;
    font-size: 11px;
    color: #fca5a5;
    max-height: 150px;
    overflow-y: auto;
    white-space: pre-wrap;
    word-break: break-all;
}
.console-log-container {
    background-color: #0b0d13;
    border: 1px solid var(--border-color);
    border-radius: 6px;
    padding: 16px;
    min-height: 220px;
    max-height: 400px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
}
.empty-log-msg {
    color: var(--text-muted);
    font-style: italic;
    font-size: 13px;
    margin: auto;
}
.console-line {
    display: flex;
    gap: 12px;
    font-size: 12px;
    line-height: 1.4;
}
.console-time {
    color: var(--text-muted);
    font-size: 11px;
    flex-shrink: 0;
}
.console-desc {
    color: #e2e8f0;
}

/* Applications Screen Styles */
.applications-screen-view {
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.apps-header-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
}
.screen-title {
    font-size: 18px;
    font-weight: 700;
}
.screen-subtitle {
    font-size: 13px;
    color: var(--text-secondary);
    margin-top: 4px;
}
.table-container {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    overflow: hidden;
}
.data-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 13px;
    text-align: left;
}
.data-table th {
    background-color: var(--bg-tertiary);
    padding: 12px 16px;
    font-weight: 600;
    color: var(--text-secondary);
    border-bottom: 1px solid var(--border-color);
}
.data-table td {
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-color);
    vertical-align: middle;
}
.data-table tr:last-child td {
    border-bottom: none;
}
.data-table tr:hover td {
    background-color: rgba(255, 255, 255, 0.02);
}
.role-cell {
    display: flex;
    align-items: center;
    gap: 8px;
}
.source-url-link {
    font-size: 11px;
    color: var(--accent);
    text-decoration: none;
}
.source-url-link:hover {
    text-decoration: underline;
}
.status-select {
    padding: 4px 8px;
    border-radius: 4px;
    border: 1px solid var(--border-color);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
}
.status-select.status-new {
    border-color: #3b82f6;
    color: #93c5fd;
}
.status-select.status-drafted {
    border-color: #f59e0b;
    color: #fde68a;
}
.status-select.status-sent {
    border-color: #8b5cf6;
    color: #ddd6fe;
}
.status-select.status-interview {
    border-color: #06b6d4;
    color: #a5f3fc;
}
.status-select.status-offer {
    border-color: #10b981;
    color: #a7f3d0;
}
.status-select.status-rejected {
    border-color: #ef4444;
    color: #fca5a5;
}
.status-select.status-withdrawn {
    border-color: #6b7280;
    color: #d1d5db;
}
.badge-none {
    font-size: 11px;
    color: var(--text-muted);
}
.action-buttons-cell {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
}
.btn-xs {
    padding: 4px 8px;
    font-size: 11px;
}
.font-semibold {
    font-weight: 600;
}
.font-xs {
    font-size: 11px;
}
.text-right {
    text-align: right;
}
.modal-lg {
    width: 680px;
}
.modal-header-flex {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 16px;
}
.modal-close-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 16px;
    cursor: pointer;
}
.modal-close-btn:hover {
    color: var(--text-primary);
}
.form-row-2col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
}
.char-count-badge {
    font-size: 11px;
    color: var(--text-muted);
}
.confirmation-jd-area {
    line-height: 1.5;
    font-family: inherit;
}
.step-lead-text {
    font-size: 13px;
    color: var(--text-secondary);
    margin-bottom: 14px;
}
.alert-warning {
    background-color: #451a03;
    border: 1px solid #b45309;
    color: #fde68a;
}
.empty-state-card {
    background-color: var(--bg-secondary);
    border: 1px dashed var(--border-color);
    border-radius: var(--radius);
    padding: 60px 24px;
    text-align: center;
    color: var(--text-secondary);
}
.empty-state-card h3 {
    color: var(--text-primary);
    margin-bottom: 8px;
}

/* Vault Editor Styles */
.vault-screen-view {
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.vault-subnav-bar {
    display: flex;
    gap: 8px;
    border-bottom: 1px solid var(--border-color);
    padding-bottom: 12px;
}
.subnav-btn {
    padding: 8px 16px;
    background: transparent;
    border: none;
    border-radius: var(--radius);
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: all 0.15s ease;
}
.subnav-btn:hover {
    background-color: var(--bg-secondary);
    color: var(--text-primary);
}
.subnav-btn.active {
    background-color: var(--bg-tertiary);
    color: var(--accent);
    font-weight: 600;
}
.profile-editor-layout {
    display: flex;
    flex-direction: column;
    gap: 24px;
}
.links-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-bottom: 18px;
}
.link-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 10px 14px;
    background-color: var(--bg-tertiary);
    border-radius: var(--radius);
}
.link-info {
    display: flex;
    gap: 12px;
    align-items: baseline;
}
.link-url {
    font-size: 12px;
    color: var(--text-muted);
}
.add-link-form {
    padding-top: 14px;
    border-top: 1px solid var(--border-color);
}
.subheading {
    font-size: 13px;
    font-weight: 600;
    margin-bottom: 10px;
    color: var(--text-secondary);
}
.entries-header-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
}
.add-entry-card {
    border-color: var(--accent);
}
.entries-stack {
    display: flex;
    flex-direction: column;
    gap: 18px;
}
.entry-item-card {
    margin-bottom: 0;
}
.entry-card-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 8px;
}
.entry-title-row {
    display: flex;
    align-items: center;
    gap: 10px;
}
.badge-kind {
    background-color: var(--bg-tertiary);
    color: var(--accent);
}
.entry-title {
    font-size: 15px;
}
.entry-org {
    color: var(--text-secondary);
    font-size: 14px;
}
.entry-meta-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
}
.meta-dot {
    color: var(--text-muted);
}
.entry-desc {
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
    margin-bottom: 16px;
}
.highlights-subcontainer {
    background-color: var(--bg-primary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 14px 18px;
}
.highlights-title {
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    color: var(--text-muted);
    margin-bottom: 12px;
}
.highlight-item-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 0;
    border-bottom: 1px solid rgba(255, 255, 255, 0.05);
}
.highlight-item-row:last-of-type {
    border-bottom: none;
}
.bullet-marker {
    color: var(--accent);
    font-size: 16px;
}
.hl-body {
    flex: 1;
    font-size: 13px;
    line-height: 1.4;
}
.hl-controls {
    display: flex;
    align-items: center;
    gap: 4px;
}
.btn-icon {
    background: transparent;
    border: 1px solid var(--border-color);
    border-radius: 4px;
    color: var(--text-secondary);
    font-size: 10px;
    padding: 3px 6px;
    cursor: pointer;
}
.btn-icon:hover:not(:disabled) {
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
}
.btn-icon:disabled {
    opacity: 0.3;
    cursor: not-allowed;
}
.add-hl-inline-form {
    display: flex;
    gap: 10px;
    margin-top: 14px;
}
.hl-input {
    flex: 1;
}
.skills-chips-container, .tags-chips-container {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 18px;
}
.skill-chip, .tag-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    background-color: var(--bg-tertiary);
    border: 1px solid var(--border-color);
    border-radius: 16px;
    font-size: 12px;
}
.skill-cat {
    color: var(--text-muted);
    font-size: 11px;
}
.chip-delete-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 12px;
    padding: 0 2px;
}
.chip-delete-btn:hover {
    color: var(--danger);
}

/* History Screen Styles */
.history-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 16px 20px;
    margin-bottom: 24px;
}
.history-select-group {
    display: flex;
    align-items: center;
    gap: 12px;
}
.select-app {
    min-width: 320px;
}
.artifact-cards {
    display: flex;
    flex-direction: column;
    gap: 16px;
    margin-top: 16px;
}
.artifact-card {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 16px;
}
.artifact-card-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
}
.artifact-title-row {
    display: flex;
    align-items: center;
    gap: 12px;
}
.artifact-version {
    font-size: 16px;
    font-weight: 700;
    color: var(--text-primary);
}
.artifact-pages {
    font-size: 12px;
    color: var(--text-muted);
}
.artifact-actions {
    display: flex;
    gap: 8px;
}
.artifact-details-grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 16px;
    background-color: var(--bg-tertiary);
    border-radius: 6px;
    padding: 12px 16px;
}
.detail-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
}
.detail-label {
    font-size: 11px;
    text-transform: uppercase;
    color: var(--text-muted);
    font-weight: 600;
}
.detail-value {
    font-size: 13px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
}

/* Templates Screen Styles */
.templates-layout {
    display: grid;
    grid-template-columns: 280px 1fr;
    gap: 24px;
    align-items: start;
}
.templates-sidebar {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    overflow: hidden;
}
.templates-sidebar-header {
    padding: 16px 20px;
    border-bottom: 1px solid var(--border-color);
}
.templates-nav-list {
    display: flex;
    flex-direction: column;
}
.template-list-item {
    padding: 14px 20px;
    border-bottom: 1px solid var(--border-color);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: background 0.15s ease;
}
.template-list-item:last-child {
    border-bottom: none;
}
.template-list-item:hover {
    background-color: var(--bg-tertiary);
}
.template-list-item.active {
    background-color: #1e263d;
    border-left: 3px solid var(--accent);
}
.template-item-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
}
.template-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
}
.template-meta {
    font-size: 12px;
    color: var(--text-muted);
}
.template-editor-pane {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.editor-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    border-bottom: 1px solid var(--border-color);
    padding-bottom: 16px;
}
.editor-header-left {
    display: flex;
    align-items: center;
    gap: 12px;
}
.editor-header-actions {
    display: flex;
    gap: 8px;
}
.template-config-row {
    display: flex;
    align-items: center;
    gap: 16px;
}
.page-target-buttons {
    display: flex;
    gap: 8px;
}
.typst-editor {
    font-family: ui-monospace, SFMono-Regular, "Cascadia Code", monospace;
    font-size: 13px;
    line-height: 1.5;
    background-color: #0d1017;
    color: #e6edf3;
    resize: vertical;
    width: 100%;
}
.diagnostic-list {
    margin-top: 8px;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 4px;
}
.diagnostic-location {
    font-weight: 600;
    color: #fca5a5;
}

/* Settings Screen Styles */
.settings-container {
    max-width: 800px;
    display: flex;
    flex-direction: column;
    gap: 28px;
}
.settings-section {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.subsection-title {
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
    border-bottom: 1px solid var(--border-color);
    padding-bottom: 10px;
}
.checkbox-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
}
.checkbox-label {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 14px;
    cursor: pointer;
    user-select: none;
}
.privacy-notice {
    margin-top: 8px;
    margin-bottom: 0;
}
.settings-actions {
    display: flex;
    gap: 12px;
    margin-top: 8px;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use quire_core::init_pool;
    use tempfile::tempdir;

    #[test]
    fn test_data_version_watcher_state_detection() {
        let mut watcher = DataVersionWatcher::new(1);
        assert_eq!(watcher.last_version(), 1);

        // Same version -> false
        assert!(!watcher.check_version(1));
        assert_eq!(watcher.last_version(), 1);

        // New version -> true and updates state
        assert!(watcher.check_version(2));
        assert_eq!(watcher.last_version(), 2);

        // Same new version -> false
        assert!(!watcher.check_version(2));
    }

    #[tokio::test]
    async fn test_data_version_watcher_with_sqlite_commits() {
        let dir = tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());

        let pool = init_pool(&paths).await.expect("init pool");
        let initial_v = get_data_version(&pool).await.expect("initial v");
        let mut watcher = DataVersionWatcher::new(initial_v);

        // Initial check without changes
        let changed = watcher.poll_step(&pool).await.expect("poll step");
        assert!(!changed, "should not report change when nothing committed");

        // Open a second connection pool representing an external process (e.g. quire --mcp)
        let external_pool = init_pool(&paths).await.expect("external pool");
        let rows_affected = sqlx::query(
            "INSERT INTO tags (id, slug, label) VALUES ('test-tag', 'test-slug', 'Test Tag')",
        )
        .execute(&external_pool)
        .await
        .expect("insert from external pool")
        .rows_affected();
        assert_eq!(rows_affected, 1);

        // Polling step on GUI pool should detect the change made by external pool
        let changed = watcher
            .poll_step(&pool)
            .await
            .expect("poll step after update");
        assert!(
            changed,
            "should detect version change after external commit"
        );

        // Subsequent poll should report false
        let changed_again = watcher.poll_step(&pool).await.expect("poll step again");
        assert!(!changed_again, "should be false after version caught up");
    }
}
