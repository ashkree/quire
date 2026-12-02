pub mod applications;
pub mod chat;
pub mod history;
pub mod log_rotator;
pub mod review;
pub mod run;
pub mod settings;
pub mod templates;
pub mod vault;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use dioxus::desktop::{Config, WindowBuilder};
use dioxus::prelude::*;
use quire_core::sqlx::SqlitePool;
use quire_core::{get_data_version, init_pool, CoreError, QuirePaths};
use tokio_util::sync::CancellationToken;

pub use log_rotator::{init_gui_logging, RotatingLogFile, RotatingLogWriter, FIVE_MB};

/// Navigation tabs for the GUI shell (SPEC 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Vault,
    Chat,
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
            Tab::Vault => "Profile",
            Tab::Chat => "Chat",
            Tab::Applications => "Applications",
            Tab::Run => "Run",
            Tab::DraftReview => "Draft Review",
            Tab::History => "History",
            Tab::Templates => "Templates",
            Tab::Settings => "Settings",
        }
    }
    pub fn subtitle(&self) -> &'static str {
        match self {
            Tab::Vault => "Maintain your career profile, experience entries, verbatim highlights, skills, and tags, or auto-fill from an existing resume.",
            Tab::Chat => "Talk naturally with your configured agent to update your career profile, log job applications, and draft CVs via MCP tools.",
            Tab::Applications => "Track job applications, fetch or paste job descriptions, and manage statuses.",
            Tab::Run => "Run Claude Code or Antigravity (agy) against your career profile to compose a tailored CV and email draft.",
            Tab::DraftReview => "Inspect 2x page previews, check validation warnings, copy outreach emails, and finalise.",
            Tab::History => "Browse all draft and finalised CV versions for each job application.",
            Tab::Templates => "Customize Typst CV templates and target page counts with compile-time validation.",
            Tab::Settings => "Configure agent runner (Claude or AGY), paths, timeouts, budgets, intake privacy, and export filenames.",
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
    pub chat_state: Signal<chat::ChatSessionState>,
    pub chat_cancel_token: Signal<Option<Arc<CancellationToken>>>,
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
    // Configure Wayland / WebKitGTK environment variables BEFORE GTK or Tokio initializes.
    // Dioxus 0.7 calls disable_dma_buf() after EventLoopBuilder::build() (which already ran gtk::init()),
    // causing a Wayland parent / X11 WebKit subprocess mismatch and DMA-BUF freezes on Wayland compositors.
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        if std::env::var("XDG_SESSION_TYPE").unwrap_or_default() == "wayland"
            && std::env::var_os("DISPLAY").is_some()
            && std::env::var_os("GDK_BACKEND").is_none()
        {
            std::env::set_var("GDK_BACKEND", "x11");
        }
    }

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

    let cfg = Config::new()
        .with_background_color((15, 17, 23, 255))
        .with_window(
            WindowBuilder::new()
                .with_title("Quire — Career Profile & CV Generator")
                .with_inner_size(dioxus::desktop::LogicalSize::new(1240.0, 820.0)),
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
    let chat_state = use_signal(chat::ChatSessionState::new);
    let chat_cancel_token = use_signal(|| None::<Arc<CancellationToken>>);

    let ctx = GuiContext {
        active_tab,
        refresh_trigger,
        selected_app_id,
        selected_artifact_id,
        chat_state,
        chat_cancel_token,
    };
    use_context_provider(|| ctx);
    use_context_provider(|| paths.clone());

    // ARCH-2: 1-second background polling loop checking PRAGMA data_version (GUI-8)
    use_future(move || async move {
        // Wait until pool is ready without holding a signal read guard across await points
        let pool = loop {
            let maybe_pool = {
                let guard = pool_resource.read();
                guard.as_ref().and_then(|res| res.as_ref().ok()).cloned()
            };
            if let Some(p) = maybe_pool {
                break p;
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

    let pool_snapshot: Option<Result<SqlitePool, String>> = {
        let guard = pool_resource.read();
        guard
            .as_ref()
            .map(|res| res.as_ref().cloned().map_err(|e| e.to_string()))
    };

    rsx! {
        style { "{GUI_STYLES}" }
        div { class: "app-shell",
            aside { class: "sidebar",
                div { class: "brand",
                    div { class: "brand-logo", "Q" }
                    div { class: "brand-text",
                        h1 { "Quire" }
                        span { class: "brand-tag", "Career Profile v{env!(\"CARGO_PKG_VERSION\")}" }
                    }
                }
                div { class: "nav-section-label", "WORKSPACE" }
                nav { class: "nav-links",
                    for tab in [
                        Tab::Vault,
                        Tab::Chat,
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
                            span { class: "nav-item-label", "{tab.label()}" }
                        }
                    }
                }
                div { class: "sidebar-footer",
                    div { class: "sync-indicator",
                        span { class: "dot" }
                        span { "SQLite live sync (1s)" }
                    }
                }
            }

            main { class: "main-content",
                match pool_snapshot {
                    None => rsx! {
                        div { class: "loading-view",
                            div { class: "spinner" }
                            p { "Initializing career vault database..." }
                        }
                    },
                    Some(Err(err)) => rsx! {
                        div { class: "error-card",
                            h3 { "Database Initialization Failed" }
                            p { "{err}" }
                        }
                    },
                    Some(Ok(pool)) => rsx! {
                        MainWorkspace { pool: PoolProp(pool) }
                    },
                }
            }
        }
    }
}

#[derive(Clone)]
struct PoolProp(SqlitePool);

impl PartialEq for PoolProp {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

#[component]
fn MainWorkspace(pool: PoolProp) -> Element {
    // Provide SqlitePool unconditionally at the top level of MainWorkspace (rules of hooks)
    use_context_provider(|| pool.0.clone());
    let ctx = use_context::<GuiContext>();
    let current_tab = (ctx.active_tab)();

    rsx! {
        header { class: "content-header",
            div { class: "content-header-titles",
                h2 { "{current_tab.label()}" }
                p { class: "content-header-subtitle", "{current_tab.subtitle()}" }
            }
        }
        div { class: "screen-container",
            match current_tab {
                Tab::Vault => rsx! {
                    vault::VaultScreen {}
                },
                Tab::Chat => rsx! {
                    chat::ChatScreen {}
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
}

pub const GUI_STYLES: &str = r#"
:root {
    color-scheme: dark;
    --bg-primary: #0f1117;
    --bg-secondary: #161922;
    --bg-tertiary: #1e2330;
    --bg-elevated: #252b3b;
    --border-color: #2a3142;
    --border-subtle: #202634;
    --text-primary: #f1f5f9;
    --text-secondary: #94a3b8;
    --text-muted: #64748b;
    --accent: #3b82f6;
    --accent-hover: #2563eb;
    --accent-soft: rgba(59, 130, 246, 0.14);
    --success: #10b981;
    --warning: #f59e0b;
    --danger: #ef4444;
    --radius: 8px;
    --radius-lg: 10px;
    --font-sans: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
    --shadow-sm: 0 1px 3px rgba(0, 0, 0, 0.25);
    --shadow-md: 0 4px 12px rgba(0, 0, 0, 0.35);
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
    -webkit-font-smoothing: antialiased;
    font-size: 14px;
    line-height: 1.5;
}

/* Custom Dark Scrollbars */
::-webkit-scrollbar {
    width: 8px;
    height: 8px;
}
::-webkit-scrollbar-track {
    background: var(--bg-primary);
}
::-webkit-scrollbar-thumb {
    background: var(--border-color);
    border-radius: 4px;
}
::-webkit-scrollbar-thumb:hover {
    background: var(--text-muted);
}

.app-shell {
    display: flex;
    height: 100vh;
    width: 100vw;
    background-color: var(--bg-primary);
}

/* Sidebar */
.sidebar {
    width: 248px;
    flex-shrink: 0;
    background-color: var(--bg-secondary);
    border-right: 1px solid var(--border-color);
    display: flex;
    flex-direction: column;
    padding: 20px 14px;
    user-select: none;
}

.brand {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 24px;
    padding: 4px 10px;
}

.brand-logo {
    width: 34px;
    height: 34px;
    border-radius: 8px;
    background: linear-gradient(135deg, #3b82f6, #1d4ed8);
    color: #ffffff;
    font-weight: 700;
    font-size: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 2px 8px rgba(59, 130, 246, 0.35);
    flex-shrink: 0;
}

.brand-text {
    display: flex;
    flex-direction: column;
}

.brand h1 {
    font-size: 18px;
    font-weight: 700;
    letter-spacing: -0.4px;
    color: var(--text-primary);
    line-height: 1.2;
}

.brand-tag {
    font-size: 11px;
    color: var(--text-muted);
    font-weight: 500;
}

.nav-section-label {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: var(--text-muted);
    padding: 0 12px;
    margin-bottom: 8px;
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
    padding: 10px 12px;
    border-radius: var(--radius);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 13.5px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background-color 0.12s ease, color 0.12s ease, border-color 0.12s ease;
}

.nav-item:hover {
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
}

.nav-item.active {
    background-color: var(--accent-soft);
    border-color: rgba(59, 130, 246, 0.35);
    color: #60a5fa;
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
    padding: 4px 10px;
}

.sync-indicator .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background-color: var(--success);
    box-shadow: 0 0 6px rgba(16, 185, 129, 0.6);
    display: inline-block;
    flex-shrink: 0;
}

/* Main Content Area */
.main-content {
    flex: 1;
    display: flex;
    flex-direction: column;
    background-color: var(--bg-primary);
    overflow-y: auto;
    min-width: 0;
}

.content-header {
    padding: 18px 32px;
    border-bottom: 1px solid var(--border-color);
    background-color: var(--bg-secondary);
    position: sticky;
    top: 0;
    z-index: 10;
}

.content-header-titles {
    display: flex;
    flex-direction: column;
    gap: 2px;
}

.content-header h2 {
    font-size: 19px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.2px;
}

.content-header-subtitle {
    font-size: 12.5px;
    color: var(--text-secondary);
}

.screen-container {
    padding: 28px 32px;
    flex: 1;
    max-width: 1280px;
    width: 100%;
    margin: 0 auto;
}

/* Screen Root Containers */
.vault-screen-view,
.entries-editor-view,
.skills-editor-view,
.tags-editor-view,
.applications-screen-view,
.run-screen-view,
.draft-review-view,
.history-screen,
.templates-screen,
.settings-screen {
    display: flex;
    flex-direction: column;
    gap: 20px;
}

.placeholder-screen,
.empty-state-card {
    background-color: var(--bg-secondary);
    border: 1px dashed var(--border-color);
    border-radius: var(--radius-lg);
    padding: 52px 24px;
    text-align: center;
    color: var(--text-secondary);
    font-size: 14px;
}

.placeholder-screen h3,
.empty-state-card h3 {
    color: var(--text-primary);
    font-size: 16px;
    font-weight: 600;
    margin-bottom: 6px;
}

.error-card {
    margin: 32px;
    background-color: #2c1215;
    border: 1px solid var(--danger);
    border-radius: var(--radius-lg);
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
    min-height: 280px;
    gap: 14px;
    color: var(--text-secondary);
}

.spinner {
    width: 30px;
    height: 30px;
    border: 3px solid var(--border-color);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
}

@keyframes spin {
    to { transform: rotate(360deg); }
}

/* Buttons */
.btn {
    padding: 8px 16px;
    border-radius: var(--radius);
    border: 1px solid transparent;
    font-size: 13px;
    font-weight: 500;
    font-family: inherit;
    cursor: pointer;
    transition: background-color 0.12s ease, border-color 0.12s ease, opacity 0.12s ease;
    text-decoration: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    white-space: nowrap;
    line-height: 1.25;
}
.btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
}
.btn-primary {
    background-color: var(--accent);
    color: #ffffff;
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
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
    background-color: var(--bg-elevated);
    border-color: #3a445c;
}
.btn-danger {
    background-color: rgba(239, 68, 68, 0.16);
    border-color: rgba(239, 68, 68, 0.4);
    color: #fca5a5;
}
.btn-danger:hover:not(:disabled) {
    background-color: var(--danger);
    border-color: var(--danger);
    color: #ffffff;
}
.btn-sm {
    padding: 6px 12px;
    font-size: 12.5px;
}
.btn-xs {
    padding: 4px 10px;
    font-size: 11.5px;
    border-radius: 6px;
}

/* Badges */
.badge {
    display: inline-flex;
    align-items: center;
    padding: 3px 8px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.03em;
}
.badge.draft {
    background-color: rgba(245, 158, 11, 0.15);
    border: 1px solid rgba(245, 158, 11, 0.35);
    color: #fcd34d;
}
.badge.final {
    background-color: rgba(16, 185, 129, 0.15);
    border: 1px solid rgba(16, 185, 129, 0.35);
    color: #6ee7b7;
}
.badge-kind {
    background-color: var(--accent-soft);
    border: 1px solid rgba(59, 130, 246, 0.3);
    color: #93c5fd;
}
.badge-none {
    font-size: 11.5px;
    color: var(--text-muted);
}

/* Alert Banners */
.alert-banner {
    padding: 12px 16px;
    border-radius: var(--radius);
    font-size: 13px;
    line-height: 1.5;
}
.alert-info {
    background-color: #172554;
    border: 1px solid #1e40af;
    color: #bfdbfe;
}
.alert-success {
    background-color: #06392a;
    border: 1px solid #059669;
    color: #a7f3d0;
}
.alert-warning {
    background-color: #3b1d06;
    border: 1px solid #d97706;
    color: #fde68a;
}
.alert-danger {
    background-color: #3b0d11;
    border: 1px solid #dc2626;
    color: #fecaca;
}

/* Cards */
.card {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    padding: 22px 24px;
    box-shadow: var(--shadow-sm);
}
.card-title {
    font-size: 15.5px;
    font-weight: 600;
    color: var(--text-primary);
    margin-bottom: 14px;
}
.card-subtitle {
    font-size: 13px;
    color: var(--text-secondary);
    margin-top: -6px;
    margin-bottom: 18px;
    line-height: 1.5;
}
.card-header-flex {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 16px;
}
.card-header-flex .card-title {
    margin-bottom: 0;
}

/* Unified Forms, Labels, Inputs, Selects, Textareas */
.form-group,
.source-editor-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 16px;
}
.form-group:last-child,
.source-editor-group:last-child {
    margin-bottom: 0;
}

.form-group > label,
.form-label,
.label-with-copy label {
    display: block;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-secondary);
}

.label-with-copy {
    display: flex;
    justify-content: space-between;
    align-items: center;
}

.form-hint {
    display: block;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.4;
    margin-top: 2px;
}

.form-hint code {
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    background-color: var(--bg-tertiary);
    padding: 1px 5px;
    border-radius: 4px;
    color: var(--text-primary);
    font-size: 11.5px;
}

.form-row,
.form-row-2col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
    margin-bottom: 14px;
}
.form-row .form-group,
.form-row-2col .form-group {
    margin-bottom: 0;
}

.input-field,
.form-input,
.textarea-field,
.form-textarea {
    width: 100%;
    padding: 9px 12px;
    background-color: var(--bg-tertiary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
    color: var(--text-primary);
    font-size: 13.5px;
    font-family: inherit;
    transition: border-color 0.12s ease, box-shadow 0.12s ease, background-color 0.12s ease;
    outline: none;
}

.input-field::placeholder,
.form-input::placeholder,
.textarea-field::placeholder,
.form-textarea::placeholder {
    color: var(--text-muted);
}

.input-field:focus,
.form-input:focus,
.textarea-field:focus,
.form-textarea:focus,
.status-select:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px rgba(59, 130, 246, 0.22);
    background-color: #181d28;
}

.input-field:disabled,
.form-input:disabled,
.textarea-field:disabled,
.form-textarea:disabled {
    opacity: 0.55;
    cursor: not-allowed;
}

select,
select.input-field,
select.form-input,
.status-select {
    -webkit-appearance: none;
    appearance: none;
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='12' height='12' viewBox='0 0 12 12' fill='none'%3E%3Cpath d='M3 4.5L6 7.5L9 4.5' stroke='%2394a3b8' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E");
    background-repeat: no-repeat;
    background-position: right 10px center;
    background-size: 12px 12px;
    padding-right: 32px;
    cursor: pointer;
}

select option,
select optgroup {
    background-color: var(--bg-secondary);
    color: var(--text-primary);
}

.textarea-field,
.form-textarea {
    resize: vertical;
    line-height: 1.55;
}

.text-readonly,
.input-field[readonly],
.textarea-field[readonly] {
    background-color: #13161f;
    color: #cbd5e1;
}

.copy-btn {
    background: transparent;
    border: none;
    color: #60a5fa;
    font-size: 12px;
    cursor: pointer;
    font-weight: 500;
    padding: 2px 6px;
    border-radius: 4px;
}
.copy-btn:hover {
    background-color: var(--accent-soft);
    text-decoration: none;
}

/* Review Screen */
.review-layout {
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.review-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    padding: 18px 24px;
}
.review-header-bar h2 {
    font-size: 18px;
    font-weight: 600;
}
.badges-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 12px;
    margin-top: 6px;
}
.meta-text {
    font-size: 12px;
    color: var(--text-muted);
}
.immutable-label {
    font-size: 12px;
    color: #6ee7b7;
    font-weight: 600;
    padding: 6px 12px;
    background-color: rgba(16, 185, 129, 0.12);
    border: 1px solid rgba(16, 185, 129, 0.35);
    border-radius: var(--radius);
}

.review-columns {
    display: grid;
    grid-template-columns: 1.05fr 0.95fr;
    gap: 24px;
    align-items: start;
}
.section-title {
    font-size: 15.5px;
    font-weight: 600;
    color: var(--text-primary);
    margin-bottom: 12px;
}
.page-preview-wrapper {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    padding: 16px;
    margin-bottom: 20px;
}
.page-number-tag {
    font-size: 12px;
    color: var(--text-secondary);
    margin-bottom: 10px;
    font-weight: 600;
}
.cv-page-image {
    width: 100%;
    height: auto;
    border-radius: 4px;
    box-shadow: var(--shadow-md);
    display: block;
    background-color: #ffffff;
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
    padding: 3px 7px;
    background-color: rgba(245, 158, 11, 0.18);
    border: 1px solid rgba(245, 158, 11, 0.4);
    color: #fde68a;
    font-size: 10.5px;
    font-weight: 700;
    border-radius: 4px;
    height: fit-content;
    white-space: nowrap;
}
.warning-content strong {
    font-size: 13px;
    color: var(--text-primary);
}
.warning-message {
    font-size: 12.5px;
    color: var(--text-secondary);
    margin: 4px 0;
}
.warning-explanation {
    font-size: 11.5px;
    color: var(--text-muted);
}

.email-body-area {
    resize: vertical;
    line-height: 1.55;
}

/* Modal Dialogs */
.modal-backdrop {
    position: fixed;
    top: 0;
    left: 0;
    width: 100vw;
    height: 100vh;
    background-color: rgba(5, 7, 11, 0.76);
    backdrop-filter: blur(2px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
    padding: 24px;
}
.modal-dialog {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    width: 500px;
    max-width: 92vw;
    max-height: 88vh;
    overflow-y: auto;
    padding: 24px;
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.6);
    display: flex;
    flex-direction: column;
    gap: 16px;
}
.modal-lg {
    width: 720px;
}
.modal-header-flex {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border-color);
}
.modal-title {
    font-size: 17px;
    font-weight: 600;
    color: var(--text-primary);
}
.modal-close-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 18px;
    cursor: pointer;
    padding: 4px 8px;
    border-radius: 6px;
}
.modal-close-btn:hover {
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
}
.modal-body,
.modal-body-content {
    font-size: 13.5px;
    line-height: 1.6;
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    gap: 4px;
}
.warning-lead {
    color: #fca5a5;
    font-weight: 600;
    margin-bottom: 8px;
}
.modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 12px;
    padding-top: 14px;
    border-top: 1px solid var(--border-color);
}

