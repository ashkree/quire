//! CLI integration tests for `quire finalise` and `quire artifact export` (SPEC 11).

use std::process::Command;
use tempfile::TempDir;

#[tokio::test]
async fn test_cli_finalise_and_export() {
    let data_dir = TempDir::new().expect("data dir");
    let out_dir = TempDir::new().expect("out dir");

    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let vault_fixture = repo_root.join("tests/fixtures/vault/full.toml");
    let selection_fixture = repo_root.join("tests/fixtures/selection/full.json");

    // 1. Import vault
    let import_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg(&vault_fixture)
        .output()
        .expect("import");
    assert_eq!(import_out.status.code(), Some(0));

    // 2. Set up DB pool, application and skills
    let paths = quire_core::QuirePaths::from_base_dir(data_dir.path());
    let pool = quire_core::init_pool(&paths).await.expect("init pool");

    let app = quire_core::create_application(
        &pool,
        "Acme Systems",
        "Systems Engineer",
        "Role description",
        None,
    )
    .await
    .expect("create app");

    sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000001' WHERE name = 'Rust'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000002' WHERE name = 'SQLite'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let sel_str = std::fs::read_to_string(&selection_fixture).unwrap();
    let selection = quire_core::parse_selection_from_str(&sel_str).unwrap();

    let draft_res = quire_core::submit_draft(
        &pool,
        quire_core::SubmitDraftInput {
            application_id: app.id.clone(),
            selection,
            template_id: None,
            created_by: "test".to_string(),
            run_id: None,
        },
    )
    .await
    .expect("submit draft");

    let artifact_id = draft_res.artifact.id;

    // 3. Test `quire finalise <artifact-id>`
    let finalise_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("finalise")
        .arg(&artifact_id)
        .output()
        .expect("quire finalise");

    assert_eq!(
        finalise_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&finalise_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&finalise_out.stdout);
    assert!(stdout.contains("Finalised artifact"));

    // 4. Test finalising twice fails with exit code 1 (INV-5)
    let finalise_again = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("finalise")
        .arg(&artifact_id)
        .output()
        .expect("quire finalise second time");

    assert_eq!(
        finalise_again.status.code(),
        Some(1),
        "Finalising twice must fail with exit code 1"
    );

    // 5. Test `quire artifact export <artifact-id> --out <file.pdf>`
    let custom_pdf = out_dir.path().join("exported_cli.pdf");
    let export_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("artifact")
        .arg("export")
        .arg(&artifact_id)
        .arg("--out")
        .arg(&custom_pdf)
        .output()
        .expect("quire artifact export");

    assert_eq!(
        export_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&export_out.stderr)
    );
    assert!(custom_pdf.exists());
    let pdf_bytes = std::fs::read(&custom_pdf).unwrap();
    assert_eq!(pdf_bytes, draft_res.artifact.pdf_bytes);
}
