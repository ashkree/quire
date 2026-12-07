//! CV selection resolution into a render-ready ResolvedCv (SPEC 8.2, RESOLVE-1..6).

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::models::EntryKind;
use crate::selection::Selection;
use crate::snapshot::VaultSnapshot;

/// A profile link with label and URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedProfileLink {
    pub label: String,
    pub url: String,
}

/// Resolved candidate profile matching SPEC 8.2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedProfile {
    pub full_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub location: Option<String>,
    pub headline: Option<String>,
    pub links: Vec<ResolvedProfileLink>,
}

/// A resolved entry with formatted dates and ordered highlights (verbatim or anchored overrides per D-037).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedEntry {
    pub title: String,
    pub organisation: Option<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub dates: Option<String>,
    pub description: Option<String>,
    pub highlights: Vec<String>,
}

/// A section containing ordered entries of a specific kind (RESOLVE-1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedSection {
    pub kind: String,
    pub title: String,
    pub entries: Vec<ResolvedEntry>,
}

/// A group of skill names sharing a category (RESOLVE-5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedSkillGroup {
    pub category: Option<String>,
    pub names: Vec<String>,
}

/// Complete resolved CV ready for Typst rendering (SPEC 8.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCv {
    pub profile: ResolvedProfile,
    pub summary: String,
    pub sections: Vec<ResolvedSection>,
    pub skills: Vec<ResolvedSkillGroup>,
}

/// Format a `YYYY-MM` month string as `Mon YYYY` using English abbreviations (RESOLVE-4).
pub fn format_month_label(month: &str) -> Option<String> {
    if month.len() != 7 || month.as_bytes().get(4) != Some(&b'-') {
        return None;
    }
    let year = &month[0..4];
    let mon = match &month[5..7] {
        "01" => "Jan",
        "02" => "Feb",
        "03" => "Mar",
        "04" => "Apr",
        "05" => "May",
        "06" => "Jun",
        "07" => "Jul",
        "08" => "Aug",
        "09" => "Sep",
        "10" => "Oct",
        "11" => "Nov",
        "12" => "Dec",
        _ => return None,
    };
    Some(format!("{mon} {year}"))
}

/// Format dates for an entry matching RESOLVE-4.
/// - `Mon YYYY – Mon YYYY`
/// - `Mon YYYY – Present` (current roles)
/// - `Mon YYYY` (single-month or certifications)
pub fn format_entry_dates(
    kind: EntryKind,
    start_month: Option<&str>,
    end_month: Option<&str>,
) -> Option<String> {
    match (start_month, end_month) {
        (Some(start), Some(end)) => {
            let start_lbl = format_month_label(start)?;
            let end_lbl = format_month_label(end)?;
            if start == end {
                Some(start_lbl)
            } else {
                Some(format!("{start_lbl} \u{2013} {end_lbl}"))
            }
        }
        (Some(start), None) => {
            let start_lbl = format_month_label(start)?;
            // D-023: a certification is an award date, not a span.
            if kind == EntryKind::Certification {
                Some(start_lbl)
            } else {
                Some(format!("{start_lbl} \u{2013} Present"))
            }
        }
        (None, Some(end)) => format_month_label(end),
        (None, None) => None,
    }
}

