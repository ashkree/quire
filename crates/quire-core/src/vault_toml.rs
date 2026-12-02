//! TOML import and export for Quire vault tables (SPEC 6, VAULT-1, VAULT-2, VAULT-3, VAULT-4).

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use toml::Spanned;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use crate::error::CoreError;
use crate::models::{
    new_id, normalize_slug, now_rfc3339, validate_month, validate_month_range, EntryKind, Profile,
};

// ---------------------------------------------------------------------------
// TOML Models matching SPEC 6
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlProfile {
    pub full_name: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headline: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlLink {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlTag {
    pub slug: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlSkill {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlEntryTag {
    pub slug: String,
    #[serde(default = "default_tag_weight")]
    pub weight: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
}

pub fn default_tag_weight() -> i64 {
    5
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlHighlightTag {
    pub slug: String,
    #[serde(default = "default_tag_weight")]
    pub weight: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlHighlight {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TomlHighlightTag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub kind: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organisation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TomlEntryTag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<TomlHighlight>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TomlVault {
    pub profile: TomlProfile,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<TomlLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TomlTag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<TomlSkill>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<TomlEntry>,
}

/// Summary returned upon successful vault import.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportSummary {
    pub profile_updated: bool,
    pub links_count: usize,
    pub tags_count: usize,
    pub skills_count: usize,
    pub entries_count: usize,
    pub highlights_count: usize,
}

// ---------------------------------------------------------------------------
// Spanned types for error location reporting (VAULT-2)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct SpannedVault {
    profile: Spanned<SpannedProfile>,
    #[serde(default)]
    links: Vec<Spanned<SpannedLink>>,
    #[serde(default)]
    tags: Vec<Spanned<SpannedTag>>,
    #[serde(default)]
    skills: Vec<Spanned<SpannedSkill>>,
    #[serde(default)]
    entries: Vec<Spanned<SpannedEntry>>,
}

#[derive(Debug, Deserialize)]
struct SpannedProfile {
    full_name: Spanned<String>,
    email: Spanned<String>,
    phone: Option<Spanned<String>>,
    location: Option<Spanned<String>>,
    headline: Option<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
struct SpannedLink {
    label: Spanned<String>,
    url: Spanned<String>,
}

#[derive(Debug, Deserialize)]
struct SpannedTag {
    slug: Spanned<String>,
    label: Spanned<String>,
}

#[derive(Debug, Deserialize)]
struct SpannedSkill {
    name: Spanned<String>,
    category: Option<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
struct SpannedEntryTag {
    slug: Spanned<String>,
    #[serde(default = "default_tag_weight")]
    weight: i64,
    rationale: Option<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
struct SpannedHighlightTag {
    slug: Spanned<String>,
    #[serde(default = "default_tag_weight")]
    weight: i64,
}

#[derive(Debug, Deserialize)]
struct SpannedHighlight {
    id: Option<Spanned<String>>,
    body: Spanned<String>,
    #[serde(default)]
    tags: Vec<Spanned<SpannedHighlightTag>>,
}

#[derive(Debug, Deserialize)]
struct SpannedEntry {
    id: Option<Spanned<String>>,
    kind: Spanned<String>,
    title: Spanned<String>,
    organisation: Option<Spanned<String>>,
    location: Option<Spanned<String>>,
    url: Option<Spanned<String>>,
    description: Option<Spanned<String>>,
    start: Option<Spanned<String>>,
    end: Option<Spanned<String>>,
    #[serde(default)]
    tags: Vec<Spanned<SpannedEntryTag>>,
    #[serde(default)]
    highlights: Vec<Spanned<SpannedHighlight>>,
}

/// Calculate 1-indexed (line, column) for a byte offset in `source`.
pub fn line_col(source: &str, byte_offset: usize) -> (usize, usize) {
    let mut line = 1;
    let mut col = 1;
    for (i, c) in source.char_indices() {
        if i >= byte_offset {
            break;
        }
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

#[derive(Debug, Clone)]
struct ParseIssue {
    line: usize,
    col: usize,
    message: String,
}

impl std::fmt::Display for ParseIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}, col {}: {}", self.line, self.col, self.message)
    }
}

// ---------------------------------------------------------------------------
// Validated in-memory structures for insertion
// ---------------------------------------------------------------------------

struct ValidatedProfile {
    full_name: String,
    email: String,
    phone: Option<String>,
    location: Option<String>,
    headline: Option<String>,
}

struct ValidatedLink {
    label: String,
    url: String,
}

struct ValidatedTag {
    norm_slug: String,
    label: String,
}

struct ValidatedSkill {
    name: String,
    category: Option<String>,
}

struct ValidatedEntryTag {
    norm_slug: String,
    weight: i64,
    rationale: Option<String>,
}

struct ValidatedHighlightTag {
    norm_slug: String,
    weight: i64,
}

struct ValidatedHighlight {
    id: Option<String>,
    body: String,
    tags: Vec<ValidatedHighlightTag>,
}

struct ValidatedEntry {
    id: Option<String>,
    kind: String,
    title: String,
    organisation: Option<String>,
    location: Option<String>,
    url: Option<String>,
    description: Option<String>,
    start: Option<String>,
    end: Option<String>,
    tags: Vec<ValidatedEntryTag>,
    highlights: Vec<ValidatedHighlight>,
}

struct ValidatedVault {
    profile: ValidatedProfile,
    links: Vec<ValidatedLink>,
    tags: Vec<ValidatedTag>,
    skills: Vec<ValidatedSkill>,
    entries: Vec<ValidatedEntry>,
    declared_entry_ids: HashSet<String>,
    declared_highlight_ids: HashSet<String>,
}

// ---------------------------------------------------------------------------
// Validation Logic (DB-1, DB-7, DB-8, DB-9, VAULT-2)
// ---------------------------------------------------------------------------

fn validate_spanned_vault(
    raw: SpannedVault,
    source: &str,
) -> Result<ValidatedVault, Vec<ParseIssue>> {
    let mut issues = Vec::new();

    // 1. Profile
    let p = raw.profile.get_ref();
    let full_name = p.full_name.get_ref().trim();
    if full_name.is_empty() {
        let (line, col) = line_col(source, p.full_name.span().start);
        issues.push(ParseIssue {
            line,
            col,
            message: "profile full_name cannot be empty".to_string(),
        });
    }

    let email = p.email.get_ref().trim();
    if email.is_empty() {
        let (line, col) = line_col(source, p.email.span().start);
        issues.push(ParseIssue {
            line,
            col,
            message: "profile email cannot be empty".to_string(),
        });
    }

    let profile = ValidatedProfile {
        full_name: full_name.to_string(),
        email: email.to_string(),
        phone: p
            .phone
            .as_ref()
            .map(|s| s.get_ref().trim().to_string())
            .filter(|s| !s.is_empty()),
        location: p
            .location
            .as_ref()
            .map(|s| s.get_ref().trim().to_string())
            .filter(|s| !s.is_empty()),
        headline: p
            .headline
            .as_ref()
            .map(|s| s.get_ref().trim().to_string())
            .filter(|s| !s.is_empty()),
    };

    // 2. Links
    let mut links = Vec::with_capacity(raw.links.len());
    for link_spanned in raw.links {
        let l = link_spanned.get_ref();
        let label = l.label.get_ref().trim();
        if label.is_empty() {
            let (line, col) = line_col(source, l.label.span().start);
            issues.push(ParseIssue {
                line,
                col,
                message: "link label cannot be empty".to_string(),
            });
        }
        let url = l.url.get_ref().trim();
        if url.is_empty() {
            let (line, col) = line_col(source, l.url.span().start);
            issues.push(ParseIssue {
                line,
                col,
                message: "link url cannot be empty".to_string(),
            });
        }
        links.push(ValidatedLink {
            label: label.to_string(),
            url: url.to_string(),
        });
    }

    // 3. Tags
    let mut tags = Vec::with_capacity(raw.tags.len());
    let mut known_tag_slugs: HashSet<String> = HashSet::new();
    for tag_spanned in raw.tags {
        let t = tag_spanned.get_ref();
        let label = t.label.get_ref().trim();
        if label.is_empty() {
            let (line, col) = line_col(source, t.label.span().start);
            issues.push(ParseIssue {
                line,
                col,
                message: "tag label cannot be empty".to_string(),
            });
        }

        match normalize_slug(t.slug.get_ref()) {
            Ok(norm) => {
                if known_tag_slugs.contains(&norm) {
                    let (line, col) = line_col(source, t.slug.span().start);
                    issues.push(ParseIssue {
                        line,
                        col,
                        message: format!("duplicate tag slug '{norm}' (DB-9)"),
                    });
                } else {
                    known_tag_slugs.insert(norm.clone());
                    tags.push(ValidatedTag {
                        norm_slug: norm,
                        label: label.to_string(),
                    });
                }
            }
            Err(e) => {
                let (line, col) = line_col(source, t.slug.span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("{e}"),
                });
            }
        }
    }

    // 4. Skills
    let mut skills = Vec::with_capacity(raw.skills.len());
    let mut known_skill_names: HashSet<String> = HashSet::new();
    for skill_spanned in raw.skills {
        let s = skill_spanned.get_ref();
        let name = s.name.get_ref().trim();
        if name.is_empty() {
            let (line, col) = line_col(source, s.name.span().start);
            issues.push(ParseIssue {
                line,
                col,
                message: "skill name cannot be empty".to_string(),
            });
        } else if known_skill_names.contains(&name.to_lowercase()) {
            let (line, col) = line_col(source, s.name.span().start);
            issues.push(ParseIssue {
                line,
                col,
                message: format!("duplicate skill name '{name}'"),
            });
        } else {
            known_skill_names.insert(name.to_lowercase());
            skills.push(ValidatedSkill {
                name: name.to_string(),
                category: s
                    .category
                    .as_ref()
                    .map(|c| c.get_ref().trim().to_string())
                    .filter(|c| !c.is_empty()),
            });
        }
    }

    // 5. Entries & Highlights
    let mut entries = Vec::with_capacity(raw.entries.len());
    let mut declared_entry_ids = HashSet::new();
    let mut declared_highlight_ids = HashSet::new();

    for entry_spanned in raw.entries {
        let e = entry_spanned.get_ref();
        let title = e.title.get_ref().trim();
        if title.is_empty() {
            let (line, col) = line_col(source, e.title.span().start);
            issues.push(ParseIssue {
                line,
                col,
                message: "entry title cannot be empty".to_string(),
            });
        }

        // Validate kind
        let kind_str = e.kind.get_ref().trim();
        let kind = match EntryKind::from_str(kind_str) {
            Ok(k) => k,
            Err(_) => {
                let (line, col) = line_col(source, e.kind.span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!(
                        "invalid entry kind '{kind_str}', expected experience, project, education, or certification"
                    ),
                });
                EntryKind::Experience // Fallback for further field checks
            }
        };

        let organisation = e
            .organisation
            .as_ref()
            .map(|o| o.get_ref().trim().to_string())
            .filter(|o| !o.is_empty());

        let start = e
            .start
            .as_ref()
            .map(|s| s.get_ref().trim().to_string())
            .filter(|s| !s.is_empty());

        let end = e
            .end
            .as_ref()
            .map(|end| end.get_ref().trim().to_string())
            .filter(|end| !end.is_empty());

        // DB-7: experience entry requires organisation and start_month
        if kind == EntryKind::Experience {
            if organisation.is_none() {
                let (line, col) = e
                    .organisation
                    .as_ref()
                    .map(|o| line_col(source, o.span().start))
                    .unwrap_or_else(|| line_col(source, entry_spanned.span().start));
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("experience entry '{title}' requires organisation (DB-7)"),
                });
            }
            if start.is_none() {
                let (line, col) = e
                    .start
                    .as_ref()
                    .map(|s| line_col(source, s.span().start))
                    .unwrap_or_else(|| line_col(source, entry_spanned.span().start));
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("experience entry '{title}' requires start month (DB-7)"),
                });
            }
        }

        // DB-7: education entry requires organisation
        if kind == EntryKind::Education && organisation.is_none() {
            let (line, col) = e
                .organisation
                .as_ref()
                .map(|o| line_col(source, o.span().start))
                .unwrap_or_else(|| line_col(source, entry_spanned.span().start));
            issues.push(ParseIssue {
                line,
                col,
                message: format!("education entry '{title}' requires organisation (DB-7)"),
            });
        }

        // DB-1: validate months
        let mut start_valid = false;
        if let Some(ref s_month) = start {
            if let Err(err) = validate_month(s_month) {
                let (line, col) = line_col(source, e.start.as_ref().unwrap().span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("{err}"),
                });
            } else {
                start_valid = true;
            }
        }

        let mut end_valid = false;
        if let Some(ref e_month) = end {
            if let Err(err) = validate_month(e_month) {
                let (line, col) = line_col(source, e.end.as_ref().unwrap().span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("{err}"),
                });
            } else {
                end_valid = true;
            }
        }

        // DB-8: end month not before start month
        if start_valid && end_valid {
            if let Err(err) = validate_month_range(start.as_deref(), end.as_deref()) {
                let (line, col) = line_col(source, e.end.as_ref().unwrap().span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("{err}"),
                });
            }
        }

        // Duplicate entry ID check
        let entry_id_opt =
            e.id.as_ref()
                .map(|i| i.get_ref().trim().to_string())
                .filter(|i| !i.is_empty());

        if let Some(ref eid) = entry_id_opt {
            if declared_entry_ids.contains(eid) {
                let (line, col) = line_col(source, e.id.as_ref().unwrap().span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("duplicate entry id '{eid}' in vault"),
                });
            } else {
                declared_entry_ids.insert(eid.clone());
            }
        }

        // Entry tags
        let mut entry_tags = Vec::with_capacity(e.tags.len());
        let mut entry_seen_tags = HashSet::new();
        for et_spanned in &e.tags {
            let et = et_spanned.get_ref();
            if !(1..=10).contains(&et.weight) {
                let (line, col) = line_col(source, et_spanned.span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: format!("tag weight {} must be between 1 and 10", et.weight),
                });
            }

            match normalize_slug(et.slug.get_ref()) {
                Ok(norm) => {
                    if !known_tag_slugs.contains(&norm) {
                        let (line, col) = line_col(source, et.slug.span().start);
                        issues.push(ParseIssue {
                            line,
                            col,
                            message: format!("tag slug '{norm}' is not defined in [[tags]]"),
                        });
                    } else if entry_seen_tags.contains(&norm) {
                        let (line, col) = line_col(source, et.slug.span().start);
                        issues.push(ParseIssue {
                            line,
                            col,
                            message: format!("duplicate tag slug '{norm}' on entry '{title}'"),
                        });
                    } else {
                        entry_seen_tags.insert(norm.clone());
                        entry_tags.push(ValidatedEntryTag {
                            norm_slug: norm,
                            weight: et.weight,
                            rationale: et
                                .rationale
                                .as_ref()
                                .map(|r| r.get_ref().trim().to_string())
                                .filter(|r| !r.is_empty()),
                        });
                    }
                }
                Err(err) => {
                    let (line, col) = line_col(source, et.slug.span().start);
                    issues.push(ParseIssue {
                        line,
                        col,
                        message: format!("{err}"),
                    });
                }
            }
        }

        // Highlights
        let mut highlights = Vec::with_capacity(e.highlights.len());
        for hl_spanned in &e.highlights {
            let hl = hl_spanned.get_ref();
            let body = hl.body.get_ref().trim();
            if body.is_empty() {
                let (line, col) = line_col(source, hl.body.span().start);
                issues.push(ParseIssue {
                    line,
                    col,
                    message: "highlight body cannot be empty".to_string(),
                });
            }

            let hl_id_opt = hl
                .id
                .as_ref()
                .map(|i| i.get_ref().trim().to_string())
                .filter(|i| !i.is_empty());

            if let Some(ref hid) = hl_id_opt {
                if declared_highlight_ids.contains(hid) {
                    let (line, col) = line_col(source, hl.id.as_ref().unwrap().span().start);
                    issues.push(ParseIssue {
                        line,
                        col,
                        message: format!("duplicate highlight id '{hid}' in vault"),
                    });
                } else {
                    declared_highlight_ids.insert(hid.clone());
                }
            }

            // Highlight tags
            let mut hl_tags = Vec::with_capacity(hl.tags.len());
            let mut hl_seen_tags = HashSet::new();
            for ht_spanned in &hl.tags {
                let ht = ht_spanned.get_ref();
                if !(1..=10).contains(&ht.weight) {
                    let (line, col) = line_col(source, ht_spanned.span().start);
                    issues.push(ParseIssue {
                        line,
                        col,
                        message: format!("tag weight {} must be between 1 and 10", ht.weight),
                    });
                }

                match normalize_slug(ht.slug.get_ref()) {
                    Ok(norm) => {
                        if !known_tag_slugs.contains(&norm) {
                            let (line, col) = line_col(source, ht.slug.span().start);
                            issues.push(ParseIssue {
                                line,
                                col,
                                message: format!("tag slug '{norm}' is not defined in [[tags]]"),
                            });
                        } else if hl_seen_tags.contains(&norm) {
                            let (line, col) = line_col(source, ht.slug.span().start);
                            issues.push(ParseIssue {
                                line,
                                col,
                                message: format!("duplicate tag slug '{norm}' on highlight"),
                            });
                        } else {
                            hl_seen_tags.insert(norm.clone());
                            hl_tags.push(ValidatedHighlightTag {
                                norm_slug: norm,
                                weight: ht.weight,
                            });
                        }
                    }
                    Err(err) => {
                        let (line, col) = line_col(source, ht.slug.span().start);
                        issues.push(ParseIssue {
                            line,
                            col,
                            message: format!("{err}"),
                        });
                    }
                }
            }

            highlights.push(ValidatedHighlight {
                id: hl_id_opt,
                body: body.to_string(),
                tags: hl_tags,
            });
        }

        entries.push(ValidatedEntry {
            id: entry_id_opt,
            kind: kind.as_str().to_string(),
            title: title.to_string(),
            organisation,
            location: e
                .location
                .as_ref()
                .map(|l| l.get_ref().trim().to_string())
                .filter(|l| !l.is_empty()),
            url: e
                .url
                .as_ref()
                .map(|u| u.get_ref().trim().to_string())
                .filter(|u| !u.is_empty()),
            description: e
                .description
                .as_ref()
                .map(|d| d.get_ref().trim().to_string())
                .filter(|d| !d.is_empty()),
            start,
            end,
            tags: entry_tags,
            highlights,
        });
    }

    if issues.is_empty() {
        Ok(ValidatedVault {
            profile,
            links,
            tags,
            skills,
            entries,
            declared_entry_ids,
            declared_highlight_ids,
        })
    } else {
        Err(issues)
    }
}