/* Run Screen */
.run-controls-row {
    display: flex;
    gap: 16px;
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
    border-radius: var(--radius-lg);
    padding: 14px 22px;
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
    color: #60a5fa;
}
.text-success {
    color: var(--success);
}
.text-danger {
    color: var(--danger);
}
.text-muted {
    color: var(--text-muted);
}
.pulsing {
    animation: pulse 1.5s infinite;
}
@keyframes pulse {
    0% { opacity: 1; }
    50% { opacity: 0.45; }
    100% { opacity: 1; }
}
.outcome-banner {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
}
.outcome-failure-content {
    display: flex;
    flex-direction: column;
    gap: 8px;
}
.stderr-console {
    background-color: #0b0d13;
    border: 1px solid #7f1d1d;
    border-radius: 6px;
    padding: 12px;
    font-family: ui-monospace, SFMono-Regular, monospace;
    font-size: 11.5px;
    color: #fca5a5;
    max-height: 160px;
    overflow-y: auto;
    white-space: pre-wrap;
    word-break: break-all;
}
.console-log-container {
    background-color: #0b0d13;
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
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
    font-size: 12.5px;
    line-height: 1.45;
}
.console-time {
    color: var(--text-muted);
    font-size: 11.5px;
    flex-shrink: 0;
}
.console-desc {
    color: #e2e8f0;
}

