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
    // Default `quire --mcp` (without --allow-vault-writes) exposes ONLY the 5 core tools (D-031).
    assert_eq!(tool_names.len(), 5);
    assert!(tool_names.contains(&"get_profile"));
    assert!(tool_names.contains(&"list_tags"));
    assert!(tool_names.contains(&"get_vault"));
    assert!(tool_names.contains(&"get_application"));
    assert!(tool_names.contains(&"submit_draft"));
    for hidden in [
        "upsert_profile",
        "upsert_entry",
        "upsert_highlight",
        "list_applications",
        "add_application",
        "update_application_status",
        "list_templates",
        "finalise",
    ] {
        assert!(
            !tool_names.contains(&hidden),
            "default --mcp must not expose '{hidden}'"
        );
    }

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

    // 12. Call submit_draft (MCP-6, MCP-9) - success
    let sel_fixture = repo_root.join("tests/fixtures/selection/full.json");
    let sel_str = std::fs::read_to_string(sel_fixture).expect("read selection fixture");
    let mut sel_val: serde_json::Value = serde_json::from_str(&sel_str).unwrap();

    // Query DB for skill IDs to match full.toml import
    let pool2 = quire_core::init_pool(&paths).await.expect("init pool 2");
    let skills = quire_core::list_skills(&pool2).await.unwrap();
    let skill_ids_val: Vec<serde_json::Value> = skills
        .iter()
        .map(|s| serde_json::Value::String(s.id.clone()))
        .collect();
    sel_val["skill_ids"] = serde_json::Value::Array(skill_ids_val);

    let submit_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": {
            "name": "submit_draft",
            "arguments": {
                "application_id": app.id,
                "selection": sel_val
            }
        }
    });
    stdin
        .write_all(format!("{}\n", submit_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line8 = reader.next_line().await.unwrap().expect("line8 exists");
    let resp8: serde_json::Value = serde_json::from_str(&line8).expect("valid JSON-RPC line 8");
    assert_eq!(resp8["id"], 8);
    assert_eq!(resp8["result"]["isError"], false);
    let draft_res = &resp8["result"]["structuredContent"];
    assert_eq!(draft_res["version"], 1);
    assert_eq!(draft_res["page_count"], 1);
    let artifact_id = draft_res["artifact_id"].as_str().unwrap().to_string();

    // 13. Call submit_draft again with identical selection (MCP-10) - reused existing
    let dupe_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": {
            "name": "submit_draft",
            "arguments": {
                "application_id": app.id,
                "selection": sel_val
            }
        }
    });
    stdin
        .write_all(format!("{}\n", dupe_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line9 = reader.next_line().await.unwrap().expect("line9 exists");
    let resp9: serde_json::Value = serde_json::from_str(&line9).expect("valid JSON-RPC line 9");
    assert_eq!(resp9["id"], 9);
    assert_eq!(resp9["result"]["isError"], false);
    let dupe_res = &resp9["result"]["structuredContent"];
    assert_eq!(dupe_res["version"], 1);
    assert_eq!(dupe_res["artifact_id"], artifact_id);

    // 14. Validation error: SCHEMA (VAL-1)
    let mut bad_schema = sel_val.clone();
    bad_schema["unknown_extra_property"] = serde_json::json!(123);
    let schema_err_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": {
            "name": "submit_draft",
            "arguments": {
                "application_id": app.id,
                "selection": bad_schema
            }
        }
    });
    stdin
        .write_all(format!("{}\n", schema_err_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line10 = reader.next_line().await.unwrap().expect("line10 exists");
    let resp10: serde_json::Value = serde_json::from_str(&line10).expect("valid JSON-RPC line 10");
    assert_eq!(resp10["id"], 10);
    assert_eq!(resp10["result"]["isError"], true);
    assert_eq!(resp10["result"]["structuredContent"]["code"], "SCHEMA");

    // 15. Validation error: UNKNOWN_ID (VAL-2)
    let mut bad_id = sel_val.clone();
    bad_id["skill_ids"] = serde_json::json!(["01930000-0000-7000-8000-000000000000"]);
    let id_err_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": {
            "name": "submit_draft",
            "arguments": {
                "application_id": app.id,
                "selection": bad_id
            }
        }
    });
    stdin
        .write_all(format!("{}\n", id_err_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line11 = reader.next_line().await.unwrap().expect("line11 exists");
    let resp11: serde_json::Value = serde_json::from_str(&line11).expect("valid JSON-RPC line 11");
    assert_eq!(resp11["id"], 11);
    assert_eq!(resp11["result"]["isError"], true);
    assert_eq!(resp11["result"]["structuredContent"]["code"], "UNKNOWN_ID");

    // 16. Validation error: WRONG_ENTRY (VAL-3)
    let mut bad_entry = sel_val.clone();
    let hl_id = bad_entry["entries"][0]["highlight_ids"][0].clone();
    bad_entry["entries"][0]["highlight_ids"] = serde_json::json!([]);
    bad_entry["entries"][1]["highlight_ids"] = serde_json::json!([hl_id]);
    let entry_err_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 12,
        "method": "tools/call",
        "params": {
            "name": "submit_draft",
            "arguments": {
                "application_id": app.id,
                "selection": bad_entry
            }
        }
    });
    stdin
        .write_all(format!("{}\n", entry_err_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line12 = reader.next_line().await.unwrap().expect("line12 exists");
    let resp12: serde_json::Value = serde_json::from_str(&line12).expect("valid JSON-RPC line 12");
    assert_eq!(resp12["id"], 12);
    assert_eq!(resp12["result"]["isError"], true);
    assert_eq!(resp12["result"]["structuredContent"]["code"], "WRONG_ENTRY");

    // 17. Validation error: DUPLICATE_ID (VAL-4)
    let mut bad_dupe = sel_val.clone();
    let first_skill = sel_val["skill_ids"][0].clone();
    bad_dupe["skill_ids"] = serde_json::json!([first_skill.clone(), first_skill]);
    let dupe_err_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 13,
        "method": "tools/call",
        "params": {
            "name": "submit_draft",
            "arguments": {
                "application_id": app.id,
                "selection": bad_dupe
            }
        }
    });
    stdin
        .write_all(format!("{}\n", dupe_err_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line13 = reader.next_line().await.unwrap().expect("line13 exists");
    let resp13: serde_json::Value = serde_json::from_str(&line13).expect("valid JSON-RPC line 13");
    assert_eq!(resp13["id"], 13);
    assert_eq!(resp13["result"]["isError"], true);
    assert_eq!(
        resp13["result"]["structuredContent"]["code"],
        "DUPLICATE_ID"
    );

    // 18. Render error (MCP-9)
    quire_core::sqlx::query(
        "UPDATE templates SET typst_source = '#panic(\"render error\")' WHERE is_default = 1",
    )
    .execute(&pool2)
    .await
    .unwrap();

    let mut diff_summary = sel_val.clone();
    diff_summary["summary"] = serde_json::json!("A fresh summary to bypass identical cache.");
    let render_err_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 14,
        "method": "tools/call",
        "params": {
            "name": "submit_draft",
            "arguments": {
                "application_id": app.id,
                "selection": diff_summary
            }
        }
    });
    stdin
        .write_all(format!("{}\n", render_err_req).as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();

    let line14 = reader.next_line().await.unwrap().expect("line14 exists");
    let resp14: serde_json::Value = serde_json::from_str(&line14).expect("valid JSON-RPC line 14");
    assert_eq!(resp14["id"], 14);
    assert_eq!(resp14["result"]["isError"], true);
    assert_eq!(
        resp14["result"]["structuredContent"]["code"],
        "RENDER_ERROR"
    );

    drop(stdin);
    let _ = child.kill().await;
}

