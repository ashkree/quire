//! CV selection models matching SPEC 7.1.

use serde::{Deserialize, Serialize};

/// An entry and its selected highlight IDs within a selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionEntry {
    pub entry_id: String,
    pub highlight_ids: Vec<String>,
}

/// Outreach email subject and body within a selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionEmail {
    pub subject: String,
    pub body: String,
}

/// A tailored CV and outreach email selection (SPEC 7.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub summary: String,
    pub entries: Vec<SelectionEntry>,
    pub skill_ids: Vec<String>,
    pub email: SelectionEmail,
}
