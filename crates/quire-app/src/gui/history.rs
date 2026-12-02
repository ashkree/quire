//! History screen (SPEC 12, GUI-5).
//!
//! Lists every artifact for a selected application by version, showing state
//! (draft/final), created_at/finalised_at, template name, and agent run_id,
//! with buttons to view in Draft Review or export PDF.

use std::path::PathBuf;

use dioxus::prelude::*;
use quire_core::intake::{list_applications, ApplicationSummary};
use quire_core::models::{Artifact, ArtifactState};
use quire_core::paths::QuirePaths;
use quire_core::pipeline::{export_artifact_pdf, sanitize_export_filename};
use quire_core::repo::{get_application, list_artifacts_for_application, list_templates};
use quire_core::settings::Settings;
use quire_core::sqlx::SqlitePool;

use crate::gui::{CreateMode, GuiContext, Tab};

/// Formats a full UUID or run identifier for compact display.
pub fn format_run_id(run_id: Option<&str>) -> String {
    match run_id {
        Some(id) if !id.trim().is_empty() => {
            if id.len() > 8 {
                format!("{}...", &id[..8])
            } else {
                id.to_string()
            }
        }
        _ => "Manual".to_string(),
    }
}

/// Computes the default export path for an artifact.
pub fn default_export_destination(
    export_dir: &std::path::Path,
    full_name: &str,
    company: &str,
    role: &str,
    version: i64,
) -> PathBuf {
    let base_name = sanitize_export_filename(full_name, company, role);
    let stem = base_name.strip_suffix(".pdf").unwrap_or(&base_name);
    let file_name = if version > 1 {
        format!("{stem}-v{version}.pdf")
    } else {
        format!("{stem}.pdf")
    };
    export_dir.join(file_name)
}

