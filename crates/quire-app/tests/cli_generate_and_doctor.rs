//! CLI integration tests for `quire generate` and `quire doctor` (SPEC 11, CLI-1, CLI-2).

use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;

fn fake_claude_exe() -> PathBuf {
    let quire_exe = PathBuf::from(env!("CARGO_BIN_EXE_quire"));
    let dir = quire_exe.parent().expect("quire parent dir");
    let candidate = dir.join(format!("fake_claude{}", std::env::consts::EXE_SUFFIX));
    if candidate.exists() {
        return candidate;
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(cargo)
        .args(["build", "-p", "quire-agent", "--bin", "fake_claude"])
        .status()
        .expect("cargo build fake_claude");
    assert!(status.success(), "failed to build fake_claude");
    assert!(
        candidate.exists(),
        "fake_claude binary still does not exist"
    );
    candidate
}

#[test]
fn test_cli_doctor_missing_claude_reports_failure_and_exits_code_1() {
    let data_dir = TempDir::new().expect("data dir");

    // Point QUIRE_CLAUDE_PATH to non-existent binary
    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", "/nonexistent/path/to/claude")
        .arg("doctor")
        .output()
        .expect("quire doctor");

    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("[FAIL] claude_cli:"));
    assert!(stdout.contains("[PASS] data_directory:"));
    assert!(stdout.contains("[PASS] database:"));
    assert!(stdout.contains("[PASS] embedded_fonts:"));
    assert!(stdout.contains("[PASS] default_template:"));

    // Also test with --json flag
    let json_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", "/nonexistent/path/to/claude")
        .args(["doctor", "--json"])
        .output()
        .expect("quire doctor --json");

    assert_eq!(json_output.status.code(), Some(1));
    let report: serde_json::Value =
        serde_json::from_slice(&json_output.stdout).expect("parse doctor json");
    assert_eq!(report["all_passed"], false);
    let checks = report["checks"].as_array().expect("checks array");
    let claude_check = checks
        .iter()
        .find(|c| c["name"] == "claude_cli")
        .expect("claude_cli check exists");
    assert_eq!(claude_check["passed"], false);
}

#[test]
fn test_cli_doctor_all_passed_when_claude_available() {
    let data_dir = TempDir::new().expect("data dir");

    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", fake_claude_exe())
        .arg("doctor")
        .output()
        .expect("quire doctor");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("[PASS] data_directory:"));
    assert!(stdout.contains("[PASS] database:"));
    assert!(stdout.contains("[PASS] embedded_fonts:"));
    assert!(stdout.contains("[PASS] default_template:"));
    assert!(stdout.contains("[PASS] claude_cli:"));

    // Test with --json
    let json_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", fake_claude_exe())
        .args(["doctor", "--json"])
        .output()
        .expect("quire doctor --json");

    assert_eq!(json_output.status.code(), Some(0));
    let report: serde_json::Value =
        serde_json::from_slice(&json_output.stdout).expect("parse doctor json");
    assert_eq!(report["all_passed"], true);
}

#[tokio::test]
async fn test_cli_generate_creates_draft_artifact_human_and_json() {
    let data_dir = TempDir::new().expect("data dir");

    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let vault_fixture = repo_root.join("tests/fixtures/vault/full.toml");

    // 1. Import vault
    let import_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg(&vault_fixture)
        .output()
        .expect("import");
    assert_eq!(import_out.status.code(), Some(0));

    // 2. Update skill IDs to match fixture
    let paths = quire_core::QuirePaths::from_base_dir(data_dir.path());
    let pool = quire_core::init_pool(&paths).await.expect("init pool");
    quire_core::sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000001' WHERE name = 'Rust'",
    )
    .execute(&pool)
    .await
    .unwrap();
    quire_core::sqlx::query(
        "UPDATE skills SET id = '019335a0-3000-7000-8000-000000000002' WHERE name = 'SQLite'",
    )
    .execute(&pool)
    .await
    .unwrap();

    // 3. Create application via CLI
    let jd_dir = TempDir::new().expect("jd dir");
    let jd_path = jd_dir.path().join("jd.txt");
    std::fs::write(&jd_path, "Build reliable distributed systems.").unwrap();

    let add_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Acme Corp",
            "--role",
            "Staff Engineer",
            "--jd-file",
            jd_path.to_str().unwrap(),
        ])
        .output()
        .expect("app add");
    assert_eq!(add_out.status.code(), Some(0));
    let app_id = String::from_utf8_lossy(&add_out.stdout).trim().to_string();

    // 4. Test `quire generate <app-id>`
    let gen_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", fake_claude_exe())
        .env("QUIRE_BINARY_PATH", env!("CARGO_BIN_EXE_quire"))
        .env("FAKE_CLAUDE_MODE", "success")
        .args(["generate", &app_id])
        .output()
        .expect("quire generate");

    assert_eq!(
        gen_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&gen_out.stderr)
    );
    let stderr = String::from_utf8_lossy(&gen_out.stderr);
    assert!(stderr.contains("Progress: Agent run started"));
    assert!(stderr.contains("Progress: Agent run finished"));

    let artifact_id = String::from_utf8_lossy(&gen_out.stdout)
        .lines()
        .next()
        .unwrap()
        .trim()
        .to_string();
    assert!(!artifact_id.is_empty());

    // Verify artifact in DB
    let artifact = quire_core::get_artifact(&pool, &artifact_id)
        .await
        .unwrap()
        .expect("artifact must exist in DB");
    assert_eq!(artifact.application_id, app_id);
    assert_eq!(artifact.version, 1);
    assert_eq!(artifact.created_by, "claude");

    // 5. Test `quire generate <app-id> --json`
    let gen_json_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", fake_claude_exe())
        .env("QUIRE_BINARY_PATH", env!("CARGO_BIN_EXE_quire"))
        .env("FAKE_CLAUDE_MODE", "success")
        .args(["generate", &app_id, "--json"])
        .output()
        .expect("quire generate --json");

    assert_eq!(gen_json_out.status.code(), Some(0));
    let json_val: serde_json::Value =
        serde_json::from_slice(&gen_json_out.stdout).expect("parse json");
    assert!(json_val.get("artifact_id").is_some());
    assert!(json_val.get("run_id").is_some());
    assert_eq!(json_val["version"], 1); // identical resubmission MCP-10
}

#[test]
fn test_cli_generate_nonexistent_app_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir");
    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["generate", "019335a0-0000-7000-8000-000000000000"])
        .output()
        .expect("quire generate");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not found"));
}
