//! Tests verifying the fake claude runner binary modes (SPEC 10.1, PLAN T5.3).

use std::process::Command;

#[test]
fn test_fake_claude_version_flag() {
    let output = Command::new(env!("CARGO_BIN_EXE_fake_claude"))
        .arg("--version")
        .output()
        .expect("must run fake_claude");

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("2.1.325 (Claude Code)"));
}

#[test]
fn test_fake_claude_success_mode() {
    let output = Command::new(env!("CARGO_BIN_EXE_fake_claude"))
        .env("FAKE_CLAUDE_MODE", "success")
        .args(["-p", "test prompt", "--output-format", "json"])
        .output()
        .expect("must run fake_claude");

    assert_eq!(output.status.code(), Some(0));
    let val: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("must parse output as JSON");
    assert_eq!(val["is_error"], false);
    assert_eq!(val["model"], "claude-sonnet-4-5");
    assert_eq!(val["total_cost_usd"], 0.042);
    assert!(val.get("structured_output").is_some());
    assert!(val["structured_output"].get("summary").is_some());
    assert!(val["structured_output"].get("entries").is_some());
}

#[test]
fn test_fake_claude_crash_mode() {
    let output = Command::new(env!("CARGO_BIN_EXE_fake_claude"))
        .env("FAKE_CLAUDE_MODE", "crash")
        .output()
        .expect("must run fake_claude");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("simulated fake claude crash"));
}

#[test]
fn test_fake_claude_malformed_json_mode() {
    let output = Command::new(env!("CARGO_BIN_EXE_fake_claude"))
        .env("FAKE_CLAUDE_MODE", "malformed_json")
        .output()
        .expect("must run fake_claude");

    assert_eq!(output.status.code(), Some(0));
    let res: Result<serde_json::Value, _> = serde_json::from_slice(&output.stdout);
    assert!(res.is_err(), "must fail to parse malformed JSON");
}

#[test]
fn test_fake_claude_no_structured_output_mode() {
    let output = Command::new(env!("CARGO_BIN_EXE_fake_claude"))
        .env("FAKE_CLAUDE_MODE", "no_structured_output")
        .output()
        .expect("must run fake_claude");

    assert_eq!(output.status.code(), Some(0));
    let val: serde_json::Value = serde_json::from_slice(&output.stdout).expect("must parse JSON");
    assert_eq!(val["is_error"], false);
    assert!(val.get("structured_output").is_none());
}

#[test]
fn test_fake_claude_is_error_mode() {
    let output = Command::new(env!("CARGO_BIN_EXE_fake_claude"))
        .env("FAKE_CLAUDE_MODE", "is_error")
        .output()
        .expect("must run fake_claude");

    assert_eq!(output.status.code(), Some(0));
    let val: serde_json::Value = serde_json::from_slice(&output.stdout).expect("must parse JSON");
    assert_eq!(val["is_error"], true);
}