/* Applications Screen */
.apps-header-row,
.entries-header-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
}
.screen-title {
    font-size: 17px;
    font-weight: 600;
    color: var(--text-primary);
}
.screen-subtitle {
    font-size: 13px;
    color: var(--text-secondary);
    margin-top: 2px;
}
.table-container {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    overflow: hidden;
    box-shadow: var(--shadow-sm);
}
.data-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 13.5px;
    text-align: left;
}
.data-table th {
    background-color: var(--bg-tertiary);
    padding: 12px 16px;
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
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
    font-size: 11.5px;
    color: #60a5fa;
    text-decoration: none;
    padding: 2px 6px;
    background-color: var(--accent-soft);
    border-radius: 4px;
}
.source-url-link:hover {
    text-decoration: underline;
}
.status-select {
    padding: 5px 26px 5px 10px;
    background-position: right 8px center;
    border-radius: 6px;
    border: 1px solid var(--border-color);
    font-size: 12px;
    font-weight: 600;
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
    outline: none;
}
.status-select.status-new {
    border-color: rgba(59, 130, 246, 0.5);
    color: #93c5fd;
}
.status-select.status-drafted {
    border-color: rgba(245, 158, 11, 0.5);
    color: #fde68a;
}
.status-select.status-sent {
    border-color: rgba(139, 92, 246, 0.5);
    color: #ddd6fe;
}
.status-select.status-interview {
    border-color: rgba(6, 182, 212, 0.5);
    color: #a5f3fc;
}
.status-select.status-offer {
    border-color: rgba(16, 185, 129, 0.5);
    color: #a7f3d0;
}
.status-select.status-rejected {
    border-color: rgba(239, 68, 68, 0.5);
    color: #fca5a5;
}
.status-select.status-withdrawn {
    border-color: rgba(107, 114, 128, 0.5);
    color: #d1d5db;
}
.action-buttons-cell {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
}
.font-semibold {
    font-weight: 600;
}
.font-xs {
    font-size: 11.5px;
}
.text-right {
    text-align: right;
}
.char-count-badge {
    font-size: 11.5px;
    color: var(--text-muted);
    font-weight: 500;
}
.confirmation-jd-area {
    line-height: 1.55;
    font-family: inherit;
}
.step-lead-text {
    font-size: 13px;
    color: var(--text-secondary);
    margin-bottom: 12px;
}

