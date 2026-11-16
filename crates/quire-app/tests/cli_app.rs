//! CLI integration tests for `quire app add` and `quire app list` (INTAKE-1, INTAKE-5, INTAKE-6, CLI-1, CLI-2).

use std::process::Command;
use tempfile::TempDir;

#[test]
fn test_cli_app_add_and_list_human_and_json() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let jd_dir = TempDir::new().expect("jd dir must be created");
    let jd_file = jd_dir.path().join("jd.txt");
    std::fs::write(
        &jd_file,
        "Rust Systems Engineer wanted to build local apps.",
    )
    .expect("write jd");

    // 1. Initial list should be empty
    let list_empty_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list"])
        .output()
        .expect("app list must succeed");
    assert_eq!(list_empty_output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&list_empty_output.stdout).contains("No applications found."));

    let list_empty_json = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list", "--json"])
        .output()
        .expect("app list --json must succeed");
    assert_eq!(list_empty_json.status.code(), Some(0));
    let json_val: serde_json::Value =
        serde_json::from_slice(&list_empty_json.stdout).expect("must parse json");
    assert_eq!(json_val, serde_json::json!([]));

    // 2. Add an application
    let add_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Acme Corp",
            "--role",
            "Senior Engineer",
            "--jd-file",
            jd_file.to_str().unwrap(),
            "--url",
            "https://example.com/jobs/1",
        ])
        .output()
        .expect("app add must succeed");

    assert_eq!(
        add_output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&add_output.stderr)
    );
    let app_id = String::from_utf8_lossy(&add_output.stdout)
        .trim()
        .to_string();
    assert!(!app_id.is_empty(), "app id must not be empty");

    // 3. List applications human format
    let list_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list"])
        .output()
        .expect("app list must succeed");
    assert_eq!(list_output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&list_output.stdout);
    assert!(stdout.contains(&app_id));
    assert!(stdout.contains("Acme Corp"));
    assert!(stdout.contains("Senior Engineer"));
    assert!(stdout.contains("new"));
    assert!(stdout.contains("none"));

    // 4. List applications JSON format
    let list_json_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "list", "--json"])
        .output()
        .expect("app list --json must succeed");
    assert_eq!(list_json_output.status.code(), Some(0));
    let apps_json: serde_json::Value =
        serde_json::from_slice(&list_json_output.stdout).expect("must parse json");
    let apps_arr = apps_json.as_array().expect("must be array");
    assert_eq!(apps_arr.len(), 1);
    assert_eq!(apps_arr[0]["id"], app_id);
    assert_eq!(apps_arr[0]["company"], "Acme Corp");
    assert_eq!(apps_arr[0]["role"], "Senior Engineer");
    assert_eq!(apps_arr[0]["status"], "new");
    assert_eq!(apps_arr[0]["latest_artifact_state"], "none");
    assert_eq!(apps_arr[0]["artifact_state"], "none");
    assert_eq!(apps_arr[0]["source_url"], "https://example.com/jobs/1");
}

#[test]
fn test_cli_app_add_intake_5_truncation_warning() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let jd_dir = TempDir::new().expect("jd dir must be created");
    let jd_file = jd_dir.path().join("long_jd.txt");
    let long_text = "X".repeat(50_050);
    std::fs::write(&jd_file, long_text).expect("write long jd");

    let add_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Big Tech",
            "--role",
            "Staff Engineer",
            "--jd-file",
            jd_file.to_str().unwrap(),
        ])
        .output()
        .expect("app add must succeed");

    assert_eq!(add_output.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&add_output.stderr);
    assert!(
        stderr.contains("exceeds 50000 characters and was truncated"),
        "stderr was: {}",
        stderr
    );
    let app_id = String::from_utf8_lossy(&add_output.stdout)
        .trim()
        .to_string();
    assert!(!app_id.is_empty());
}

#[test]
fn test_cli_app_add_intake_6_duplicate_source_url_warning() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let jd_dir = TempDir::new().expect("jd dir must be created");
    let jd_file = jd_dir.path().join("jd.txt");
    std::fs::write(&jd_file, "Short JD").expect("write jd");

    let url = "https://example.com/job/42";

    // First add
    let add1 = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Company A",
            "--role",
            "Role A",
            "--jd-file",
            jd_file.to_str().unwrap(),
            "--url",
            url,
        ])
        .output()
        .expect("app add must succeed");
    assert_eq!(add1.status.code(), Some(0));
    let id1 = String::from_utf8_lossy(&add1.stdout).trim().to_string();
    let stderr1 = String::from_utf8_lossy(&add1.stderr);
    assert!(!stderr1.contains("already exists"));

    // Second add with duplicate url
    let add2 = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Company B",
            "--role",
            "Role B",
            "--jd-file",
            jd_file.to_str().unwrap(),
            "--url",
            url,
        ])
        .output()
        .expect("second app add must succeed");
    assert_eq!(add2.status.code(), Some(0));
    let id2 = String::from_utf8_lossy(&add2.stdout).trim().to_string();
    assert_ne!(id1, id2);

    let stderr2 = String::from_utf8_lossy(&add2.stderr);
    assert!(
        stderr2.contains("already exists"),
        "stderr was: {}",
        stderr2
    );
    assert!(stderr2.contains(&id1));
}

#[test]
fn test_cli_app_add_missing_jd_file_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args([
            "app",
            "add",
            "--company",
            "Company",
            "--role",
            "Role",
            "--jd-file",
            "nonexistent_file_path.txt",
        ])
        .output()
        .expect("must run");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Error reading jd file"));
}

#[test]
fn test_cli_app_add_neither_jd_file_nor_url_fails_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["app", "add", "--company", "Company", "--role", "Role"])
        .output()
        .expect("must run");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("either --jd-file <path> or --url <url> must be provided"));
}
