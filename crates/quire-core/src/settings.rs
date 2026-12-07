//! Application settings management (SPEC 14, SET-1, SET-2, AGENT-1, AGENT-9).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use toml_edit::{value, DocumentMut, Item, Table};

use crate::error::CoreError;
use crate::paths::QuirePaths;

/// Agent runner settings (SPEC 14, D-028).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentSettings {
    /// Active agent runner: `"claude"` (default) or `"agy"` (D-028).
    #[serde(default = "default_runner")]
    pub runner: String,
    /// Absolute path to `claude` CLI binary (resolved on demand per AGENT-1).
    pub claude_path: Option<String>,
    /// Absolute path to `agy` CLI binary (resolved on demand per D-028).
    #[serde(default)]
    pub agy_path: Option<String>,
    /// Model name passed as `--model` when set.
    #[serde(default)]
    pub model: Option<String>,
    /// Timeout in seconds for agent runs (AGENT-9, default 300).
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    /// Maximum budget in USD passed as `--max-budget-usd` (default 1.00).
    #[serde(default = "default_max_budget_usd")]
    pub max_budget_usd: f64,
    /// Whether to run in bare mode (`--bare`, AGENT-7, default false).
    #[serde(default)]
    pub use_bare: bool,
}

fn default_runner() -> String {
    "claude".to_string()
}

fn default_timeout_secs() -> u64 {
    300
}

fn default_max_budget_usd() -> f64 {
    1.00
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            runner: default_runner(),
            claude_path: None,
            agy_path: None,
            model: None,
            timeout_secs: default_timeout_secs(),
            max_budget_usd: default_max_budget_usd(),
            use_bare: false,
        }
    }
}

/// Intake settings (SPEC 14, INTAKE-4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntakeSettings {
    /// Whether to use Jina Reader for URL extraction (default false).
    #[serde(default)]
    pub use_jina: bool,
}

/// Export settings (SPEC 14, SET-1, SET-2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSettings {
    /// Destination directory for exported PDFs (default: system Downloads folder).
    #[serde(default)]
    pub dir: Option<String>,
    /// Filename pattern for exported PDFs (default `"{full_name} - {company} - {role}.pdf"`).
    #[serde(default = "default_export_filename")]
    pub filename: String,
}

fn default_export_filename() -> String {
    "{full_name} - {company} - {role}.pdf".to_string()
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            dir: None,
            filename: default_export_filename(),
        }
    }
}

impl ExportSettings {
    /// Resolve the default export directory: the system Downloads folder,
    /// falling back to `~/Downloads` and finally `<data_dir>/exports` if user
    /// directories cannot be resolved.
    pub fn default_dir(paths: &QuirePaths) -> PathBuf {
        if let Some(user_dirs) = directories::UserDirs::new() {
            if let Some(download_dir) = user_dirs.download_dir() {
                return download_dir.to_path_buf();
            }
            return user_dirs.home_dir().join("Downloads");
        }
        paths.data_dir.join("exports")
    }

    /// Resolve the export directory, falling back to the system Downloads folder if unset (SPEC 14).
    pub fn resolved_dir(&self, paths: &QuirePaths) -> PathBuf {
        match &self.dir {
            Some(d) => PathBuf::from(d),
            None => Self::default_dir(paths),
        }
    }
}

/// Application settings loaded from `settings.toml` (SPEC 14).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub agent: AgentSettings,
    #[serde(default)]
    pub intake: IntakeSettings,
    #[serde(default)]
    pub export: ExportSettings,
    #[serde(skip)]
    pub raw_doc: Option<DocumentMut>,
}

impl PartialEq for Settings {
    fn eq(&self, other: &Self) -> bool {
        self.agent == other.agent && self.intake == other.intake && self.export == other.export
    }
}

impl Settings {
    /// Resolve export directory using loaded settings or defaults.
    pub fn export_dir(&self, paths: &QuirePaths) -> PathBuf {
        self.export.resolved_dir(paths)
    }

