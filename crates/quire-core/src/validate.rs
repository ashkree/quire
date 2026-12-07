//! Selection validation rules (SPEC 7.2, VAL-1 to VAL-5, VAL-7).

use std::collections::{HashMap, HashSet};

pub use crate::render::Warning;
pub use crate::selection::{validate_selection_schema, Selection, ValidationError};
use crate::snapshot::VaultSnapshot;

/// Extract maximal runs matching `\d+([.,]\d+)?` optionally followed by `%`, `k`, `m`, `bn`, or `x` (VAL-5).
pub fn extract_numbers(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut results = Vec::new();
    let mut i = 0;

    while i < n {
        // VAL-5, D-024: every maximal digit run counts, including ones touching letters
        // ("Q3", "50ms", "10TB"), so the agent cannot slip a number past the check.
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }

        let start = i;
        // Consume digits
        while i < n && chars[i].is_ascii_digit() {
            i += 1;
        }
        // Consume optional [.,]\d+
        while i + 1 < n && (chars[i] == '.' || chars[i] == ',') && chars[i + 1].is_ascii_digit() {
            i += 1;
            while i < n && chars[i].is_ascii_digit() {
                i += 1;
            }
        }

        // Optional suffix: %, bn, k, m, x. A letter suffix is taken only when it ends the
        // word, so "50ms" yields "50" (matching a vault "50 ms") rather than "50m".
        let suffix_len = if i < n && chars[i] == '%' {
            1
        } else if i + 1 < n
            && (chars[i] == 'b' || chars[i] == 'B')
            && (chars[i + 1] == 'n' || chars[i + 1] == 'N')
        {
            2
        } else if i < n && matches!(chars[i], 'k' | 'K' | 'm' | 'M' | 'x' | 'X') {
            1
        } else {
            0
        };
        let suffix_end = i + suffix_len;
        let at_word_end = suffix_end >= n || !chars[suffix_end].is_alphanumeric();
        let end = if suffix_len > 0 && (chars[i] == '%' || at_word_end) {
            suffix_end
        } else {
            i
        };

        results.push(chars[start..end].iter().collect());
        i = end;
    }

    results
}

/// Normalize a number string for comparison, ignoring thousands separators and lowercasing suffixes (VAL-5).
pub fn normalize_number(num: &str) -> String {
    let mut lower = num.to_lowercase();
    let suffix = if lower.ends_with('%') {
        lower.pop();
        "%"
    } else if lower.ends_with("bn") {
        lower.pop();
        lower.pop();
        "bn"
    } else if lower.ends_with('k') || lower.ends_with('m') || lower.ends_with('x') {
        let s = lower.pop().unwrap_or_default();
        match s {
            'k' => "k",
            'm' => "m",
            'x' => "x",
            _ => "",
        }
    } else {
        ""
    };

    let numeric: String = lower.chars().filter(|c| *c != ',').collect();
    format!("{numeric}{suffix}")
}

