//! Protocol integration test for `quire --mcp` (MCP-1, MCP-2, MCP-3, MCP-4, ARCH-3, INV-4).

use std::process::Stdio;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[tokio::test]
async fn test_mcp_server_skeleton_protocol() {
    let data_dir = TempDir::new().expect("data dir");

    let mut child = Command::new(env!("CARGO_BIN_EXE_quire"))
        .arg("--mcp")
        .env("QUIRE_DATA_DIR", data_dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn quire --mcp");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout).lines();

    // 1. Send initialize request
    let init_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {
                "name": "test-client",
                "version": "1.0.0"
            }
        }
    });
    stdin
        .write_all(format!("{}\n", init_req).as_bytes())
        .await
        .expect("write init");
    stdin.flush().await.expect("flush init");

    // Read initialize response and verify
    let line1 = reader
        .next_line()
        .await
        .expect("read line1")
        .expect("line1 exists");
    let resp1: serde_json::Value =
        serde_json::from_str(&line1).expect("stdout line must be valid JSON-RPC");
    assert_eq!(resp1["jsonrpc"], "2.0");
    assert_eq!(resp1["id"], 1);
    assert_eq!(resp1["result"]["serverInfo"]["name"], "quire");
    assert_eq!(
        resp1["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    let instructions = resp1["result"]["instructions"]
        .as_str()
        .expect("instructions string");
    assert!(
        instructions.contains("The vault is the only source of facts"),
        "unexpected instructions: {}",
        instructions
    );

    // 2. Send initialized notification
    let notif = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    stdin
        .write_all(format!("{}\n", notif).as_bytes())
        .await
        .expect("write notif");
    stdin.flush().await.expect("flush notif");

    // 3. Send tools/list request
    let tools_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    });
    stdin
        .write_all(format!("{}\n", tools_req).as_bytes())
        .await
        .expect("write tools list");
    stdin.flush().await.expect("flush tools list");

    let line2 = reader
        .next_line()
        .await
        .expect("read line2")
        .expect("line2 exists");
    let resp2: serde_json::Value =
        serde_json::from_str(&line2).expect("stdout line must be valid JSON-RPC");
    assert_eq!(resp2["jsonrpc"], "2.0");
    assert_eq!(resp2["id"], 2);
    assert!(
        resp2["result"]["tools"].is_array(),
        "result.tools must be an array: {:?}",
        resp2
    );

    // Close stdin and wait for child to terminate cleanly
    drop(stdin);
    let _ = child.kill().await;
}