#[component]
pub fn HistoryScreen() -> Element {
    let pool = use_context::<SqlitePool>();
    let paths = use_context::<QuirePaths>();
    let mut ctx = use_context::<GuiContext>();

    let mut selected_app_id = use_signal(|| (ctx.selected_app_id)());
    let mut export_message = use_signal(|| None::<(bool, String)>);

    // Fetch applications
    let pool_apps = pool.clone();
    let apps_resource = use_resource(move || {
        let pool = pool_apps.clone();
        let _ = (ctx.refresh_trigger)();
        async move { list_applications(&pool).await.unwrap_or_default() }
    });

    let applications: Vec<ApplicationSummary> = apps_resource.read().clone().unwrap_or_default();

    // Auto-select first application if none selected
    let current_app_id = selected_app_id();
    let effective_app_id = current_app_id.or_else(|| applications.first().map(|a| a.id.clone()));

    // Fetch artifacts for selected application
    let pool_arts = pool.clone();
    let first_app_id = applications.first().map(|a| a.id.clone());
    let arts_resource = use_resource(move || {
        let pool = pool_arts.clone();
        let app_id = selected_app_id().or_else(|| first_app_id.clone());
        let _ = (ctx.refresh_trigger)();
        async move {
            if let Some(id) = app_id.as_deref() {
                list_artifacts_for_application(&pool, id)
                    .await
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        }
    });

    let artifacts: Vec<Artifact> = arts_resource.read().clone().unwrap_or_default();

    // Fetch template map (id -> name)
    let pool_tmpls = pool.clone();
    let tmpls_resource = use_resource(move || {
        let pool = pool_tmpls.clone();
        async move { list_templates(&pool).await.unwrap_or_default() }
    });

    let templates = tmpls_resource.read().clone().unwrap_or_default();
    let template_map: std::collections::HashMap<String, String> =
        templates.into_iter().map(|t| (t.id, t.name)).collect();

    // Settings for export dir
    let settings = Settings::load(&paths).unwrap_or_default();
    let export_dir = settings.export_dir(&paths);

    rsx! {
        div { class: "history-screen",
            // Header bar with application selector
            div { class: "history-header-bar",
                div { class: "history-select-group",
                    label { class: "form-label", "Target Application:" }
                    select {
                        class: "form-input select-app",
                        value: effective_app_id.clone().unwrap_or_default(),
                        onchange: move |evt: Event<FormData>| {
                            let val = evt.value();
                            if !val.is_empty() {
                                selected_app_id.set(Some(val.clone()));
                                ctx.selected_app_id.set(Some(val));
                            }
                        },
                        if applications.is_empty() {
                            option { value: "", "No applications created yet" }
                        } else {
                            for app in &applications {
                                option {
                                    key: "{app.id}",
                                    value: "{app.id}",
                                    selected: effective_app_id.as_deref() == Some(&app.id),
                                    "{app.company} — {app.role} ({app.status})"
                                }
                            }
                        }
                    }
                }

                if let Some(app_id) = &effective_app_id {
                    div { class: "history-quick-actions",
                        button {
                            class: "btn btn-secondary btn-sm",
                            onclick: {
                                let app_id = app_id.clone();
                                move |_| {
                                    ctx.selected_app_id.set(Some(app_id.clone()));
                                    ctx.create_mode.set(CreateMode::Generate);
                                    ctx.active_tab.set(Tab::Create);
                                }
                            },
                            "Run Agent for this Application"
                        }
                    }
                }
            }

            // Export alert banner
            if let Some((is_success, msg)) = export_message() {
                div {
                    class: if is_success { "alert-banner alert-success" } else { "alert-banner alert-danger" },
                    "{msg}"
                }
            }

            // Artifacts list or empty state
            if applications.is_empty() {
                div { class: "placeholder-screen",
                    h3 { "No Applications Yet" }
                    p { "Create an application first under the Applications tab to generate CV artifacts." }
                    button {
                        class: "btn btn-primary",
                        style: "margin-top: 16px;",
                        onclick: move |_| {
                            ctx.active_tab.set(Tab::Applications);
                        },
                        "Go to Applications"
                    }
                }
            } else if artifacts.is_empty() {
                div { class: "placeholder-screen",
                    h3 { "No Artifacts for this Application" }
                    p { "No draft or final CVs have been produced yet for the selected application." }
                    button {
                        class: "btn btn-primary",
                        style: "margin-top: 16px;",
                        onclick: {
                            let app_id = effective_app_id.clone();
                            move |_| {
                                if let Some(id) = &app_id {
                                    ctx.selected_app_id.set(Some(id.clone()));
                                }
                                ctx.create_mode.set(CreateMode::Generate);
                                ctx.active_tab.set(Tab::Create);
                            }
                        },
                        "Start Agent Run"
                    }
                }
            } else {
                div { class: "artifact-list",
                    h3 { class: "section-title", "Artifact History ({artifacts.len()})" }
                    div { class: "artifact-cards",
                        for art in &artifacts {
                            {
                                let art_id = art.id.clone();
                                let art_version = art.version;
                                let art_state = art.state;
                                let tmpl_name = art.template_id.as_ref()
                                    .and_then(|tid| template_map.get(tid))
                                    .cloned()
                                    .unwrap_or_else(|| "Default".to_string());
                                let run_display = format_run_id(art.run_id.as_deref());
                                let created_at = art.created_at.clone();
                                let finalised_at = art.finalised_at.clone();
                                let page_count = art.page_count;

                                rsx! {
                                    div { key: "{art_id}", class: "artifact-card",
                                        div { class: "artifact-card-header",
                                            div { class: "artifact-title-row",
                                                span { class: "artifact-version", "Version {art_version}" }
                                                span {
                                                    class: if art_state == ArtifactState::Final { "badge final" } else { "badge draft" },
                                                    "{art_state.as_str()}"
                                                }
                                                span { class: "artifact-pages", "{page_count} page(s)" }
                                            }
                                            div { class: "artifact-actions",
                                                button {
                                                    class: "btn btn-primary btn-sm",
                                                    onclick: {
                                                        let art_id = art_id.clone();
                                                        let app_id = effective_app_id.clone();
                                                        move |_| {
                                                            ctx.selected_artifact_id.set(Some(art_id.clone()));
                                                            if let Some(id) = &app_id {
                                                                ctx.selected_app_id.set(Some(id.clone()));
                                                            }
                                                            ctx.create_mode.set(CreateMode::DraftReview);
                                                            ctx.active_tab.set(Tab::Create);
                                                        }
                                                    },
                                                    "Draft Review"
                                                }
                                                button {
                                                    class: "btn btn-secondary btn-sm",
                                                    onclick: {
                                                        let pool = pool.clone();
                                                        let art_id = art_id.clone();
                                                        let app_id = effective_app_id.clone();
                                                        let export_dir = export_dir.clone();
                                                        move |_| {
                                                            let pool = pool.clone();
                                                            let art_id = art_id.clone();
                                                            let app_id = app_id.clone();
                                                            let export_dir = export_dir.clone();
                                                            spawn(async move {
                                                                let app = if let Some(id) = &app_id {
                                                                    get_application(&pool, id).await.unwrap_or(None)
                                                                } else {
                                                                    None
                                                                };
                                                                let company = app.as_ref().map(|a| a.company.as_str()).unwrap_or("Unknown");
                                                                let role = app.as_ref().map(|a| a.role.as_str()).unwrap_or("Role");
                                                                let profile = quire_core::repo::get_profile(&pool).await.unwrap_or(None);
                                                                let full_name = profile.as_ref().map(|p| p.full_name.as_str()).unwrap_or("Candidate");
                                                                let dest = default_export_destination(&export_dir, full_name, company, role, art_version);

                                                                match export_artifact_pdf(&pool, &art_id, &dest).await {
                                                                    Ok(bytes) => {
                                                                        export_message.set(Some((true, format!("Successfully exported PDF ({bytes} bytes) to {}", dest.display()))));
                                                                    }
                                                                    Err(err) => {
                                                                        export_message.set(Some((false, format!("Failed to export PDF: {err}"))));
                                                                    }
                                                                }
                                                            });
                                                        }
                                                    },
                                                    "Export PDF"
                                                }
                                            }
                                        }

                                        div { class: "artifact-details-grid",
                                            div { class: "detail-item",
                                                span { class: "detail-label", "Template:" }
                                                span { class: "detail-value", "{tmpl_name}" }
                                            }
                                            div { class: "detail-item",
                                                span { class: "detail-label", "Agent Run:" }
                                                span { class: "detail-value", "{run_display}" }
                                            }
                                            div { class: "detail-item",
                                                span { class: "detail-label", "Created:" }
                                                span { class: "detail-value", "{created_at}" }
                                            }
                                            div { class: "detail-item",
                                                span { class: "detail-label", "Finalised:" }
                                                span { class: "detail-value",
                                                    if let Some(f) = finalised_at {
                                                        "{f}"
                                                    } else {
                                                        "—"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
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
    fn test_format_run_id() {
        assert_eq!(format_run_id(None), "Manual");
        assert_eq!(format_run_id(Some("")), "Manual");
        assert_eq!(format_run_id(Some("   ")), "Manual");
        assert_eq!(format_run_id(Some("12345678")), "12345678");
        assert_eq!(
            format_run_id(Some("01931f24-2c35-7188-b22f-87a41ec59123")),
            "01931f24..."
        );
    }

    #[tokio::test]
    async fn test_history_artifact_listing_and_export() {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());
        let pool = quire_core::init_pool(&paths).await.expect("init pool");

        // Create application
        let app = quire_core::repo::create_application(
            &pool,
            "Acme Corp",
            "Software Engineer",
            "Job description text",
            None,
        )
        .await
        .expect("create app");

        let now = quire_core::models::now_rfc3339();
        quire_core::repo::insert_agent_run(
            &pool,
            "run-123",
            &app.id,
            "claude",
            Some("claude-3-5-sonnet"),
            &now,
        )
        .await
        .expect("insert agent run");

        // Insert artifact
        let art_id = "01931f24-2c35-7188-b22f-87a41ec59001";
        sqlx::query(
            "INSERT INTO artifacts (id, application_id, version, state, selection_json, resolved_json, \
             template_id, template_source, template_sha256, typst_version, quire_version, \
             pdf_bytes, pdf_sha256, page_count, warnings_json, email_subject, email_body, \
             created_by, run_id, created_at, finalised_at) \
             VALUES (?, ?, 1, 'draft', '{}', '{}', NULL, '= CV', 'hash', '0.12.0', '0.1.0', \
             X'25504446', 'pdfhash', 1, '[]', 'Subject', 'Body', 'agent', 'run-123', ?, NULL)"
        )
        .bind(art_id)
        .bind(&app.id)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("insert artifact");

        // List artifacts
        let arts = list_artifacts_for_application(&pool, &app.id)
            .await
            .expect("list artifacts");
        assert_eq!(arts.len(), 1);
        assert_eq!(arts[0].id, art_id);
        assert_eq!(arts[0].version, 1);
        assert_eq!(arts[0].state, ArtifactState::Draft);
        assert_eq!(format_run_id(arts[0].run_id.as_deref()), "run-123");

        // Export PDF
        let dest = dir.path().join("exported.pdf");
        let bytes_written = export_artifact_pdf(&pool, art_id, &dest)
            .await
            .expect("export artifact");
        assert_eq!(bytes_written, 4); // X'25504446' is "%PDF"
        assert!(dest.exists());
    }
}
