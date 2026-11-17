//! Applications screen with intake confirmation flow (SPEC 12, GUI-2, INTAKE-1, INTAKE-3, INTAKE-5, INTAKE-6).

use dioxus::prelude::*;
use quire_core::now_rfc3339;
use quire_core::sqlx::SqlitePool;
use quire_core::{
    intake_application_with_fetched_at, list_applications, ApplicationSummary, CoreError,
    FetchOptions, QuirePaths, Settings, MAX_JD_CHARS,
};

use crate::gui::{GuiContext, Tab};

/// Allowed application status values per SPEC 5.2.
pub const VALID_STATUSES: [&str; 7] = [
    "new",
    "drafted",
    "sent",
    "interview",
    "offer",
    "rejected",
    "withdrawn",
];

/// Helper to validate if a status string is valid.
pub fn is_valid_status(status: &str) -> bool {
    VALID_STATUSES.contains(&status)
}

/// Compute client-side intake warnings before saving (INTAKE-5, INTAKE-6).
pub fn check_intake_warnings(jd_text: &str, is_duplicate_url: bool) -> Vec<String> {
    let mut warnings = Vec::new();

    let char_count = jd_text.chars().count();
    if char_count > MAX_JD_CHARS {
        warnings.push(format!(
            "Job description text exceeds {MAX_JD_CHARS} characters ({char_count} chars) and will be truncated (INTAKE-5)."
        ));
    }

    if is_duplicate_url {
        warnings.push(
            "An application with this source URL already exists (INTAKE-6). Saving will create an additional application.".to_string(),
        );
    }

    warnings
}

/// Validate company, role, and job description input.
pub fn validate_intake_inputs(
    company: &str,
    role: &str,
    jd_text: &str,
) -> Result<(), &'static str> {
    if company.trim().is_empty() {
        return Err("Company name cannot be empty.");
    }
    if role.trim().is_empty() {
        return Err("Role / job title cannot be empty.");
    }
    if jd_text.trim().is_empty() {
        return Err("Job description text cannot be empty.");
    }
    Ok(())
}

/// Update an application's status in the database (SPEC 12, GUI-2).
pub async fn update_application_status(
    pool: &SqlitePool,
    app_id: &str,
    new_status: &str,
) -> Result<(), CoreError> {
    if !is_valid_status(new_status) {
        return Err(CoreError::Validation(format!(
            "Invalid status '{new_status}'"
        )));
    }

    let now = now_rfc3339();
    sqlx::query("UPDATE applications SET status = ?, updated_at = ? WHERE id = ?")
        .bind(new_status)
        .bind(&now)
        .bind(app_id)
        .execute(pool)
        .await
        .map_err(CoreError::Database)?;

    Ok(())
}

/// Check if a source URL already exists in the applications table (INTAKE-6).
pub async fn is_url_duplicate(pool: &SqlitePool, url: &str) -> Result<bool, CoreError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM applications WHERE source_url = ?")
        .bind(trimmed)
        .fetch_one(pool)
        .await
        .map_err(CoreError::Database)?;

    Ok(count > 0)
}

/// Simple local URL text fetcher for intake (INTAKE-2).
pub async fn fetch_url_text(url: &str) -> Result<String, String> {
    quire_core::fetch_url_text(url, false)
        .await
        .map_err(|e| e.to_string())
}

/// Wizard step for application creation modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntakeStep {
    Entry,
    Confirmation,
}

