pub mod applications;
pub mod chat;
pub mod create;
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
use quire_core::{get_data_version, init_pool, CoreError, QuirePaths, Settings};
use tokio_util::sync::CancellationToken;

pub use log_rotator::{init_gui_logging, RotatingLogFile, RotatingLogWriter, FIVE_MB};

/// Navigation tabs for the GUI shell (SPEC 12, D-033).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Create,
    Profile,
    Chat,
    Applications,
    Settings,
}

/// Active sub-view inside the unified `Create` workspace (D-033).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateMode {
    Generate,
    DraftReview,
    Templates,
}

impl Tab {
    pub fn label(&self) -> &'static str {
        match self {
            Tab::Create => "Create",
            Tab::Profile => "Profile",
            Tab::Chat => "Chat",
            Tab::Applications => "Applications",
            Tab::Settings => "Settings",
        }
    }
    pub fn subtitle(&self) -> &'static str {
        match self {
            Tab::Create => "Generate tailored CVs and outreach drafts, inspect 2x previews, and finalise.",
            Tab::Profile => "Maintain your career profile, experience entries, verbatim highlights, skills, and tags, or auto-fill from an existing resume.",
            Tab::Chat => "Talk naturally with your configured agent to update your career profile, log job applications, and draft CVs via MCP tools.",
            Tab::Applications => "Track job applications, fetch or paste job descriptions, and manage statuses.",
            Tab::Settings => "Configure agent runner (Claude or AGY), paths, timeouts, budgets, intake privacy, and export filenames.",
        }
    }
}

/// Shared non-blocking GUI context (GUI-8).
#[derive(Clone, Copy)]
pub struct GuiContext {
    pub active_tab: Signal<Tab>,
    pub create_mode: Signal<CreateMode>,
    pub active_runner: Signal<String>,
    pub refresh_trigger: Signal<u64>,
    pub selected_app_id: Signal<Option<String>>,
    pub selected_artifact_id: Signal<Option<String>>,
    pub chat_state: Signal<chat::ChatSessionState>,
    pub chat_cancel_token: Signal<Option<Arc<CancellationToken>>>,
}

/// Normalise an agent runner identifier to `"claude"` or `"agy"`.
pub fn normalize_runner(runner: &str) -> &'static str {
    if runner.trim().eq_ignore_ascii_case("agy") {
        "agy"
    } else {
        "claude"
    }
}

/// Persist the selected agent runner to `settings.toml` while preserving all other settings and unknown keys (SET-1).
pub fn persist_active_runner(paths: &QuirePaths, runner: &str) {
    let normalized = normalize_runner(runner).to_string();
    let mut settings = Settings::load(paths).unwrap_or_default();
    if settings.agent.runner == normalized {
        return;
    }
    settings.agent.runner = normalized;
    if let Err(err) = settings.save(paths) {
        tracing::warn!("Failed to persist active agent runner: {}", err);
    }
}