#[tokio::test]
async fn test_mcp_allow_vault_writes_protocol() {
    let data_dir = TempDir::new().expect("data dir");

    // Spawn quire --mcp --allow-vault-writes on a fresh database
    let mut child = Command::new(env!("CARGO_BIN_EXE_quire"))
        .args(["--mcp", "--allow-vault-writes"])
        .env("QUIRE_DATA_DIR", data_dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn quire --mcp --allow-vault-writes");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout).lines();

    async fn send_rpc(
        stdin: &mut tokio::process::ChildStdin,
        reader: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
        req: serde_json::Value,
    ) -> serde_json::Value {
        stdin
            .write_all(format!("{req}\n").as_bytes())
            .await
            .expect("write rpc");
        stdin.flush().await.expect("flush rpc");
        let line = reader
            .next_line()
            .await
            .expect("read stdout line")
            .expect("stdout line exists");
        serde_json::from_str(&line).expect("INV-4: stdout line must be valid JSON-RPC")
    }

    // 1. Initialize
    let init_resp = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-write-client", "version": "1.0.0" }
            }
        }),
    )
    .await;
    assert_eq!(init_resp["id"], 1);
    let instructions = init_resp["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("--allow-vault-writes"));

    // Send initialized notification
    stdin
        .write_all(
            format!(
                "{}\n",
                serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
            )
            .as_bytes(),
        )
        .await
        .expect("write notif");
    stdin.flush().await.expect("flush notif");

    // 2. tools/list contains all 21 tools and NEVER finalise (INV-1, D-031)
    let list_resp = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
    )
    .await;
    let tools = list_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    let tool_names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(tool_names.len(), 21);
    for expected in [
        "get_profile",
        "list_tags",
        "get_vault",
        "get_application",
        "submit_draft",
        "upsert_profile",
        "upsert_link",
        "delete_link",
        "upsert_skill",
        "archive_skill",
        "upsert_entry",
        "archive_entry",
        "upsert_highlight",
        "archive_highlight",
        "upsert_tag",
        "set_entry_tags",
        "set_highlight_tags",
        "list_applications",
        "add_application",
        "update_application_status",
        "list_templates",
    ] {
        assert!(
            tool_names.contains(&expected),
            "write mode must expose '{expected}'"
        );
    }
    assert!(
        !tool_names.iter().any(|n| n.contains("finalis")),
        "INV-1: finalise must never be exposed via MCP"
    );

    // 3. Round-trip write + read: upsert_profile -> get_profile
    let upsert_prof = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "upsert_profile",
                "arguments": {
                    "full_name": "Samira Patel",
                    "email": "samira@example.com",
                    "location": "London, UK",
                    "headline": "Staff Systems Engineer"
                }
            }
        }),
    )
    .await;
    assert_eq!(upsert_prof["result"]["isError"], false);

    let get_prof = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "get_profile", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(get_prof["result"]["isError"], false);
    assert_eq!(
        get_prof["result"]["structuredContent"]["profile"]["full_name"],
        "Samira Patel"
    );

    // 4. Round-trip entry + highlight + tag -> get_vault
    let upsert_entry = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "upsert_entry",
                "arguments": {
                    "kind": "experience",
                    "title": "Senior Rust Engineer",
                    "organisation": "Northstar Labs",
                    "start_month": "2023-01",
                    "summary": "Core networking team"
                }
            }
        }),
    )
    .await;
    assert_eq!(upsert_entry["result"]["isError"], false);
    let entry_id = upsert_entry["result"]["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let upsert_hl = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "upsert_highlight",
                "arguments": {
                    "entry_id": entry_id,
                    "body": "Cut tail latency by 35% in packet router"
                }
            }
        }),
    )
    .await;
    assert_eq!(upsert_hl["result"]["isError"], false);

    let set_tags = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "set_entry_tags",
                "arguments": {
                    "entry_id": entry_id,
                    "tags": [{ "tag": "Rust Networking", "weight": 9 }]
                }
            }
        }),
    )
    .await;
    assert_eq!(set_tags["result"]["isError"], false);

    let vault_resp = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "get_vault",
                "arguments": { "tags": ["rust-networking"] }
            }
        }),
    )
    .await;
    assert_eq!(vault_resp["result"]["isError"], false);
    let vault_entries = vault_resp["result"]["structuredContent"]["entries"]
        .as_array()
        .unwrap();
    assert_eq!(vault_entries.len(), 1);
    assert_eq!(vault_entries[0]["score"], 9);
    assert_eq!(
        vault_entries[0]["highlights"][0]["body"],
        "Cut tail latency by 35% in packet router"
    );

    // 5. Round-trip tracker: add_application -> update_application_status -> list_applications
    let add_app = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "add_application",
                "arguments": {
                    "company": "Helios Systems",
                    "role": "Staff Engineer",
                    "jd_text": "Build high-throughput distributed systems in Rust.",
                    "source_url": "https://helios.example.com/jobs/7"
                }
            }
        }),
    )
    .await;
    assert_eq!(add_app["result"]["isError"], false);
    let app_id = add_app["result"]["structuredContent"]["application"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let upd_status = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "update_application_status",
                "arguments": {
                    "application_id": app_id,
                    "status": "sent"
                }
            }
        }),
    )
    .await;
    assert_eq!(upd_status["result"]["isError"], false);
    assert_eq!(upd_status["result"]["structuredContent"]["status"], "sent");

    let list_apps = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "list_applications",
                "arguments": { "status": "sent" }
            }
        }),
    )
    .await;
    assert_eq!(list_apps["result"]["isError"], false);
    let apps = list_apps["result"]["structuredContent"]["applications"]
        .as_array()
        .unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["id"], app_id);

    // 6. list_templates returns default template
    let tmpl_resp = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": { "name": "list_templates", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(tmpl_resp["result"]["isError"], false);
    assert!(!tmpl_resp["result"]["structuredContent"]["templates"]
        .as_array()
        .unwrap()
        .is_empty());

    // 7. Invalid status rejected cleanly
    let bad_status = send_rpc(
        &mut stdin,
        &mut reader,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "update_application_status",
                "arguments": {
                    "application_id": app_id,
                    "status": "hired"
                }
            }
        }),
    )
    .await;
    assert_eq!(bad_status["result"]["isError"], true);
    assert_eq!(
        bad_status["result"]["structuredContent"]["code"],
        "INVALID_ARGUMENT"
    );

    drop(stdin);
    let _ = child.kill().await;
}