    /// Load settings from `<config_dir>/settings.toml`.
    ///
    /// If the file does not exist, returns default settings without error.
    pub fn load(paths: &QuirePaths) -> Result<Self, CoreError> {
        if !paths.settings_path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&paths.settings_path).map_err(|e| {
            CoreError::Validation(format!(
                "Failed to read settings file '{}': {}",
                paths.settings_path.display(),
                e
            ))
        })?;
        Self::load_from_str(&content)
    }

    /// Parse settings from a TOML string, logging warnings for unknown keys and preserving them for round-trip saving.
    pub fn load_from_str(toml_str: &str) -> Result<Self, CoreError> {
        let mut settings: Settings = toml::from_str(toml_str)
            .map_err(|e| CoreError::Validation(format!("Invalid settings.toml format: {}", e)))?;

        let doc: DocumentMut = toml_str.parse().map_err(|e| {
            CoreError::Validation(format!("Failed to parse settings.toml document: {}", e))
        })?;

        scan_and_log_unknown_keys(&doc);

        settings.raw_doc = Some(doc);
        Ok(settings)
    }

    /// Save settings to `<config_dir>/settings.toml`, preserving any unknown keys/comments.
    pub fn save(&self, paths: &QuirePaths) -> Result<(), CoreError> {
        let toml_str = self.to_toml_string()?;
        if let Some(parent) = paths.settings_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                CoreError::Validation(format!(
                    "Failed to create config directory '{}': {}",
                    parent.display(),
                    e
                ))
            })?;
        }
        std::fs::write(&paths.settings_path, toml_str).map_err(|e| {
            CoreError::Validation(format!(
                "Failed to write settings file '{}': {}",
                paths.settings_path.display(),
                e
            ))
        })?;
        Ok(())
    }

    /// Serialize settings to TOML string, updating modified known fields while preserving unknown keys and comments.
    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        let mut doc = self.raw_doc.clone().unwrap_or_default();

        // Update agent section
        let agent_tbl = ensure_table(&mut doc, "agent");
        if self.agent.runner != "claude" || agent_tbl.contains_key("runner") {
            agent_tbl["runner"] = value(&self.agent.runner);
        }
        match &self.agent.claude_path {
            Some(p) => agent_tbl["claude_path"] = value(p),
            None => {
                agent_tbl.remove("claude_path");
            }
        }
        match &self.agent.agy_path {
            Some(p) => agent_tbl["agy_path"] = value(p),
            None => {
                agent_tbl.remove("agy_path");
            }
        }
        match &self.agent.model {
            Some(m) => agent_tbl["model"] = value(m),
            None => {
                agent_tbl.remove("model");
            }
        }
        agent_tbl["timeout_secs"] = value(self.agent.timeout_secs as i64);
        agent_tbl["max_budget_usd"] = value(self.agent.max_budget_usd);
        agent_tbl["use_bare"] = value(self.agent.use_bare);

        // Update intake section
        let intake_tbl = ensure_table(&mut doc, "intake");
        intake_tbl["use_jina"] = value(self.intake.use_jina);

        // Update export section
        let export_tbl = ensure_table(&mut doc, "export");
        match &self.export.dir {
            Some(d) => export_tbl["dir"] = value(d),
            None => {
                export_tbl.remove("dir");
            }
        }
        export_tbl["filename"] = value(&self.export.filename);

        Ok(doc.to_string())
    }
}

fn ensure_table<'a>(doc: &'a mut DocumentMut, key: &str) -> &'a mut Table {
    if !doc.contains_key(key) || !doc[key].is_table() {
        doc[key] = Item::Table(Table::new());
    }
    doc[key].as_table_mut().expect("table must exist")
}

