//! Templates screen (SPEC 12, GUI-6, RENDER-3, DB-5).
//!
//! List templates, set default, edit page_target (1–4), and edit typst_source
//! with a compile check against `tests/fixtures/resolved/full.json` on save (RENDER-3),
//! displaying line and column diagnostics on failure.

use dioxus::prelude::*;
use quire_core::models::Template;
use quire_core::render::{validate_template, RenderDiagnostic};
use quire_core::repo::{list_templates, set_default_template, update_template};
use quire_core::sqlx::SqlitePool;

use crate::gui::GuiContext;

/// Result of checking template compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateCheckResult {
    Success(String),
    Failure {
        message: String,
        diagnostics: Vec<RenderDiagnostic>,
    },
}

/// Validates page target bounds (1 to 4).
pub fn validate_page_target(target: i64) -> Result<(), &'static str> {
    if (1..=4).contains(&target) {
        Ok(())
    } else {
        Err("page_target must be between 1 and 4")
    }
}

/// Runs compile validation on template source (RENDER-3).
pub fn check_template_source(source: &str) -> TemplateCheckResult {
    match validate_template(source) {
        Ok(()) => TemplateCheckResult::Success(
            "Template validated successfully! Compiles cleanly against tests/fixtures/resolved/full.json."
                .to_string(),
        ),
        Err(err) => TemplateCheckResult::Failure {
            message: err.message,
            diagnostics: err.diagnostics,
        },
    }
}

