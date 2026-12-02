//! Draft review screen (SPEC 12, GUI-4, RENDER-7, D-007).

use dioxus::prelude::*;
use quire_core::{
    finalise_artifact_with_export, get_application, render_preview, QuirePaths, ResolvedCv,
    Settings, Warning,
};
use sqlx::SqlitePool;
use std::fmt::Write as _;

use crate::gui::GuiContext;

/// Percent-encode a string for mailto query parameter values per RFC 3986 (D-007).
pub fn percent_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len() * 3);
    for byte in input.as_bytes() {
        match *byte {
            // Unreserved characters
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char);
            }
            // Space to %20
            b' ' => encoded.push_str("%20"),
            // Everything else hex-encoded
            b => {
                let _ = write!(encoded, "%{:02X}", b);
            }
        }
    }
    encoded
}

/// Construct a properly encoded `mailto:?subject=...&body=...` link (D-007).
pub fn mailto_url(subject: &str, body: &str) -> String {
    format!(
        "mailto:?subject={}&body={}",
        percent_encode(subject),
        percent_encode(body)
    )
}

/// Base64 encode raw bytes without third-party dependencies.
pub fn encode_base64(bytes: &[u8]) -> String {
    const B64_CHARS: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };

        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(B64_CHARS[((n >> 18) & 63) as usize] as char);
        out.push(B64_CHARS[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_CHARS[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_CHARS[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Format PNG bytes into a base64 Data-URI for rendering in an `<img>` tag (RENDER-7).
pub fn png_data_uri(png_bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", encode_base64(png_bytes))
}

/// Detailed plain-English explanation for artifact warnings (GUI-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarningExplanation {
    pub title: &'static str,
    pub explanation: &'static str,
}

/// Return plain-English explanation for an artifact warning code (GUI-4).
pub fn explain_warning(code: &str) -> WarningExplanation {
    match code {
        "UNSOURCED_NUMBER" => WarningExplanation {
            title: "Unsourced Number in Text (VAL-5)",
            explanation: "A number or statistic in your summary or outreach email does not match any fact in your vault. Verify this number to prevent hallucination.",
        },
        "OVER_PAGE_TARGET" => WarningExplanation {
            title: "Target Page Count Exceeded (VAL-6)",
            explanation: "The rendered CV exceeds the template's designated page count. Consider removing entries or highlights so the document fits the page target.",
        },
        "EMPTY_ENTRY" => WarningExplanation {
            title: "Entry Without Highlights (VAL-7)",
            explanation: "An experience, project, education, or certification entry has no highlights and no description. Consider adding bullet points or removing it.",
        },
        "MISSING_GLYPH" => WarningExplanation {
            title: "Missing Font Glyph (RENDER-4)",
            explanation: "The embedded Noto Sans font does not contain a glyph for one or more characters in your text. Those characters may not display properly.",
        },
        _ => WarningExplanation {
            title: "Review Warning",
            explanation: "A warning was flagged for this draft. Review the warning details to ensure the output matches your expectations.",
        },
    }
}

/// Loaded artifact review view data.
#[derive(Debug, Clone)]
pub struct ArtifactReviewData {
    pub id: String,
    pub application_id: String,
    pub company: String,
    pub role: String,
    pub version: i64,
    pub state: String,
    pub page_count: i64,
    pub email_subject: Option<String>,
    pub email_body: Option<String>,
    pub warnings: Vec<Warning>,
    pub page_previews: Vec<String>,
    pub finalised_at: Option<String>,
    pub created_at: String,
}

pub async fn load_artifact_for_review(
    pool: &SqlitePool,
    artifact_id: Option<String>,
    app_id: Option<String>,
) -> Result<Option<ArtifactReviewData>, quire_core::CoreError> {
    #[derive(sqlx::FromRow)]
    struct ArtifactRow {
        id: String,
        application_id: String,
        version: i64,
        state: String,
        resolved_json: String,
        template_source: String,
        page_count: i64,
        warnings_json: String,
        email_subject: Option<String>,
        email_body: Option<String>,
        created_at: String,
        finalised_at: Option<String>,
    }

    let row: Option<ArtifactRow> = if let Some(id) = artifact_id {
        sqlx::query_as("SELECT id, application_id, version, state, resolved_json, template_source, page_count, warnings_json, email_subject, email_body, created_at, finalised_at FROM artifacts WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?
    } else if let Some(app) = app_id {
        sqlx::query_as("SELECT id, application_id, version, state, resolved_json, template_source, page_count, warnings_json, email_subject, email_body, created_at, finalised_at FROM artifacts WHERE application_id = ? ORDER BY version DESC LIMIT 1")
            .bind(app)
            .fetch_optional(pool)
            .await?
    } else {
        sqlx::query_as("SELECT id, application_id, version, state, resolved_json, template_source, page_count, warnings_json, email_subject, email_body, created_at, finalised_at FROM artifacts ORDER BY created_at DESC LIMIT 1")
            .fetch_optional(pool)
            .await?
    };

    let Some(row) = row else {
        return Ok(None);
    };

    let app = get_application(pool, &row.application_id).await?;
    let (company, role) = match app {
        Some(a) => (a.company, a.role),
        None => ("Unknown Company".to_string(), "Unknown Role".to_string()),
    };

    let warnings: Vec<Warning> = serde_json::from_str(&row.warnings_json).unwrap_or_default();

    // RENDER-7: Generate 2x PNG previews
    let page_previews = match serde_json::from_str::<ResolvedCv>(&row.resolved_json) {
        Ok(resolved) => match render_preview(&row.template_source, &resolved) {
            Ok(pngs) => pngs.into_iter().map(|b| png_data_uri(&b)).collect(),
            Err(err) => {
                tracing::error!("Failed to render 2x preview: {}", err);
                vec![]
            }
        },
        Err(err) => {
            tracing::error!("Failed to parse resolved CV: {}", err);
            vec![]
        }
    };

    Ok(Some(ArtifactReviewData {
        id: row.id,
        application_id: row.application_id,
        company,
        role,
        version: row.version,
        state: row.state,
        page_count: row.page_count,
        email_subject: row.email_subject,
        email_body: row.email_body,
        warnings,
        page_previews,
        finalised_at: row.finalised_at,
        created_at: row.created_at,
    }))
}

#[component]
pub fn DraftReviewScreen() -> Element {
    let pool = use_context::<SqlitePool>();
    let ctx = use_context::<GuiContext>();

    let mut show_confirm_modal = use_signal(|| false);
    let mut finalise_in_progress = use_signal(|| false);
    let mut finalise_error = use_signal(|| None::<String>);
    let mut finalise_success = use_signal(|| None::<String>);
    let mut copy_notification = use_signal(|| None::<String>);

    let pool_for_resource = pool.clone();
    let artifact_resource = use_resource(move || {
        let pool = pool_for_resource.clone();
        let art_id = (ctx.selected_artifact_id)();
        let app_id = (ctx.selected_app_id)();
        let _ = (ctx.refresh_trigger)();
        async move { load_artifact_for_review(&pool, art_id, app_id).await }
    });

    let artifact_opt = artifact_resource.read();

    rsx! {
        div { class: "draft-review-view",
            match &*artifact_opt {
                None => rsx! {
                    div { class: "loading-view",
                        div { class: "spinner" }
                        p { "Loading artifact review..." }
                    }
                },
                Some(Err(err)) => rsx! {
                    div { class: "error-card",
                        h3 { "Error Loading Artifact" }
                        p { "{err}" }
                    }
                },
                Some(Ok(None)) => rsx! {
                    div { class: "empty-state-card",
                        h3 { "No Artifact Selected" }
                        p { "Select an application or generate a CV draft to review it here." }
                    }
                },
                Some(Ok(Some(data))) => {
                    let data = data.clone();
                    let is_draft = data.state == "draft";
                    let email_subj = data.email_subject.clone().unwrap_or_default();
                    let email_body = data.email_body.clone().unwrap_or_default();
                    let mailto_link = mailto_url(&email_subj, &email_body);
                    let pages_text = if data.page_count == 1 {
                        "1 page".to_string()
                    } else {
                        format!("{} pages", data.page_count)
                    };

                    rsx! {
                        div { class: "review-layout",
                            // Header bar
                            header { class: "review-header-bar",
                                div { class: "artifact-meta-headline",
                                    h2 { "{data.company} — {data.role}" }
                                    div { class: "badges-row",
                                        span { class: if is_draft { "badge draft" } else { "badge final" },
                                            if is_draft { "DRAFT v{data.version}" } else { "FINAL v{data.version}" }
                                        }
                                        span { class: "meta-text", "Created: {data.created_at}" }
                                        if let Some(fin) = &data.finalised_at {
                                            span { class: "meta-text", "Finalised: {fin}" }
                                        }
                                    }
                                }
                                div { class: "review-actions",
                                    if is_draft {
                                        button {
                                            class: "btn btn-primary btn-finalise",
                                            disabled: *finalise_in_progress.read(),
                                            onclick: move |_| {
                                                show_confirm_modal.set(true);
                                                finalise_error.set(None);
                                            },
                                            "Finalise Artifact"
                                        }
                                    } else {
                                        span { class: "immutable-label", "Immutable (INV-5)" }
                                    }
                                }
                            }

                            // Notification banners
                            if let Some(msg) = copy_notification.read().as_ref() {
                                div { class: "alert-banner alert-info",
                                    span { "{msg}" }
                                }
                            }
                            if let Some(err) = finalise_error.read().as_ref() {
                                div { class: "alert-banner alert-danger",
                                    strong { "Error finalising: " }
                                    span { "{err}" }
                                }
                            }
                            if let Some(path) = finalise_success.read().as_ref() {
                                div { class: "alert-banner alert-success",
                                    strong { "Artifact finalised! " }
                                    span { "Exported to: {path}" }
                                }
                            }

                            // Content: Columns for Previews and Details
                            div { class: "review-columns",
                                // Left Column: 2x PDF Page Previews
                                section { class: "previews-column",
                                    h3 { class: "section-title", "CV Preview ({pages_text})" }
                                    if data.page_previews.is_empty() {
                                        div { class: "preview-placeholder", "No preview images available" }
                                    } else {
                                        div { class: "preview-images-list",
                                            for (idx, preview_uri) in data.page_previews.iter().enumerate() {
                                                div { key: "{idx}", class: "page-preview-wrapper",
                                                    div { class: "page-number-tag", "Page {idx + 1}" }
                                                    img {
                                                        src: "{preview_uri}",
                                                        alt: "CV Page {idx + 1}",
                                                        class: "cv-page-image",
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // Right Column: Warnings & Email Draft
                                section { class: "details-column",
                                    // Warnings
                                    if !data.warnings.is_empty() {
                                        div { class: "card warnings-card",
                                            h3 { class: "card-title text-warning", "Warnings ({data.warnings.len()})" }
                                            div { class: "warnings-list",
                                                for (idx, w) in data.warnings.iter().enumerate() {
                                                    {
                                                        let explanation = explain_warning(&w.code);
                                                        rsx! {
                                                            div { key: "{idx}", class: "warning-item",
                                                                div { class: "warning-badge", "{w.code}" }
                                                                div { class: "warning-content",
                                                                    strong { "{explanation.title}" }
                                                                    p { class: "warning-message", "{w.message}" }
                                                                    p { class: "warning-explanation", "{explanation.explanation}" }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    // Outreach Email
                                    div { class: "card email-card",
                                        div { class: "card-header-flex",
                                            h3 { class: "card-title", "Outreach Email Draft" }
                                            div { class: "email-actions-flex",
                                                a {
                                                    href: "{mailto_link}",
                                                    class: "btn btn-secondary btn-sm",
                                                    target: "_blank",
                                                    "Open in Email Client (mailto:)"
                                                }
                                            }
                                        }

                                        div { class: "form-group",
                                            div { class: "label-with-copy",
                                                label { "Subject" }
                                                button {
                                                    class: "copy-btn",
                                                    onclick: {
                                                        let subj = email_subj.clone();
                                                        move |_| {
                                                            if let Ok(json_text) = serde_json::to_string(&subj) {
                                                                let _ = dioxus::document::eval(&format!(
                                                                    "navigator.clipboard.writeText({json_text});"
                                                                ));
                                                            }
                                                            copy_notification.set(Some(format!("Copied subject to clipboard: \"{}\"", subj)));
                                                        }
                                                    },
                                                    "Copy Subject"
                                                }
                                            }
                                            input {
                                                r#type: "text",
                                                class: "input-field text-readonly",
                                                readonly: true,
                                                value: "{email_subj}",
                                            }
                                        }

                                        div { class: "form-group",
                                            div { class: "label-with-copy",
                                                label { "Body" }
                                                button {
                                                    class: "copy-btn",
                                                    onclick: {
                                                        let body = email_body.clone();
                                                        move |_| {
                                                            if let Ok(json_text) = serde_json::to_string(&body) {
                                                                let _ = dioxus::document::eval(&format!(
                                                                    "navigator.clipboard.writeText({json_text});"
                                                                ));
                                                            }
                                                            copy_notification.set(Some(format!("Copied email body to clipboard ({} characters)", body.len())));
                                                        }
                                                    },
                                                    "Copy Body"
                                                }
                                            }
                                            textarea {
                                                class: "textarea-field text-readonly email-body-area",
                                                readonly: true,
                                                rows: "12",
                                                value: "{email_body}",
                                            }
                                        }
                                    }
                                }
                            }

                            // Finalise Confirmation Modal (GUI-4)
                            if *show_confirm_modal.read() {
                                div { class: "modal-backdrop",
                                    div { class: "modal-dialog",
                                        h3 { class: "modal-title", "Confirm Finalisation" }
                                        div { class: "modal-body",
                                            p { class: "warning-lead",
                                                "Finalising is permanent and CANNOT be undone (INV-5)."
                                            }
                                            p {
                                                "Once finalised, this artifact cannot be updated, regenerated, or deleted. The PDF will be saved permanently in the database and exported to your configured export directory."
                                            }
                                        }
                                        div { class: "modal-footer",
                                            button {
                                                class: "btn btn-secondary",
                                                onclick: move |_| {
                                                    show_confirm_modal.set(false);
                                                },
                                                "Cancel"
                                            }
                                            button {
                                                class: "btn btn-danger",
                                                disabled: *finalise_in_progress.read(),
                                                onclick: {
                                                    let pool = pool.clone();
                                                    let artifact_id = data.id.clone();
                                                    let mut ctx = ctx;
                                                    move |_| {
                                                        finalise_in_progress.set(true);
                                                        show_confirm_modal.set(false);
                                                        let pool = pool.clone();
                                                        let art_id = artifact_id.clone();
                                                        spawn(async move {
                                                            let paths = match QuirePaths::resolve() {
                                                                Ok(p) => p,
                                                                Err(err) => {
                                                                    finalise_error.set(Some(err.to_string()));
                                                                    finalise_in_progress.set(false);
                                                                    return;
                                                                }
                                                            };
                                                            let settings = Settings::load(&paths).unwrap_or_default();
                                                            let export_dir = settings.export_dir(&paths);
                                                            let filename_template = settings.export.filename.clone();

                                                            match finalise_artifact_with_export(
                                                                &pool,
                                                                &art_id,
                                                                Some(&export_dir),
                                                                Some(&filename_template),
                                                            )
                                                            .await
                                                            {
                                                                Ok(res) => {
                                                                    let export_str = res
                                                                        .exported_path
                                                                        .map(|p| p.display().to_string())
                                                                        .unwrap_or_else(|| export_dir.display().to_string());
                                                                    finalise_success.set(Some(export_str));
                                                                    ctx.refresh_trigger += 1;
                                                                }
                                                                Err(err) => {
                                                                    finalise_error.set(Some(err.to_string()));
                                                                }
                                                            }
                                                            finalise_in_progress.set(false);
                                                        });
                                                    }
                                                },
                                                if *finalise_in_progress.read() { "Finalising..." } else { "Yes, Finalise Now" }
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
    fn test_percent_encode_unreserved_and_reserved() {
        assert_eq!(percent_encode("Hello World"), "Hello%20World");
        assert_eq!(
            percent_encode("Role: Developer & Architect!"),
            "Role%3A%20Developer%20%26%20Architect%21"
        );
        assert_eq!(percent_encode("abc-123_.~"), "abc-123_.~");
    }

    #[test]
    fn test_mailto_url_formatting() {
        let subject = "Application for Risk Analyst";
        let body = "Hi,\nI would like to apply.\n\nThanks,\nJane";
        let url = mailto_url(subject, body);

        assert!(url.starts_with("mailto:?subject="));
        assert!(url.contains("Application%20for%20Risk%20Analyst"));
        assert!(url.contains("&body="));
        assert!(url.contains("Hi%2C%0AI%20would%20like%20to%20apply"));
    }

    #[test]
    fn test_encode_base64_and_png_data_uri() {
        let sample = b"PNG binary content";
        let b64 = encode_base64(sample);
        assert!(!b64.is_empty());
        let uri = png_data_uri(sample);
        assert!(uri.starts_with("data:image/png;base64,"));
        assert!(uri.ends_with(&b64));
    }

    #[test]
    fn test_explain_warning_known_and_fallback() {
        let e1 = explain_warning("UNSOURCED_NUMBER");
        assert_eq!(e1.title, "Unsourced Number in Text (VAL-5)");
        assert!(e1.explanation.contains("vault"));

        let e2 = explain_warning("OVER_PAGE_TARGET");
        assert_eq!(e2.title, "Target Page Count Exceeded (VAL-6)");

        let e3 = explain_warning("EMPTY_ENTRY");
        assert_eq!(e3.title, "Entry Without Highlights (VAL-7)");

        let e4 = explain_warning("MISSING_GLYPH");
        assert_eq!(e4.title, "Missing Font Glyph (RENDER-4)");

        let e5 = explain_warning("CUSTOM_UNKNOWN");
        assert_eq!(e5.title, "Review Warning");
    }

    #[tokio::test]
    async fn test_load_artifact_for_review_generates_previews_and_warnings() {
        use quire_core::{
            create_application, import_vault_from_toml, init_pool, submit_draft, Selection,
            SubmitDraftInput,
        };
        use tempfile::tempdir;

        let dir = tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(dir.path());
        let pool = init_pool(&paths).await.expect("init pool");

        // Import full vault fixture
        let vault_toml = include_str!("../../../../tests/fixtures/vault/full.toml");
        import_vault_from_toml(&pool, vault_toml)
            .await
            .expect("import vault");

        // Create application
        let app = create_application(
            &pool,
            "Apex Finance",
            "Quantitative Risk Lead",
            "Seeking risk lead with financial modeling skills",
            Some("https://example.com/jobs/1"),
        )
        .await
        .expect("create app");

        // Execute draft pipeline with full selection
        let selection_json = include_str!("../../../../tests/fixtures/selection/full.json");
        let mut selection: Selection =
            serde_json::from_str(selection_json).expect("parse selection");
        let skills = quire_core::list_skills(&pool).await.expect("skills");
        selection.skill_ids = skills.into_iter().map(|s| s.id).collect();

        let draft = submit_draft(
            &pool,
            SubmitDraftInput {
                application_id: app.id.clone(),
                selection,
                template_id: None,
                created_by: "test-user".to_string(),
                run_id: None,
            },
        )
        .await
        .expect("submit draft");

        // Load artifact for review
        let review_data = load_artifact_for_review(&pool, Some(draft.artifact.id.clone()), None)
            .await
            .expect("load review")
            .expect("artifact found");

        assert_eq!(review_data.id, draft.artifact.id);
        assert_eq!(review_data.company, "Apex Finance");
        assert_eq!(review_data.role, "Quantitative Risk Lead");
        assert_eq!(review_data.state, "draft");
        assert!(
            !review_data.page_previews.is_empty(),
            "must render 2x previews"
        );
        assert!(review_data.page_previews[0].starts_with("data:image/png;base64,"));
        assert!(review_data.email_subject.is_some());
        assert!(review_data.email_body.is_some());
    }
}
