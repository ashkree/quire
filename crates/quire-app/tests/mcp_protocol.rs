//! Protocol integration test for `quire --mcp` (MCP-1 to MCP-5d, MCP-7, MCP-8, ARCH-3, INV-4).

use std::process::Stdio;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[tokio::test]
async fn test_mcp_server_skeleton_and_read_tools_protocol() {
    let data_dir = TempDir::new().expect("data dir");

    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let vault_fixture = repo_root.join("tests/fixtures/vault/full.toml");

    // 1. Seed database with vault
    let import_out = std::process::Command::new(env!("CARGO_BIN_EXE_quire"))
        .env("QUIRE_DATA_DIR", data_dir.path())
        .arg("import")
        .arg(&vault_fixture)
        .output()
        .expect("import");
    assert_eq!(import_out.status.code(), Some(0));

    // 2. Create an application in DB
    let paths = quire_core::QuirePaths::from_base_dir(data_dir.path());
    let pool = quire_core::init_pool(&paths).await.expect("init pool");
    let app = quire_core::create_application(
        &pool,
        "Acme Cloud",
        "Staff Systems Engineer",
        "Detailed JD text here...",
        Some("https://example.com/apply/123"),
    )
    .await
    .expect("create app");
    drop(pool);

    // 3. Spawn quire --mcp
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

    // 4. Send initialize request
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

    let line1 = reader.next_line().await.unwrap().expect("line1 exists");
    let resp1: serde_json::Value = serde_json::from_str(&line1).expect("valid JSON-RPC line 1");
    assert_eq!(resp1["jsonrpc"], "2.0");
    assert_eq!(resp1["id"], 1);
    assert_eq!(resp1["result"]["serverInfo"]["name"], "quire");
    assert_eq!(
        resp1["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    let instructions = resp1["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("The vault is the only source of facts"));

    // 5. Send initialized notification
    let notif = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    stdin
        .write_all(format!("{}\n", notif).as_bytes())
        .await
        .expect("write notif");
    stdin.flush().await.expect("flush notif");

    // 6. Send tools/list request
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

    let line2 = reader.next_line().await.unwrap().expect("line2 exists");
    let resp2: serde_json::Value = serde_json::from_str(&line2).expect("valid JSON-RPC line 2");
    assert_eq!(resp2["id"], 2);
    let tools = resp2["result"]["tools"].as_array().expect("tools array");
    let tool_names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(tool_names.contains(&"get_profile"));
    assert!(tool_names.contains(&"list_tags"));
    assert!(tool_names.contains(&"get_vault"));
    assert!(tool_names.contains(&"get_application"));

    // 7. Call get_profile (MCP-5a)
    let profile_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "get_profile",
            "arguments": {}
        }
    });
    stdin
        .write_all(format!("{}\n", profile_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line3 = reader.next_line().await.unwrap().expect("line3 exists");
    let resp3: serde_json::Value = serde_json::from_str(&line3).expect("valid JSON-RPC line 3");
    assert_eq!(resp3["id"], 3);
    assert_eq!(resp3["result"]["isError"], false);
    let profile_content = &resp3["result"]["structuredContent"];
    assert_eq!(profile_content["profile"]["full_name"], "Alex Mercer");

    // 8. Call list_tags (MCP-5b)
    let tags_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "list_tags",
            "arguments": {}
        }
    });
    stdin
        .write_all(format!("{}\n", tags_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line4 = reader.next_line().await.unwrap().expect("line4 exists");
    let resp4: serde_json::Value = serde_json::from_str(&line4).expect("valid JSON-RPC line 4");
    assert_eq!(resp4["id"], 4);
    assert_eq!(resp4["result"]["isError"], false);
    let tags_list = resp4["result"]["structuredContent"]
        .as_array()
        .expect("tags array");
    assert_eq!(tags_list[0]["slug"], "distributed-systems");
    assert_eq!(tags_list[0]["entry_count"], 2);

    // 9. Call get_vault with tags, scoring, unknown_tags, and limit (MCP-5c, MCP-7, MCP-8)
    let vault_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "get_vault",
            "arguments": {
                "tags": ["distributed-systems", "nonexistent-tag"],
                "limit": 1
            }
        }
    });
    stdin
        .write_all(format!("{}\n", vault_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line5 = reader.next_line().await.unwrap().expect("line5 exists");
    let resp5: serde_json::Value = serde_json::from_str(&line5).expect("valid JSON-RPC line 5");
    assert_eq!(resp5["id"], 5);
    assert_eq!(resp5["result"]["isError"], false);
    let vault_content = &resp5["result"]["structuredContent"];
    assert_eq!(
        vault_content["unknown_tags"].as_array().unwrap(),
        &["nonexistent-tag"]
    );
    let entries = vault_content["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1); // limit was 1
    assert_eq!(entries[0]["title"], "Senior Systems Engineer");
    assert_eq!(entries[0]["score"], 9);

    // 10. Call get_application (MCP-5d) - success
    let app_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "get_application",
            "arguments": {
                "application_id": app.id
            }
        }
    });
    stdin
        .write_all(format!("{}\n", app_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line6 = reader.next_line().await.unwrap().expect("line6 exists");
    let resp6: serde_json::Value = serde_json::from_str(&line6).expect("valid JSON-RPC line 6");
    assert_eq!(resp6["id"], 6);
    assert_eq!(resp6["result"]["isError"], false);
    let app_content = &resp6["result"]["structuredContent"];
    assert_eq!(app_content["company"], "Acme Cloud");
    assert_eq!(app_content["role"], "Staff Systems Engineer");
    assert_eq!(app_content["source_url"], "https://example.com/apply/123");

    // 11. Call get_application (MCP-5d, MCP-3) - not found error
    let app_not_found_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "get_application",
            "arguments": {
                "application_id": "01930000-0000-7000-8000-000000000000"
            }
        }
    });
    stdin
        .write_all(format!("{}\n", app_not_found_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line7 = reader.next_line().await.unwrap().expect("line7 exists");
    let resp7: serde_json::Value = serde_json::from_str(&line7).expect("valid JSON-RPC line 7");
    assert_eq!(resp7["id"], 7);
    assert_eq!(resp7["result"]["isError"], true);
    let err_content = &resp7["result"]["structuredContent"];
    assert_eq!(err_content["code"], "NOT_FOUND");

    drop(stdin);
    let _ = child.kill().await;
}
