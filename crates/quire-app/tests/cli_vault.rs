//! CLI integration tests for `quire import` and `quire export` (SPEC 6, SPEC 11, CLI-1).

use std::process::Command;
use tempfile::TempDir;

#[test]
fn test_cli_import_and_export_round_trip() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let export_dir = TempDir::new().expect("export dir must be created");
    let export_file = export_dir.path().join("exported.toml");

    let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/fixtures/vault/full.toml");
    let full_toml = std::fs::read_to_string(&fixture_path).expect("fixture must exist");

    // 1. quire import full.toml -> exit 0, stdout human output
    let import_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg(&fixture_path)
        .output()
        .expect("must execute quire import");

    assert_eq!(
        import_output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&import_output.stderr)
    );
    let stdout = String::from_utf8_lossy(&import_output.stdout);
    assert!(stdout.contains("Imported vault from"));
    assert!(stdout.contains("profile"));

    // 2. quire export -> exit 0, stdout human output
    let export_output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("export")
        .arg(&export_file)
        .output()
        .expect("must execute quire export");

    assert_eq!(
        export_output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&export_output.stderr)
    );
    let export_stdout = String::from_utf8_lossy(&export_output.stdout);
    assert!(export_stdout.contains("Exported vault to"));

    // 3. Compare exported file with fixture
    let exported_content = std::fs::read_to_string(&export_file).expect("exported file must exist");
    assert_eq!(exported_content, full_toml);
}

#[test]
fn test_cli_import_nonexistent_file_exits_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");

    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg("nonexistent_path_to_file.toml")
        .output()
        .expect("must execute quire import");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Error reading file"));
}

#[test]
fn test_cli_import_invalid_file_reports_location_and_exits_code_1() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let test_dir = TempDir::new().expect("test dir must be created");
    let invalid_file = test_dir.path().join("invalid.toml");

    let invalid_content = r#"[profile]
full_name = "Jane Doe"
email = "jane@example.com"

[[entries]]
kind = "experience"
title = "Senior Engineer"
start = "2025-13"
"#;
    std::fs::write(&invalid_file, invalid_content).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg(&invalid_file)
        .output()
        .expect("must execute quire import");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Validation error:"));
    assert!(stderr.contains("line ") && stderr.contains("col "));
    assert!(stderr.contains("month component in '2025-13' must be between 01 and 12"));
}