/// Update `GuiContext.active_runner` immediately and persist to `settings.toml` on a background thread.
pub fn set_active_runner(mut ctx: GuiContext, paths: &QuirePaths, runner: &str) {
    let normalized = normalize_runner(runner).to_string();
    if *ctx.active_runner.peek() != normalized {
        ctx.active_runner.set(normalized.clone());
    }
    let paths_save = paths.clone();
    tokio::task::spawn_blocking(move || {
        persist_active_runner(&paths_save, &normalized);
    });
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

    let mut active_tab = use_signal(|| Tab::Create);
    let mut create_mode = use_signal(|| CreateMode::Generate);
    let active_runner = use_signal(|| {
        let loaded = Settings::load(&paths)
            .map(|s| s.agent.runner)
            .unwrap_or_else(|_| "claude".to_string());
        normalize_runner(&loaded).to_string()
    });
    let mut refresh_trigger = use_signal(|| 0u64);
    let selected_app_id = use_signal(|| None::<String>);
    let selected_artifact_id = use_signal(|| None::<String>);
    let chat_state = use_signal(chat::ChatSessionState::new);
    let chat_cancel_token = use_signal(|| None::<Arc<CancellationToken>>);

    let ctx = GuiContext {
        active_tab,
        create_mode,
        active_runner,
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
            header { class: "top-rail-wrapper",
                nav { class: "icon-rail", aria_label: "Primary navigation",
                    for tab in [
                        Tab::Create,
                        Tab::Profile,
                        Tab::Chat,
                        Tab::Applications,
                        Tab::Settings,
                    ] {
                        button {
                            key: "{tab.label()}",
                            class: if active_tab() == tab { "rail-icon-btn active" } else { "rail-icon-btn" },
                            title: "{tab.label()}",
                            aria_label: "{tab.label()}",
                            "data-tooltip": "{tab.label()}",
                            onclick: move |_| {
                                if tab == Tab::Create && active_tab() == Tab::Create && create_mode() == CreateMode::Templates {
                                    create_mode.set(CreateMode::Generate);
                                }
                                active_tab.set(tab);
                            },
                            {render_tab_icon(tab)}
                        }
                    }
                }
                div {
                    class: "driver-switcher",
                    role: "group",
                    aria_label: "Active AI driver",
                    for (driver_id, driver_label, driver_tooltip) in [
                        ("claude", "Claude", "Use Claude Code CLI (claude)"),
                        ("agy", "agy", "Use Antigravity CLI (agy)"),
                    ] {
                        button {
                            key: "{driver_id}",
                            class: if active_runner() == driver_id { "driver-pill-btn active" } else { "driver-pill-btn" },
                            title: "{driver_tooltip}",
                            aria_label: "{driver_tooltip}",
                            aria_pressed: if active_runner() == driver_id { "true" } else { "false" },
                            onclick: {
                                let paths = paths.clone();
                                move |_| {
                                    set_active_runner(ctx, &paths, driver_id);
                                }
                            },
                            "{driver_label}"
                        }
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

/// Crisp minimal inline SVG icons for the floating top icon-only rail.
fn render_tab_icon(tab: Tab) -> Element {
    match tab {
        Tab::Create => rsx! {
            svg {
                width: "18",
                height: "18",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.9",
                stroke_linecap: "round",
                stroke_linejoin: "round",
                path { d: "M12 20h9" }
                path { d: "M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z" }
            }
        },
        Tab::Profile => rsx! {
            svg {
                width: "18",
                height: "18",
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
                width: "18",
                height: "18",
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
                width: "18",
                height: "18",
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
        Tab::Settings => rsx! {
            svg {
                width: "18",
                height: "18",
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
    let mut ctx = use_context::<GuiContext>();
    let current_tab = (ctx.active_tab)();
    let current_create_mode = (ctx.create_mode)();

    let (header_title, header_subtitle) =
        if current_tab == Tab::Create && current_create_mode == CreateMode::Templates {
            (
                "Templates",
                "Customize Typst CV templates and target page counts with compile-time validation.",
            )
        } else {
            (current_tab.label(), current_tab.subtitle())
        };

    rsx! {
        header { class: "content-header",
            div { class: "content-header-row",
                div { class: "content-header-titles",
                    h2 { "{header_title}" }
                    p { class: "content-header-subtitle", "{header_subtitle}" }
                }
                if current_tab == Tab::Create {
                    div { class: "content-header-actions",
                        if current_create_mode == CreateMode::Templates {
                            button {
                                class: "btn btn-secondary btn-sm",
                                onclick: move |_| ctx.create_mode.set(CreateMode::Generate),
                                "← Back to Create"
                            }
                        } else {
                            button {
                                class: "btn btn-secondary btn-sm",
                                onclick: move |_| ctx.create_mode.set(CreateMode::Templates),
                                "Templates"
                            }
                        }
                    }
                }
            }
        }
        div { class: "screen-container",
            match current_tab {
                Tab::Create => rsx! {
                    create::CreateScreen {}
                },
                Tab::Profile => rsx! {
                    vault::VaultScreen {}
                },
                Tab::Chat => rsx! {
                    chat::ChatScreen {}
                },
                Tab::Applications => rsx! {
                    applications::ApplicationsScreen {}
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

    #[test]
    fn test_normalize_runner_and_persist_preserves_unknown_keys() {
        assert_eq!(normalize_runner("claude"), "claude");
        assert_eq!(normalize_runner("agy"), "agy");
        assert_eq!(normalize_runner(" AGY "), "agy");
        assert_eq!(normalize_runner("other"), "claude");

        let dir = tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());
        std::fs::create_dir_all(&paths.config_dir).expect("config dir");
        std::fs::write(
            &paths.settings_path,
            "[agent]\nrunner = \"claude\"\ncustom_key = \"keep\"\n",
        )
        .expect("write settings");

        persist_active_runner(&paths, "agy");

        let reloaded = Settings::load(&paths).expect("load settings");
        assert_eq!(reloaded.agent.runner, "agy");
        let raw = std::fs::read_to_string(&paths.settings_path).expect("read settings");
        assert!(raw.contains("custom_key = \"keep\""));
    }
}