/* Vault Editor */
.vault-subnav-bar {
    display: flex;
    gap: 6px;
    border-bottom: 1px solid var(--border-color);
    padding-bottom: 12px;
}
.subnav-btn {
    padding: 8px 16px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    font-family: inherit;
    cursor: pointer;
    transition: all 0.12s ease;
}
.subnav-btn:hover {
    background-color: var(--bg-secondary);
    color: var(--text-primary);
}
.subnav-btn.active {
    background-color: var(--accent-soft);
    border-color: rgba(59, 130, 246, 0.35);
    color: #60a5fa;
    font-weight: 600;
}
.profile-editor-layout {
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.links-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 18px;
}
.link-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 10px 14px;
    background-color: var(--bg-tertiary);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius);
}
.link-info {
    display: flex;
    gap: 12px;
    align-items: baseline;
}
.link-url {
    font-size: 12.5px;
    color: var(--text-secondary);
}
.add-link-form {
    padding-top: 16px;
    border-top: 1px solid var(--border-color);
}
.subheading {
    font-size: 13px;
    font-weight: 600;
    margin-bottom: 10px;
    color: var(--text-secondary);
}
.add-entry-card {
    border-color: rgba(59, 130, 246, 0.5);
}
.entries-stack {
    display: flex;
    flex-direction: column;
    gap: 16px;
}
.entry-item-card {
    margin-bottom: 0;
}
.entry-card-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 8px;
    gap: 12px;
}
.entry-title-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
}
.entry-title {
    font-size: 15.5px;
    color: var(--text-primary);
}
.entry-org {
    color: var(--text-secondary);
    font-size: 14px;
}
.entry-meta-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 12px;
}
.meta-dot {
    color: var(--text-muted);
}
.entry-desc {
    font-size: 13.5px;
    line-height: 1.55;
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
    font-size: 11.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
    margin-bottom: 10px;
}
.highlight-item-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 9px 0;
    border-bottom: 1px solid var(--border-subtle);
}
.highlight-item-row:last-of-type {
    border-bottom: none;
}
.bullet-marker {
    color: var(--accent);
    font-size: 16px;
    line-height: 1.3;
}
.hl-body {
    flex: 1;
    font-size: 13.5px;
    line-height: 1.45;
    color: var(--text-primary);
}
.hl-controls {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
}
.btn-icon {
    background: var(--bg-tertiary);
    border: 1px solid var(--border-color);
    border-radius: 5px;
    color: var(--text-secondary);
    font-size: 10px;
    padding: 4px 7px;
    cursor: pointer;
}
.btn-icon:hover:not(:disabled) {
    background-color: var(--bg-elevated);
    color: var(--text-primary);
}
.btn-icon:disabled {
    opacity: 0.3;
    cursor: not-allowed;
}
.add-hl-inline-form {
    display: flex;
    gap: 10px;
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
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
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 500;
}
.skill-cat {
    color: var(--text-muted);
    font-size: 11.5px;
}
.chip-delete-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 12px;
    padding: 0 2px;
    line-height: 1;
}
.chip-delete-btn:hover {
    color: var(--danger);
}

