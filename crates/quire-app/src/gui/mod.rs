pub mod log_rotator;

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

    let pool_resource = use_resource(move || {
        let paths = paths.clone();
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
                    Some(Ok(_pool)) => rsx! {
                        header { class: "content-header",
                            h2 { "{active_tab().label()}" }
                        }
                        div { class: "screen-container",
                            match active_tab() {
                                Tab::Vault => rsx! {
                                    div { class: "placeholder-screen", "Vault Editor (T6.5)" }
                                },
                                Tab::Applications => rsx! {
                                    div { class: "placeholder-screen", "Applications Screen (T6.4)" }
                                },
                                Tab::Run => rsx! {
                                    div { class: "placeholder-screen", "Agent Run Screen (T6.3)" }
                                },
                                Tab::DraftReview => rsx! {
                                    div { class: "placeholder-screen", "Draft Review Screen (T6.2)" }
                                },
                                Tab::History => rsx! {
                                    div { class: "placeholder-screen", "History Screen (T6.6)" }
                                },
                                Tab::Templates => rsx! {
                                    div { class: "placeholder-screen", "Templates Screen (T6.6)" }
                                },
                                Tab::Settings => rsx! {
                                    div { class: "placeholder-screen", "Settings Screen (T6.6)" }
                                },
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
