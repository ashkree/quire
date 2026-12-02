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

#[tokio::test]
async fn test_cli_autofill_and_generate_with_agy_runner() {
    let data_dir = TempDir::new().expect("data dir");
    let resume_dir = TempDir::new().expect("resume dir");
    let resume_path = resume_dir.path().join("resume.txt");
    std::fs::write(
        &resume_path,
        "Jordan Rivera - Principal Distributed Systems Engineer at Nimbus Cloud",
    )
    .unwrap();

    // 1. Run `quire autofill <file> --runner agy`
    let autofill_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_AGY_PATH", fake_claude_exe())
        .env("FAKE_CLAUDE_MODE", "autofill")
        .args(["autofill", resume_path.to_str().unwrap(), "--runner", "agy"])
        .output()
        .expect("quire autofill");

    assert_eq!(
        autofill_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&autofill_out.stderr)
    );
    let autofill_stdout = String::from_utf8_lossy(&autofill_out.stdout);
    assert!(autofill_stdout.contains("Auto-filled profile from"));

    // 2. Verify doctor checks agy_cli when QUIRE_AGY_PATH is set
    let doctor_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", fake_claude_exe())
        .env("QUIRE_AGY_PATH", fake_claude_exe())
        .args(["doctor", "--json"])
        .output()
        .expect("quire doctor --json");

    assert_eq!(doctor_out.status.code(), Some(0));
    let report: serde_json::Value =
        serde_json::from_slice(&doctor_out.stdout).expect("parse doctor json");
    assert_eq!(report["all_passed"], true);
    let checks = report["checks"].as_array().expect("checks array");
    assert!(checks
        .iter()
        .any(|c| c["name"] == "agy_cli" && c["passed"] == true));
}

// AGENT-10: Ctrl-C during `quire generate` cancels the run, records it as cancelled and
// exits 1 (CLI-1), instead of leaving the row `running`.
#[cfg(unix)]
#[tokio::test]
async fn test_cli_generate_ctrl_c_cancels_run_and_records_it() {
    let data_dir = TempDir::new().expect("data dir");
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let import_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg(repo_root.join("tests/fixtures/vault/full.toml"))
        .output()
        .expect("import");
    assert_eq!(import_out.status.code(), Some(0));

    let jd_dir = TempDir::new().expect("jd dir");
    let jd_path = jd_dir.path().join("jd.txt");
    std::fs::write(&jd_path, "Build reliable distributed systems.").unwrap();
    let add_out = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "add", "--company", "Acme", "--role", "Engineer"])
        .arg("--jd-file")
        .arg(&jd_path)
        .output()
        .expect("app add");
    assert_eq!(add_out.status.code(), Some(0));
    let app_id = String::from_utf8_lossy(&add_out.stdout).trim().to_string();

    let child = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .env("QUIRE_CLAUDE_PATH", fake_claude_exe())
        .env("QUIRE_BINARY_PATH", env!("CARGO_BIN_EXE_quire"))
        .env("FAKE_CLAUDE_MODE", "hang")
        .args(["generate", &app_id])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn generate");

    // Wait until the run row exists, so the agent process has been started.
    let paths = quire_core::QuirePaths::from_base_dir(data_dir.path());
    let pool = quire_core::init_pool(&paths).await.expect("init pool");
    let mut started = false;
    for _ in 0..100 {
        let n: i64 = quire_core::sqlx::query_scalar(
            "SELECT COUNT(*) FROM agent_runs WHERE state = 'running'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if n == 1 {
            started = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(started, "agent run never started");
    // Give the runner a moment to spawn the child after inserting the row.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;

    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("send SIGINT");
    assert!(status.success());

    let output = child.wait_with_output().expect("generate must exit");
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let state: String = quire_core::sqlx::query_scalar("SELECT state FROM agent_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(state, "cancelled");
}