fn scan_and_log_unknown_keys(doc: &DocumentMut) {
    for (key, item) in doc.iter() {
        match key {
            "agent" => {
                if let Some(table) = item.as_table_like() {
                    for (sub_key, _) in table.iter() {
                        if !matches!(
                            sub_key,
                            "runner"
                                | "claude_path"
                                | "agy_path"
                                | "model"
                                | "timeout_secs"
                                | "max_budget_usd"
                                | "use_bare"
                        ) {
                            tracing::warn!("Unknown agent setting: agent.{}", sub_key);
                        }
                    }
                }
            }
            "intake" => {
                if let Some(table) = item.as_table_like() {
                    for (sub_key, _) in table.iter() {
                        if sub_key != "use_jina" {
                            tracing::warn!("Unknown intake setting: intake.{}", sub_key);
                        }
                    }
                }
            }
            "export" => {
                if let Some(table) = item.as_table_like() {
                    for (sub_key, _) in table.iter() {
                        if !matches!(sub_key, "dir" | "filename") {
                            tracing::warn!("Unknown export setting: export.{}", sub_key);
                        }
                    }
                }
            }
            unknown => {
                tracing::warn!("Unknown settings key: {}", unknown);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_settings_defaults_when_file_missing() {
        let temp = TempDir::new().unwrap();
        let paths = QuirePaths::from_base_dir(temp.path().to_path_buf());
        let settings = Settings::load(&paths).expect("loading missing settings should succeed");

        assert_eq!(settings, Settings::default());
        assert_eq!(settings.agent.claude_path, None);
        assert_eq!(settings.agent.model, None);
        assert_eq!(settings.agent.timeout_secs, 300);
        assert_eq!(settings.agent.max_budget_usd, 1.00);
        assert!(!settings.agent.use_bare);
        assert!(!settings.intake.use_jina);
        assert_eq!(settings.export.dir, None);
        assert_eq!(
            settings.export.filename,
            "{full_name} - {company} - {role}.pdf"
        );
        assert_eq!(
            settings.export_dir(&paths),
            ExportSettings::default_dir(&paths)
        );
    }

    #[test]
    fn test_settings_load_custom_values() {
        let toml_data = r#"
[agent]
claude_path = "/usr/local/bin/claude"
model = "claude-3-5-sonnet"
timeout_secs = 600
max_budget_usd = 2.50
use_bare = true

[intake]
use_jina = true

[export]
dir = "/tmp/cv_exports"
filename = "{role}_{company}.pdf"
"#;
        let settings = Settings::load_from_str(toml_data).expect("must parse settings");
        assert_eq!(
            settings.agent.claude_path.as_deref(),
            Some("/usr/local/bin/claude")
        );
        assert_eq!(settings.agent.model.as_deref(), Some("claude-3-5-sonnet"));
        assert_eq!(settings.agent.timeout_secs, 600);
        assert_eq!(settings.agent.max_budget_usd, 2.50);
        assert!(settings.agent.use_bare);
        assert!(settings.intake.use_jina);
        assert_eq!(settings.export.dir.as_deref(), Some("/tmp/cv_exports"));
        assert_eq!(settings.export.filename, "{role}_{company}.pdf");
    }

    #[test]
    fn test_settings_round_trip_preserves_unknown_keys_and_sections() {
        let toml_data = r#"# Top comment
unrecognized_root = "hello"

[agent]
timeout_secs = 450
agent_custom = 123

[export]
filename = "my_cv.pdf"

[custom_section]
feature_flag = true
"#;
        let mut settings = Settings::load_from_str(toml_data).expect("load should succeed");
        assert_eq!(settings.agent.timeout_secs, 450);

        // Modify a known setting
        settings.agent.timeout_secs = 500;
        settings.agent.model = Some("claude-sonnet-4-5".into());

        let saved_str = settings
            .to_toml_string()
            .expect("to_toml_string must succeed");

        // Check that unknown keys and sections are preserved
        assert!(saved_str.contains("unrecognized_root = \"hello\""));
        assert!(saved_str.contains("agent_custom = 123"));
        assert!(saved_str.contains("[custom_section]"));
        assert!(saved_str.contains("feature_flag = true"));

        // Check that modified settings are updated
        assert!(saved_str.contains("timeout_secs = 500"));
        assert!(saved_str.contains("model = \"claude-sonnet-4-5\""));

        // Load again from saved string
        let reloaded = Settings::load_from_str(&saved_str).expect("reloaded settings must parse");
        assert_eq!(reloaded.agent.timeout_secs, 500);
        assert_eq!(reloaded.agent.model.as_deref(), Some("claude-sonnet-4-5"));
    }
}
