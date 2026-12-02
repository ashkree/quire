//! Agent-powered Profile (Vault) Auto-Fill from unstructured resume/CV text (D-029).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use quire_core::models::{normalize_slug, validate_month, validate_month_range};
use quire_core::sqlx::SqlitePool;
use quire_core::vault_toml::{
    import_vault_from_toml, ImportSummary, TomlEntry, TomlEntryTag, TomlHighlight,
    TomlHighlightTag, TomlLink, TomlProfile, TomlSkill, TomlTag, TomlVault,
};
use quire_core::{QuirePaths, Settings};
use tempfile::TempDir;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

use crate::agy::{extract_structured_json, strip_markdown_json_fence};
use crate::claude::tail_4kb;
use crate::{AgentError, AgyRunner, ClaudeRunner};

/// JSON Schema enforced on the agent when extracting a structured career profile from resume text.
pub const VAULT_AUTOFILL_SCHEMA_JSON: &str = r#"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "type": "object",
  "additionalProperties": false,
  "required": ["profile", "links", "tags", "skills", "entries"],
  "properties": {
    "profile": {
      "type": "object",
      "additionalProperties": false,
      "required": ["full_name", "email", "phone", "location", "headline"],
      "properties": {
        "full_name": { "type": "string", "minLength": 1 },
        "email": { "type": "string", "minLength": 1 },
        "phone": { "type": ["string", "null"] },
        "location": { "type": ["string", "null"] },
        "headline": { "type": ["string", "null"] }
      }
    },
    "links": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["label", "url"],
        "properties": {
          "label": { "type": "string", "minLength": 1 },
          "url": { "type": "string", "minLength": 1 }
        }
      }
    },
    "tags": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["slug", "label"],
        "properties": {
          "slug": { "type": "string", "minLength": 1 },
          "label": { "type": "string", "minLength": 1 }
        }
      }
    },
    "skills": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["name", "category"],
        "properties": {
          "name": { "type": "string", "minLength": 1 },
          "category": { "type": ["string", "null"] }
        }
      }
    },
    "entries": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["kind", "title", "organisation", "location", "url", "description", "start", "end", "tags", "highlights"],
        "properties": {
          "kind": { "type": "string", "enum": ["experience", "project", "education", "certification"] },
          "title": { "type": "string", "minLength": 1 },
          "organisation": { "type": ["string", "null"] },
          "location": { "type": ["string", "null"] },
          "url": { "type": ["string", "null"] },
          "description": { "type": ["string", "null"] },
          "start": { "type": ["string", "null"] },
          "end": { "type": ["string", "null"] },
          "tags": {
            "type": "array",
            "items": {
              "type": "object",
              "additionalProperties": false,
              "required": ["slug", "weight", "rationale"],
              "properties": {
                "slug": { "type": "string", "minLength": 1 },
                "weight": { "type": "integer", "minimum": 1, "maximum": 10 },
                "rationale": { "type": ["string", "null"] }
              }
            }
          },
          "highlights": {
            "type": "array",
            "items": {
              "type": "object",
              "additionalProperties": false,
              "required": ["body", "tags"],
              "properties": {
                "body": { "type": "string", "minLength": 1 },
                "tags": {
                  "type": "array",
                  "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["slug", "weight"],
                    "properties": {
                      "slug": { "type": "string", "minLength": 1 },
                      "weight": { "type": "integer", "minimum": 1, "maximum": 10 }
                    }
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}"#;

/// Coerce a free-form date string (e.g. "2023-05", "2023") into a valid `YYYY-MM` month or `None`.
fn coerce_month(raw: Option<String>) -> Option<String> {
    let s = raw?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "present" || lower == "current" || lower == "now" {
        return None;
    }
    if validate_month(trimmed).is_ok() {
        return Some(trimmed.to_string());
    }
    // Check if it starts with a 4-digit year (e.g. "2022")
    if trimmed.len() == 4 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        let candidate = format!("{trimmed}-01");
        if validate_month(&candidate).is_ok() {
            return Some(candidate);
        }
    }
    if trimmed.len() >= 7 {
        let prefix = &trimmed[..7];
        if validate_month(prefix).is_ok() {
            return Some(prefix.to_string());
        }
    }
    None
}

fn non_empty_opt(opt: Option<String>) -> Option<String> {
    opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Deterministically sanitize and normalize an agent-extracted `TomlVault` so it satisfies
/// all database and import constraints (DB-7, DB-8, DB-9, VAULT-2).
pub fn sanitize_extracted_vault(raw: TomlVault) -> TomlVault {
    let full_name = {
        let t = raw.profile.full_name.trim();
        if t.is_empty() {
            "Candidate".to_string()
        } else {
            t.to_string()
        }
    };
    let email = {
        let t = raw.profile.email.trim();
        if t.is_empty() {
            "candidate@example.com".to_string()
        } else {
            t.to_string()
        }
    };

    let profile = TomlProfile {
        full_name,
        email,
        phone: non_empty_opt(raw.profile.phone),
        location: non_empty_opt(raw.profile.location),
        headline: non_empty_opt(raw.profile.headline),
    };

    let links: Vec<TomlLink> = raw
        .links
        .into_iter()
        .filter_map(|l| {
            let label = l.label.trim().to_string();
            let url = l.url.trim().to_string();
            if label.is_empty() || url.is_empty() {
                None
            } else {
                Some(TomlLink { label, url })
            }
        })
        .collect();

    // Collect and normalize top-level tags
    let mut tag_map: HashMap<String, String> = HashMap::new();
    let mut tag_order: Vec<String> = Vec::new();

    for t in raw.tags {
        let slug = normalize_slug(&t.slug)
            .or_else(|_| normalize_slug(&t.label))
            .unwrap_or_default();
        if slug.is_empty() {
            continue;
        }
        let label = if t.label.trim().is_empty() {
            slug.replace('-', " ")
        } else {
            t.label.trim().to_string()
        };
        if let std::collections::hash_map::Entry::Vacant(v) = tag_map.entry(slug.clone()) {
            tag_order.push(slug);
            v.insert(label);
        }
    }

    let mut seen_skills = HashSet::new();
    let skills: Vec<TomlSkill> = raw
        .skills
        .into_iter()
        .filter_map(|s| {
            let name = s.name.trim().to_string();
            if name.is_empty() || !seen_skills.insert(name.clone()) {
                None
            } else {
                Some(TomlSkill {
                    name,
                    category: non_empty_opt(s.category),
                })
            }
        })
        .collect();

    let mut entries: Vec<TomlEntry> = Vec::new();
    for e in raw.entries {
        let title = e.title.trim().to_string();
        if title.is_empty() {
            continue;
        }
        let kind = match e.kind.trim().to_ascii_lowercase().as_str() {
            "experience" => "experience".to_string(),
            "project" => "project".to_string(),
            "education" => "education".to_string(),
            "certification" => "certification".to_string(),
            _ => "experience".to_string(),
        };

        let mut organisation = non_empty_opt(e.organisation);
        let mut start = coerce_month(e.start);
        let mut end = coerce_month(e.end);

        // DB-7: experience requires organisation and start_month; education requires organisation
        if kind == "experience" {
            if organisation.is_none() {
                organisation = Some("Independent".to_string());
            }
            if start.is_none() {
                start = end.clone().or_else(|| Some("2020-01".to_string()));
            }
        } else if kind == "education" && organisation.is_none() {
            organisation = Some("Institution".to_string());
        }

        // DB-8: end_month must not be before start_month
        if validate_month_range(start.as_deref(), end.as_deref()).is_err() {
            std::mem::swap(&mut start, &mut end);
        }

        let mut seen_entry_tags = HashSet::new();
        let mut entry_tags: Vec<TomlEntryTag> = Vec::new();
        for et in e.tags {
            let Ok(slug) = normalize_slug(&et.slug) else {
                continue;
            };
            if !seen_entry_tags.insert(slug.clone()) {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(v) = tag_map.entry(slug.clone()) {
                tag_order.push(slug.clone());
                v.insert(slug.replace('-', " "));
            }
            entry_tags.push(TomlEntryTag {
                slug,
                weight: et.weight.clamp(1, 10),
                rationale: non_empty_opt(et.rationale),
            });
        }

        let mut highlights: Vec<TomlHighlight> = Vec::new();
        for h in e.highlights {
            let body = h.body.trim().to_string();
            if body.is_empty() {
                continue;
            }
            let mut seen_hl_tags = HashSet::new();
            let mut hl_tags: Vec<TomlHighlightTag> = Vec::new();
            for ht in h.tags {
                let Ok(slug) = normalize_slug(&ht.slug) else {
                    continue;
                };
                if !seen_hl_tags.insert(slug.clone()) {
                    continue;
                }
                if let std::collections::hash_map::Entry::Vacant(v) = tag_map.entry(slug.clone()) {
                    tag_order.push(slug.clone());
                    v.insert(slug.replace('-', " "));
                }
                hl_tags.push(TomlHighlightTag {
                    slug,
                    weight: ht.weight.clamp(1, 10),
                });
            }
            highlights.push(TomlHighlight {
                id: None,
                body,
                tags: hl_tags,
            });
        }

        entries.push(TomlEntry {
            id: None,
            kind,
            title,
            organisation,
            location: non_empty_opt(e.location),
            url: non_empty_opt(e.url),
            description: non_empty_opt(e.description),
            start,
            end,
            tags: entry_tags,
            highlights,
        });
    }

    let tags: Vec<TomlTag> = tag_order
        .into_iter()
        .filter_map(|slug| {
            let label = tag_map.remove(&slug)?;
            Some(TomlTag { slug, label })
        })
        .collect();

    TomlVault {
        profile,
        links,
        tags,
        skills,
        entries,
    }
}

/// Run the specified agent CLI (`claude` or `agy`) in a temporary directory to extract a `TomlVault`
/// from unstructured resume/CV text.
#[allow(clippy::too_many_arguments)]
pub async fn extract_vault_with_cli(
    cli_path: &str,
    runner_name: &str,
    model: Option<&str>,
    use_bare: bool,
    timeout: Duration,
    resume_text: &str,
    env_vars: &HashMap<String, String>,
    cancel: CancellationToken,
) -> Result<TomlVault, AgentError> {
    if resume_text.trim().is_empty() {
        return Err(AgentError::Other(
            "Resume / CV text cannot be empty.".to_string(),
        ));
    }

    let temp_dir = TempDir::new().map_err(AgentError::Io)?;
    let truncated_resume: String = resume_text.chars().take(50_000).collect();

    let prompt = format!(
        "Extract a structured career profile from the following resume/CV text into the required JSON schema. \
Preserve achievement bullets verbatim under each entry's highlights, infer concise domain tags (kebab-case slugs, weights 1-10), \
format dates as YYYY-MM (or null for current/unknown), and categorize skills.\n\n\
--- BEGIN RESUME TEXT ---\n{}\n--- END RESUME TEXT ---",
        truncated_resume
    );

    let mut cmd = tokio::process::Command::new(cli_path);
    cmd.current_dir(temp_dir.path());
    cmd.arg("-p").arg(&prompt);

    if runner_name == "agy" {
        cmd.arg("--dangerously-skip-permissions");
        cmd.arg("--disable-slash-commands");
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema").arg(VAULT_AUTOFILL_SCHEMA_JSON);
    } else {
        cmd.arg("--permission-mode").arg("dontAsk");
        cmd.arg("--output-format").arg("json");
        cmd.arg("--json-schema").arg(VAULT_AUTOFILL_SCHEMA_JSON);
        if use_bare {
            cmd.arg("--bare");
        }
    }

    if let Some(m) = model {
        if !m.trim().is_empty() {
            cmd.arg("--model").arg(m);
        }
    }

    for (k, v) in env_vars {
        cmd.env(k, v);
    }

    #[cfg(unix)]
    cmd.process_group(0);

    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());

    let mut child = cmd.spawn().map_err(AgentError::Io)?;
    let stdout_pipe = child.stdout.take().expect("stdout piped");
    let stderr_pipe = child.stderr.take().expect("stderr piped");

    let stdout_handle = tokio::spawn(async move {
        let mut buf = Vec::new();
        let mut pipe = stdout_pipe;
        let _ = pipe.read_to_end(&mut buf).await;
        buf
    });

    let stderr_handle = tokio::spawn(async move {
        let mut buf = Vec::new();
        let mut pipe = stderr_pipe;
        let _ = pipe.read_to_end(&mut buf).await;
        buf
    });

    let child_res = tokio::select! {
        _ = cancel.cancelled() => {
            #[cfg(unix)]
            if let Some(pid) = child.id() {
                let _ = std::process::Command::new("kill").args(["-9", &format!("-{pid}")]).output();
            }
            let _ = child.kill().await;
            let stderr_bytes = stderr_handle.await.unwrap_or_default();
            let tail = tail_4kb(&String::from_utf8_lossy(&stderr_bytes));
            return Err(AgentError::Cancelled { stderr_tail: Some(tail) });
        }
        _ = tokio::time::sleep(timeout) => {
            #[cfg(unix)]
            if let Some(pid) = child.id() {
                let _ = std::process::Command::new("kill").args(["-9", &format!("-{pid}")]).output();
            }
            let _ = child.kill().await;
            let stderr_bytes = stderr_handle.await.unwrap_or_default();
            let tail = tail_4kb(&String::from_utf8_lossy(&stderr_bytes));
            return Err(AgentError::TimedOut {
                timeout_secs: timeout.as_secs(),
                stderr_tail: Some(tail),
            });
        }
        status = child.wait() => status,
    };

    let status = child_res.map_err(AgentError::Io)?;
    let stdout_bytes = stdout_handle.await.unwrap_or_default();
    let stderr_bytes = stderr_handle.await.unwrap_or_default();
    let stderr_str = String::from_utf8_lossy(&stderr_bytes).to_string();

    if !status.success() {
        return Err(AgentError::ProcessFailed {
            exit_code: status.code(),
            stderr: stderr_str,
        });
    }

    let stdout_text = String::from_utf8_lossy(&stdout_bytes);
    let cleaned_stdout = strip_markdown_json_fence(&stdout_text);
    let val: serde_json::Value = serde_json::from_str(cleaned_stdout).map_err(|e| {
        AgentError::ParseError(format!(
            "Failed to parse {runner_name} auto-fill output as JSON: {e}"
        ))
    })?;

    let structured = extract_structured_json(&val, runner_name)?;
    let raw_vault: TomlVault = serde_json::from_value(structured).map_err(|e| {
        AgentError::ParseError(format!(
            "Extracted profile JSON did not match TomlVault structure: {e}"
        ))
    })?;

    Ok(sanitize_extracted_vault(raw_vault))
}

/// High-level helper that extracts a career profile from unstructured resume text using the
/// selected runner (`"claude"` or `"agy"`) and imports it into SQLite.
pub async fn autofill_profile_from_text(
    pool: &SqlitePool,
    paths: &QuirePaths,
    settings: &Settings,
    runner_override: Option<&str>,
    resume_text: &str,
    cancel: CancellationToken,
) -> Result<ImportSummary, AgentError> {
    let runner_kind = runner_override
        .unwrap_or(settings.agent.runner.as_str())
        .trim()
        .to_ascii_lowercase();

    let (cli_path, runner_name) = if runner_kind == "agy" {
        let mut r = AgyRunner::new()
            .with_paths(paths.clone())
            .with_settings(settings.clone());
        if let Ok(p) = std::env::var("QUIRE_AGY_PATH") {
            r = r.with_cli_path(p);
        }
        (r.resolve_cli_path()?, "agy")
    } else {
        let mut r = ClaudeRunner::new()
            .with_paths(paths.clone())
            .with_settings(settings.clone());
        if let Ok(p) = std::env::var("QUIRE_CLAUDE_PATH") {
            r = r.with_cli_path(p);
        }
        (r.resolve_cli_path()?, "claude")
    };

    let extracted = extract_vault_with_cli(
        &cli_path,
        runner_name,
        settings.agent.model.as_deref(),
        settings.agent.use_bare,
        Duration::from_secs(settings.agent.timeout_secs),
        resume_text,
        &HashMap::new(),
        cancel,
    )
    .await?;

    let toml_str = toml::to_string_pretty(&extracted).map_err(|e| {
        AgentError::Other(format!(
            "Failed to serialize extracted profile to TOML: {e}"
        ))
    })?;

    let summary = import_vault_from_toml(pool, &toml_str).await?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_extracted_vault_fixes_missing_fields_and_undeclared_tags() {
        let raw = TomlVault {
            profile: TomlProfile {
                full_name: "  Alex Mercer ".to_string(),
                email: " ".to_string(),
                phone: Some("".to_string()),
                location: Some("Dubai, UAE".to_string()),
                headline: Some("Systems Architect".to_string()),
            },
            links: vec![
                TomlLink {
                    label: "GitHub".to_string(),
                    url: "https://github.com/alex".to_string(),
                },
                TomlLink {
                    label: "".to_string(),
                    url: "https://empty.example.com".to_string(),
                },
            ],
            tags: vec![],
            skills: vec![
                TomlSkill {
                    name: "Rust".to_string(),
                    category: Some("Languages".to_string()),
                },
                TomlSkill {
                    name: "Rust".to_string(),
                    category: None,
                },
            ],
            entries: vec![TomlEntry {
                id: None,
                kind: "experience".to_string(),
                title: "Senior Engineer".to_string(),
                organisation: None, // missing org on experience (DB-7)
                location: None,
                url: None,
                description: None,
                start: Some("2024".to_string()), // year-only date
                end: Some("Present".to_string()),
                tags: vec![TomlEntryTag {
                    slug: "Distributed Systems!".to_string(), // unnormalized & undeclared in top-level tags
                    weight: 15,                               // out of 1..=10 bounds
                    rationale: None,
                }],
                highlights: vec![TomlHighlight {
                    id: None,
                    body: "Reduced p99 latency by 40%.".to_string(),
                    tags: vec![TomlHighlightTag {
                        slug: "Rust_Lang".to_string(),
                        weight: 0,
                    }],
                }],
            }],
        };

        let clean = sanitize_extracted_vault(raw);
        assert_eq!(clean.profile.full_name, "Alex Mercer");
        assert_eq!(clean.profile.email, "candidate@example.com");
        assert!(clean.profile.phone.is_none());
        assert_eq!(clean.links.len(), 1);
        assert_eq!(clean.skills.len(), 1);
        assert_eq!(clean.entries.len(), 1);

        let entry = &clean.entries[0];
        assert_eq!(entry.organisation.as_deref(), Some("Independent"));
        assert_eq!(entry.start.as_deref(), Some("2024-01"));
        assert!(entry.end.is_none());
        assert_eq!(entry.tags[0].slug, "distributed-systems");
        assert_eq!(entry.tags[0].weight, 10);
        assert_eq!(entry.highlights[0].tags[0].slug, "rust-lang");
        assert_eq!(entry.highlights[0].tags[0].weight, 1);

        // Both undeclared tags must now exist in top-level tags
        let tag_slugs: Vec<&str> = clean.tags.iter().map(|t| t.slug.as_str()).collect();
        assert!(tag_slugs.contains(&"distributed-systems"));
        assert!(tag_slugs.contains(&"rust-lang"));
    }
}