/// Resolve a `Selection` against a `VaultSnapshot` to produce a `ResolvedCv` (SPEC 8.2).
pub fn resolve(selection: &Selection, snapshot: &VaultSnapshot) -> ResolvedCv {
    // 1. Resolve Profile
    let profile = if let Some(p) = &snapshot.profile {
        ResolvedProfile {
            full_name: p.full_name.clone(),
            email: p.email.clone(),
            phone: p.phone.clone(),
            location: p.location.clone(),
            headline: p.headline.clone(),
            links: snapshot
                .links
                .iter()
                .map(|l| ResolvedProfileLink {
                    label: l.label.clone(),
                    url: l.url.clone(),
                })
                .collect(),
        }
    } else {
        ResolvedProfile {
            full_name: String::new(),
            email: String::new(),
            phone: None,
            location: None,
            headline: None,
            links: Vec::new(),
        }
    };

    // 2. Index selected entries by kind
    // Keep map of entry_id -> SelectionEntry preserving selection order and highlight overrides (D-037)
    let selected_entry_map: HashMap<&str, &crate::selection::SelectionEntry> = selection
        .entries
        .iter()
        .map(|e| (e.entry_id.as_str(), e))
        .collect();

    // Group selected entries from the snapshot by kind
    let mut entries_by_kind: HashMap<EntryKind, Vec<ResolvedEntry>> = HashMap::new();

    // Map of entries present in selection
    let mut selected_snapshot_entries = Vec::new();
    for sel_entry in &selection.entries {
        if let Some(entry_with_hls) = snapshot.get_entry(&sel_entry.entry_id) {
            selected_snapshot_entries.push(entry_with_hls);
        }
    }

    // RESOLVE-1: Ordered kinds
    let kinds = [
        (EntryKind::Experience, "experience", "Experience"),
        (EntryKind::Project, "project", "Projects"),
        (EntryKind::Education, "education", "Education"),
        (EntryKind::Certification, "certification", "Certifications"),
    ];

    for (kind, _, _) in kinds {
        // Collect entries matching this kind
        let mut kind_entries: Vec<&_> = selected_snapshot_entries
            .iter()
            .copied()
            .filter(|e| e.entry.kind == kind)
            .collect();

        // RESOLVE-2: Sort entries: current first, then end_month desc, start_month desc, sort_order asc
        kind_entries.sort_by_key(|e| {
            let is_current = e.entry.end_month.is_none() && e.entry.start_month.is_some();
            (
                !is_current,
                Reverse(e.entry.end_month.as_deref()),
                Reverse(e.entry.start_month.as_deref()),
                e.entry.sort_order,
                &e.entry.id,
            )
        });

        let mut resolved_entries = Vec::with_capacity(kind_entries.len());
        for e in kind_entries {
            // RESOLVE-3: Order highlights exactly as listed in selection; apply anchored overrides (D-037)
            let mut highlights = Vec::new();
            if let Some(sel_entry) = selected_entry_map.get(e.entry.id.as_str()) {
                highlights.reserve(sel_entry.highlight_ids.len());
                for hl_id in &sel_entry.highlight_ids {
                    if let Some(hl) = e
                        .highlights
                        .iter()
                        .find(|h| h.highlight.id == hl_id.as_str())
                    {
                        let text = sel_entry
                            .highlight_overrides
                            .get(hl_id)
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| hl.highlight.body.clone());
                        highlights.push(text);
                    }
                }
            }

            let dates = format_entry_dates(
                e.entry.kind,
                e.entry.start_month.as_deref(),
                e.entry.end_month.as_deref(),
            );

            resolved_entries.push(ResolvedEntry {
                title: e.entry.title.clone(),
                organisation: e.entry.organisation.clone(),
                location: e.entry.location.clone(),
                url: e.entry.url.clone(),
                dates,
                description: e.entry.description.clone(),
                highlights,
            });
        }

        if !resolved_entries.is_empty() {
            entries_by_kind.insert(kind, resolved_entries);
        }
    }

    // Assemble sections in strict order: experience, project, education, certification (RESOLVE-1)
    let mut sections = Vec::new();
    for (kind, kind_str, title_str) in kinds {
        if let Some(entries) = entries_by_kind.remove(&kind) {
            sections.push(ResolvedSection {
                kind: kind_str.to_string(),
                title: title_str.to_string(),
                entries,
            });
        }
    }

    // 3. RESOLVE-5: Group skills by category in first-seen selection order
    let mut seen_categories = Vec::new();
    let mut category_set = HashSet::new();
    let mut categorized_skills: HashMap<String, Vec<String>> = HashMap::new();
    let mut uncategorized_skills = Vec::new();

    for skill_id in &selection.skill_ids {
        if let Some(skill) = snapshot.get_skill(skill_id) {
            if let Some(cat) = &skill.category {
                if category_set.insert(cat.clone()) {
                    seen_categories.push(cat.clone());
                }
                categorized_skills
                    .entry(cat.clone())
                    .or_default()
                    .push(skill.name.clone());
            } else {
                uncategorized_skills.push(skill.name.clone());
            }
        }
    }

    let mut skill_groups = Vec::new();
    for cat in seen_categories {
        if let Some(names) = categorized_skills.remove(&cat) {
            skill_groups.push(ResolvedSkillGroup {
                category: Some(cat),
                names,
            });
        }
    }
    if !uncategorized_skills.is_empty() {
        skill_groups.push(ResolvedSkillGroup {
            category: None,
            names: uncategorized_skills,
        });
    }

    ResolvedCv {
        profile,
        summary: selection.summary.clone(),
        sections,
        skills: skill_groups,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Entry, Highlight, Profile, ProfileLink, Skill};
    use crate::selection::{SelectionEmail, SelectionEntry};
    use crate::snapshot::{EntryWithHighlights, SnapshotHighlight};

    fn make_test_snapshot() -> VaultSnapshot {
        VaultSnapshot {
            profile: Some(Profile {
                id: 1,
                full_name: "Jane Doe".into(),
                email: "jane@example.com".into(),
                phone: Some("+971 50 000 0000".into()),
                location: Some("Dubai, UAE".into()),
                headline: Some("Risk Analyst".into()),
                updated_at: "2026-01-01T00:00:00Z".into(),
            }),
            links: vec![ProfileLink {
                id: "link-1".into(),
                label: "LinkedIn".into(),
                url: "https://linkedin.com/in/janedoe".into(),
                sort_order: 0,
            }],
            skills: vec![
                Skill {
                    id: "sk-1".into(),
                    name: "Excel".into(),
                    category: Some("Tools".into()),
                    sort_order: 0,
                },
                Skill {
                    id: "sk-2".into(),
                    name: "Python".into(),
                    category: Some("Programming".into()),
                    sort_order: 1,
                },
                Skill {
                    id: "sk-3".into(),
                    name: "Financial Modeling".into(),
                    category: Some("Tools".into()),
                    sort_order: 2,
                },
                Skill {
                    id: "sk-4".into(),
                    name: "Critical Thinking".into(),
                    category: None,
                    sort_order: 3,
                },
            ],
            tags: vec![],
            entries: vec![
                EntryWithHighlights {
                    entry: Entry {
                        id: "ent-cert-1".into(),
                        kind: EntryKind::Certification,
                        title: "FRM Certified".into(),
                        organisation: Some("GARP".into()),
                        location: None,
                        url: None,
                        description: None,
                        start_month: Some("2024-05".into()),
                        end_month: None,
                        sort_order: 0,
                        archived_at: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                    },
                    tags: vec![],
                    highlights: vec![],
                },
                EntryWithHighlights {
                    entry: Entry {
                        id: "ent-exp-past".into(),
                        kind: EntryKind::Experience,
                        title: "Risk Analyst".into(),
                        organisation: Some("Global Bank".into()),
                        location: Some("Dubai".into()),
                        url: None,
                        description: None,
                        start_month: Some("2023-01".into()),
                        end_month: Some("2024-01".into()),
                        sort_order: 1,
                        archived_at: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                    },
                    tags: vec![],
                    highlights: vec![
                        SnapshotHighlight {
                            highlight: Highlight {
                                id: "hl-1".into(),
                                entry_id: "ent-exp-past".into(),
                                body: "Automated VaR calculation in Python".into(),
                                sort_order: 0,
                                archived_at: None,
                                updated_at: "2026-01-01T00:00:00Z".into(),
                            },
                            tags: vec![],
                        },
                        SnapshotHighlight {
                            highlight: Highlight {
                                id: "hl-2".into(),
                                entry_id: "ent-exp-past".into(),
                                body: "Audited credit risk models".into(),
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
                        id: "ent-exp-curr".into(),
                        kind: EntryKind::Experience,
                        title: "Senior Risk Analyst".into(),
                        organisation: Some("Apex Capital".into()),
                        location: Some("Dubai".into()),
                        url: None,
                        description: None,
                        start_month: Some("2024-02".into()),
                        end_month: None,
                        sort_order: 0,
                        archived_at: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                    },
                    tags: vec![],
                    highlights: vec![SnapshotHighlight {
                        highlight: Highlight {
                            id: "hl-3".into(),
                            entry_id: "ent-exp-curr".into(),
                            body: "Led risk stress testing framework".into(),
                            sort_order: 0,
                            archived_at: None,
                            updated_at: "2026-01-01T00:00:00Z".into(),
                        },
                        tags: vec![],
                    }],
                },
                EntryWithHighlights {
                    entry: Entry {
                        id: "ent-edu-1".into(),
                        kind: EntryKind::Education,
                        title: "B.S. in Economics".into(),
                        organisation: Some("National University".into()),
                        location: Some("Abu Dhabi".into()),
                        url: None,
                        description: None,
                        start_month: Some("2018-09".into()),
                        end_month: Some("2022-06".into()),
                        sort_order: 0,
                        archived_at: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                    },
                    tags: vec![],
                    highlights: vec![],
                },
            ],
        }
    }

    #[test]
    fn test_resolve_rule_1_section_ordering_and_omits_empty() {
        let snapshot = make_test_snapshot();

        // Selection with only certification and experience (no project or education)
        let selection = Selection {
            summary: "Experienced risk professional.".into(),
            entries: vec![
                SelectionEntry {
                    entry_id: "ent-cert-1".into(),
                    highlight_ids: vec![],
                    ..Default::default()
                },
                SelectionEntry {
                    entry_id: "ent-exp-past".into(),
                    highlight_ids: vec!["hl-1".into()],
                    ..Default::default()
                },
            ],
            skill_ids: vec!["sk-1".into()],
            email: SelectionEmail {
                subject: "Application".into(),
                body: "Hello".into(),
            },
        };

        let resolved = resolve(&selection, &snapshot);

        // RESOLVE-1: Sections appear in strict order: experience, project, education, certification.
        // Empty sections (project, education) are omitted!
        assert_eq!(resolved.sections.len(), 2);
        assert_eq!(resolved.sections[0].kind, "experience");
        assert_eq!(resolved.sections[0].title, "Experience");
        assert_eq!(resolved.sections[1].kind, "certification");
        assert_eq!(resolved.sections[1].title, "Certifications");
    }

    #[test]
    fn test_resolve_rule_2_entries_ordered_current_first_then_date() {
        let snapshot = make_test_snapshot();

        // Selection gives past experience before current experience
        let selection = Selection {
            summary: "Summary".into(),
            entries: vec![
                SelectionEntry {
                    entry_id: "ent-exp-past".into(),
                    highlight_ids: vec![],
                    ..Default::default()
                },
                SelectionEntry {
                    entry_id: "ent-exp-curr".into(),
                    highlight_ids: vec![],
                    ..Default::default()
                },
            ],
            skill_ids: vec![],
            email: SelectionEmail {
                subject: "Subj".into(),
                body: "Body".into(),
            },
        };

        let resolved = resolve(&selection, &snapshot);

        // RESOLVE-2: Current role (ent-exp-curr) must come first despite selection order
        assert_eq!(resolved.sections[0].entries.len(), 2);
        assert_eq!(resolved.sections[0].entries[0].title, "Senior Risk Analyst");
        assert_eq!(resolved.sections[0].entries[1].title, "Risk Analyst");
    }

    #[test]
    fn test_resolve_rule_3_highlights_preserve_selection_order() {
        let snapshot = make_test_snapshot();

        // Selection lists hl-2 before hl-1
        let selection = Selection {
            summary: "Summary".into(),
            entries: vec![SelectionEntry {
                entry_id: "ent-exp-past".into(),
                highlight_ids: vec!["hl-2".into(), "hl-1".into()],
                ..Default::default()
            }],
            skill_ids: vec![],
            email: SelectionEmail {
                subject: "Subj".into(),
                body: "Body".into(),
            },
        };

        let resolved = resolve(&selection, &snapshot);

        // RESOLVE-3: Highlights keep selection order
        let highlights = &resolved.sections[0].entries[0].highlights;
        assert_eq!(highlights.len(), 2);
        assert_eq!(highlights[0], "Audited credit risk models");
        assert_eq!(highlights[1], "Automated VaR calculation in Python");
    }

    #[test]
    fn test_resolve_rule_4_date_formatting() {
        let snapshot = make_test_snapshot();

        let selection = Selection {
            summary: "Summary".into(),
            entries: vec![
                SelectionEntry {
                    entry_id: "ent-exp-curr".into(),
                    highlight_ids: vec![],
                    ..Default::default()
                },
                SelectionEntry {
                    entry_id: "ent-exp-past".into(),
                    highlight_ids: vec![],
                    ..Default::default()
                },
                SelectionEntry {
                    entry_id: "ent-cert-1".into(),
                    highlight_ids: vec![],
                    ..Default::default()
                },
                SelectionEntry {
                    entry_id: "ent-edu-1".into(),
                    highlight_ids: vec![],
                    ..Default::default()
                },
            ],
            skill_ids: vec![],
            email: SelectionEmail {
                subject: "Subj".into(),
                body: "Body".into(),
            },
        };

        let resolved = resolve(&selection, &snapshot);

        // Experience: current role has "Feb 2024 – Present"
        assert_eq!(
            resolved.sections[0].entries[0].dates.as_deref(),
            Some("Feb 2024 \u{2013} Present")
        );
        // Experience: past role has "Jan 2023 – Jan 2024"
        assert_eq!(
            resolved.sections[0].entries[1].dates.as_deref(),
            Some("Jan 2023 \u{2013} Jan 2024")
        );
        // Education: "Sep 2018 – Jun 2022"
        assert_eq!(
            resolved.sections[1].entries[0].dates.as_deref(),
            Some("Sep 2018 \u{2013} Jun 2022")
        );
        // Certification: single month "May 2024"
        assert_eq!(
            resolved.sections[2].entries[0].dates.as_deref(),
            Some("May 2024")
        );
    }

    #[test]
    fn test_resolve_rule_5_skills_grouping_and_null_category_last() {
        let snapshot = make_test_snapshot();

        // Selection order: sk-4 (None category), sk-2 (Programming), sk-1 (Tools), sk-3 (Tools)
        let selection = Selection {
            summary: "Summary".into(),
            entries: vec![],
            skill_ids: vec!["sk-4".into(), "sk-2".into(), "sk-1".into(), "sk-3".into()],
            email: SelectionEmail {
                subject: "Subj".into(),
                body: "Body".into(),
            },
        };

        let resolved = resolve(&selection, &snapshot);

        // RESOLVE-5: Programming is first seen, then Tools, and null category is placed last!
        assert_eq!(resolved.skills.len(), 3);
        assert_eq!(resolved.skills[0].category.as_deref(), Some("Programming"));
        assert_eq!(resolved.skills[0].names, vec!["Python"]);

        assert_eq!(resolved.skills[1].category.as_deref(), Some("Tools"));
        assert_eq!(
            resolved.skills[1].names,
            vec!["Excel", "Financial Modeling"]
        );

        assert_eq!(resolved.skills[2].category, None);
        assert_eq!(resolved.skills[2].names, vec!["Critical Thinking"]);
    }

    #[test]
    fn test_resolve_rule_6_absent_optional_fields_serialize_as_null() {
        let snapshot = make_test_snapshot();

        let selection = Selection {
            summary: "Summary".into(),
            entries: vec![SelectionEntry {
                entry_id: "ent-cert-1".into(), // has no location, url, description
                highlight_ids: vec![],
                ..Default::default()
            }],
            skill_ids: vec!["sk-4".into()], // has no category
            email: SelectionEmail {
                subject: "Subj".into(),
                body: "Body".into(),
            },
        };

        let resolved = resolve(&selection, &snapshot);
        let json_str = serde_json::to_string_pretty(&resolved).expect("json serialize");

        // RESOLVE-6: Assert that absent optional fields serialize as null, never empty strings
        let val: serde_json::Value = serde_json::from_str(&json_str).expect("parse json");
        let entry_json = &val["sections"][0]["entries"][0];
        assert!(entry_json["location"].is_null());
        assert!(entry_json["url"].is_null());
        assert!(entry_json["description"].is_null());

        let skill_json = &val["skills"][0];
        assert!(skill_json["category"].is_null());
    }

    #[test]
    fn test_generate_and_verify_all_fixtures() {
        use std::path::Path;

        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = manifest_dir.parent().unwrap().parent().unwrap();
        let fixtures_dir = root.join("tests").join("fixtures");

        let selection_dir = fixtures_dir.join("selection");
        let resolved_dir = fixtures_dir.join("resolved");
        std::fs::create_dir_all(&selection_dir).unwrap();
        std::fs::create_dir_all(&resolved_dir).unwrap();

        // 1. FULL FIXTURE
        let full_snapshot = VaultSnapshot {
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
        };

        let full_selection = Selection {
            summary: "Distributed systems engineer with deep expertise in consensus protocols, storage engines, and high-throughput services. Track record of improving latency by 45% and reducing production incidents.".into(),
            entries: vec![
                SelectionEntry {
                    entry_id: "019335a0-1000-7000-8000-000000000001".into(),
                    highlight_ids: vec![
                        "019335a0-1000-7000-8000-000000000002".into(),
                        "019335a0-1000-7000-8000-000000000003".into(),
                    ],
                    ..Default::default()
                },
                SelectionEntry {
                    entry_id: "019335a0-2000-7000-8000-000000000001".into(),
                    highlight_ids: vec![
                        "019335a0-2000-7000-8000-000000000002".into(),
                    ],
                    ..Default::default()
                },
            ],
            skill_ids: vec![
                "019335a0-3000-7000-8000-000000000001".into(),
                "019335a0-3000-7000-8000-000000000002".into(),
            ],
            email: SelectionEmail {
                subject: "Application for Distributed Systems Engineer - Alex Mercer".into(),
                body: "Dear Engineering Team,\n\nI am writing to express my strong interest in the Distributed Systems Engineer position. With my background in architecting consensus protocols and optimizing tail latency in Rust, I am confident I can make an immediate impact.\n\nBest regards,\nAlex Mercer".into(),
            },
        };

        let full_resolved = resolve(&full_selection, &full_snapshot);
        let full_sel_json = serde_json::to_string_pretty(&full_selection).unwrap() + "\n";
        let full_res_json = serde_json::to_string_pretty(&full_resolved).unwrap() + "\n";

        std::fs::write(selection_dir.join("full.json"), &full_sel_json).unwrap();
        std::fs::write(resolved_dir.join("full.json"), &full_res_json).unwrap();

        // 2. MINIMAL FIXTURE
        let minimal_snapshot = VaultSnapshot {
            profile: Some(Profile {
                id: 1,
                full_name: "Dev Minimal".into(),
                email: "dev@example.com".into(),
                phone: None,
                location: None,
                headline: None,
                updated_at: "2026-01-01T00:00:00Z".into(),
            }),
            links: vec![],
            skills: vec![Skill {
                id: "019335a0-5000-7000-8000-000000000001".into(),
                name: "Problem Solving".into(),
                category: None,
                sort_order: 0,
            }],
            tags: vec![],
            entries: vec![EntryWithHighlights {
                entry: Entry {
                    id: "019335a0-4000-7000-8000-000000000001".into(),
                    kind: EntryKind::Project,
                    title: "Minimal Project".into(),
                    organisation: None,
                    location: None,
                    url: None,
                    description: None,
                    start_month: None,
                    end_month: None,
                    sort_order: 0,
                    archived_at: None,
                    updated_at: "2026-01-01T00:00:00Z".into(),
                },
                tags: vec![],
                highlights: vec![],
            }],
        };

        let minimal_selection = Selection {
            summary: "Minimalist software developer.".into(),
            entries: vec![SelectionEntry {
                entry_id: "019335a0-4000-7000-8000-000000000001".into(),
                highlight_ids: vec![],
                ..Default::default()
            }],
            skill_ids: vec!["019335a0-5000-7000-8000-000000000001".into()],
            email: SelectionEmail {
                subject: "Inquiry".into(),
                body: "Hello".into(),
            },
        };

        let minimal_resolved = resolve(&minimal_selection, &minimal_snapshot);
        let min_sel_json = serde_json::to_string_pretty(&minimal_selection).unwrap() + "\n";
        let min_res_json = serde_json::to_string_pretty(&minimal_resolved).unwrap() + "\n";

        std::fs::write(selection_dir.join("minimal.json"), &min_sel_json).unwrap();
        std::fs::write(resolved_dir.join("minimal.json"), &min_res_json).unwrap();

        // 3. SPECIAL-CHARS FIXTURE
        // Tests the exact string: C# $2M R&D 50% *nix user@host a_b <tag> \
        let special_text = "C# $2M R&D 50% *nix user@host a_b <tag> \\";

        let special_snapshot = VaultSnapshot {
            profile: Some(Profile {
                id: 1,
                full_name: special_text.into(),
                email: "user@host".into(),
                phone: Some(special_text.into()),
                location: Some(special_text.into()),
                headline: Some(special_text.into()),
                updated_at: "2026-01-01T00:00:00Z".into(),
            }),
            links: vec![ProfileLink {
                id: "link-special".into(),
                label: special_text.into(),
                url: "https://example.com/user@host".into(),
                sort_order: 0,
            }],
            skills: vec![Skill {
                id: "019335a0-7000-7000-8000-000000000001".into(),
                name: special_text.into(),
                category: Some(special_text.into()),
                sort_order: 0,
            }],
            tags: vec![],
            entries: vec![EntryWithHighlights {
                entry: Entry {
                    id: "019335a0-6000-7000-8000-000000000001".into(),
                    kind: EntryKind::Experience,
                    title: special_text.into(),
                    organisation: Some(special_text.into()),
                    location: Some(special_text.into()),
                    url: Some("https://example.com/C#".into()),
                    description: Some(special_text.into()),
                    start_month: Some("2024-01".into()),
                    end_month: Some("2025-01".into()),
                    sort_order: 0,
                    archived_at: None,
                    updated_at: "2026-01-01T00:00:00Z".into(),
                },
                tags: vec![],
                highlights: vec![SnapshotHighlight {
                    highlight: Highlight {
                        id: "019335a0-6000-7000-8000-000000000002".into(),
                        entry_id: "019335a0-6000-7000-8000-000000000001".into(),
                        body: special_text.into(),
                        sort_order: 0,
                        archived_at: None,
                        updated_at: "2026-01-01T00:00:00Z".into(),
                    },
                    tags: vec![],
                }],
            }],
        };

        let special_selection = Selection {
            summary: special_text.into(),
            entries: vec![SelectionEntry {
                entry_id: "019335a0-6000-7000-8000-000000000001".into(),
                highlight_ids: vec!["019335a0-6000-7000-8000-000000000002".into()],
                ..Default::default()
            }],
            skill_ids: vec!["019335a0-7000-7000-8000-000000000001".into()],
            email: SelectionEmail {
                subject: special_text.into(),
                body: special_text.into(),
            },
        };

        let special_resolved = resolve(&special_selection, &special_snapshot);
        let special_sel_json = serde_json::to_string_pretty(&special_selection).unwrap() + "\n";
        let special_res_json = serde_json::to_string_pretty(&special_resolved).unwrap() + "\n";

        std::fs::write(selection_dir.join("special-chars.json"), &special_sel_json).unwrap();
        std::fs::write(resolved_dir.join("special-chars.json"), &special_res_json).unwrap();

        // 4. Assert all files read back cleanly and match resolve output
        let read_full_res: ResolvedCv = serde_json::from_str(&full_res_json).unwrap();
        assert_eq!(read_full_res, full_resolved);

        let read_min_res: ResolvedCv = serde_json::from_str(&min_res_json).unwrap();
        assert_eq!(read_min_res, minimal_resolved);

        let read_special_res: ResolvedCv = serde_json::from_str(&special_res_json).unwrap();
        assert_eq!(read_special_res, special_resolved);
    }

    #[test]
    fn test_resolve_applies_trimmed_highlight_overrides_and_falls_back_d_037() {
        let snapshot = make_test_snapshot();
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert(
            "hl-1".to_string(),
            "  Automated Python VaR pipelines for regulatory risk reporting  ".to_string(),
        );
        overrides.insert("hl-2".to_string(), "   ".to_string());

        let selection = Selection {
            summary: "Summary".into(),
            entries: vec![SelectionEntry {
                entry_id: "ent-exp-past".into(),
                highlight_ids: vec!["hl-1".into(), "hl-2".into()],
                highlight_overrides: overrides,
            }],
            skill_ids: vec![],
            email: SelectionEmail {
                subject: "Subj".into(),
                body: "Body".into(),
            },
        };

        let resolved = resolve(&selection, &snapshot);
        let highlights = &resolved.sections[0].entries[0].highlights;
        assert_eq!(highlights.len(), 2);
        assert_eq!(
            highlights[0],
            "Automated Python VaR pipelines for regulatory risk reporting"
        );
        assert_eq!(highlights[1], "Audited credit risk models");
    }
}
