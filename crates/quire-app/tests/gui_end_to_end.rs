//! End-to-end GUI backend integration test (T6.7, SPEC 12).
//!
//! Exercises the full application lifecycle through GUI backend methods:
//! Vault editing -> Application creation -> Draft creation -> Review ->
//! Finalisation -> History listing -> Templates editing -> Settings management.

use std::fs;
use tempfile::tempdir;

use quire_core::init_pool;
use quire_core::intake::{intake_application, list_applications};
use quire_core::models::{
    ApplicationStatus, ArtifactState, EntryKind, NewEntry, NewHighlight, NewProfileLink,
    ProfileInput,
};
use quire_core::paths::QuirePaths;
use quire_core::pipeline::{finalise_artifact_with_export, submit_draft, SubmitDraftInput};
use quire_core::render::validate_template;
use quire_core::repo::{
    add_highlight_tag, add_profile_link, add_skill, create_entry, create_highlight, create_tag,
    get_application, get_default_template, list_artifacts_for_application,
    list_highlights_for_entry, list_templates, update_profile, update_template,
};
use quire_core::selection::Selection;
use quire_core::settings::Settings;

#[tokio::test]
async fn test_full_gui_backend_lifecycle_end_to_end() {
    let dir = tempdir().expect("tempdir");
    let paths = QuirePaths::from_base_dir(dir.path());
    let pool = init_pool(&paths).await.expect("init pool");

    // =========================================================================
    // 1. Vault Editor (GUI-1, DB-6, DB-7, DB-8, DB-9)
    // =========================================================================
    // 1.1 Update profile
    let profile = update_profile(
        &pool,
        &ProfileInput {
            full_name: "Morgan Vance".to_string(),
            email: "morgan@example.com".to_string(),
            phone: Some("+1 555 0199".to_string()),
            location: Some("San Francisco, CA".to_string()),
            headline: Some("Lead Systems Architect".to_string()),
        },
    )
    .await
    .expect("update profile");
    assert_eq!(profile.full_name, "Morgan Vance");

    // 1.2 Add link
    let link = add_profile_link(
        &pool,
        &NewProfileLink {
            id: None,
            label: "GitHub".to_string(),
            url: "https://github.com/morganvance".to_string(),
            sort_order: Some(0),
        },
    )
    .await
    .expect("add link");
    assert_eq!(link.label, "GitHub");

    // 1.3 Create tags with slug normalization (DB-9)
    let tag_sys = create_tag(&pool, "systems-eng", "Systems Engineering")
        .await
        .expect("create tag systems");
    let tag_rust = create_tag(&pool, "rust-lang", "Rust")
        .await
        .expect("create tag rust");

    // 1.4 Create experience entry (DB-7, DB-8)
    let entry = create_entry(
        &pool,
        &NewEntry {
            id: None,
            kind: EntryKind::Experience,
            title: "Staff Distributed Systems Engineer".to_string(),
            organisation: Some("CloudCore Inc".to_string()),
            location: Some("San Francisco, CA".to_string()),
            url: Some("https://cloudcore.example.com".to_string()),
            start_month: Some("2021-03".to_string()),
            end_month: None,
            description: Some("Led consensus engine core team".to_string()),
            sort_order: Some(0),
            archived_at: None,
        },
    )
    .await
    .expect("create entry");

    // 1.5 Create highlights and associate tags
    let hl1 = create_highlight(
        &pool,
        &NewHighlight {
            id: None,
            entry_id: entry.id.clone(),
            body: "Architected multi-region consensus reducing failover from 30s to 450ms."
                .to_string(),
            sort_order: Some(0),
            archived_at: None,
        },
    )
    .await
    .expect("create highlight 1");

    let hl2 = create_highlight(
        &pool,
        &NewHighlight {
            id: None,
            entry_id: entry.id.clone(),
            body: "Implemented zero-copy network serialization in Rust serving 1.2M req/sec."
                .to_string(),
            sort_order: Some(1),
            archived_at: None,
        },
    )
    .await
    .expect("create highlight 2");

    add_highlight_tag(&pool, &hl1.id, &tag_sys.id, 9)
        .await
        .expect("add tag 1");
    add_highlight_tag(&pool, &hl2.id, &tag_rust.id, 10)
        .await
        .expect("add tag 2");

    // 1.6 Add skills
    let skill1 = add_skill(&pool, "Rust", Some("Languages"), 0)
        .await
        .expect("add skill 1");
    let skill2 = add_skill(&pool, "Raft", Some("Distributed Systems"), 1)
        .await
        .expect("add skill 2");

    let highlights = list_highlights_for_entry(&pool, &entry.id, false)
        .await
        .expect("list highlights");
    assert_eq!(highlights.len(), 2);

    // =========================================================================
    // 2. Applications Screen (GUI-2, INTAKE-1, INTAKE-3, INTAKE-5, INTAKE-6)
    // =========================================================================
    let jd_text =
        "Looking for a Principal Systems Engineer with Raft consensus and Rust expertise.";
    let intake_res = intake_application(
        &pool,
        "Distributed Labs",
        "Principal Systems Engineer",
        jd_text,
        Some("https://distributedlabs.example.com/jobs/principal"),
    )
    .await
    .expect("intake application");

    assert_eq!(intake_res.application.status, ApplicationStatus::New);
    assert!(intake_res.warnings.is_empty());
    let app_id = intake_res.application.id;

    let apps = list_applications(&pool).await.expect("list apps");
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].company, "Distributed Labs");

    // =========================================================================
    // 3. Agent Selection & Draft Generation (GUI-3, MCP-10)
    // =========================================================================
    let selection_json = serde_json::json!({
        "summary": "Distributed systems engineer specializing in Rust consensus engines.",
        "entries": [
            {
                "entry_id": entry.id,
                "highlight_ids": [hl1.id, hl2.id]
            }
        ],
        "skill_ids": [skill1.id, skill2.id],
        "email": {
            "subject": "Application for Principal Systems Engineer - Morgan Vance",
            "body": "Dear Hiring Team,\n\nI am thrilled to apply for the Principal Systems Engineer position. With extensive experience in Rust and consensus systems, I look forward to discussing how my background aligns with your team.\n\nBest regards,\nMorgan Vance"
        }
    });

    let selection: Selection =
        serde_json::from_value(selection_json).expect("deserialize selection");
    let draft_res = submit_draft(
        &pool,
        SubmitDraftInput {
            application_id: app_id.clone(),
            selection,
            template_id: None,
            created_by: "claude".to_string(),
            run_id: None,
        },
    )
    .await
    .expect("submit draft");

    assert_eq!(draft_res.artifact.version, 1);
    let artifact_id = draft_res.artifact.id;

    // =========================================================================
    // 4. Draft Review & Mailto / Warnings (GUI-4, D-007)
    // =========================================================================
    let loaded_art = quire_core::repo::get_artifact(&pool, &artifact_id)
        .await
        .expect("get artifact")
        .expect("artifact exists");
    assert_eq!(loaded_art.state, ArtifactState::Draft);
    assert_eq!(loaded_art.version, 1);
    assert!(loaded_art.email_subject.is_some());
    assert!(loaded_art.email_body.is_some());

    // =========================================================================
    // 5. Finalise Artifact (GUI-4, INV-1, INV-5, SET-1)
    // =========================================================================
    let export_dir = paths.data_dir.join("exports");
    fs::create_dir_all(&export_dir).expect("create export dir");

    let finalise_res = finalise_artifact_with_export(&pool, &artifact_id, Some(&export_dir), None)
        .await
        .expect("finalise artifact");

    assert_eq!(finalise_res.artifact.state, ArtifactState::Final);
    assert!(finalise_res.artifact.finalised_at.is_some());
    assert!(finalise_res.exported_path.is_some());
    let exported_file = finalise_res.exported_path.unwrap();
    assert!(
        exported_file.exists(),
        "Finalised PDF must be written to destination"
    );

    // Application status transitions to 'drafted' (CLI / Finalise rule)
    let updated_app = get_application(&pool, &app_id)
        .await
        .expect("get updated app")
        .expect("app exists");
    assert_eq!(updated_app.status, ApplicationStatus::Drafted);

    // =========================================================================
    // 6. History Screen (GUI-5)
    // =========================================================================
    let history_artifacts = list_artifacts_for_application(&pool, &app_id)
        .await
        .expect("list artifacts for app");
    assert_eq!(history_artifacts.len(), 1);
    assert_eq!(history_artifacts[0].id, artifact_id);
    assert_eq!(history_artifacts[0].state, ArtifactState::Final);
    assert_eq!(history_artifacts[0].version, 1);

    // =========================================================================
    // 7. Templates Screen (GUI-6, RENDER-3, DB-5)
    // =========================================================================
    let default_tmpl = get_default_template(&pool)
        .await
        .expect("get default template")
        .expect("default exists");
    assert_eq!(default_tmpl.name, "default");
    assert!(default_tmpl.is_default);

    // Validate default template against fixtures
    let valid_check = validate_template(&default_tmpl.typst_source);
    assert!(
        valid_check.is_ok(),
        "default template must validate cleanly"
    );

    // Edit page_target and typst_source
    let updated_tmpl = update_template(&pool, &default_tmpl.id, 2, &default_tmpl.typst_source)
        .await
        .expect("update template");
    assert_eq!(updated_tmpl.page_target, 2);

    let templates = list_templates(&pool).await.expect("list templates");
    assert!(!templates.is_empty());

    // =========================================================================
    // 8. Settings Screen (GUI-7, INTAKE-4, SPEC 14)
    // =========================================================================
    let mut settings = Settings::load(&paths).expect("load settings");
    settings.agent.timeout_secs = 450;
    settings.agent.max_budget_usd = 2.50;
    settings.agent.use_bare = true;
    settings.intake.use_jina = true; // enables privacy notice in GUI
    settings.export.filename = "{full_name} - {company}.pdf".to_string();

    settings.save(&paths).expect("save settings");

    let reloaded_settings = Settings::load(&paths).expect("reload settings");
    assert_eq!(reloaded_settings.agent.timeout_secs, 450);
    assert!((reloaded_settings.agent.max_budget_usd - 2.50).abs() < f64::EPSILON);
    assert!(reloaded_settings.agent.use_bare);
    assert!(reloaded_settings.intake.use_jina);
    assert_eq!(
        reloaded_settings.export.filename,
        "{full_name} - {company}.pdf"
    );
}
