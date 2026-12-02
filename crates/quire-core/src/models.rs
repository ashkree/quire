//! Strongly typed domain models and helpers for Quire vault tables (SPEC 5.1, 5.2).

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::CoreError;

// ---------------------------------------------------------------------------
// DB-1 and DB-9 Helpers
// ---------------------------------------------------------------------------

/// Generate a new UUIDv7 string identifier (DB-1).
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Generate current timestamp formatted as an RFC 3339 UTC string (DB-1, DB-2).
pub fn now_rfc3339() -> String {
    format_rfc3339(SystemTime::now())
}

/// Format a `SystemTime` as an RFC 3339 UTC string (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_rfc3339(time: SystemTime) -> String {
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let total_secs = duration.as_secs();
    let days = (total_secs / 86400) as i64;
    let rem_secs = (total_secs % 86400) as u32;

    let (year, month, day) = civil_from_days(days);
    let hour = rem_secs / 3600;
    let minute = (rem_secs % 3600) / 60;
    let second = rem_secs % 60;

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Convert days since UNIX epoch (1970-01-01) to civil (year, month, day).
///
/// Implements Howard Hinnant's civil date algorithm.
pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m, d)
}

/// Normalise a tag slug per DB-9:
/// - lower case
/// - spaces and underscores become `-`
/// - other punctuation / non-alphanumeric chars are removed
/// - repeated `-` collapse
/// - leading and trailing `-` are trimmed
pub fn normalize_slug(input: &str) -> Result<String, CoreError> {
    let lower = input.trim().to_lowercase();
    let mut replaced = String::with_capacity(lower.len());
    for c in lower.chars() {
        if c == ' ' || c == '_' {
            replaced.push('-');
        } else if c.is_ascii_alphanumeric() || c == '-' {
            replaced.push(c);
        }
    }

    // Collapse consecutive '-'
    let mut collapsed = String::with_capacity(replaced.len());
    let mut prev_dash = false;
    for c in replaced.chars() {
        if c == '-' {
            if !prev_dash {
                collapsed.push('-');
                prev_dash = true;
            }
        } else {
            collapsed.push(c);
            prev_dash = false;
        }
    }

    let trimmed = collapsed.trim_matches('-');
    if trimmed.is_empty() {
        return Err(CoreError::Validation(format!(
            "slug '{input}' cannot be normalised to a valid slug (DB-9)"
        )));
    }

    // Verify database constraint: starts with [a-z0-9] and only contains [a-z0-9-]
    let first = trimmed.chars().next().unwrap();
    if !first.is_ascii_alphanumeric() {
        return Err(CoreError::Validation(format!(
            "normalised slug '{trimmed}' does not start with an alphanumeric character (DB-9)"
        )));
    }

    Ok(trimmed.to_string())
}

/// Validate a `YYYY-MM` month string (DB-1).
pub fn validate_month(month: &str) -> Result<(), CoreError> {
    if month.len() != 7 {
        return Err(CoreError::Validation(format!(
            "invalid month format '{month}', expected YYYY-MM (DB-1)"
        )));
    }
    let bytes = month.as_bytes();
    if !bytes[0..4].iter().all(|b| b.is_ascii_digit())
        || bytes[4] != b'-'
        || !bytes[5..7].iter().all(|b| b.is_ascii_digit())
    {
        return Err(CoreError::Validation(format!(
            "invalid month format '{month}', expected YYYY-MM (DB-1)"
        )));
    }
    let m: u32 = month[5..7].parse().map_err(|_| {
        CoreError::Validation(format!(
            "invalid month component in '{month}', expected 01-12 (DB-1)"
        ))
    })?;
    if !(1..=12).contains(&m) {
        return Err(CoreError::Validation(format!(
            "month component in '{month}' must be between 01 and 12 (DB-1)"
        )));
    }
    Ok(())
}

