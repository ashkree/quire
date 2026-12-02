//! Settings screen (SPEC 12, GUI-7, INTAKE-4, SPEC 14).
//!
//! Edits every key in section 14 and saves via Settings::save (preserving unknown keys).
//! Prominently displays privacy notice when intake.use_jina is enabled (INTAKE-4).

use dioxus::prelude::*;
use quire_core::paths::QuirePaths;
use quire_core::settings::{AgentSettings, ExportSettings, IntakeSettings, Settings};

use crate::gui::{normalize_runner, GuiContext};

/// Validates settings form inputs.
pub fn validate_settings_form(
    timeout_secs_str: &str,
    budget_usd_str: &str,
    filename_pattern: &str,
) -> Result<(u64, f64), String> {
    let timeout = timeout_secs_str
        .trim()
        .parse::<u64>()
        .map_err(|_| "Timeout must be a positive integer in seconds (e.g. 300)".to_string())?;

    if timeout == 0 {
        return Err("Timeout must be greater than 0".to_string());
    }

    let budget = budget_usd_str
        .trim()
        .parse::<f64>()
        .map_err(|_| "Max budget must be a positive number in USD (e.g. 1.00)".to_string())?;

    if budget < 0.0 {
        return Err("Max budget cannot be negative".to_string());
    }

    if filename_pattern.trim().is_empty() {
        return Err("Export filename pattern cannot be empty".to_string());
    }

    Ok((timeout, budget))
}