// ---------------------------------------------------------------------------
// VAULT-4 / DB-6 Artifact Reference Checks
// ---------------------------------------------------------------------------

/// Entry and highlight ids named in artifact selections.
#[derive(Debug, Default)]
struct ReferencedIds {
    entries: HashSet<String>,
    highlights: HashSet<String>,
}

/// Collect the entry and highlight ids referenced by artifacts, optionally only final ones.
async fn referenced_ids(
    conn: &mut SqliteConnection,
    final_only: bool,
) -> Result<ReferencedIds, CoreError> {
    let sql = if final_only {
        "SELECT selection_json FROM artifacts WHERE state = 'final'"
    } else {
        "SELECT selection_json FROM artifacts"
    };
    let selections: Vec<String> = sqlx::query_scalar(sql)
        .fetch_all(&mut *conn)
        .await
        .map_err(CoreError::Database)?;

    let mut ids = ReferencedIds::default();
    for sel_json in selections {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&sel_json) else {
            continue;
        };
        let Some(entries) = val.get("entries").and_then(|e| e.as_array()) else {
            continue;
        };
        for entry in entries {
            if let Some(eid) = entry.get("entry_id").and_then(|id| id.as_str()) {
                ids.entries.insert(eid.to_string());
            }
            if let Some(hids) = entry.get("highlight_ids").and_then(|h| h.as_array()) {
                ids.highlights
                    .extend(hids.iter().filter_map(|h| h.as_str()).map(str::to_string));
            }
        }
    }
    Ok(ids)
}