/// Validate a selection against the vault snapshot (SPEC 7.2).
///
/// Returns `Ok(warnings)` if the selection is valid, or `Err(errors)` if any rule is broken.
pub fn validate(
    selection: &Selection,
    snapshot: &VaultSnapshot,
) -> Result<Vec<Warning>, Vec<ValidationError>> {
    let mut errors: Vec<ValidationError> = Vec::new();

    // VAL-1: Selection schema validation
    if let Ok(selection_val) = serde_json::to_value(selection) {
        if let Err(schema_errs) = validate_selection_schema(&selection_val) {
            errors.extend(schema_errs);
        }
    }

    // Build lookup indexes for snapshot items
    let mut entry_map: HashMap<&str, &crate::snapshot::EntryWithHighlights> = HashMap::new();
    let mut highlight_to_entry: HashMap<&str, &str> = HashMap::new();
    for e in &snapshot.entries {
        entry_map.insert(&e.entry.id, e);
        for h in &e.highlights {
            highlight_to_entry.insert(&h.highlight.id, &e.entry.id);
        }
    }
    let skill_ids: HashSet<&str> = snapshot.skills.iter().map(|s| s.id.as_str()).collect();

    // Map to track duplicate IDs across entries, highlights, and skills (VAL-4)
    let mut seen_ids: HashMap<String, String> = HashMap::new();

    // VAL-2 (UNKNOWN_ID), VAL-3 (WRONG_ENTRY), VAL-4 (DUPLICATE_ID)
    for (entry_idx, sel_entry) in selection.entries.iter().enumerate() {
        let entry_path = format!("/entries/{entry_idx}/entry_id");

        // Check duplicate entry ID
        if let Some(prev_path) = seen_ids.get(&sel_entry.entry_id) {
            errors.push(ValidationError {
                code: "DUPLICATE_ID".to_string(),
                message: format!(
                    "Duplicate ID '{}' found at '{}' and '{}'. Each ID may only appear once in a selection.",
                    sel_entry.entry_id, prev_path, entry_path
                ),
                path: entry_path.clone(),
            });
        } else {
            seen_ids.insert(sel_entry.entry_id.clone(), entry_path.clone());
        }

        // Check unknown entry ID
        let snap_entry = match entry_map.get(sel_entry.entry_id.as_str()) {
            Some(e) => Some(*e),
            None => {
                errors.push(ValidationError {
                    code: "UNKNOWN_ID".to_string(),
                    message: format!(
                        "Unknown entry ID '{}'. Only use entry IDs returned by get_vault.",
                        sel_entry.entry_id
                    ),
                    path: entry_path.clone(),
                });
                None
            }
        };

        // Check highlights
        for (hl_idx, hl_id) in sel_entry.highlight_ids.iter().enumerate() {
            let hl_path = format!("/entries/{entry_idx}/highlight_ids/{hl_idx}");

            // Check duplicate highlight ID
            if let Some(prev_path) = seen_ids.get(hl_id) {
                errors.push(ValidationError {
                    code: "DUPLICATE_ID".to_string(),
                    message: format!(
                        "Duplicate ID '{}' found at '{}' and '{}'. Each ID may only appear once in a selection.",
                        hl_id, prev_path, hl_path
                    ),
                    path: hl_path.clone(),
                });
            } else {
                seen_ids.insert(hl_id.clone(), hl_path.clone());
            }

            // Check unknown highlight ID vs wrong entry
            match highlight_to_entry.get(hl_id.as_str()) {
                None => {
                    errors.push(ValidationError {
                        code: "UNKNOWN_ID".to_string(),
                        message: format!(
                            "Unknown highlight ID '{}'. Only use highlight IDs returned by get_vault.",
                            hl_id
                        ),
                        path: hl_path.clone(),
                    });
                }
                Some(&actual_entry_id) => {
                    if let Some(expected_entry) = snap_entry {
                        if actual_entry_id != expected_entry.entry.id {
                            errors.push(ValidationError {
                                code: "WRONG_ENTRY".to_string(),
                                message: format!(
                                    "Highlight '{}' belongs to entry '{}', not '{}'. List highlights under their owning entry from get_vault.",
                                    hl_id, actual_entry_id, expected_entry.entry.id
                                ),
                                path: hl_path.clone(),
                            });
                        }
                    }
                }
            }
        }

        // D-037: Validate highlight_overrides keys are selected in this entry and values are 1..=600 trimmed chars
        let selected_hl_ids: HashSet<&str> =
            sel_entry.highlight_ids.iter().map(String::as_str).collect();
        for (hl_id, override_text) in &sel_entry.highlight_overrides {
            let override_path = format!("/entries/{entry_idx}/highlight_overrides/{hl_id}");
            if !selected_hl_ids.contains(hl_id.as_str()) {
                errors.push(ValidationError {
                    code: "INVALID_OVERRIDE".to_string(),
                    message: format!(
                        "Highlight override '{}' is not listed in entries[{entry_idx}].highlight_ids. Only override highlight IDs selected for this entry, or remove the override key.",
                        hl_id
                    ),
                    path: override_path.clone(),
                });
            }

            let trimmed = override_text.trim();
            if trimmed.is_empty() {
                errors.push(ValidationError {
                    code: "INVALID_OVERRIDE".to_string(),
                    message: format!(
                        "Highlight override for '{}' must be non-empty after trimming. Provide tailored bullet text (1-600 chars) or remove the override key to use the vault original.",
                        hl_id
                    ),
                    path: override_path.clone(),
                });
            } else if trimmed.chars().count() > 600 {
                errors.push(ValidationError {
                    code: "INVALID_OVERRIDE".to_string(),
                    message: format!(
                        "Highlight override for '{}' exceeds 600 characters ({} chars). Shorten the tailored bullet to 600 characters or fewer.",
                        hl_id,
                        trimmed.chars().count()
                    ),
                    path: override_path,
                });
            }
        }
    }

    // Check skills
    for (skill_idx, s_id) in selection.skill_ids.iter().enumerate() {
        let skill_path = format!("/skill_ids/{skill_idx}");

        // Check duplicate skill ID
        if let Some(prev_path) = seen_ids.get(s_id) {
            errors.push(ValidationError {
                code: "DUPLICATE_ID".to_string(),
                message: format!(
                    "Duplicate ID '{}' found at '{}' and '{}'. Each ID may only appear once in a selection.",
                    s_id, prev_path, skill_path
                ),
                path: skill_path.clone(),
            });
        } else {
            seen_ids.insert(s_id.clone(), skill_path.clone());
        }

        // Check unknown skill ID
        if !skill_ids.contains(s_id.as_str()) {
            errors.push(ValidationError {
                code: "UNKNOWN_ID".to_string(),
                message: format!(
                    "Unknown skill ID '{}'. Only use skill IDs returned by get_profile.",
                    s_id
                ),
                path: skill_path.clone(),
            });
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // Warnings collection
    let mut warnings: Vec<Warning> = Vec::new();

    // VAL-7: Empty entry warning
    for sel_entry in &selection.entries {
        if sel_entry.highlight_ids.is_empty() {
            if let Some(e) = entry_map.get(sel_entry.entry_id.as_str()) {
                let has_desc = e
                    .entry
                    .description
                    .as_deref()
                    .map(|d| !d.trim().is_empty())
                    .unwrap_or(false);
                if !has_desc {
                    warnings.push(Warning {
                        code: "EMPTY_ENTRY".to_string(),
                        message: format!(
                            "Entry '{}' ('{}') has zero highlights and no description.",
                            sel_entry.entry_id, e.entry.title
                        ),
                    });
                }
            }
        }
    }

    // VAL-5: Unsourced number warning
    let mut vault_numbers: HashSet<String> = HashSet::new();
    for text in snapshot.all_vault_text() {
        for num in extract_numbers(&text) {
            vault_numbers.insert(num.to_lowercase());
            vault_numbers.insert(normalize_number(&num));
        }
    }

    let mut check_field_numbers = |text: &str, field_name: &str| {
        let mut seen_in_field = HashSet::new();
        for num in extract_numbers(text) {
            let normalized = normalize_number(&num);
            let raw_lower = num.to_lowercase();
            if !vault_numbers.contains(&normalized)
                && !vault_numbers.contains(&raw_lower)
                && seen_in_field.insert(normalized)
            {
                warnings.push(Warning {
                    code: "UNSOURCED_NUMBER".to_string(),
                    message: format!(
                        "Number '{num}' in {field_name} appears nowhere in the vault text. Sourced facts must come directly from the vault.",
                    ),
                });
            }
        }
    };

    check_field_numbers(&selection.summary, "summary");
    check_field_numbers(&selection.email.subject, "email.subject");
    check_field_numbers(&selection.email.body, "email.body");

    // D-037 / VAL-5: scan all tailored highlight overrides for unsourced numbers
    for (entry_idx, sel_entry) in selection.entries.iter().enumerate() {
        for (hl_id, override_text) in &sel_entry.highlight_overrides {
            let field_name = format!("entries[{entry_idx}].highlight_overrides[{hl_id}]");
            check_field_numbers(override_text, &field_name);
        }
    }

    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Entry, EntryKind, Highlight, Profile, ProfileLink, Skill};
    use crate::selection::parse_selection_from_str;
    use crate::snapshot::{EntryWithHighlights, SnapshotHighlight, VaultSnapshot};
    use proptest::prelude::*;

    fn sample_snapshot() -> VaultSnapshot {
        VaultSnapshot {
            profile: Some(Profile {
                id: 1,
                full_name: "Alex Mercer".into(),
                email: "alex.mercer@example.com".into(),
                phone: Some("+1 555 019 2834".into()),
                location: Some("San Francisco, CA".into()),
                headline: Some("Distributed Systems Engineer".into()),
                updated_at: "2026-01-01T00:00:00Z".into(),
            }),
            links: vec![
                ProfileLink {
                    id: "link-1".into(),
                    label: "GitHub".into(),
                    url: "https://github.com/alexmercer".into(),
                    sort_order: 0,
                },
                ProfileLink {
                    id: "link-2".into(),
                    label: "LinkedIn".into(),
                    url: "https://www.linkedin.com/in/alexmercer".into(),
                    sort_order: 1,
                },
            ],
            skills: vec![
                Skill {
                    id: "019335a0-3000-7000-8000-000000000001".into(),
                    name: "Rust".into(),
                    category: Some("Languages".into()),
                    sort_order: 0,
                },
                Skill {
                    id: "019335a0-3000-7000-8000-000000000002".into(),
                    name: "SQLite".into(),
                    category: Some("Databases".into()),
                    sort_order: 1,
                },
            ],
            tags: vec![],
            entries: vec![
                EntryWithHighlights {
                    entry: Entry {
                        id: "019335a0-1000-7000-8000-000000000001".into(),
                        kind: EntryKind::Experience,
                        title: "Senior Systems Engineer".into(),
                        organisation: Some("Acme Cloud".into()),
                        location: Some("San Francisco, CA".into()),
                        url: None,
                        description: None,
                        start_month: Some("2023-01".into()),
                        end_month: Some("2025-06".into()),
                        sort_order: 0,
                        archived_at: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                    },
                    tags: vec![],
                    highlights: vec![
                        SnapshotHighlight {
                            highlight: Highlight {
                                id: "019335a0-1000-7000-8000-000000000002".into(),
                                entry_id: "019335a0-1000-7000-8000-000000000001".into(),
                                body: "Designed a multi-raft storage engine in Rust that improved tail latency by 45%.".into(),
                                sort_order: 0,
                                archived_at: None,
                                updated_at: "2026-01-01T00:00:00Z".into(),
                            },
                            tags: vec![],
                        },
                        SnapshotHighlight {
                            highlight: Highlight {
                                id: "019335a0-1000-7000-8000-000000000003".into(),
                                entry_id: "019335a0-1000-7000-8000-000000000001".into(),
                                body: "Automated chaos engineering pipeline reducing production incidents by 30%.".into(),
                                sort_order: 1,
                                archived_at: None,
                                updated_at: "2026-01-01T00:00:00Z".into(),
                            },
                            tags: vec![],
                        },
                    ],
                },
                EntryWithHighlights {
                    entry: Entry {
                        id: "019335a0-2000-7000-8000-000000000001".into(),
                        kind: EntryKind::Education,
                        title: "B.S. in Computer Science".into(),
                        organisation: Some("University of California, Berkeley".into()),
                        location: Some("Berkeley, CA".into()),
                        url: None,
                        description: None,
                        start_month: Some("2018-08".into()),
                        end_month: Some("2022-05".into()),
                        sort_order: 0,
                        archived_at: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                    },
                    tags: vec![],
                    highlights: vec![
                        SnapshotHighlight {
                            highlight: Highlight {
                                id: "019335a0-2000-7000-8000-000000000002".into(),
                                entry_id: "019335a0-2000-7000-8000-000000000001".into(),
                                body: "Published undergraduate paper on gossip protocols in peer-to-peer networks.".into(),
                                sort_order: 0,
                                archived_at: None,
                                updated_at: "2026-01-01T00:00:00Z".into(),
                            },
                            tags: vec![],
                        },
                    ],
                },
            ],
        }
    }

    fn sample_selection() -> Selection {
        let sel_str = include_str!("../../../tests/fixtures/selection/full.json");
        parse_selection_from_str(sel_str).unwrap()
    }

    #[test]
    fn test_valid_selection_passes_val_1_to_val_5_and_val_7() {
        let snapshot = sample_snapshot();
        let selection = sample_selection();

        let res = validate(&selection, &snapshot);
        assert!(res.is_ok(), "Validation should succeed: {:?}", res.err());
        let warnings = res.unwrap();
        assert!(
            warnings.is_empty(),
            "Expected zero warnings for full fixture, got {:?}",
            warnings
        );
    }

    #[test]
    fn test_val_1_schema_failure() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        selection.summary = "".to_string(); // schema minLength: 1

        let res = validate(&selection, &snapshot);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_val_2_unknown_entry_id() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        selection.entries[0].entry_id = "019335a0-9999-7000-8000-000000000001".to_string();

        let res = validate(&selection, &snapshot);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.code == "UNKNOWN_ID" && e.path == "/entries/0/entry_id"));
    }

    #[test]
    fn test_val_2_unknown_highlight_id() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        selection.entries[0].highlight_ids[0] = "019335a0-9999-7000-8000-000000000002".to_string();

        let res = validate(&selection, &snapshot);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.code == "UNKNOWN_ID" && e.path == "/entries/0/highlight_ids/0"));
    }

    #[test]
    fn test_val_2_unknown_skill_id() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        selection.skill_ids[0] = "019335a0-9999-7000-8000-000000000003".to_string();

        let res = validate(&selection, &snapshot);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs
            .iter()
            .any(|e| e.code == "UNKNOWN_ID" && e.path == "/skill_ids/0"));
    }

    #[test]
    fn test_val_3_wrong_entry_highlight() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        // Move highlight from entry 1 to entry 0
        let hl_from_entry_1 = selection.entries[1].highlight_ids[0].clone();
        selection.entries[0].highlight_ids.push(hl_from_entry_1);

        let res = validate(&selection, &snapshot);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "WRONG_ENTRY"));
    }

    #[test]
    fn test_val_4_duplicate_id() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        // Duplicate highlight in same entry
        let hl_0 = selection.entries[0].highlight_ids[0].clone();
        selection.entries[0].highlight_ids.push(hl_0);

        let res = validate(&selection, &snapshot);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "DUPLICATE_ID"));
    }

    #[test]
    fn test_val_5_unsourced_number_warning() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        selection.summary = "Increased throughput by 87% with 999 nodes.".to_string();

        let res = validate(&selection, &snapshot);
        assert!(res.is_ok());
        let warnings = res.unwrap();
        assert!(warnings
            .iter()
            .any(|w| w.code == "UNSOURCED_NUMBER" && w.message.contains("87%")));
        assert!(warnings
            .iter()
            .any(|w| w.code == "UNSOURCED_NUMBER" && w.message.contains("999")));
    }

    #[test]
    fn test_val_5_extract_numbers_touching_letters() {
        assert_eq!(extract_numbers("Q3 results"), vec!["3"]);
        assert_eq!(extract_numbers("p99 at 50ms"), vec!["99", "50"]);
        assert_eq!(
            extract_numbers("10TB and 2.5bn and 3x"),
            vec!["10", "2.5bn", "3x"]
        );
        assert_eq!(
            extract_numbers("40% off, 1,200 users, 5k"),
            vec!["40%", "1,200", "5k"]
        );
        assert_eq!(extract_numbers("no numbers here"), Vec::<String>::new());
    }

    #[test]
    fn test_val_5_number_touching_letters_is_flagged_when_unsourced() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        selection.summary = "Cut p99 latency to 37ms in Q4.".to_string();

        let warnings = validate(&selection, &snapshot).expect("warnings only");
        for n in ["99", "37", "4"] {
            assert!(
                warnings.iter().any(|w| w.code == "UNSOURCED_NUMBER"
                    && w.message.contains(&format!("Number '{n}'"))),
                "expected UNSOURCED_NUMBER for {n}, got {warnings:?}"
            );
        }
    }

    #[test]
    fn test_val_5_thousands_separator_matching() {
        let mut snapshot = sample_snapshot();
        // Add a highlight with 1,200 in the vault
        snapshot.entries[0].highlights[0].highlight.body =
            "Managed 1,200 servers globally.".to_string();

        let mut selection = sample_selection();
        // Selection uses 1200 without comma
        selection.summary = "Managed 1200 servers globally.".to_string();

        let res = validate(&selection, &snapshot);
        assert!(res.is_ok());
        let warnings = res.unwrap();
        assert!(
            !warnings.iter().any(|w| w.code == "UNSOURCED_NUMBER"),
            "1200 should match 1,200 ignoring thousands separators, got warnings: {:?}",
            warnings
        );
    }

    #[test]
    fn test_val_7_empty_entry_warning() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        // Entry 1 has no description in sample fixture, clear its highlights
        selection.entries[1].highlight_ids.clear();

        let res = validate(&selection, &snapshot);
        assert!(res.is_ok());
        let warnings = res.unwrap();
        assert!(warnings.iter().any(|w| w.code == "EMPTY_ENTRY"));
    }

    #[test]
    fn test_d_037_valid_highlight_override_passes() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        let hl_id = selection.entries[0].highlight_ids[0].clone();
        selection.entries[0].highlight_overrides.insert(
            hl_id,
            "Built a Rust multi-raft storage engine, cutting tail latency by 45%.".to_string(),
        );

        let warnings = validate(&selection, &snapshot).expect("valid override should pass");
        assert!(
            warnings.is_empty(),
            "expected no warnings, got {warnings:?}"
        );
    }

    #[test]
    fn test_d_037_override_for_unselected_highlight_fails() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        selection.entries[0].highlight_overrides.insert(
            "019335a0-9999-7000-8000-000000000099".to_string(),
            "Tailored text for an unselected highlight.".to_string(),
        );

        let errs = validate(&selection, &snapshot).expect_err("unselected override must fail");
        assert!(errs.iter().any(|e| e.code == "INVALID_OVERRIDE"
            && e.path == "/entries/0/highlight_overrides/019335a0-9999-7000-8000-000000000099"));
    }

    #[test]
    fn test_d_037_whitespace_or_too_long_override_fails() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        let hl_id = selection.entries[0].highlight_ids[0].clone();
        selection.entries[0]
            .highlight_overrides
            .insert(hl_id.clone(), "   \t\n  ".to_string());

        let errs = validate(&selection, &snapshot).expect_err("whitespace override must fail");
        assert!(errs.iter().any(|e| e.code == "INVALID_OVERRIDE"));

        selection.entries[0]
            .highlight_overrides
            .insert(hl_id, "x".repeat(601));
        let errs_long = validate(&selection, &snapshot).expect_err("too-long override must fail");
        assert!(errs_long
            .iter()
            .any(|e| e.code == "INVALID_OVERRIDE" || e.code == "SCHEMA"));
    }

    #[test]
    fn test_d_037_val_5_unsourced_number_in_highlight_override_warns() {
        let snapshot = sample_snapshot();
        let mut selection = sample_selection();
        let hl_id = selection.entries[0].highlight_ids[0].clone();
        selection.entries[0].highlight_overrides.insert(
            hl_id.clone(),
            "Designed a Rust storage engine reducing tail latency by 92%.".to_string(),
        );

        let warnings = validate(&selection, &snapshot).expect("VAL-5 is a warning");
        assert!(warnings.iter().any(|w| {
            w.code == "UNSOURCED_NUMBER" && w.message.contains("92%") && w.message.contains(&hl_id)
        }));
    }

    // Property-based test for VAL-5
    proptest! {
        #[test]
        fn prop_unsourced_number_always_warns(
            n in 100_000u32..999_999u32,
            suffix in prop_oneof![Just("%"), Just("k"), Just("m"), Just("bn"), Just("x"), Just("")]
        ) {
            let snapshot = sample_snapshot();
            let mut selection = sample_selection();

            let target_num = format!("{n}{suffix}");
            selection.summary = format!("Engineered system handling {target_num} requests.");

            let res = validate(&selection, &snapshot);
            prop_assert!(res.is_ok());
            let warnings = res.unwrap();

            let vault_has = snapshot.all_vault_text().iter().any(|t| t.contains(&n.to_string()));
            let warned = warnings.iter().any(|w| w.code == "UNSOURCED_NUMBER" && w.message.contains(&target_num));

            if !vault_has {
                prop_assert!(warned, "Expected UNSOURCED_NUMBER warning for number absent from vault: {}", target_num);
            }
        }
    }
}
