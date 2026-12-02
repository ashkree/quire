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
        .with_background_color((232, 228, 216, 255))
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
                            span { class: "nav-icon-badge",
                                {render_tab_icon(tab)}
                            }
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

/// Crisp minimal inline SVG icons for the floating navigation rail.
fn render_tab_icon(tab: Tab) -> Element {
    match tab {
        Tab::Vault => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                circle { cx: "12", cy: "8", r: "4" }
                path { d: "M4.5 20a7.5 7.5 0 0 1 15 0" }
            }
        },
        Tab::Chat => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                path { d: "M21 12a8.5 8.5 0 0 1-8.5 8.5c-1.5 0-2.9-.4-4.1-1.1L3.5 20.5l1.1-4.9A8.5 8.5 0 1 1 21 12Z" }
            }
        },
        Tab::Applications => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                rect { x: "3", y: "7", width: "18", height: "13", rx: "2.5" }
                path { d: "M8 7V5a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" }
                path { d: "M3 12h18" }
            }
        },
        Tab::Run => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                polygon { points: "6 4 20 12 6 20 6 4" }
            }
        },
        Tab::DraftReview => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                path { d: "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8Z" }
                path { d: "M14 3v5h5" }
                path { d: "M9 14l2 2 4-4" }
            }
        },
        Tab::History => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                circle { cx: "12", cy: "12", r: "8.5" }
                path { d: "M12 7.5V12l3 1.8" }
            }
        },
        Tab::Templates => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                rect { x: "3.5", y: "3.5", width: "17", height: "17", rx: "2.5" }
                path { d: "M3.5 9.5h17" }
                path { d: "M10 9.5v11" }
            }
        },
        Tab::Settings => rsx! {
            svg {
                width: "15",
                height: "15",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                path { d: "M4 7h10" }
                circle { cx: "17", cy: "7", r: "2.5" }
                path { d: "M20 17H10" }
                circle { cx: "7", cy: "17", r: "2.5" }
            }
        },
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

/// Embedded Paper & Notes stylesheet (NFR-3 single-binary, INV-9 local system fonts only).
pub const GUI_STYLES: &str = include_str!("../../../../assets/styles/app.css");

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
    fn test_gui_styles_paper_light_select_rules() {
        assert!(GUI_STYLES.contains("color-scheme: light;"));
        assert!(GUI_STYLES.contains("-webkit-appearance: none;"));
        assert!(GUI_STYLES.contains("appearance: none;"));
        assert!(GUI_STYLES.contains("select option,"));
        assert!(GUI_STYLES.contains("select optgroup {"));
    }
}