/// Existing entry and highlight rows, with their archived state.
#[derive(Debug, Default)]
struct ExistingVaultRows {
    /// (id, archived)
    entries: Vec<(String, bool)>,
    /// (id, entry_id, archived)
    highlights: Vec<(String, String, bool)>,
}

async fn existing_vault_rows(conn: &mut SqliteConnection) -> Result<ExistingVaultRows, CoreError> {
    let entries: Vec<(String, bool)> =
        sqlx::query_as("SELECT id, archived_at IS NOT NULL FROM entries")
            .fetch_all(&mut *conn)
            .await
            .map_err(CoreError::Database)?;
    let highlights: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT id, entry_id, archived_at IS NOT NULL FROM highlights")
            .fetch_all(&mut *conn)
            .await
            .map_err(CoreError::Database)?;
    Ok(ExistingVaultRows {
        entries,
        highlights,
    })
}

/// VAULT-4: refuse an import that would archive or delete an active entry or highlight
/// a final artifact references. Rows that are already archived are left untouched by
/// import, so omitting them from the file is not a change and is allowed.
fn check_vault4_final_artifact_references(
    vault: &ValidatedVault,
    existing: &ExistingVaultRows,
    final_refs: &ReferencedIds,
) -> Result<(), CoreError> {
    for (id, archived) in &existing.entries {
        if !archived && final_refs.entries.contains(id) && !vault.declared_entry_ids.contains(id) {
            return Err(CoreError::ReferencedByArtifact(format!(
                "final artifact references entry '{id}' which is omitted from incoming vault (VAULT-4); keep that entry, with its id, in the file"
            )));
        }
    }
    for (id, _, archived) in &existing.highlights {
        if !archived
            && final_refs.highlights.contains(id)
            && !vault.declared_highlight_ids.contains(id)
        {
            return Err(CoreError::ReferencedByArtifact(format!(
                "final artifact references highlight '{id}' which is omitted from incoming vault (VAULT-4); keep that highlight, with its id, in the file"
            )));
        }
    }
    Ok(())
}

/// Rows absent from the incoming file that import keeps (archived) instead of deleting.
#[derive(Debug, Default)]
struct KeptRows {
    entries: HashSet<String>,
    highlights: HashSet<String>,
}