/// Validate month range consistency (DB-8):
/// `end_month`, when present, is not before `start_month`.
pub fn validate_month_range(
    start_month: Option<&str>,
    end_month: Option<&str>,
) -> Result<(), CoreError> {
    if let Some(start) = start_month {
        validate_month(start)?;
    }
    if let Some(end) = end_month {
        validate_month(end)?;
    }
    if let (Some(start), Some(end)) = (start_month, end_month) {
        if end < start {
            return Err(CoreError::Validation(format!(
                "end_month '{end}' cannot be before start_month '{start}' (DB-8)"
            )));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Profile Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Profile {
    pub id: i64,
    pub full_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub location: Option<String>,
    pub headline: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInput {
    pub full_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub location: Option<String>,
    pub headline: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct ProfileLink {
    pub id: String,
    pub label: String,
    pub url: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewProfileLink {
    pub id: Option<String>,
    pub label: String,
    pub url: String,
    pub sort_order: Option<i64>,
}

// ---------------------------------------------------------------------------
// Entry & Highlight Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Experience,
    Project,
    Education,
    Certification,
}

impl EntryKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Experience => "experience",
            Self::Project => "project",
            Self::Education => "education",
            Self::Certification => "certification",
        }
    }
}

impl fmt::Display for EntryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for EntryKind {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "experience" => Ok(Self::Experience),
            "project" => Ok(Self::Project),
            "education" => Ok(Self::Education),
            "certification" => Ok(Self::Certification),
            other => Err(CoreError::Validation(format!(
                "invalid entry kind '{other}', expected experience, project, education, or certification"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Entry {
    pub id: String,
    pub kind: EntryKind,
    pub title: String,
    pub organisation: Option<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub description: Option<String>,
    pub start_month: Option<String>,
    pub end_month: Option<String>,
    pub sort_order: i64,
    pub archived_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewEntry {
    pub id: Option<String>,
    pub kind: EntryKind,
    pub title: String,
    pub organisation: Option<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub description: Option<String>,
    pub start_month: Option<String>,
    pub end_month: Option<String>,
    pub sort_order: Option<i64>,
    pub archived_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Highlight {
    pub id: String,
    pub entry_id: String,
    pub body: String,
    pub sort_order: i64,
    pub archived_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewHighlight {
    pub id: Option<String>,
    pub entry_id: String,
    pub body: String,
    pub sort_order: Option<i64>,
    pub archived_at: Option<String>,
}

// ---------------------------------------------------------------------------
// Tag & Association Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Tag {
    pub id: String,
    pub slug: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTag {
    pub id: Option<String>,
    pub slug: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct EntryTag {
    pub entry_id: String,
    pub tag_id: String,
    pub weight: i64,
    pub rationale: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct HighlightTag {
    pub highlight_id: String,
    pub tag_id: String,
    pub weight: i64,
}

// ---------------------------------------------------------------------------
// Skill Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub sort_order: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSkill {
    pub id: Option<String>,
    pub name: String,
    pub category: Option<String>,
    pub sort_order: Option<i64>,
}

// ---------------------------------------------------------------------------
// Template Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub typst_source: String,
    pub page_target: i64,
    pub is_default: bool,
    pub updated_at: String,
}

// ---------------------------------------------------------------------------
// Application, AgentRun & Artifact Models
// ---------------------------------------------------------------------------

/// Allowed application status values per SPEC 5.2.
pub const VALID_STATUSES: [&str; 7] = [
    "new",
    "drafted",
    "sent",
    "interview",
    "offer",
    "rejected",
    "withdrawn",
];

/// Validate whether an application status string is one of `VALID_STATUSES` (SPEC 5.2).
pub fn is_valid_status(status: &str) -> bool {
    VALID_STATUSES.contains(&status)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum ApplicationStatus {
    New,
    Drafted,
    Sent,
    Interview,
    Offer,
    Rejected,
    Withdrawn,
}

impl ApplicationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Drafted => "drafted",
            Self::Sent => "sent",
            Self::Interview => "interview",
            Self::Offer => "offer",
            Self::Rejected => "rejected",
            Self::Withdrawn => "withdrawn",
        }
    }
}

impl fmt::Display for ApplicationStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for ApplicationStatus {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "new" => Ok(Self::New),
            "drafted" => Ok(Self::Drafted),
            "sent" => Ok(Self::Sent),
            "interview" => Ok(Self::Interview),
            "offer" => Ok(Self::Offer),
            "rejected" => Ok(Self::Rejected),
            "withdrawn" => Ok(Self::Withdrawn),
            other => Err(CoreError::Validation(format!(
                "invalid application status '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Application {
    pub id: String,
    pub company: String,
    pub role: String,
    pub source_url: Option<String>,
    pub jd_text: String,
    pub jd_fetched_at: Option<String>,
    pub status: ApplicationStatus,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum AgentRunState {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
}

impl AgentRunState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed_out",
        }
    }
}

impl fmt::Display for AgentRunState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for AgentRunState {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "running" => Ok(Self::Running),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            "timed_out" => Ok(Self::TimedOut),
            other => Err(CoreError::Validation(format!(
                "invalid agent run state '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct AgentRun {
    pub id: String,
    pub application_id: String,
    pub runner: String,
    pub model: Option<String>,
    pub state: AgentRunState,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub cost_usd: Option<f64>,
    pub error: Option<String>,
    pub stderr_tail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[sqlx(rename_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum ArtifactState {
    Draft,
    Final,
}

impl ArtifactState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Final => "final",
        }
    }
}

impl fmt::Display for ArtifactState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for ArtifactState {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "draft" => Ok(Self::Draft),
            "final" => Ok(Self::Final),
            other => Err(CoreError::Validation(format!(
                "invalid artifact state '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct Artifact {
    pub id: String,
    pub application_id: String,
    pub version: i64,
    pub state: ArtifactState,
    pub selection_json: String,
    pub resolved_json: String,
    pub template_id: Option<String>,
    pub template_source: String,
    pub template_sha256: String,
    pub typst_version: String,
    pub quire_version: String,
    pub pdf_bytes: Vec<u8>,
    pub pdf_sha256: String,
    pub page_count: i64,
    pub warnings_json: String,
    pub email_subject: Option<String>,
    pub email_body: Option<String>,
    pub created_by: String,
    pub run_id: Option<String>,
    pub created_at: String,
    pub finalised_at: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_uuid_v7_generation() {
        let id = new_id();
        let parsed = uuid::Uuid::parse_str(&id).expect("new_id must produce valid uuid");
        assert_eq!(parsed.get_version_num(), 7);
    }

    #[test]
    fn test_now_rfc3339_format() {
        let ts = now_rfc3339();
        assert_eq!(ts.len(), 20);
        assert!(ts.ends_with('Z'));
        assert_eq!(&ts[10..11], "T");
    }

    #[test]
    fn test_civil_from_days_known_dates() {
        // 1970-01-01 is day 0
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2000-01-01 is day 10957
        assert_eq!(civil_from_days(10957), (2000, 1, 1));
        // 2000-02-29 is day 11016 (leap day)
        assert_eq!(civil_from_days(11016), (2000, 2, 29));
        // 2026-11-16
        // Days between 1970-01-01 and 2026-11-16:
        let duration = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1794854400); // approx
        let rfc = format_rfc3339(duration);
        assert!(rfc.starts_with("2026-"));
    }

    #[test]
    fn test_normalize_slug_valid() {
        assert_eq!(normalize_slug("Rust").unwrap(), "rust");
        assert_eq!(
            normalize_slug("Risk Management").unwrap(),
            "risk-management"
        );
        assert_eq!(
            normalize_slug("  Data_Science & AI  ").unwrap(),
            "data-science-ai"
        );
        assert_eq!(
            normalize_slug("---leading-and-trailing---").unwrap(),
            "leading-and-trailing"
        );
        assert_eq!(normalize_slug("c++ / c#").unwrap(), "c-c");
        assert_eq!(normalize_slug("k8s_cluster").unwrap(), "k8s-cluster");
    }

    #[test]
    fn test_normalize_slug_invalid() {
        assert!(normalize_slug("").is_err());
        assert!(normalize_slug("   ").is_err());
        assert!(normalize_slug("---___---").is_err());
        assert!(normalize_slug("!@#$%^&*()").is_err());
    }

    #[test]
    fn test_validate_month_valid() {
        assert!(validate_month("2026-01").is_ok());
        assert!(validate_month("2026-12").is_ok());
        assert!(validate_month("1999-07").is_ok());
    }

    #[test]
    fn test_validate_month_invalid() {
        assert!(validate_month("2026").is_err());
        assert!(validate_month("2026-00").is_err());
        assert!(validate_month("2026-13").is_err());
        assert!(validate_month("2026-1").is_err());
        assert!(validate_month("abcd-ef").is_err());
    }

    #[test]
    fn test_validate_month_range() {
        assert!(validate_month_range(Some("2024-01"), Some("2026-05")).is_ok());
        assert!(validate_month_range(Some("2024-01"), Some("2024-01")).is_ok());
        assert!(validate_month_range(Some("2024-01"), None).is_ok());
        assert!(validate_month_range(None, Some("2024-01")).is_ok());
        assert!(validate_month_range(None, None).is_ok());

        // End before start fails
        assert!(validate_month_range(Some("2026-05"), Some("2024-01")).is_err());
    }
}