/* History Screen */
.history-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 16px;
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    padding: 16px 20px;
}
.history-select-group {
    display: flex;
    align-items: center;
    gap: 12px;
}
.history-select-group .form-label {
    margin-bottom: 0;
    white-space: nowrap;
}
.select-app {
    min-width: 320px;
}
.artifact-cards {
    display: flex;
    flex-direction: column;
    gap: 14px;
}
.artifact-card {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    padding: 20px 22px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    box-shadow: var(--shadow-sm);
}
.artifact-card-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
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
    font-size: 12.5px;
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
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius);
    padding: 12px 16px;
}
.detail-item {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
}
.detail-label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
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

/* Templates Screen */
.templates-layout {
    display: grid;
    grid-template-columns: 260px 1fr;
    gap: 24px;
    align-items: start;
}
.templates-sidebar {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    overflow: hidden;
}
.templates-sidebar-header {
    padding: 15px 18px;
    border-bottom: 1px solid var(--border-color);
}
.templates-sidebar-header h3 {
    font-size: 14.5px;
    font-weight: 600;
}
.templates-nav-list {
    display: flex;
    flex-direction: column;
}
.template-list-item {
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-color);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: background-color 0.12s ease;
}
.template-list-item:last-child {
    border-bottom: none;
}
.template-list-item:hover {
    background-color: var(--bg-tertiary);
}
.template-list-item.active {
    background-color: var(--accent-soft);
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
    border-radius: var(--radius-lg);
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 20px;
}
.editor-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 12px;
    border-bottom: 1px solid var(--border-color);
    padding-bottom: 16px;
}
.editor-header-left {
    display: flex;
    align-items: center;
    gap: 12px;
}
.editor-header-left h2 {
    font-size: 17px;
    font-weight: 600;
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
.template-config-row .form-label {
    margin-bottom: 0;
}
.page-target-buttons {
    display: flex;
    gap: 8px;
}
.typst-editor {
    font-family: ui-monospace, SFMono-Regular, "Cascadia Code", Menlo, Consolas, monospace;
    font-size: 13px;
    line-height: 1.55;
    background-color: #0b0d13;
    color: #e6edf3;
    resize: vertical;
    width: 100%;
    padding: 14px;
    border: 1px solid var(--border-color);
    border-radius: var(--radius);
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

/* Settings Screen */
.settings-container {
    max-width: 820px;
    display: flex;
    flex-direction: column;
    gap: 22px;
}
.settings-section {
    background-color: var(--bg-secondary);
    border: 1px solid var(--border-color);
    border-radius: var(--radius-lg);
    padding: 22px 24px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    box-shadow: var(--shadow-sm);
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
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-primary);
    cursor: pointer;
    user-select: none;
}
.checkbox-label input[type="checkbox"] {
    width: 16px;
    height: 16px;
    accent-color: var(--accent);
    cursor: pointer;
}
.privacy-notice {
    margin-top: 4px;
    margin-bottom: 0;
}
.settings-actions {
    display: flex;
    gap: 12px;
    padding-top: 4px;
}

/* Chat Screen */
.chat-screen-view {
    display: flex;
    flex-direction: column;
    gap: 16px;
    height: calc(100vh - 148px);
    min-height: 480px;
}
.chat-header-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 20px;
    gap: 12px;
    flex-shrink: 0;
}
.chat-header-left {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
}
.chat-header-left .card-title {
    margin-bottom: 0;
}
.chat-mode-hint {
    font-size: 12px;
    color: var(--text-muted);
}
.chat-error-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
}
.chat-messages-pane {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    padding: 20px;
    min-height: 220px;
}
.chat-empty-state {
    margin: auto;
    max-width: 680px;
    text-align: center;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px 8px;
}
.chat-empty-state h3 {
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
}
.chat-empty-state p {
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.5;
}
.chat-example-prompts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 10px;
    margin-top: 8px;
}
.chat-example-chip {
    display: flex;
    flex-direction: column;
    gap: 6px;
    text-align: left;
    padding: 12px 14px;
    border-radius: var(--radius);
    border: 1px solid var(--border-color);
    background-color: var(--bg-tertiary);
    color: var(--text-primary);
    cursor: pointer;
    font-family: inherit;
    transition: border-color 0.12s ease, background-color 0.12s ease;
}
.chat-example-chip:hover:not(:disabled) {
    border-color: var(--accent);
    background-color: var(--bg-elevated);
}
.chat-example-chip:disabled {
    opacity: 0.5;
    cursor: not-allowed;
}
.chat-example-title {
    font-size: 12.5px;
    font-weight: 600;
    color: #93c5fd;
}
.chat-example-body {
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.4;
}
.chat-messages-list {
    display: flex;
    flex-direction: column;
    gap: 14px;
}
.chat-bubble-row {
    display: flex;
    width: 100%;
}
.chat-bubble-row.user {
    justify-content: flex-end;
}
.chat-bubble-row.assistant {
    justify-content: flex-start;
}
.chat-bubble {
    max-width: 78%;
    border-radius: var(--radius-lg);
    padding: 12px 16px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    border: 1px solid var(--border-color);
}
.chat-bubble.user {
    background-color: rgba(59, 130, 246, 0.16);
    border-color: rgba(59, 130, 246, 0.35);
}
.chat-bubble.assistant {
    background-color: var(--bg-tertiary);
    border-color: var(--border-color);
}
.chat-bubble-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 11px;
}
.chat-bubble-role {
    font-weight: 600;
    color: var(--text-secondary);
}
.chat-bubble.user .chat-bubble-role {
    color: #93c5fd;
}
.chat-bubble-time {
    color: var(--text-muted);
}
.chat-bubble-content {
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
}
.chat-thinking-bubble {
    flex-direction: row;
    align-items: center;
    gap: 10px;
    color: var(--text-secondary);
    font-size: 13px;
}
.chat-inline-spinner {
    width: 16px;
    height: 16px;
    border-width: 2px;
    flex-shrink: 0;
}
.chat-composer {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px;
    flex-shrink: 0;
}
.chat-composer-input {
    width: 100%;
    resize: vertical;
    min-height: 68px;
    font-family: inherit;
    font-size: 13.5px;
    line-height: 1.5;
}
.chat-composer-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
}
.chat-composer-buttons {
    display: flex;
    gap: 8px;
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

    #[test]
    fn test_gui_styles_dark_select_rules() {
        assert!(GUI_STYLES.contains("color-scheme: dark;"));
        assert!(GUI_STYLES.contains("-webkit-appearance: none;"));
        assert!(GUI_STYLES.contains("appearance: none;"));
        assert!(GUI_STYLES.contains("select option,"));
        assert!(GUI_STYLES.contains("select optgroup {"));
    }
}
