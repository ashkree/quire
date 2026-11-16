//! CLI integration tests for `quire render` (SPEC 11, CLI-1).

use std::process::Command;
use tempfile::TempDir;

#[tokio::test]
async fn test_cli_render_success() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let out_dir = TempDir::new().expect("out dir must be created");
    let out_pdf = out_dir.path().join("cv.pdf");

    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let vault_fixture = repo_root.join("tests/fixtures/vault/full.toml");
    let selection_fixture = repo_root.join("tests/fixtures/selection/full.json");

    // 1. Import full vault
    let import_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg(&vault_fixture)
        .output()
        .expect("must execute quire import");
    assert_eq!(import_output.status.code(), Some(0));

    // 2. Insert test application into DB
    let paths = quire_core::QuirePaths::from_base_dir(data_dir.path());
    let pool = quire_core::init_pool(&paths)
        .await
        .expect("init pool must succeed");
    sqlx::query(
        "INSERT INTO applications (id, company, role, jd_text, created_at, updated_at) \
         VALUES ('app-test-01', 'Acme Systems', 'Systems Engineer', 'Distributed systems role', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')"
    )
    .execute(&pool)
    .await
    .expect("insert application must succeed");

    // Align skill IDs with selection fixture
    sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000001' WHERE name = 'Rust'",
    )
    .execute(&pool)
    .await
    .expect("update skill rust");
    sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000002' WHERE name = 'SQLite'",
    )
    .execute(&pool)
    .await
    .expect("update skill sqlite");

    // 3. Run quire render
    let render_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("render")
        .arg(&selection_fixture)
        .arg("--application")
        .arg("app-test-01")
        .arg("--out")
        .arg(&out_pdf)
        .output()
        .expect("must execute quire render");

    assert_eq!(
        render_output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&render_output.stderr)
    );

    let stdout = String::from_utf8_lossy(&render_output.stdout);
    assert!(
        stdout.contains("Rendered 1 page(s) to"),
        "stdout should state rendered page count, got: {stdout}"
    );

    // 4. Verify PDF was written and is valid
    let pdf_bytes = std::fs::read(&out_pdf).expect("rendered PDF file must exist");
    assert!(!pdf_bytes.is_empty());
    assert_eq!(&pdf_bytes[0..4], b"%PDF");

    // 5. Verify NO artifact row was inserted (SPEC 11: writes no artifact)
    let artifact_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM artifacts")
        .fetch_one(&pool)
        .await
        .expect("count artifacts query");
    assert_eq!(
        artifact_count, 0,
        "quire render must NOT insert any artifact row"
    );
}

#[tokio::test]
async fn test_cli_render_missing_application_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let out_dir = TempDir::new().expect("out dir must be created");
    let out_pdf = out_dir.path().join("cv.pdf");

    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let selection_fixture = repo_root.join("tests/fixtures/selection/full.json");

    let render_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("render")
        .arg(&selection_fixture)
        .arg("--application")
        .arg("nonexistent-app")
        .arg("--out")
        .arg(&out_pdf)
        .output()
        .expect("must execute quire render");

    assert_eq!(render_output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&render_output.stderr);
    assert!(stderr.contains("Application 'nonexistent-app' not found"));
}

#[tokio::test]
async fn test_cli_render_missing_selection_file_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let out_dir = TempDir::new().expect("out dir must be created");
    let out_pdf = out_dir.path().join("cv.pdf");

    let render_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("render")
        .arg("nonexistent-selection.json")
        .arg("--application")
        .arg("app-test")
        .arg("--out")
        .arg(&out_pdf)
        .output()
        .expect("must execute quire render");

    assert_eq!(render_output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&render_output.stderr);
    assert!(stderr.contains("Error reading selection file"));
}