#[component]
pub fn ApplicationsScreen() -> Element {
    let pool = use_context::<SqlitePool>();
    let ctx = use_context::<GuiContext>();

    let refresh_count = (ctx.refresh_trigger)();

    // Modal state
    let mut show_create_modal = use_signal(|| false);
    let mut current_step = use_signal(|| IntakeStep::Entry);
    let mut is_fetching = use_signal(|| false);
    let mut is_saving = use_signal(|| false);
    let mut error_msg = use_signal(|| None::<String>);

    // Form fields
    let mut form_company = use_signal(String::new);
    let mut form_role = use_signal(String::new);
    let mut form_url = use_signal(String::new);
    let mut form_jd = use_signal(String::new);
    let mut form_fetched_at = use_signal(|| None::<String>);
    let mut form_is_duplicate = use_signal(|| false);

    // Load applications list
    let pool_for_apps = pool.clone();
    let apps_resource = use_resource(move || {
        let pool = pool_for_apps.clone();
        let _ = refresh_count;
        async move { list_applications(&pool).await }
    });

    let apps = apps_resource.read();
    let apps_list: Vec<ApplicationSummary> = match &*apps {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };

    rsx! {
        div { class: "applications-screen-view",
            // Header bar
            div { class: "apps-header-row",
                div {
                    h3 { class: "screen-title", "Applications ({apps_list.len()})" }
                    p { class: "screen-subtitle", "Manage job applications, update statuses, and create tailored drafts." }
                }
                button {
                    class: "btn btn-primary",
                    onclick: move |_| {
                        form_company.set(String::new());
                        form_role.set(String::new());
                        form_url.set(String::new());
                        form_jd.set(String::new());
                        form_fetched_at.set(None);
                        form_is_duplicate.set(false);
                        current_step.set(IntakeStep::Entry);
                        error_msg.set(None);
                        show_create_modal.set(true);
                    },
                    "+ Add Application"
                }
            }

            // Applications Table
            if apps_list.is_empty() {
                div { class: "empty-state-card",
                    h3 { "No Applications Yet" }
                    p { "Click \"+ Add Application\" above to paste or fetch a job description." }
                }
            } else {
                div { class: "table-container",
                    table { class: "data-table",
                        thead {
                            tr {
                                th { "Company" }
                                th { "Role" }
                                th { "Status" }
                                th { "Latest Artifact" }
                                th { "Created" }
                                th { class: "text-right", "Quick Actions" }
                            }
                        }
                        tbody {
                            for app in &apps_list {
                                {
                                    let app_id = app.id.clone();
                                    let current_status = app.status.clone();
                                    rsx! {
                                        tr { key: "{app.id}",
                                            td { class: "font-semibold", "{app.company}" }
                                            td {
                                                div { class: "role-cell",
                                                    span { "{app.role}" }
                                                    if let Some(url) = &app.source_url {
                                                        a {
                                                            href: "{url}",
                                                            target: "_blank",
                                                            class: "source-url-link",
                                                            "Link ↗"
                                                        }
                                                    }
                                                }
                                            }
                                            td {
                                                select {
                                                    class: "status-select status-{current_status}",
                                                    value: "{current_status}",
                                                    onchange: {
                                                        let pool = pool.clone();
                                                        let app_id = app_id.clone();
                                                        let mut ctx = ctx;
                                                        move |evt| {
                                                            let new_val = evt.value();
                                                            let pool = pool.clone();
                                                            let app_id = app_id.clone();
                                                            spawn(async move {
                                                                if let Err(e) = update_application_status(&pool, &app_id, &new_val).await {
                                                                    tracing::error!("Failed to update status: {}", e);
                                                                } else {
                                                                    ctx.refresh_trigger += 1;
                                                                }
                                                            });
                                                        }
                                                    },
                                                    for st in VALID_STATUSES {
                                                        option { value: "{st}", "{st}" }
                                                    }
                                                }
                                            }
                                            td {
                                                span {
                                                    class: match app.latest_artifact_state.as_str() {
                                                        "final" => "badge final",
                                                        "draft" => "badge draft",
                                                        _ => "badge-none",
                                                    },
                                                    "{app.latest_artifact_state}"
                                                }
                                            }
                                            td { class: "text-muted font-mono font-xs",
                                                "{app.created_at.chars().take(10).collect::<String>()}"
                                            }
                                            td { class: "text-right action-buttons-cell",
                                                button {
                                                    class: "btn btn-secondary btn-xs",
                                                    title: "Start agent run",
                                                    onclick: {
                                                        let mut ctx = ctx;
                                                        let id = app.id.clone();
                                                        move |_| {
                                                            ctx.selected_app_id.set(Some(id.clone()));
                                                            ctx.active_tab.set(Tab::Run);
                                                        }
                                                    },
                                                    "Run"
                                                }
                                                button {
                                                    class: "btn btn-secondary btn-xs",
                                                    title: "Open draft review",
                                                    disabled: app.latest_artifact_state == "none",
                                                    onclick: {
                                                        let mut ctx = ctx;
                                                        let id = app.id.clone();
                                                        move |_| {
                                                            ctx.selected_app_id.set(Some(id.clone()));
                                                            ctx.selected_artifact_id.set(None);
                                                            ctx.active_tab.set(Tab::DraftReview);
                                                        }
                                                    },
                                                    "Review"
                                                }
                                                button {
                                                    class: "btn btn-secondary btn-xs",
                                                    title: "View history",
                                                    onclick: {
                                                        let mut ctx = ctx;
                                                        let id = app.id.clone();
                                                        move |_| {
                                                            ctx.selected_app_id.set(Some(id.clone()));
                                                            ctx.active_tab.set(Tab::History);
                                                        }
                                                    },
                                                    "History"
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

            // Create Application Modal (INTAKE-1, INTAKE-3, INTAKE-5, INTAKE-6)
            if *show_create_modal.read() {
                div { class: "modal-backdrop",
                    div { class: "modal-dialog modal-lg",
                        div { class: "modal-header-flex",
                            h3 { class: "modal-title",
                                if *current_step.read() == IntakeStep::Entry {
                                    "New Application: Step 1 (Input)"
                                } else {
                                    "New Application: Step 2 (Confirmation & Review)"
                                }
                            }
                            button {
                                class: "modal-close-btn",
                                onclick: move |_| show_create_modal.set(false),
                                "✕"
                            }
                        }

                        if let Some(err) = error_msg.read().as_ref() {
                            div { class: "alert-banner alert-danger",
                                span { "{err}" }
                            }
                        }

                        if *current_step.read() == IntakeStep::Entry {
                            // Step 1: Input
                            div { class: "modal-body-content",
                                div { class: "form-row-2col",
                                    div { class: "form-group",
                                        label { "Company Name *" }
                                        input {
                                            r#type: "text",
                                            class: "input-field",
                                            placeholder: "e.g. Acme Corp",
                                            value: "{form_company.read()}",
                                            oninput: move |e| form_company.set(e.value()),
                                        }
                                    }
                                    div { class: "form-group",
                                        label { "Role / Title *" }
                                        input {
                                            r#type: "text",
                                            class: "input-field",
                                            placeholder: "e.g. Senior Software Engineer",
                                            value: "{form_role.read()}",
                                            oninput: move |e| form_role.set(e.value()),
                                        }
                                    }
                                }

                                div { class: "form-group",
                                    div { class: "label-with-copy",
                                        label { "Source URL (optional)" }
                                        if !form_url.read().trim().is_empty() {
                                            button {
                                                class: "btn btn-secondary btn-xs",
                                                disabled: *is_fetching.read(),
                                                onclick: {
                                                    let url_str = form_url.read().clone();
                                                    move |_| {
                                                        is_fetching.set(true);
                                                        error_msg.set(None);
                                                        let url_str = url_str.clone();
                                                        spawn(async move {
                                                            let paths = QuirePaths::resolve().ok();
                                                            let settings = paths
                                                                .as_ref()
                                                                .and_then(|p| Settings::load(p).ok())
                                                                .unwrap_or_default();
                                                            let options = FetchOptions {
                                                                use_jina: settings.intake.use_jina,
                                                                ..Default::default()
                                                            };
                                                            match quire_core::fetch_url_job_description(
                                                                &url_str, &options,
                                                            )
                                                            .await
                                                            {
                                                                Ok(fetched) => {
                                                                    form_jd.set(fetched.text);
                                                                    form_fetched_at.set(Some(fetched.fetched_at));
                                                                }
                                                                Err(err) => {
                                                                    error_msg.set(Some(format!(
                                                                        "Failed to fetch URL: {}",
                                                                        err
                                                                    )));
                                                                }
                                                            }
                                                            is_fetching.set(false);
                                                        });
                                                    }
                                                },
                                                if *is_fetching.read() { "Fetching..." } else { "Fetch JD from URL" }
                                            }
                                        }
                                    }
                                    input {
                                        r#type: "url",
                                        class: "input-field",
                                        placeholder: "https://boards.greenhouse.io/...",
                                        value: "{form_url.read()}",
                                        oninput: move |e| form_url.set(e.value()),
                                    }
                                }

                                div { class: "form-group",
                                    label { "Job Description Text *" }
                                    textarea {
                                        class: "textarea-field",
                                        rows: "8",
                                        placeholder: "Paste full job description text here...",
                                        value: "{form_jd.read()}",
                                        oninput: move |e| form_jd.set(e.value()),
                                    }
                                }
                            }

                            div { class: "modal-footer",
                                button {
                                    class: "btn btn-secondary",
                                    onclick: move |_| show_create_modal.set(false),
                                    "Cancel"
                                }
                                button {
                                    class: "btn btn-primary",
                                    onclick: {
                                        let pool = pool.clone();
                                        move |_| {
                                            let comp = form_company.read().clone();
                                            let role = form_role.read().clone();
                                            let jd = form_jd.read().clone();
                                            let url = form_url.read().clone();

                                            if let Err(e) = validate_intake_inputs(&comp, &role, &jd) {
                                                error_msg.set(Some(e.to_string()));
                                                return;
                                            }

                                            error_msg.set(None);
                                            let pool = pool.clone();
                                            spawn(async move {
                                                let is_dup = if !url.trim().is_empty() {
                                                    is_url_duplicate(&pool, &url).await.unwrap_or(false)
                                                } else {
                                                    false
                                                };
                                                form_is_duplicate.set(is_dup);
                                                current_step.set(IntakeStep::Confirmation);
                                            });
                                        }
                                    },
                                    "Next: Review & Confirm ->"
                                }
                            }
                        } else {
                            {
                                // Step 2: Confirmation & Editing (INTAKE-3)
                                let warnings = check_intake_warnings(&form_jd.read(), *form_is_duplicate.read());
                                rsx! {
                                    div { class: "modal-body-content",
                                        p { class: "step-lead-text",
                                            "Please verify and edit the extracted job description text before saving (INTAKE-3)."
                                        }

                                        // Display warnings (INTAKE-5, INTAKE-6)
                                        for w in warnings {
                                            div { key: "{w}", class: "alert-banner alert-warning",
                                                strong { "Warning: " }
                                                span { "{w}" }
                                            }
                                        }

                                        div { class: "form-row-2col",
                                            div { class: "form-group",
                                                label { "Company" }
                                                input {
                                                    r#type: "text",
                                                    class: "input-field",
                                                    value: "{form_company.read()}",
                                                    oninput: move |e| form_company.set(e.value()),
                                                }
                                            }
                                            div { class: "form-group",
                                                label { "Role" }
                                                input {
                                                    r#type: "text",
                                                    class: "input-field",
                                                    value: "{form_role.read()}",
                                                    oninput: move |e| form_role.set(e.value()),
                                                }
                                            }
                                        }

                                        div { class: "form-group",
                                            div { class: "label-with-copy",
                                                label { "Job Description Text (Editable)" }
                                                span { class: "char-count-badge", "{form_jd.read().chars().count()} chars" }
                                            }
                                            textarea {
                                                class: "textarea-field confirmation-jd-area",
                                                rows: "10",
                                                value: "{form_jd.read()}",
                                                oninput: move |e| form_jd.set(e.value()),
                                            }
                                        }
                                    }

                                    div { class: "modal-footer",
                                        button {
                                            class: "btn btn-secondary",
                                            disabled: *is_saving.read(),
                                            onclick: move |_| current_step.set(IntakeStep::Entry),
                                            "<- Back to Edit"
                                        }
                                        button {
                                            class: "btn btn-primary",
                                            disabled: *is_saving.read(),
                                            onclick: {
                                                let pool = pool.clone();
                                                let mut ctx = ctx;
                                                move |_| {
                                                    let comp = form_company.read().clone();
                                                    let role = form_role.read().clone();
                                                    let jd = form_jd.read().clone();
                                                    let url_str = form_url.read().clone();
                                                    let clean_url = if url_str.trim().is_empty() { None } else { Some(url_str) };
                                                    let fetched_at = form_fetched_at.read().clone();

                                                    if let Err(e) = validate_intake_inputs(&comp, &role, &jd) {
                                                        error_msg.set(Some(e.to_string()));
                                                        return;
                                                    }

                                                    is_saving.set(true);
                                                    error_msg.set(None);
                                                    let pool = pool.clone();
                                                    spawn(async move {
                                                        match intake_application_with_fetched_at(
                                                            &pool,
                                                            &comp,
                                                            &role,
                                                            &jd,
                                                            clean_url.as_deref(),
                                                            fetched_at.as_deref(),
                                                        )
                                                        .await
                                                        {
                                                            Ok(res) => {
                                                                ctx.selected_app_id.set(Some(res.application.id));
                                                                ctx.refresh_trigger += 1;
                                                                show_create_modal.set(false);
                                                            }
                                                            Err(err) => {
                                                                error_msg.set(Some(err.to_string()));
                                                            }
                                                        }
                                                        is_saving.set(false);
                                                    });
                                                }
                                            },
                                            if *is_saving.read() { "Saving..." } else { "Confirm & Save Application" }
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
    use quire_core::{create_application, init_pool, QuirePaths};
    use tempfile::tempdir;

    #[test]
    fn test_is_valid_status() {
        assert!(is_valid_status("new"));
        assert!(is_valid_status("drafted"));
        assert!(is_valid_status("sent"));
        assert!(is_valid_status("interview"));
        assert!(is_valid_status("offer"));
        assert!(is_valid_status("rejected"));
        assert!(is_valid_status("withdrawn"));

        assert!(!is_valid_status("pending"));
        assert!(!is_valid_status("invalid"));
    }

    #[test]
    fn test_validate_intake_inputs() {
        assert!(validate_intake_inputs("Acme", "Lead Dev", "Building services").is_ok());

        assert_eq!(
            validate_intake_inputs("", "Role", "JD").unwrap_err(),
            "Company name cannot be empty."
        );
        assert_eq!(
            validate_intake_inputs("Acme", "  ", "JD").unwrap_err(),
            "Role / job title cannot be empty."
        );
        assert_eq!(
            validate_intake_inputs("Acme", "Role", "   ").unwrap_err(),
            "Job description text cannot be empty."
        );
    }

    #[test]
    fn test_check_intake_warnings_truncation_and_duplicate() {
        let short_jd = "Short description";
        let warnings_clean = check_intake_warnings(short_jd, false);
        assert!(warnings_clean.is_empty());

        let warnings_dup = check_intake_warnings(short_jd, true);
        assert_eq!(warnings_dup.len(), 1);
        assert!(warnings_dup[0].contains("INTAKE-6"));

        let long_jd = "A".repeat(50_001);
        let warnings_trunc = check_intake_warnings(&long_jd, false);
        assert_eq!(warnings_trunc.len(), 1);
        assert!(warnings_trunc[0].contains("INTAKE-5"));

        let warnings_both = check_intake_warnings(&long_jd, true);
        assert_eq!(warnings_both.len(), 2);
    }

    #[tokio::test]
    async fn test_update_application_status_and_duplicate_check() {
        let dir = tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());
        let pool = init_pool(&paths).await.expect("init pool");

        let app = create_application(
            &pool,
            "Apex Corp",
            "Staff Engineer",
            "Full stack role",
            Some("https://example.com/careers/42"),
        )
        .await
        .expect("create app");

        assert_eq!(app.status.as_str(), "new");

        // Update status to valid status
        update_application_status(&pool, &app.id, "interview")
            .await
            .expect("update status");

        let updated = quire_core::get_application(&pool, &app.id)
            .await
            .expect("get app")
            .expect("app exists");
        assert_eq!(updated.status.as_str(), "interview");

        // Invalid status fails
        let err = update_application_status(&pool, &app.id, "nonexistent")
            .await
            .unwrap_err();
        assert!(matches!(err, CoreError::Validation(_)));

        // Duplicate URL check
        assert!(is_url_duplicate(&pool, "https://example.com/careers/42")
            .await
            .expect("check dup"));
        assert!(
            !is_url_duplicate(&pool, "https://example.com/careers/different")
                .await
                .expect("check non-dup")
        );
    }
}
