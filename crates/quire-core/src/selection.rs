//! CV selection models matching SPEC 7.1.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Embedded JSON Schema matching SPEC 7.1.
pub const SELECTION_SCHEMA_JSON: &str = include_str!("../schemas/selection.schema.json");

/// A validation error returned when a selection fails schema or business rules (VAL-1 to VAL-4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationError {
    /// Error code (e.g. "SCHEMA", "UNKNOWN_ID", "WRONG_ENTRY", "DUPLICATE_ID").
    pub code: String,
    /// Explanatory message written for an agent to act on (what was wrong and what to send instead).
    pub message: String,
    /// JSON pointer path to the problematic element (e.g. "/summary", "/entries/0/entry_id").
    pub path: String,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] at {}: {}", self.code, self.path, self.message)
    }
}

impl std::error::Error for ValidationError {}

/// An entry and its selected highlight IDs (with optional anchored phrasing overrides per D-037) within a selection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionEntry {
    pub entry_id: String,
    pub highlight_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub highlight_overrides: BTreeMap<String, String>,
}

/// Outreach email subject and body within a selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionEmail {
    pub subject: String,
    pub body: String,
}

/// A tailored CV and outreach email selection (SPEC 7.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub summary: String,
    pub entries: Vec<SelectionEntry>,
    pub skill_ids: Vec<String>,
    pub email: SelectionEmail,
}

fn compiled_validator() -> &'static jsonschema::Validator {
    static VALIDATOR: OnceLock<jsonschema::Validator> = OnceLock::new();
    VALIDATOR.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(SELECTION_SCHEMA_JSON)
            .expect("embedded selection schema is valid JSON");
        jsonschema::validator_for(&v).expect("embedded selection schema compiles successfully")
    })
}