/// DB-6, D-025: a row absent from the file is hard-deleted only when no artifact references it.
/// Referenced rows are archived instead, and rows that are already archived (which export
/// omits) are kept, so an export/import round trip never destroys them. Pure, for testing.
fn rows_to_keep(
    vault: &ValidatedVault,
    existing: &ExistingVaultRows,
    any_refs: &ReferencedIds,
) -> KeptRows {
    let mut kept = KeptRows::default();
    for (id, archived) in &existing.entries {
        if !vault.declared_entry_ids.contains(id) && (*archived || any_refs.entries.contains(id)) {
            kept.entries.insert(id.clone());
        }
    }
    for (id, entry_id, archived) in &existing.highlights {
        if !vault.declared_highlight_ids.contains(id)
            && (*archived || any_refs.highlights.contains(id))
        {
            kept.highlights.insert(id.clone());
            // A kept highlight needs its parent row, or the cascade would delete it.
            if !vault.declared_entry_ids.contains(entry_id) {
                kept.entries.insert(entry_id.clone());
            }
        }
    }
    kept
}

fn json_id_list<'a>(ids: impl IntoIterator<Item = &'a String>) -> String {
    serde_json::Value::Array(
        ids.into_iter()
            .map(|id| serde_json::Value::String(id.clone()))
            .collect(),
    )
    .to_string()
}

// ---------------------------------------------------------------------------
// Public Import and Export Functions (VAULT-1, VAULT-2, VAULT-3, VAULT-4)
// ---------------------------------------------------------------------------