#[component]
pub fn SettingsScreen() -> Element {
    let paths = use_context::<QuirePaths>();
    let mut ctx = use_context::<GuiContext>();

    // Load initial settings
    let initial_settings = use_hook(|| Settings::load(&paths).unwrap_or_default());

    // Agent settings signals
    let mut runner_choice = use_signal(|| (ctx.active_runner)());
    let mut claude_path = use_signal(|| {
        initial_settings
            .agent
            .claude_path
            .clone()
            .unwrap_or_default()
    });
    let mut agy_path = use_signal(|| initial_settings.agent.agy_path.clone().unwrap_or_default());
    let mut model = use_signal(|| initial_settings.agent.model.clone().unwrap_or_default());
    let mut timeout_secs = use_signal(|| initial_settings.agent.timeout_secs.to_string());
    let mut max_budget_usd = use_signal(|| format!("{:.2}", initial_settings.agent.max_budget_usd));
    let mut use_bare = use_signal(|| initial_settings.agent.use_bare);

    // Intake settings signals
    let mut use_jina = use_signal(|| initial_settings.intake.use_jina);

    // Export settings signals
    let mut export_dir = use_signal(|| initial_settings.export.dir.clone().unwrap_or_default());
    let mut export_filename = use_signal(|| initial_settings.export.filename.clone());

    // Feedback message
    let mut feedback = use_signal(|| None::<(bool, String)>);

    // Raw document to preserve unknown keys
    let mut raw_settings = use_signal(|| initial_settings.clone());

    // Keep Settings dropdown in sync when the top rail driver switcher changes active_runner
    use_effect(move || {
        let active = (ctx.active_runner)();
        if *runner_choice.peek() != active {
            runner_choice.set(active.clone());
            raw_settings.write().agent.runner = active;
        }
    });

    rsx! {
        div { class: "settings-screen",
            div { class: "settings-container",
                h3 { class: "section-title", "Application Settings (SPEC 14)" }

                if let Some((is_success, msg)) = feedback() {
                    div {
                        class: if is_success { "alert-banner alert-success" } else { "alert-banner alert-danger" },
                        "{msg}"
                    }
                }

                div { class: "settings-section",
                    h4 { class: "subsection-title", "Agent Runner Settings (SPEC 10, 14, D-028)" }

                    div { class: "form-group",
                        label { class: "form-label", "Default Agent Driver (agent.runner):" }
                        select {
                            class: "form-input",
                            value: "{runner_choice()}",
                            onchange: move |evt: Event<FormData>| {
                                runner_choice.set(evt.value());
                            },
                            option { value: "claude", "Claude Code CLI (claude)" }
                            option { value: "agy", "Antigravity CLI (agy)" }
                        }
                        span { class: "form-hint", "Choose the default AI CLI driver used for CV tailoring and profile auto-fill." }
                    }

                    div { class: "form-row",
                        div { class: "form-group",
                            label { class: "form-label", "Claude CLI Path (agent.claude_path):" }
                            input {
                                class: "form-input",
                                r#type: "text",
                                placeholder: "Auto-detect in PATH (e.g. /usr/local/bin/claude)",
                                value: "{claude_path()}",
                                oninput: move |evt: Event<FormData>| {
                                    claude_path.set(evt.value());
                                },
                            }
                            span { class: "form-hint", "Leave blank to auto-detect `claude` on your system PATH." }
                        }

                        div { class: "form-group",
                            label { class: "form-label", "Antigravity CLI Path (agent.agy_path):" }
                            input {
                                class: "form-input",
                                r#type: "text",
                                placeholder: "Auto-detect in PATH (e.g. ~/.local/bin/agy)",
                                value: "{agy_path()}",
                                oninput: move |evt: Event<FormData>| {
                                    agy_path.set(evt.value());
                                },
                            }
                            span { class: "form-hint", "Leave blank to auto-detect `agy` on your system PATH." }
                        }
                    }

                    div { class: "form-group",
                        label { class: "form-label", "Agent Model Override (agent.model):" }
                        input {
                            class: "form-input",
                            r#type: "text",
                            placeholder: "Default model (e.g. claude-sonnet-4-5)",
                            value: "{model()}",
                            oninput: move |evt: Event<FormData>| {
                                model.set(evt.value());
                            },
                        }
                        span { class: "form-hint", "Passed as `--model` to the active agent CLI when specified." }
                    }

                    div { class: "form-row",
                        div { class: "form-group",
                            label { class: "form-label", "Timeout in Seconds (agent.timeout_secs):" }
                            input {
                                class: "form-input",
                                r#type: "number",
                                min: "10",
                                max: "3600",
                                value: "{timeout_secs()}",
                                oninput: move |evt: Event<FormData>| {
                                    timeout_secs.set(evt.value());
                                },
                            }
                            span { class: "form-hint", "Default: 300 seconds (5 minutes). Terminated if exceeded (AGENT-9)." }
                        }

                        div { class: "form-group",
                            label { class: "form-label", "Max Budget in USD (agent.max_budget_usd):" }
                            input {
                                class: "form-input",
                                r#type: "number",
                                step: "0.05",
                                min: "0.05",
                                value: "{max_budget_usd()}",
                                oninput: move |evt: Event<FormData>| {
                                    max_budget_usd.set(evt.value());
                                },
                            }
                            span { class: "form-hint", "Passed as `--max-budget-usd` (default: 1.00 USD)." }
                        }
                    }

                    div { class: "form-group checkbox-group",
                        label { class: "checkbox-label",
                            input {
                                r#type: "checkbox",
                                checked: use_bare(),
                                onchange: move |evt: Event<FormData>| {
                                    use_bare.set(evt.value() == "true");
                                },
                            }
                            span { "Run Claude in Bare Mode (agent.use_bare)" }
                        }
                        span { class: "form-hint", "Passes `--bare` to prevent loading user configuration files." }
                    }
                }

                div { class: "settings-section",
                    h4 { class: "subsection-title", "Intake Settings (SPEC 13, 14, INTAKE-4)" }

                    div { class: "form-group checkbox-group",
                        label { class: "checkbox-label",
                            input {
                                r#type: "checkbox",
                                checked: use_jina(),
                                onchange: move |evt: Event<FormData>| {
                                    use_jina.set(evt.value() == "true");
                                },
                            }
                            span { "Enable Jina Reader for URL Extraction (intake.use_jina)" }
                        }
                    }

                    // INTAKE-4: Prominent privacy notice when Jina is enabled
                    if use_jina() {
                        div { class: "alert-banner alert-warning privacy-notice",
                            strong { "Privacy Notice (INTAKE-4): " }
                            span {
                                "When Jina Reader is enabled, job posting URLs are transmitted to the third-party Jina service (r.jina.ai) to extract readable text. Do not enable this if you are applying through private links, internal portals, or confidential URLs."
                            }
                        }
                    }
                }

                div { class: "settings-section",
                    h4 { class: "subsection-title", "Export Settings (SPEC 14, SET-1, SET-2)" }

                    div { class: "form-group",
                        label { class: "form-label", "Export Directory (export.dir):" }
                        input {
                            class: "form-input",
                            r#type: "text",
                            placeholder: "{paths.data_dir.join(\"exports\").display()}",
                            value: "{export_dir()}",
                            oninput: move |evt: Event<FormData>| {
                                export_dir.set(evt.value());
                            },
                        }
                        span { class: "form-hint", "Directory where finalised PDF artifacts are copied. Defaults to `<data_dir>/exports`." }
                    }

                    div { class: "form-group",
                        label { class: "form-label", "Export Filename Pattern (export.filename):" }
                        input {
                            class: "form-input",
                            r#type: "text",
                            value: "{export_filename()}",
                            oninput: move |evt: Event<FormData>| {
                                export_filename.set(evt.value());
                            },
                        }
                        span { class: "form-hint",
                            "Supported template placeholders: "
                            code { "{{full_name}}" }
                            ", "
                            code { "{{company}}" }
                            ", and "
                            code { "{{role}}" }
                            ". Illegal filesystem characters will be sanitised to `-`."
                        }
                    }
                }

                // Action buttons
                div { class: "settings-actions",
                    button {
                        class: "btn btn-primary",
                        onclick: {
                            let paths = paths.clone();
                            move |_| {
                                let paths = paths.clone();
                                let t_str = timeout_secs();
                                let b_str = max_budget_usd();
                                let fn_pattern = export_filename();

                                match validate_settings_form(&t_str, &b_str, &fn_pattern) {
                                    Ok((timeout, budget)) => {
                                        let mut current = raw_settings();
                                        current.agent = AgentSettings {
                                            runner: normalize_runner(&runner_choice()).to_string(),
                                            claude_path: if claude_path().trim().is_empty() {
                                                None
                                            } else {
                                                Some(claude_path().trim().to_string())
                                            },
                                            agy_path: if agy_path().trim().is_empty() {
                                                None
                                            } else {
                                                Some(agy_path().trim().to_string())
                                            },
                                            model: if model().trim().is_empty() {
                                                None
                                            } else {
                                                Some(model().trim().to_string())
                                            },
                                            timeout_secs: timeout,
                                            max_budget_usd: budget,
                                            use_bare: use_bare(),
                                        };
                                        current.intake = IntakeSettings {
                                            use_jina: use_jina(),
                                        };
                                        current.export = ExportSettings {
                                            dir: if export_dir().trim().is_empty() {
                                                None
                                            } else {
                                                Some(export_dir().trim().to_string())
                                            },
                                            filename: fn_pattern.trim().to_string(),
                                        };

                                        match current.save(&paths) {
                                            Ok(()) => {
                                                let saved_runner = current.agent.runner.clone();
                                                raw_settings.set(current);
                                                if *ctx.active_runner.peek() != saved_runner {
                                                    ctx.active_runner.set(saved_runner);
                                                }
                                                feedback.set(Some((
                                                    true,
                                                    format!("Settings saved successfully to {}!", paths.settings_path.display()),
                                                )));
                                            }
                                            Err(err) => {
                                                feedback.set(Some((
                                                    false,
                                                    format!("Failed to save settings: {err}"),
                                                )));
                                            }
                                        }
                                    }
                                    Err(err_msg) => {
                                        feedback.set(Some((false, err_msg)));
                                    }
                                }
                            }
                        },
                        "Save Settings"
                    }

                    button {
                        class: "btn btn-secondary",
                        onclick: {
                            let paths = paths.clone();
                            move |_| {
                                let loaded = Settings::load(&paths).unwrap_or_default();
                                let reloaded_runner =
                                    normalize_runner(&loaded.agent.runner).to_string();
                                runner_choice.set(reloaded_runner.clone());
                                if *ctx.active_runner.peek() != reloaded_runner {
                                    ctx.active_runner.set(reloaded_runner);
                                }
                                claude_path.set(loaded.agent.claude_path.clone().unwrap_or_default());
                                agy_path.set(loaded.agent.agy_path.clone().unwrap_or_default());
                                model.set(loaded.agent.model.clone().unwrap_or_default());
                                timeout_secs.set(loaded.agent.timeout_secs.to_string());
                                max_budget_usd.set(format!("{:.2}", loaded.agent.max_budget_usd));
                                use_bare.set(loaded.agent.use_bare);
                                use_jina.set(loaded.intake.use_jina);
                                export_dir.set(loaded.export.dir.clone().unwrap_or_default());
                                export_filename.set(loaded.export.filename.clone());
                                raw_settings.set(loaded);
                                feedback.set(Some((true, "Settings reloaded from disk.".to_string())));
                            }
                        },
                        "Reload"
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
    fn test_validate_settings_form_valid() {
        let result = validate_settings_form("300", "1.50", "{company}.pdf");
        assert!(result.is_ok());
        let (timeout, budget) = result.unwrap();
        assert_eq!(timeout, 300);
        assert!((budget - 1.50).abs() < f64::EPSILON);
    }

    #[test]
    fn test_validate_settings_form_invalid_timeout() {
        assert!(validate_settings_form("abc", "1.00", "file.pdf").is_err());
        assert!(validate_settings_form("0", "1.00", "file.pdf").is_err());
        assert!(validate_settings_form("-5", "1.00", "file.pdf").is_err());
    }

    #[test]
    fn test_validate_settings_form_invalid_budget() {
        assert!(validate_settings_form("300", "not-a-number", "file.pdf").is_err());
        assert!(validate_settings_form("300", "-0.50", "file.pdf").is_err());
    }

    #[test]
    fn test_validate_settings_form_empty_filename() {
        assert!(validate_settings_form("300", "1.00", "   ").is_err());
    }

    #[test]
    fn test_settings_preserves_unknown_keys_on_save() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let paths = QuirePaths::from_base_dir(temp_dir.path());

        let original_toml = r#"
# Custom comment
[agent]
timeout_secs = 240
unknown_agent_key = "custom_value"

[custom_section]
custom_flag = true
"#;
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(&paths.settings_path, original_toml).unwrap();

        // Load settings
        let mut settings = Settings::load(&paths).expect("load settings");
        assert_eq!(settings.agent.timeout_secs, 240);

        // Modify a known key
        settings.agent.timeout_secs = 450;
        settings.save(&paths).expect("save settings");

        // Verify round-trip preserves custom keys and sections
        let reloaded_content = std::fs::read_to_string(&paths.settings_path).unwrap();
        assert!(reloaded_content.contains("timeout_secs = 450"));
        assert!(reloaded_content.contains("unknown_agent_key = \"custom_value\""));
        assert!(reloaded_content.contains("[custom_section]"));
        assert!(reloaded_content.contains("custom_flag = true"));
    }
}