#[component]
pub fn TemplatesScreen() -> Element {
    let pool = use_context::<SqlitePool>();
    let ctx = use_context::<GuiContext>();

    let mut selected_template_id = use_signal(|| None::<String>);
    let mut page_target_input = use_signal(|| 1i64);
    let mut source_input = use_signal(String::new);
    let mut status_message = use_signal(|| None::<TemplateCheckResult>);
    let mut save_success = use_signal(|| None::<String>);

    // Fetch templates
    let pool_tmpls = pool.clone();
    let tmpls_resource = use_resource(move || {
        let pool = pool_tmpls.clone();
        let _ = (ctx.refresh_trigger)();
        async move { list_templates(&pool).await.unwrap_or_default() }
    });

    let templates: Vec<Template> = tmpls_resource.read().clone().unwrap_or_default();

    // Auto-select first template or keep selected
    let current_id = selected_template_id();
    let effective_id = current_id.or_else(|| templates.first().map(|t| t.id.clone()));

    let active_tmpl = templates
        .iter()
        .find(|t| Some(&t.id) == effective_id.as_ref())
        .cloned();

    // Populate initial form state in an effect rather than mutating signals during render
    let first_tmpl = active_tmpl.clone();
    use_effect(move || {
        if selected_template_id.read().is_none() {
            if let Some(tmpl) = &first_tmpl {
                selected_template_id.set(Some(tmpl.id.clone()));
                page_target_input.set(tmpl.page_target);
                source_input.set(tmpl.typst_source.clone());
            }
        }
    });

    rsx! {
        div { class: "templates-screen",
            div { class: "templates-layout",
                // Left sidebar: list of templates
                div { class: "templates-sidebar",
                    div { class: "templates-sidebar-header",
                        h3 { "Templates ({templates.len()})" }
                    }
                    div { class: "templates-nav-list",
                        for tmpl in &templates {
                            {
                                let tid = tmpl.id.clone();
                                let tname = tmpl.name.clone();
                                let is_def = tmpl.is_default;
                                let is_selected = effective_id.as_deref() == Some(&tid);
                                let ptarget = tmpl.page_target;
                                let typst = tmpl.typst_source.clone();

                                rsx! {
                                    div {
                                        key: "{tid}",
                                        class: if is_selected { "template-list-item active" } else { "template-list-item" },
                                        onclick: move |_| {
                                            selected_template_id.set(Some(tid.clone()));
                                            page_target_input.set(ptarget);
                                            source_input.set(typst.clone());
                                            status_message.set(None);
                                            save_success.set(None);
                                        },
                                        div { class: "template-item-top",
                                            span { class: "template-name", "{tname}" }
                                            if is_def {
                                                span { class: "badge final", "Default" }
                                            }
                                        }
                                        span { class: "template-meta", "{ptarget} page target" }
                                    }
                                }
                            }
                        }
                    }
                }

                // Right editor pane
                div { class: "template-editor-pane",
                    if let Some(tmpl) = active_tmpl {
                        {
                            let tmpl_id = tmpl.id.clone();
                            let is_default = tmpl.is_default;

                            rsx! {
                                div { class: "editor-header-bar",
                                    div { class: "editor-header-left",
                                        h2 { "{tmpl.name}" }
                                        if is_default {
                                            span { class: "badge final", "Default Template (DB-5)" }
                                        }
                                    }
                                    div { class: "editor-header-actions",
                                        if !is_default {
                                            button {
                                                class: "btn btn-secondary btn-sm",
                                                onclick: {
                                                    let pool = pool.clone();
                                                    let tmpl_id = tmpl_id.clone();
                                                    move |_| {
                                                        let pool = pool.clone();
                                                        let tmpl_id = tmpl_id.clone();
                                                        spawn(async move {
                                                            if let Ok(()) = set_default_template(&pool, &tmpl_id).await {
                                                                save_success.set(Some("Template set as default successfully.".to_string()));
                                                                status_message.set(None);
                                                            }
                                                        });
                                                    }
                                                },
                                                "Set as Default"
                                            }
                                        }
                                        button {
                                            class: "btn btn-secondary btn-sm",
                                            onclick: move |_| {
                                                save_success.set(None);
                                                let result = check_template_source(&source_input());
                                                status_message.set(Some(result));
                                            },
                                            "Test Compile"
                                        }
                                        button {
                                            class: "btn btn-primary btn-sm",
                                            onclick: {
                                                let pool = pool.clone();
                                                let tmpl_id = tmpl_id.clone();
                                                move |_| {
                                                    let pool = pool.clone();
                                                    let tmpl_id = tmpl_id.clone();
                                                    let ptarget = page_target_input();
                                                    let src = source_input();

                                                    // RENDER-3: compile check before saving
                                                    let result = check_template_source(&src);
                                                    match result {
                                                        TemplateCheckResult::Success(_) => {
                                                            status_message.set(None);
                                                            spawn(async move {
                                                                match update_template(&pool, &tmpl_id, ptarget, &src).await {
                                                                    Ok(_) => {
                                                                        save_success.set(Some("Template validated and saved successfully!".to_string()));
                                                                    }
                                                                    Err(err) => {
                                                                        status_message.set(Some(TemplateCheckResult::Failure {
                                                                            message: format!("Database update failed: {err}"),
                                                                            diagnostics: Vec::new(),
                                                                        }));
                                                                    }
                                                                }
                                                            });
                                                        }
                                                        TemplateCheckResult::Failure { .. } => {
                                                            save_success.set(None);
                                                            status_message.set(Some(result));
                                                        }
                                                    }
                                                }
                                            },
                                            "Validate & Save"
                                        }
                                    }
                                }

                                // Status message / Diagnostics
                                if let Some(msg) = save_success() {
                                    div { class: "alert-banner alert-success", "{msg}" }
                                }

                                if let Some(check) = status_message() {
                                    match check {
                                        TemplateCheckResult::Success(msg) => rsx! {
                                            div { class: "alert-banner alert-success", "{msg}" }
                                        },
                                        TemplateCheckResult::Failure { message, diagnostics } => rsx! {
                                            div { class: "alert-banner alert-danger",
                                                div { class: "diagnostic-title",
                                                    strong { "Template Compilation Error (RENDER-3): " }
                                                    span { "{message}" }
                                                }
                                                if !diagnostics.is_empty() {
                                                    ul { class: "diagnostic-list",
                                                        for d in &diagnostics {
                                                            li {
                                                                key: "{d.message}-{d.line.unwrap_or(0)}-{d.column.unwrap_or(0)}",
                                                                span { class: "diagnostic-location",
                                                                    "Line {d.line.unwrap_or(0)}, Col {d.column.unwrap_or(0)}: "
                                                                }
                                                                span { class: "diagnostic-msg", "{d.message}" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        },
                                    }
                                }

                                // Configuration form
                                div { class: "template-config-row",
                                    label { class: "form-label", "Target Page Count (1–4):" }
                                    div { class: "page-target-buttons",
                                        for target in 1..=4 {
                                            {
                                                let label_text = if target > 1 {
                                                    format!("{target} pages")
                                                } else {
                                                    "1 page".to_string()
                                                };
                                                rsx! {
                                                    button {
                                                        key: "{target}",
                                                        class: if page_target_input() == target { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" },
                                                        onclick: move |_| {
                                                            page_target_input.set(target);
                                                        },
                                                        "{label_text}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // Typst source editor
                                div { class: "source-editor-group",
                                    label { class: "form-label", "Typst Source:" }
                                    textarea {
                                        class: "typst-editor form-textarea",
                                        value: "{source_input()}",
                                        rows: 24,
                                        oninput: move |evt: Event<FormData>| {
                                            source_input.set(evt.value());
                                        },
                                    }
                                }
                            }
                        }
                    } else {
                        div { class: "placeholder-screen", "Select a template to view or edit." }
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
    fn test_validate_page_target_bounds() {
        assert!(validate_page_target(1).is_ok());
        assert!(validate_page_target(2).is_ok());
        assert!(validate_page_target(3).is_ok());
        assert!(validate_page_target(4).is_ok());
        assert!(validate_page_target(0).is_err());
        assert!(validate_page_target(5).is_err());
    }

    #[test]
    fn test_check_template_source_valid_default() {
        let default_source = include_str!("../../../../assets/templates/default.typ");
        let result = check_template_source(default_source);
        assert!(
            matches!(result, TemplateCheckResult::Success(_)),
            "default template must pass compile check"
        );
    }

    #[test]
    fn test_check_template_source_forbidden_construct_render_3() {
        // eval is forbidden per RENDER-3
        let bad_source = r#"
#let cv = json(bytes(sys.inputs.cv_json))
#eval("1 + 1")
"#;
        let result = check_template_source(bad_source);
        match result {
            TemplateCheckResult::Failure {
                message,
                diagnostics,
            } => {
                assert!(message.contains("forbidden") || !diagnostics.is_empty());
                assert!(diagnostics.iter().any(|d| d.message.contains("eval")));
            }
            _ => panic!("eval should fail compile validation"),
        }

        // include is forbidden per RENDER-3
        let include_source = r#"
#include "some_file.typ"
"#;
        let result = check_template_source(include_source);
        match result {
            TemplateCheckResult::Failure { diagnostics, .. } => {
                assert!(diagnostics.iter().any(|d| d.message.contains("include")));
            }
            _ => panic!("include should fail compile validation"),
        }
    }

    #[test]
    fn test_check_template_source_syntax_error() {
        let syntax_error = r#"
#let cv = json(bytes(sys.inputs.cv_json)
"#; // missing closing parenthesis
        let result = check_template_source(syntax_error);
        match result {
            TemplateCheckResult::Failure { diagnostics, .. } => {
                assert!(
                    !diagnostics.is_empty(),
                    "syntax error must produce diagnostics"
                );
                assert!(diagnostics.iter().any(|d| d.line.is_some()));
            }
            _ => panic!("syntax error should fail compile validation"),
        }
    }
}