/// Validate a JSON value against the selection JSON Schema (VAL-1).
pub fn validate_selection_schema(value: &serde_json::Value) -> Result<(), Vec<ValidationError>> {
    let validator = compiled_validator();
    let mut errors: Vec<ValidationError> = Vec::new();

    for err in validator.iter_errors(value) {
        let p = err.instance_path().to_string();
        let path = if p.is_empty() {
            "/".to_string()
        } else if !p.starts_with('/') {
            format!("/{p}")
        } else {
            p
        };
        let message = format!(
            "Schema validation failed: {}. Ensure your selection matches the schema in SPEC 7.1.",
            err
        );
        errors.push(ValidationError {
            code: "SCHEMA".to_string(),
            message,
            path,
        });
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Parse and validate a selection from a JSON string, enforcing the JSON Schema (VAL-1).
pub fn parse_selection_from_str(json_str: &str) -> Result<Selection, Vec<ValidationError>> {
    let value: serde_json::Value = serde_json::from_str(json_str).map_err(|e| {
        vec![ValidationError {
            code: "SCHEMA".to_string(),
            message: format!("Malformed JSON: {e}. Provide valid JSON matching SPEC 7.1."),
            path: "/".to_string(),
        }]
    })?;
    validate_selection_schema(&value)?;
    serde_json::from_value(value).map_err(|e| {
        vec![ValidationError {
            code: "SCHEMA".to_string(),
            message: format!("Failed to deserialise Selection: {e}"),
            path: "/".to_string(),
        }]
    })
}

/// Parse and validate a selection from a JSON Value, enforcing the JSON Schema (VAL-1).
pub fn parse_selection_from_value(
    value: &serde_json::Value,
) -> Result<Selection, Vec<ValidationError>> {
    validate_selection_schema(value)?;
    serde_json::from_value(value.clone()).map_err(|e| {
        vec![ValidationError {
            code: "SCHEMA".to_string(),
            message: format!("Failed to deserialise Selection: {e}"),
            path: "/".to_string(),
        }]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_fixtures_validate_and_deserialize() {
        let fixtures = [
            include_str!("../../../tests/fixtures/selection/full.json"),
            include_str!("../../../tests/fixtures/selection/minimal.json"),
            include_str!("../../../tests/fixtures/selection/special-chars.json"),
        ];

        for fixture in fixtures {
            let res = parse_selection_from_str(fixture);
            assert!(res.is_ok(), "Fixture should parse: {:?}", res.err());
            let sel = res.unwrap();
            let json_val = serde_json::to_value(&sel).unwrap();
            assert!(validate_selection_schema(&json_val).is_ok());
        }
    }

    #[test]
    fn test_schema_rejects_extra_field_at_top_level_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        val["unexpected_extra_field"] = serde_json::json!("not allowed");

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));

        let parse_res = parse_selection_from_value(&val);
        assert!(parse_res.is_err());
        let parse_errs = parse_res.unwrap_err();
        assert!(parse_errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_extra_field_in_nested_object_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        val["entries"][0]["extra_prop"] = serde_json::json!("not allowed");

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));

        val["entries"][0]
            .as_object_mut()
            .unwrap()
            .remove("extra_prop");
        val["email"]["extra_cc"] = serde_json::json!("cc@example.com");
        let res2 = validate_selection_schema(&val);
        assert!(res2.is_err());
        let errs2 = res2.unwrap_err();
        assert!(errs2.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_empty_summary_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        val["summary"] = serde_json::json!("");

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_too_long_summary_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        val["summary"] = serde_json::json!("a".repeat(601));

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_empty_entries_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        val["entries"] = serde_json::json!([]);

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_too_many_entries_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        let single_entry = val["entries"][0].clone();
        let mut entries = Vec::new();
        for _ in 0..13 {
            entries.push(single_entry.clone());
        }
        val["entries"] = serde_json::Value::Array(entries);

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_too_many_highlights_per_entry_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        let hl_ids: Vec<serde_json::Value> = (0..7)
            .map(|i| serde_json::json!(format!("019335a0-0000-7000-8000-{i:012}")))
            .collect();
        val["entries"][0]["highlight_ids"] = serde_json::Value::Array(hl_ids);

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_too_many_skills_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        let skill_ids: Vec<serde_json::Value> = (0..31)
            .map(|i| serde_json::json!(format!("019335a0-0000-7000-8000-{i:012}")))
            .collect();
        val["skill_ids"] = serde_json::Value::Array(skill_ids);

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_rejects_empty_email_fields_and_overflow_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        val["email"]["subject"] = serde_json::json!("");
        assert!(validate_selection_schema(&val).is_err());

        val["email"]["subject"] = serde_json::json!("a".repeat(151));
        assert!(validate_selection_schema(&val).is_err());

        val["email"]["subject"] = serde_json::json!("Valid Subject");
        val["email"]["body"] = serde_json::json!("");
        assert!(validate_selection_schema(&val).is_err());

        val["email"]["body"] = serde_json::json!("a".repeat(3001));
        assert!(validate_selection_schema(&val).is_err());
    }

    #[test]
    fn test_schema_rejects_missing_required_fields_val_1() {
        let mut val: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/selection/minimal.json"
        ))
        .unwrap();
        val.as_object_mut().unwrap().remove("email");

        let res = validate_selection_schema(&val);
        assert!(res.is_err());
        let errs = res.unwrap_err();
        assert!(errs.iter().any(|e| e.code == "SCHEMA"));
    }

    #[test]
    fn test_schema_accepts_valid_highlight_overrides_d_037() {
        let mut val: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/selection/full.json"))
                .unwrap();
        let hl_id = val["entries"][0]["highlight_ids"][0]
            .as_str()
            .unwrap()
            .to_string();
        val["entries"][0]["highlight_overrides"] = serde_json::json!({
            hl_id.clone(): "Architected a multi-raft Rust storage engine cutting tail latency by 45%."
        });

        let sel = parse_selection_from_value(&val).expect("valid override should parse");
        assert_eq!(
            sel.entries[0]
                .highlight_overrides
                .get(&hl_id)
                .map(String::as_str),
            Some("Architected a multi-raft Rust storage engine cutting tail latency by 45%.")
        );

        let serialized = serde_json::to_value(&sel).unwrap();
        assert!(validate_selection_schema(&serialized).is_ok());
        assert!(serialized["entries"][0]
            .get("highlight_overrides")
            .is_some());
        assert!(serialized["entries"][1]
            .get("highlight_overrides")
            .is_none());
    }

    #[test]
    fn test_schema_rejects_empty_or_too_long_highlight_overrides_d_037() {
        let mut val: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/selection/full.json"))
                .unwrap();
        let hl_id = val["entries"][0]["highlight_ids"][0]
            .as_str()
            .unwrap()
            .to_string();

        val["entries"][0]["highlight_overrides"] = serde_json::json!({ hl_id.clone(): "" });
        assert!(validate_selection_schema(&val).is_err());

        val["entries"][0]["highlight_overrides"] = serde_json::json!({ hl_id: "a".repeat(601) });
        assert!(validate_selection_schema(&val).is_err());
    }
}
