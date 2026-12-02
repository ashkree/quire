//! CLI integration tests for `quire install-mcp` (SPEC 11).

use std::process::Command;
use tempfile::TempDir;

#[test]
fn test_cli_install_mcp_creates_new_config_and_is_idempotent() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let bin_path = env!("CARGO_BIN_EXE_quire");

    // 1. First run: creates the configuration file
    let output1 = Command::new(bin_path)
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["install-mcp"])
        .output()
        .expect("install-mcp must run");

    assert_eq!(
        output1.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output1.stderr)
    );
    let stdout1 = String::from_utf8_lossy(&output1.stdout);
    assert!(
        stdout1.contains("registered Quire MCP server") || stdout1.contains("Created"),
        "stdout was: {stdout1}"
    );
    assert!(stdout1.contains("--mcp"), "stdout was: {stdout1}");

    let config_file = data_dir.path().join("claude.json");
    assert!(config_file.exists(), "claude.json must be created");

    let content1 = std::fs::read_to_string(&config_file).expect("read config");
    let json1: serde_json::Value = serde_json::from_str(&content1).expect("parse json");

    assert_eq!(
        json1["mcpServers"]["quire"]["args"],
        serde_json::json!(["--mcp"])
    );
    let registered_cmd = json1["mcpServers"]["quire"]["command"]
        .as_str()
        .expect("command must be string");
    assert!(
        registered_cmd.contains("quire"),
        "registered command should point to quire: {registered_cmd}"
    );

    // 2. Second run: strictly idempotent, reports already up to date
    let output2 = Command::new(bin_path)
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["install-mcp"])
        .output()
        .expect("second install-mcp must run");

    assert_eq!(output2.status.code(), Some(0));
    let stdout2 = String::from_utf8_lossy(&output2.stdout);
    assert!(
        stdout2.contains("already up to date"),
        "second run stdout must indicate already up to date, got: {stdout2}"
    );

    let content2 = std::fs::read_to_string(&config_file).expect("read config");
    assert_eq!(
        content1, content2,
        "second run must make no changes to the configuration file"
    );
}

#[test]
fn test_cli_install_mcp_preserves_other_settings_and_servers() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let bin_path = env!("CARGO_BIN_EXE_quire");
    let config_file = data_dir.path().join("claude.json");

    let initial_json = serde_json::json!({
        "theme": "dark",
        "mcpServers": {
            "filesystem": {
                "command": "npx",
                "args": ["-y", "@modelcontextprotocol/server-filesystem"]
            }
        }
    });

    std::fs::write(
        &config_file,
        serde_json::to_string_pretty(&initial_json).unwrap(),
    )
    .expect("write initial config");

    let output = Command::new(bin_path)
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["install-mcp"])
        .output()
        .expect("install-mcp must run");

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("added Quire MCP server") || stdout.contains("registered"),
        "stdout was: {stdout}"
    );

    let content = std::fs::read_to_string(&config_file).expect("read config");
    let parsed: serde_json::Value = serde_json::from_str(&content).expect("parse json");

    // Preserved existing keys and servers
    assert_eq!(parsed["theme"], "dark");
    assert_eq!(parsed["mcpServers"]["filesystem"]["command"], "npx");
    assert_eq!(
        parsed["mcpServers"]["filesystem"]["args"],
        serde_json::json!(["-y", "@modelcontextprotocol/server-filesystem"])
    );

    // Added quire server
    assert_eq!(
        parsed["mcpServers"]["quire"]["args"],
        serde_json::json!(["--mcp"])
    );
}

#[test]
fn test_cli_install_mcp_updates_outdated_registration() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let bin_path = env!("CARGO_BIN_EXE_quire");
    let config_file = data_dir.path().join("claude.json");

    let initial_json = serde_json::json!({
        "mcpServers": {
            "quire": {
                "command": "/outdated/bin/quire",
                "args": ["--old-arg"]
            }
        }
    });

    std::fs::write(
        &config_file,
        serde_json::to_string_pretty(&initial_json).unwrap(),
    )
    .expect("write initial config");

    let output = Command::new(bin_path)
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["install-mcp"])
        .output()
        .expect("install-mcp must run");

    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("modified") || stdout.contains("changed") || stdout.contains("previous"),
        "stdout was: {stdout}"
    );
    assert!(stdout.contains("/outdated/bin/quire"));

    let content = std::fs::read_to_string(&config_file).expect("read config");
    let parsed: serde_json::Value = serde_json::from_str(&content).expect("parse json");

    assert_eq!(
        parsed["mcpServers"]["quire"]["args"],
        serde_json::json!(["--mcp"])
    );
    assert_ne!(
        parsed["mcpServers"]["quire"]["command"],
        "/outdated/bin/quire"
    );
}

#[test]
fn test_cli_install_mcp_custom_env_path_override() {
    let custom_dir = TempDir::new().expect("custom dir must be created");
    let custom_config = custom_dir
        .path()
        .join("subfolder")
        .join("custom_claude.json");
    let bin_path = env!("CARGO_BIN_EXE_quire");

    let output = Command::new(bin_path)
        .env("QUIRE_CLAUDE_CONFIG_PATH", &custom_config)
        .args(["install-mcp"])
        .output()
        .expect("install-mcp must run");

    assert_eq!(output.status.code(), Some(0));
    assert!(custom_config.exists(), "custom config file must be created");

    let content = std::fs::read_to_string(&custom_config).expect("read config");
    let parsed: serde_json::Value = serde_json::from_str(&content).expect("parse json");
    assert_eq!(
        parsed["mcpServers"]["quire"]["args"],
        serde_json::json!(["--mcp"])
    );
}

#[test]
fn test_cli_install_mcp_agy_runner_creates_agy_config() {
    let data_dir = TempDir::new().expect("data dir must be created");
    let bin_path = env!("CARGO_BIN_EXE_quire");

    let output = Command::new(bin_path)
        .env("QUIRE_DATA_DIR", data_dir.path())
        .args(["install-mcp", "--runner", "agy"])
        .output()
        .expect("install-mcp --runner agy must run");

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let agy_config = data_dir.path().join("agy_mcp_config.json");
    assert!(agy_config.exists(), "agy_mcp_config.json must be created");

    let content = std::fs::read_to_string(&agy_config).expect("read agy config");
    let parsed: serde_json::Value = serde_json::from_str(&content).expect("parse json");
    assert_eq!(
        parsed["mcpServers"]["quire"]["args"],
        serde_json::json!(["--mcp"])
    );
}
