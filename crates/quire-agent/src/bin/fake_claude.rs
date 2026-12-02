//! Fake Claude CLI binary for testing agent orchestration without network access (SPEC 10.1, 10.2).

use std::time::Duration;

static DEFAULT_SELECTION_JSON: &str =
    include_str!("../../../../tests/fixtures/selection/full.json");

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Check for --version or -v
    if args.iter().any(|arg| arg == "--version" || arg == "-v") {
        println!("2.1.325 (Claude Code)");
        return;
    }

    let mode = std::env::var("FAKE_CLAUDE_MODE").unwrap_or_else(|_| "success".to_string());

    match mode.as_str() {
        "success" => {
            let selection_str = std::env::var("FAKE_CLAUDE_SELECTION")
                .unwrap_or_else(|_| DEFAULT_SELECTION_JSON.to_string());
            let selection_val: serde_json::Value = serde_json::from_str(&selection_str)
                .expect("valid selection JSON must be provided");

            let output = serde_json::json!({
                "is_error": false,
                "total_cost_usd": 0.042,
                "model": "claude-sonnet-4-5",
                "structured_output": selection_val
            });
            println!("{}", output);
            std::process::exit(0);
        }
        "hang" => {
            // Sleep for 60 seconds to allow timeout / cancel to trigger
            std::thread::sleep(Duration::from_secs(60));
            std::process::exit(0);
        }
        "crash" => {
            eprintln!("Error: simulated fake claude crash: failed to initialize session");
            std::process::exit(1);
        }
        "malformed_json" => {
            println!("{{ invalid json payload from claude ...");
            std::process::exit(0);
        }
        "no_structured_output" => {
            println!(r#"{{"is_error": false, "result": "text only response"}}"#);
            std::process::exit(0);
        }
        "is_error" => {
            println!(r#"{{"is_error": true, "error": "simulated rate limit exceeded"}}"#);
            std::process::exit(0);
        }
        "invalid_selection" => {
            let invalid_selection = serde_json::json!({
                "summary": "",
                "entries": [],
                "skill_ids": [],
                "email": {
                    "subject": "",
                    "body": ""
                }
            });
            let output = serde_json::json!({
                "is_error": false,
                "total_cost_usd": 0.015,
                "model": "claude-sonnet-4-5",
                "structured_output": invalid_selection
            });
            println!("{}", output);
            std::process::exit(0);
        }
        "autofill" => {
            let autofill_vault = serde_json::json!({
                "profile": {
                    "full_name": "Jordan Rivera",
                    "email": "jordan@example.com",
                    "phone": "+1 415 555 0142",
                    "location": "San Francisco, CA",
                    "headline": "Principal Distributed Systems Engineer"
                },
                "links": [
                    { "label": "GitHub", "url": "https://github.com/jrivera" }
                ],
                "tags": [
                    { "slug": "distributed-systems", "label": "Distributed Systems" },
                    { "slug": "rust", "label": "Rust" }
                ],
                "skills": [
                    { "name": "Rust", "category": "Languages" },
                    { "name": "Raft", "category": "Consensus" }
                ],
                "entries": [
                    {
                        "kind": "experience",
                        "title": "Principal Systems Engineer",
                        "organisation": "Nimbus Cloud",
                        "location": "San Francisco, CA",
                        "url": null,
                        "description": "Architected core storage engine.",
                        "start": "2022-03",
                        "end": null,
                        "tags": [
                            { "slug": "distributed-systems", "weight": 9, "rationale": "Core storage replication" }
                        ],
                        "highlights": [
                            {
                                "body": "Cut multi-region replication latency by 45% across 120 storage nodes.",
                                "tags": [
                                    { "slug": "distributed-systems", "weight": 9 },
                                    { "slug": "rust", "weight": 8 }
                                ]
                            }
                        ]
                    }
                ]
            });
            let output = serde_json::json!({
                "is_error": false,
                "total_cost_usd": 0.021,
                "model": "agy-pro",
                "structured_output": autofill_vault
            });
            println!("{}", output);
            std::process::exit(0);
        }
        "chat_reply" => {
            let reply_text = std::env::var("FAKE_CLAUDE_CHAT_REPLY").unwrap_or_else(|_| {
                "Updated your career profile.\n\nChanges made:\n- Added role at Acme Corp"
                    .to_string()
            });
            let output = serde_json::json!({
                "is_error": false,
                "result": reply_text
            });
            println!("{}", output);
            std::process::exit(0);
        }
        "chat_raw" => {
            let reply_text = std::env::var("FAKE_CLAUDE_CHAT_REPLY")
                .unwrap_or_else(|_| "Plain text assistant reply.".to_string());
            println!("{}", reply_text);
            std::process::exit(0);
        }
        other => {
            eprintln!("Unknown FAKE_CLAUDE_MODE: {}", other);
            std::process::exit(2);
        }
    }
}