/// Import a vault from a TOML string, replacing the vault in one transaction (VAULT-2).
///
/// If invalid or referencing conflicts occur, nothing changes and every error is reported with location.
pub async fn import_vault_from_toml(
    pool: &SqlitePool,
    toml_str: &str,
) -> Result<ImportSummary, CoreError> {
    // 1. Parse TOML syntax into spanned structure
    let spanned_vault: SpannedVault = match toml::from_str(toml_str) {
        Ok(v) => v,
        Err(err) => {
            let (line, col) = err
                .span()
                .map(|s| line_col(toml_str, s.start))
                .unwrap_or((1, 1));
            return Err(CoreError::Validation(format!(
                "line {line}, col {col}: TOML parse error: {}",
                err.message()
            )));
        }
    };

    // 2. Validate all domain constraints (DB-1, DB-7, DB-8, DB-9)
    let validated = match validate_spanned_vault(spanned_vault, toml_str) {
        Ok(v) => v,
        Err(issues) => {
            let messages: Vec<String> = issues.into_iter().map(|i| i.to_string()).collect();
            return Err(CoreError::Validation(messages.join("\n")));
        }
    };

    // 3. Execute the replacement in one transaction (VAULT-2). The reference checks read
    // inside it so they see the same state the writes apply to.
    let mut tx = pool.begin().await.map_err(CoreError::Database)?;

    let existing = existing_vault_rows(&mut tx).await?;
    let final_refs = referenced_ids(&mut tx, true).await?;
    check_vault4_final_artifact_references(&validated, &existing, &final_refs)?;
    let any_refs = referenced_ids(&mut tx, false).await?;
    let kept = rows_to_keep(&validated, &existing, &any_refs);

    let now = now_rfc3339();

    // DB-6: archive kept rows that are still active; they leave the vault but stay
    // resolvable for the artifacts that name them.
    let kept_entries_json = json_id_list(&kept.entries);
    let kept_highlights_json = json_id_list(&kept.highlights);
    sqlx::query(
        "UPDATE entries SET archived_at = ?, updated_at = ? \
         WHERE archived_at IS NULL AND id IN (SELECT value FROM json_each(?))",
    )
    .bind(&now)
    .bind(&now)
    .bind(&kept_entries_json)
    .execute(&mut *tx)
    .await
    .map_err(CoreError::Database)?;
    sqlx::query(
        "UPDATE highlights SET archived_at = ?, updated_at = ? \
         WHERE archived_at IS NULL AND id IN (SELECT value FROM json_each(?))",
    )
    .bind(&now)
    .bind(&now)
    .bind(&kept_highlights_json)
    .execute(&mut *tx)
    .await
    .map_err(CoreError::Database)?;

    // Tag links of rows in the file are rewritten below; kept rows keep theirs.
    sqlx::query(
        "DELETE FROM highlight_tags WHERE highlight_id NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(&kept_highlights_json)
    .execute(&mut *tx)
    .await
    .map_err(CoreError::Database)?;
    sqlx::query("DELETE FROM entry_tags WHERE entry_id NOT IN (SELECT value FROM json_each(?))")
        .bind(&kept_entries_json)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

    // Hard-delete only unreferenced rows absent from the file (DB-6). Rows in the file are
    // upserted below rather than deleted, so the cascade never reaches kept highlights.
    let declared_entries_json = json_id_list(&validated.declared_entry_ids);
    let declared_highlights_json = json_id_list(&validated.declared_highlight_ids);
    sqlx::query(
        "DELETE FROM highlights WHERE id NOT IN (SELECT value FROM json_each(?)) \
         AND id NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(&kept_highlights_json)
    .bind(&declared_highlights_json)
    .execute(&mut *tx)
    .await
    .map_err(CoreError::Database)?;
    sqlx::query(
        "DELETE FROM entries WHERE id NOT IN (SELECT value FROM json_each(?)) \
         AND id NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(&kept_entries_json)
    .bind(&declared_entries_json)
    .execute(&mut *tx)
    .await
    .map_err(CoreError::Database)?;

    sqlx::query("DELETE FROM skills")
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;
    sqlx::query("DELETE FROM profile_links")
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;
    sqlx::query("DELETE FROM profile")
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

    // Insert profile
    sqlx::query(
        "INSERT INTO profile (id, full_name, email, phone, location, headline, updated_at) \
         VALUES (1, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&validated.profile.full_name)
    .bind(&validated.profile.email)
    .bind(&validated.profile.phone)
    .bind(&validated.profile.location)
    .bind(&validated.profile.headline)
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(CoreError::Database)?;

    // Insert links
    for (i, link) in validated.links.iter().enumerate() {
        let link_id = new_id();
        sqlx::query(
            "INSERT INTO profile_links (id, label, url, sort_order) \
             VALUES (?, ?, ?, ?)",
        )
        .bind(link_id)
        .bind(&link.label)
        .bind(&link.url)
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;
    }

    // Upsert tags by slug so existing ids (and kept rows' tag links) survive; drop the rest.
    let mut tag_slug_to_id: HashMap<String, String> = HashMap::new();
    for tag in &validated.tags {
        let tag_id: String = sqlx::query_scalar(
            "INSERT INTO tags (id, slug, label) VALUES (?, ?, ?) \
             ON CONFLICT(slug) DO UPDATE SET label = excluded.label \
             RETURNING id",
        )
        .bind(new_id())
        .bind(&tag.norm_slug)
        .bind(&tag.label)
        .fetch_one(&mut *tx)
        .await
        .map_err(CoreError::Database)?;
        tag_slug_to_id.insert(tag.norm_slug.clone(), tag_id);
    }
    let incoming_slugs_json = json_id_list(tag_slug_to_id.keys());
    sqlx::query("DELETE FROM tags WHERE slug NOT IN (SELECT value FROM json_each(?))")
        .bind(&incoming_slugs_json)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

    // Insert skills
    for (i, skill) in validated.skills.iter().enumerate() {
        let skill_id = new_id();
        sqlx::query(
            "INSERT INTO skills (id, name, category, sort_order) \
             VALUES (?, ?, ?, ?)",
        )
        .bind(skill_id)
        .bind(&skill.name)
        .bind(&skill.category)
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;
    }

    // Upsert entries and highlights. Rows in the file are active, so archived_at is cleared.
    let mut total_highlights = 0;
    for (i, entry) in validated.entries.iter().enumerate() {
        // VAULT-3: Preserve ID if present, generate new UUIDv7 if absent
        let entry_id = entry.id.clone().unwrap_or_else(new_id);

        sqlx::query(
            "INSERT INTO entries (id, kind, title, organisation, location, url, description, \
             start_month, end_month, sort_order, archived_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?) \
             ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, title = excluded.title, \
             organisation = excluded.organisation, location = excluded.location, \
             url = excluded.url, description = excluded.description, \
             start_month = excluded.start_month, end_month = excluded.end_month, \
             sort_order = excluded.sort_order, archived_at = NULL, \
             updated_at = excluded.updated_at",
        )
        .bind(&entry_id)
        .bind(&entry.kind)
        .bind(&entry.title)
        .bind(&entry.organisation)
        .bind(&entry.location)
        .bind(&entry.url)
        .bind(&entry.description)
        .bind(&entry.start)
        .bind(&entry.end)
        .bind(i as i64)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(CoreError::Database)?;

        for et in &entry.tags {
            let tag_id = lookup_tag_id(&tag_slug_to_id, &et.norm_slug)?;
            sqlx::query(
                "INSERT INTO entry_tags (entry_id, tag_id, weight, rationale) \
                 VALUES (?, ?, ?, ?)",
            )
            .bind(&entry_id)
            .bind(tag_id)
            .bind(et.weight)
            .bind(&et.rationale)
            .execute(&mut *tx)
            .await
            .map_err(CoreError::Database)?;
        }

        for (j, hl) in entry.highlights.iter().enumerate() {
            total_highlights += 1;
            // VAULT-3: Preserve ID if present, generate new UUIDv7 if absent
            let hl_id = hl.id.clone().unwrap_or_else(new_id);

            sqlx::query(
                "INSERT INTO highlights (id, entry_id, body, sort_order, archived_at, updated_at) \
                 VALUES (?, ?, ?, ?, NULL, ?) \
                 ON CONFLICT(id) DO UPDATE SET entry_id = excluded.entry_id, \
                 body = excluded.body, sort_order = excluded.sort_order, archived_at = NULL, \
                 updated_at = excluded.updated_at",
            )
            .bind(&hl_id)
            .bind(&entry_id)
            .bind(&hl.body)
            .bind(j as i64)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(CoreError::Database)?;

            for ht in &hl.tags {
                let tag_id = lookup_tag_id(&tag_slug_to_id, &ht.norm_slug)?;
                sqlx::query(
                    "INSERT INTO highlight_tags (highlight_id, tag_id, weight) \
                     VALUES (?, ?, ?)",
                )
                .bind(&hl_id)
                .bind(tag_id)
                .bind(ht.weight)
                .execute(&mut *tx)
                .await
                .map_err(CoreError::Database)?;
            }
        }
    }

    tx.commit().await.map_err(CoreError::Database)?;

    Ok(ImportSummary {
        profile_updated: true,
        links_count: validated.links.len(),
        tags_count: validated.tags.len(),
        skills_count: validated.skills.len(),
        entries_count: validated.entries.len(),
        highlights_count: total_highlights,
    })
}

/// Validation guarantees every tag slug on an entry or highlight is declared in `[[tags]]`;
/// this turns a broken guarantee into an error instead of a panic.
fn lookup_tag_id<'a>(
    tag_slug_to_id: &'a HashMap<String, String>,
    slug: &str,
) -> Result<&'a String, CoreError> {
    tag_slug_to_id.get(slug).ok_or_else(|| {
        CoreError::Validation(format!(
            "tag slug '{slug}' is not defined in [[tags]]; add it there before using it"
        ))
    })
}

/// Export the entire vault (profile, links, tags, skills, entries, highlights) to TOML (VAULT-1).
pub async fn export_vault_to_toml(pool: &SqlitePool) -> Result<String, CoreError> {
    let profile = sqlx::query_as::<_, Profile>(
        "SELECT id, full_name, email, phone, location, headline, updated_at FROM profile WHERE id = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(CoreError::Database)?
    .ok_or_else(|| CoreError::NotFound("vault profile not found".to_string()))?;

    let links: Vec<(String, String)> =
        sqlx::query_as("SELECT label, url FROM profile_links ORDER BY sort_order ASC, id ASC")
            .fetch_all(pool)
            .await
            .map_err(CoreError::Database)?;

    let tags: Vec<(String, String, String)> =
        sqlx::query_as("SELECT id, slug, label FROM tags ORDER BY slug ASC")
            .fetch_all(pool)
            .await
            .map_err(CoreError::Database)?;

    let skills: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT name, category FROM skills ORDER BY sort_order ASC, name ASC")
            .fetch_all(pool)
            .await
            .map_err(CoreError::Database)?;

    type EntryRow = (
        String,         // id
        String,         // kind
        String,         // title
        Option<String>, // organisation
        Option<String>, // location
        Option<String>, // url
        Option<String>, // description
        Option<String>, // start_month
        Option<String>, // end_month
    );

    let entries: Vec<EntryRow> = sqlx::query_as(
        "SELECT id, kind, title, organisation, location, url, description, start_month, end_month \
         FROM entries WHERE archived_at IS NULL ORDER BY sort_order ASC, id ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(CoreError::Database)?;

    // Build TOML document via toml_edit
    let mut doc = DocumentMut::new();

    // 1. [profile]
    let mut p_table = Table::new();
    p_table.insert("full_name", Item::Value(profile.full_name.into()));
    p_table.insert("email", Item::Value(profile.email.into()));
    if let Some(phone) = profile.phone {
        p_table.insert("phone", Item::Value(phone.into()));
    }
    if let Some(loc) = profile.location {
        p_table.insert("location", Item::Value(loc.into()));
    }
    if let Some(head) = profile.headline {
        p_table.insert("headline", Item::Value(head.into()));
    }
    doc.insert("profile", Item::Table(p_table));

    // 2. [[links]]
    if !links.is_empty() {
        let mut links_arr = ArrayOfTables::new();
        for (label, url) in links {
            let mut lt = Table::new();
            lt.insert("label", Item::Value(label.into()));
            lt.insert("url", Item::Value(url.into()));
            links_arr.push(lt);
        }
        doc.insert("links", Item::ArrayOfTables(links_arr));
    }

    // 3. [[tags]]
    if !tags.is_empty() {
        let mut tags_arr = ArrayOfTables::new();
        for (_id, slug, label) in tags {
            let mut tt = Table::new();
            tt.insert("slug", Item::Value(slug.into()));
            tt.insert("label", Item::Value(label.into()));
            tags_arr.push(tt);
        }
        doc.insert("tags", Item::ArrayOfTables(tags_arr));
    }

    // 4. [[skills]]
    if !skills.is_empty() {
        let mut skills_arr = ArrayOfTables::new();
        for (name, category) in skills {
            let mut st = Table::new();
            st.insert("name", Item::Value(name.into()));
            if let Some(cat) = category {
                st.insert("category", Item::Value(cat.into()));
            }
            skills_arr.push(st);
        }
        doc.insert("skills", Item::ArrayOfTables(skills_arr));
    }

    // 5. [[entries]]
    if !entries.is_empty() {
        let mut entries_arr = ArrayOfTables::new();

        for (id, kind, title, organisation, location, url, description, start_month, end_month) in
            entries
        {
            let mut et = Table::new();
            et.insert("id", Item::Value(id.clone().into()));
            et.insert("kind", Item::Value(kind.into()));
            et.insert("title", Item::Value(title.into()));
            if let Some(org) = organisation {
                et.insert("organisation", Item::Value(org.into()));
            }
            if let Some(loc) = location {
                et.insert("location", Item::Value(loc.into()));
            }
            if let Some(u) = url {
                et.insert("url", Item::Value(u.into()));
            }
            if let Some(desc) = description {
                et.insert("description", Item::Value(desc.into()));
            }
            if let Some(start) = start_month {
                et.insert("start", Item::Value(start.into()));
            }
            if let Some(end) = end_month {
                et.insert("end", Item::Value(end.into()));
            }

            // Entry tags
            type TagRow = (String, i64, Option<String>);
            let entry_tags: Vec<TagRow> = sqlx::query_as(
                "SELECT t.slug, et.weight, et.rationale \
                 FROM entry_tags et JOIN tags t ON et.tag_id = t.id \
                 WHERE et.entry_id = ? ORDER BY t.slug ASC",
            )
            .bind(&id)
            .fetch_all(pool)
            .await
            .map_err(CoreError::Database)?;

            if !entry_tags.is_empty() {
                let mut et_arr = Array::new();
                for (slug, weight, rationale) in entry_tags {
                    let mut it = InlineTable::new();
                    it.insert("slug", slug.into());
                    it.insert("weight", weight.into());
                    if let Some(rat) = rationale {
                        it.insert("rationale", rat.into());
                    }
                    et_arr.push(Value::InlineTable(it));
                }
                et.insert("tags", Item::Value(Value::Array(et_arr)));
            }

            // Highlights
            let highlights: Vec<(String, String)> = sqlx::query_as(
                "SELECT id, body FROM highlights \
                 WHERE entry_id = ? AND archived_at IS NULL \
                 ORDER BY sort_order ASC, id ASC",
            )
            .bind(&id)
            .fetch_all(pool)
            .await
            .map_err(CoreError::Database)?;

            if !highlights.is_empty() {
                let mut hl_arr = ArrayOfTables::new();
                for (hl_id, body) in highlights {
                    let mut ht = Table::new();
                    ht.insert("id", Item::Value(hl_id.clone().into()));
                    ht.insert("body", Item::Value(body.into()));

                    type HlTagRow = (String, i64);
                    let hl_tags: Vec<HlTagRow> = sqlx::query_as(
                        "SELECT t.slug, ht.weight \
                         FROM highlight_tags ht JOIN tags t ON ht.tag_id = t.id \
                         WHERE ht.highlight_id = ? ORDER BY t.slug ASC",
                    )
                    .bind(&hl_id)
                    .fetch_all(pool)
                    .await
                    .map_err(CoreError::Database)?;

                    if !hl_tags.is_empty() {
                        let mut ht_tags_arr = Array::new();
                        for (slug, weight) in hl_tags {
                            let mut it = InlineTable::new();
                            it.insert("slug", slug.into());
                            it.insert("weight", weight.into());
                            ht_tags_arr.push(Value::InlineTable(it));
                        }
                        ht.insert("tags", Item::Value(Value::Array(ht_tags_arr)));
                    }

                    hl_arr.push(ht);
                }
                et.insert("highlights", Item::ArrayOfTables(hl_arr));
            }

            entries_arr.push(et);
        }

        doc.insert("entries", Item::ArrayOfTables(entries_arr));
    }

    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::init_pool;
    use crate::paths::QuirePaths;
    use tempfile::TempDir;

    async fn create_test_pool() -> (TempDir, SqlitePool) {
        let temp_dir = TempDir::new().expect("temp dir must be created");
        let paths = QuirePaths::from_base_dir(temp_dir.path());
        let pool = init_pool(&paths).await.expect("init_pool must succeed");
        (temp_dir, pool)
    }

    #[tokio::test]
    async fn test_import_and_export_round_trip() {
        let (_dir, pool) = create_test_pool().await;

        let toml_content = r#"[profile]
full_name = "Jane Doe"
email = "jane@example.com"
phone = "+971 50 000 0000"
location = "Dubai, UAE"
headline = "Risk analyst"

[[links]]
label = "LinkedIn"
url = "https://www.linkedin.com/in/example"

[[tags]]
slug = "risk-management"
label = "Risk management"

[[skills]]
name = "Excel"
category = "Tools"

[[entries]]
id = "019335a0-0000-7000-8000-000000000001"
kind = "experience"
title = "Risk Analyst Intern"
organisation = "Example Bank"
location = "Dubai"
start = "2025-06"
end = "2025-08"
tags = [{ slug = "risk-management", weight = 8, rationale = "Core of the role" }]

[[entries.highlights]]
id = "019335a0-0000-7000-8000-000000000002"
body = "Built a reconciliation model in Excel that cut month-end close from 5 days to 3."
tags = [{ slug = "risk-management", weight = 6 }]
"#;

        let summary = import_vault_from_toml(&pool, toml_content)
            .await
            .expect("import must succeed");
        assert_eq!(summary.links_count, 1);
        assert_eq!(summary.tags_count, 1);
        assert_eq!(summary.skills_count, 1);
        assert_eq!(summary.entries_count, 1);
        assert_eq!(summary.highlights_count, 1);

        let exported = export_vault_to_toml(&pool)
            .await
            .expect("export must succeed");
        assert_eq!(exported, toml_content);
    }

    #[tokio::test]
    async fn test_full_toml_fixture_round_trips_unchanged() {
        let (_dir, pool) = create_test_pool().await;
        let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("tests/fixtures/vault/full.toml");
        let toml_content = std::fs::read_to_string(&fixture_path)
            .unwrap_or_else(|e| panic!("failed to read fixture at {:?}: {}", fixture_path, e));

        let summary = import_vault_from_toml(&pool, &toml_content)
            .await
            .expect("import must succeed");
        assert_eq!(summary.links_count, 2);
        assert_eq!(summary.tags_count, 2);
        assert_eq!(summary.skills_count, 2);
        assert_eq!(summary.entries_count, 2);
        assert_eq!(summary.highlights_count, 3);

        let exported = export_vault_to_toml(&pool)
            .await
            .expect("export must succeed");
        assert_eq!(exported, toml_content);
    }

    #[tokio::test]
    async fn test_invalid_toml_syntax_reports_location_and_changes_nothing() {
        let (_dir, pool) = create_test_pool().await;

        let initial_toml = r#"[profile]
full_name = "Original Name"
email = "orig@example.com"
"#;
        import_vault_from_toml(&pool, initial_toml)
            .await
            .expect("initial import must succeed");

        let bad_syntax = r#"[profile]
full_name = "Jane Doe"
email = "unclosed string
"#;
        let err = import_vault_from_toml(&pool, bad_syntax)
            .await
            .expect_err("bad syntax must fail");

        match err {
            CoreError::Validation(msg) => {
                assert!(
                    msg.contains("line") && msg.contains("col"),
                    "expected line and col in error message, got: {msg}"
                );
            }
            other => panic!("expected Validation error, got: {other:?}"),
        }

        // Verify database data unchanged (VAULT-2)
        let exported = export_vault_to_toml(&pool).await.unwrap();
        assert!(exported.contains("Original Name"));
    }

    #[tokio::test]
    async fn test_invalid_semantic_rules_report_each_location_and_changes_nothing() {
        let (_dir, pool) = create_test_pool().await;

        let initial_toml = r#"[profile]
full_name = "Original Name"
email = "orig@example.com"
"#;
        import_vault_from_toml(&pool, initial_toml)
            .await
            .expect("initial import must succeed");

        let bad_vault = r#"[profile]
full_name = "Jane Doe"
email = "jane@example.com"

[[tags]]
slug = "rust"
label = "Rust"

[[entries]]
kind = "experience"
title = "Senior Engineer"
start = "2025-13"

[[entries]]
kind = "education"
title = "Computer Science"

[[entries]]
kind = "project"
title = "Compiler"
start = "2025-06"
end = "2024-01"
tags = [{ slug = "unknown-tag", weight = 15 }]
"#;

        let err = import_vault_from_toml(&pool, bad_vault)
            .await
            .expect_err("bad semantic data must fail");

        let msg = match err {
            CoreError::Validation(m) => m,
            other => panic!("expected Validation error, got: {other:?}"),
        };

        // Check that multiple errors are reported with their line & col:
        // 1. experience missing organisation (DB-7)
        assert!(msg.contains("experience entry 'Senior Engineer' requires organisation (DB-7)"));
        // 2. invalid month 2025-13 (DB-1)
        assert!(msg.contains("month component in '2025-13' must be between 01 and 12"));
        // 3. education missing organisation (DB-7)
        assert!(msg.contains("education entry 'Computer Science' requires organisation (DB-7)"));
        // 4. end before start (DB-8)
        assert!(msg.contains("end_month '2024-01' cannot be before start_month '2025-06'"));
        // 5. unknown tag slug
        assert!(msg.contains("tag slug 'unknown-tag' is not defined in [[tags]]"));
        // 6. tag weight > 10
        assert!(msg.contains("tag weight 15 must be between 1 and 10"));

        // Confirm lines and cols are present
        assert!(msg.contains("line ") && msg.contains("col "));

        // Verify database is completely unchanged (VAULT-2)
        let exported = export_vault_to_toml(&pool).await.unwrap();
        assert!(exported.contains("Original Name"));
        assert!(!exported.contains("Senior Engineer"));
    }

    #[tokio::test]
    async fn test_vault4_final_artifact_blocks_import_and_names_item() {
        let (_dir, pool) = create_test_pool().await;

        let entry_id = "019335a0-1000-7000-8000-000000000001";
        let highlight_id = "019335a0-1000-7000-8000-000000000002";

        let initial_toml = format!(
            r#"[profile]
full_name = "Alex Mercer"
email = "alex@example.com"

[[entries]]
id = "{entry_id}"
kind = "experience"
title = "Senior Engineer"
organisation = "Acme Corp"
start = "2023-01"

[[entries.highlights]]
id = "{highlight_id}"
body = "Core highlight"
"#
        );

        import_vault_from_toml(&pool, &initial_toml)
            .await
            .expect("initial import must succeed");

        // Insert application and a FINAL artifact referencing the entry and highlight
        let app_id = "app-test-1";
        sqlx::query(
            "INSERT INTO applications (id, company, role, jd_text, created_at, updated_at) \
             VALUES (?, 'Acme Corp', 'Engineer', 'JD', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(app_id)
        .execute(&pool)
        .await
        .unwrap();

        let selection_json = format!(
            r#"{{"summary":"Summary","skill_ids":[],"email":{{"subject":"Sub","body":"Body"}},"entries":[{{"entry_id":"{entry_id}","highlight_ids":["{highlight_id}"]}}]}}"#
        );

        sqlx::query(
            "INSERT INTO artifacts (id, application_id, version, state, selection_json, resolved_json, \
             template_source, template_sha256, typst_version, quire_version, pdf_bytes, pdf_sha256, \
             page_count, created_by, created_at) \
             VALUES ('art-final-1', ?, 1, 'final', ?, '{{}}', 'src', 'hash', '0.15.1', '0.1.0', X'', 'hash', 1, 'user', '2026-01-01T00:00:00Z')",
        )
        .bind(app_id)
        .bind(&selection_json)
        .execute(&pool)
        .await
        .unwrap();

        // Attempt 1: Import a new vault omitting the entry
        let toml_omitting_entry = r#"[profile]
full_name = "New Profile"
email = "new@example.com"

[[entries]]
id = "019335a0-9999-7000-8000-000000000001"
kind = "experience"
title = "Other Job"
organisation = "Other Corp"
start = "2024-01"
"#;
        let err1 = import_vault_from_toml(&pool, toml_omitting_entry)
            .await
            .expect_err("omitting referenced entry must fail per VAULT-4");

        match err1 {
            CoreError::ReferencedByArtifact(msg) => {
                assert!(
                    msg.contains(entry_id),
                    "error must name referenced entry, got: {msg}"
                );
                assert!(msg.contains("VAULT-4"));
            }
            other => panic!("expected ReferencedByArtifact error, got: {other:?}"),
        }

        // Attempt 2: Import a new vault with the entry but omitting the highlight
        let toml_omitting_highlight = format!(
            r#"[profile]
full_name = "New Profile"
email = "new@example.com"

[[entries]]
id = "{entry_id}"
kind = "experience"
title = "Senior Engineer"
organisation = "Acme Corp"
start = "2023-01"

[[entries.highlights]]
id = "019335a0-9999-7000-8000-000000000002"
body = "Different highlight"
"#
        );
        let err2 = import_vault_from_toml(&pool, &toml_omitting_highlight)
            .await
            .expect_err("omitting referenced highlight must fail per VAULT-4");

        match err2 {
            CoreError::ReferencedByArtifact(msg) => {
                assert!(
                    msg.contains(highlight_id),
                    "error must name referenced highlight, got: {msg}"
                );
                assert!(msg.contains("VAULT-4"));
            }
            other => panic!("expected ReferencedByArtifact error, got: {other:?}"),
        }

        // Verify existing vault was preserved (VAULT-4 rollback)
        let exported = export_vault_to_toml(&pool).await.unwrap();
        assert!(exported.contains("Alex Mercer"));
        assert!(exported.contains(entry_id));
        assert!(exported.contains(highlight_id));
    }

    #[tokio::test]
    async fn test_draft_artifact_does_not_block_import() {
        let (_dir, pool) = create_test_pool().await;

        let entry_id = "019335a0-1000-7000-8000-000000000001";
        let initial_toml = format!(
            r#"[profile]
full_name = "Draft User"
email = "draft@example.com"

[[entries]]
id = "{entry_id}"
kind = "experience"
title = "Draft Job"
organisation = "Draft Corp"
start = "2023-01"
"#
        );
        import_vault_from_toml(&pool, &initial_toml)
            .await
            .expect("initial import must succeed");

        // Insert application and a DRAFT artifact (state = 'draft')
        let app_id = "app-draft-1";
        sqlx::query(
            "INSERT INTO applications (id, company, role, jd_text, created_at, updated_at) \
             VALUES (?, 'Draft Corp', 'Engineer', 'JD', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(app_id)
        .execute(&pool)
        .await
        .unwrap();

        let selection_json = format!(
            r#"{{"summary":"Summary","skill_ids":[],"email":{{"subject":"Sub","body":"Body"}},"entries":[{{"entry_id":"{entry_id}","highlight_ids":[]}}]}}"#
        );
        sqlx::query(
            "INSERT INTO artifacts (id, application_id, version, state, selection_json, resolved_json, \
             template_source, template_sha256, typst_version, quire_version, pdf_bytes, pdf_sha256, \
             page_count, created_by, created_at) \
             VALUES ('art-draft-1', ?, 1, 'draft', ?, '{{}}', 'src', 'hash', '0.15.1', '0.1.0', X'', 'hash', 1, 'user', '2026-01-01T00:00:00Z')",
        )
        .bind(app_id)
        .bind(&selection_json)
        .execute(&pool)
        .await
        .unwrap();

        // Import a new vault omitting that entry - draft artifacts should not block it
        let new_toml = r#"[profile]
full_name = "Replaced Profile"
email = "replaced@example.com"
"#;
        let summary = import_vault_from_toml(&pool, new_toml)
            .await
            .expect("draft artifact must not prevent vault replacement");
        assert_eq!(summary.entries_count, 0);

        let exported = export_vault_to_toml(&pool).await.unwrap();
        assert!(exported.contains("Replaced Profile"));

        // DB-6: the draft still references the entry, so it is archived, not deleted.
        let archived: Option<String> =
            sqlx::query_scalar("SELECT archived_at FROM entries WHERE id = ?")
                .bind(entry_id)
                .fetch_one(&pool)
                .await
                .expect("referenced entry must still exist");
        assert!(archived.is_some(), "referenced entry must be archived");
    }

    async fn insert_artifact(pool: &SqlitePool, art_id: &str, state: &str, selection: &str) {
        let app_id = format!("app-{art_id}");
        sqlx::query(
            "INSERT INTO applications (id, company, role, jd_text, created_at, updated_at) \
             VALUES (?, 'Co', 'Role', 'JD', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(&app_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO artifacts (id, application_id, version, state, selection_json, resolved_json, \
             template_source, template_sha256, typst_version, quire_version, pdf_bytes, pdf_sha256, \
             page_count, created_by, created_at) \
             VALUES (?, ?, 1, ?, ?, '{}', 'src', 'hash', '0.15.1', '0.1.0', X'', 'hash', 1, 'user', '2026-01-01T00:00:00Z')",
        )
        .bind(art_id)
        .bind(&app_id)
        .bind(state)
        .bind(selection)
        .execute(pool)
        .await
        .unwrap();
    }

    const TWO_ENTRY_VAULT: &str = r#"[profile]
full_name = "Pat Example"
email = "pat@example.com"

[[tags]]
slug = "rust"
label = "Rust"

[[entries]]
id = "019335a0-2000-7000-8000-000000000001"
kind = "experience"
title = "Kept Job"
organisation = "Acme"
start = "2023-01"
tags = [{ slug = "rust", weight = 7 }]

[[entries.highlights]]
id = "019335a0-2000-7000-8000-000000000002"
body = "Kept highlight"

[[entries]]
id = "019335a0-2000-7000-8000-000000000003"
kind = "project"
title = "Old Project"
"#;

    // DB-6 failing side: an unreferenced entry absent from the file is hard-deleted.
    #[tokio::test]
    async fn test_import_hard_deletes_unreferenced_omitted_entry() {
        let (_dir, pool) = create_test_pool().await;
        import_vault_from_toml(&pool, TWO_ENTRY_VAULT)
            .await
            .unwrap();

        let only_first = TWO_ENTRY_VAULT
            .split("\n[[entries]]\nid = \"019335a0-2000-7000-8000-000000000003\"")
            .next()
            .unwrap();
        import_vault_from_toml(&pool, only_first).await.unwrap();

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM entries WHERE id = ?")
            .bind("019335a0-2000-7000-8000-000000000003")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    // VAULT-1/VAULT-3 with DB-6: archived rows are omitted from export, and importing that
    // export must neither delete them nor trip VAULT-4 when a final artifact names them.
    #[tokio::test]
    async fn test_round_trip_keeps_archived_rows_referenced_by_final_artifact() {
        let (_dir, pool) = create_test_pool().await;
        import_vault_from_toml(&pool, TWO_ENTRY_VAULT)
            .await
            .unwrap();
        insert_artifact(
            &pool,
            "art-final-archived",
            "final",
            r#"{"summary":"S","skill_ids":[],"email":{"subject":"a","body":"b"},"entries":[{"entry_id":"019335a0-2000-7000-8000-000000000003","highlight_ids":[]}]}"#,
        )
        .await;
        sqlx::query("UPDATE entries SET archived_at = '2026-02-01T00:00:00Z' WHERE id = ?")
            .bind("019335a0-2000-7000-8000-000000000003")
            .execute(&pool)
            .await
            .unwrap();
        // Also an archived, unreferenced highlight under the kept entry.
        sqlx::query(
            "INSERT INTO highlights (id, entry_id, body, sort_order, archived_at, updated_at) \
             VALUES ('019335a0-2000-7000-8000-000000000004', '019335a0-2000-7000-8000-000000000001', \
             'Archived highlight', 5, '2026-02-01T00:00:00Z', '2026-02-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let exported = export_vault_to_toml(&pool).await.unwrap();
        assert!(!exported.contains("Old Project"));
        import_vault_from_toml(&pool, &exported)
            .await
            .expect("re-importing an export must succeed");

        let archived_rows: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM entries WHERE archived_at IS NOT NULL) + \
             (SELECT COUNT(*) FROM highlights WHERE archived_at IS NOT NULL)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            archived_rows, 2,
            "archived rows must survive the round trip"
        );
        assert_eq!(export_vault_to_toml(&pool).await.unwrap(), exported);
    }

    #[test]
    fn test_rows_to_keep_keeps_referenced_and_archived_parents() {
        let vault = ValidatedVault {
            declared_entry_ids: ["e-in-file".to_string()].into(),
            declared_highlight_ids: HashSet::new(),
            ..validated_empty_vault()
        };
        let existing = ExistingVaultRows {
            entries: vec![
                ("e-in-file".into(), false),
                ("e-unref".into(), false),
                ("e-parent".into(), false),
                ("e-archived".into(), true),
            ],
            highlights: vec![
                ("h-ref".into(), "e-parent".into(), false),
                ("h-unref".into(), "e-in-file".into(), false),
            ],
        };
        let refs = ReferencedIds {
            entries: HashSet::new(),
            highlights: ["h-ref".to_string()].into(),
        };
        let kept = rows_to_keep(&vault, &existing, &refs);
        assert_eq!(
            kept.entries,
            ["e-parent".to_string(), "e-archived".to_string()].into()
        );
        assert_eq!(kept.highlights, ["h-ref".to_string()].into());
    }

    fn validated_empty_vault() -> ValidatedVault {
        let toml = "[profile]\nfull_name = \"A\"\nemail = \"a@example.com\"\n";
        let spanned: SpannedVault = toml::from_str(toml).unwrap();
        validate_spanned_vault(spanned, toml).unwrap()
    }

    #[tokio::test]
    async fn test_omitted_ids_are_generated_and_preserved() {
        let (_dir, pool) = create_test_pool().await;

        let toml_without_ids = r#"[profile]
full_name = "Auto Id User"
email = "autoid@example.com"

[[entries]]
kind = "experience"
title = "Software Engineer"
organisation = "Acme Corp"
start = "2024-01"

[[entries.highlights]]
body = "Created new service from scratch."
"#;

        let summary = import_vault_from_toml(&pool, toml_without_ids)
            .await
            .expect("import without ids must succeed");
        assert_eq!(summary.entries_count, 1);
        assert_eq!(summary.highlights_count, 1);

        // Verify IDs were generated in database
        let entry_id: String = sqlx::query_scalar("SELECT id FROM entries")
            .fetch_one(&pool)
            .await
            .unwrap();
        let hl_id: String = sqlx::query_scalar("SELECT id FROM highlights")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(!entry_id.is_empty());
        assert!(!hl_id.is_empty());

        // Export and ensure generated IDs are included in exported TOML
        let exported = export_vault_to_toml(&pool).await.unwrap();
        assert!(exported.contains(&format!("id = \"{entry_id}\"")));
        assert!(exported.contains(&format!("id = \"{hl_id}\"")));

        // Re-importing the exported TOML preserves the exact same IDs (VAULT-3)
        let summary2 = import_vault_from_toml(&pool, &exported)
            .await
            .expect("re-import must succeed");
        assert_eq!(summary2.entries_count, 1);

        let re_entry_id: String = sqlx::query_scalar("SELECT id FROM entries")
            .fetch_one(&pool)
            .await
            .unwrap();
        let re_hl_id: String = sqlx::query_scalar("SELECT id FROM highlights")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(re_entry_id, entry_id);
        assert_eq!(re_hl_id, hl_id);
    }
}
