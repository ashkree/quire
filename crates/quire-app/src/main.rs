//! Quire application: CLI and Dioxus desktop GUI.

pub mod gui;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use quire_agent::AgentRunner;
use quire_core::{
    export_vault_to_toml, get_application, get_default_template, get_template_by_name,
    import_vault_from_toml, init_pool, render, resolve, CoreError, QuirePaths, Selection,
    VaultSnapshot, DEFAULT_TEMPLATE,
};

#[derive(Parser, Debug)]
#[command(
    name = "quire",
    version,
    about = "Quire: local career vault and CV generator"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Run the MCP server on stdio
    #[arg(long)]
    mcp: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Import vault from a TOML file (replaces current vault)
    Import {
        /// Path to the TOML file to import
        file: PathBuf,
    },
    /// Export vault to a TOML file
    Export {
        /// Path to the destination TOML file
        file: PathBuf,
    },
    /// Validate, resolve and render a selection to PDF without the agent (SPEC 11)
    Render {
        /// Path to the selection JSON file
        selection: PathBuf,

        /// Application ID to render for
        #[arg(long)]
        application: String,

        /// Template name (defaults to active default template)
        #[arg(long)]
        template: Option<String>,

        /// Destination path for the rendered PDF
        #[arg(long)]
        out: PathBuf,
    },
    /// Mark a draft artifact final, updating application status to drafted and exporting PDF (SPEC 11, SET-1)
    Finalise {
        /// ID of the artifact to finalise
        artifact_id: String,
    },
    /// Manage job applications (SPEC 11)
    App {
        #[command(subcommand)]
        command: AppCommands,
    },
    /// Run the agent to generate a tailored CV draft for an application (SPEC 11, CLI-2)
    Generate {
        /// Application ID to generate CV for
        application_id: String,

        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Check system environment, database, fonts, templates, and agent availability (SPEC 11, CLI-2)
    Doctor {
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Artifact operations (SPEC 11)
    Artifact {
        #[command(subcommand)]
        command: ArtifactCommands,
    },
    /// Register quire --mcp with Claude Code for interactive use (SPEC 11)
    #[command(name = "install-mcp")]
    InstallMcp,
}

#[derive(Subcommand, Debug)]
enum AppCommands {
    /// Add a new job application (SPEC 11, INTAKE-1, INTAKE-5, INTAKE-6)
    Add {
        /// Company name
        #[arg(long)]
        company: String,

        /// Role / job title
        #[arg(long)]
        role: String,

        /// Path to file containing job description text
        #[arg(long)]
        jd_file: Option<PathBuf>,

        /// Source URL of the job posting
        #[arg(long)]
        url: Option<String>,
    },
    /// List all job applications (SPEC 11, CLI-2)
    List {
        /// Output as JSON array
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ArtifactCommands {
    /// Export stored PDF bytes for an artifact to a file (SPEC 11)
    Export {
        /// ID of the artifact to export
        artifact_id: String,

        /// Destination path for the PDF file
        #[arg(long)]
        out: PathBuf,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    // ARCH-3, INV-4, MCP-1: In --mcp mode, enter stdio MCP server before any GUI code
    if cli.mcp {
        return run_mcp().await;
    }

    match cli.command {
        Some(Commands::Import { file }) => run_import(file).await,
        Some(Commands::Export { file }) => run_export(file).await,
        Some(Commands::Render {
            selection,
            application,
            template,
            out,
        }) => run_render(selection, application, template, out).await,
        Some(Commands::Finalise { artifact_id }) => run_finalise(artifact_id).await,
        Some(Commands::App { command }) => match command {
            AppCommands::Add {
                company,
                role,
                jd_file,
                url,
            } => run_app_add(company, role, jd_file, url).await,
            AppCommands::List { json } => run_app_list(json).await,
        },
        Some(Commands::Generate {
            application_id,
            json,
        }) => run_generate(application_id, json).await,
        Some(Commands::Doctor { json }) => run_doctor(json).await,
        Some(Commands::Artifact { command }) => match command {
            ArtifactCommands::Export { artifact_id, out } => {
                run_artifact_export(artifact_id, out).await
            }
        },
        Some(Commands::InstallMcp) => run_install_mcp().await,
        None => gui::run_gui(),
    }
}

async fn run_mcp() -> ExitCode {
    // MCP-2, INV-4: Ensure tracing logs exclusively to stderr. Stdout is strictly for JSON-RPC.
    let env_filter = tracing_subscriber::EnvFilter::try_from_env("QUIRE_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_writer(std::io::stderr)
        .init();

    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            tracing::error!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };

    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            tracing::error!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    match quire_mcp::run_stdio_server(pool).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("MCP server error: {}", err);
            ExitCode::from(1)
        }
    }
}

async fn run_import(file: PathBuf) -> ExitCode {
    let toml_str = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Error reading file '{}': {}", file.display(), err);
            return ExitCode::from(1);
        }
    };

    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };

    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    match import_vault_from_toml(&pool, &toml_str).await {
        Ok(summary) => {
            println!(
                "Imported vault from {}: profile, {} links, {} tags, {} skills, {} entries, {} highlights",
                file.display(),
                summary.links_count,
                summary.tags_count,
                summary.skills_count,
                summary.entries_count,
                summary.highlights_count
            );
            ExitCode::SUCCESS
        }
        Err(CoreError::Validation(msg)) => {
            eprintln!("Validation error:\n{}", msg);
            ExitCode::from(1)
        }
        Err(CoreError::ReferencedByArtifact(msg)) => {
            eprintln!("Artifact reference conflict:\n{}", msg);
            ExitCode::from(1)
        }
        Err(CoreError::NotFound(msg)) => {
            eprintln!("Error: {}", msg);
            ExitCode::from(1)
        }
        Err(err) => {
            eprintln!("Internal error: {}", err);
            ExitCode::from(2)
        }
    }
}

async fn run_export(file: PathBuf) -> ExitCode {
    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };

    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    let toml_str = match export_vault_to_toml(&pool).await {
        Ok(s) => s,
        Err(CoreError::NotFound(msg)) => {
            eprintln!("Export error: {}", msg);
            return ExitCode::from(1);
        }
        Err(CoreError::Validation(msg)) => {
            eprintln!("Export validation error: {}", msg);
            return ExitCode::from(1);
        }
        Err(err) => {
            eprintln!("Internal error: {}", err);
            return ExitCode::from(2);
        }
    };

    if let Err(err) = std::fs::write(&file, toml_str) {
        eprintln!("Error writing file '{}': {}", file.display(), err);
        return ExitCode::from(1);
    }

    println!("Exported vault to {}", file.display());
    ExitCode::SUCCESS
}

async fn run_render(
    selection_file: PathBuf,
    application_id: String,
    template_name: Option<String>,
    out_file: PathBuf,
) -> ExitCode {
    let selection_json = match std::fs::read_to_string(&selection_file) {
        Ok(s) => s,
        Err(err) => {
            eprintln!(
                "Error reading selection file '{}': {}",
                selection_file.display(),
                err
            );
            return ExitCode::from(1);
        }
    };

    let selection: Selection = match serde_json::from_str(&selection_json) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Error parsing selection JSON: {}", err);
            return ExitCode::from(1);
        }
    };

    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };

    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    // Verify application exists (SPEC 11)
    match get_application(&pool, &application_id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            eprintln!("Application '{}' not found", application_id);
            return ExitCode::from(1);
        }
        Err(err) => {
            eprintln!("Internal error retrieving application: {}", err);
            return ExitCode::from(2);
        }
    }

    // Load template source and page target
    let (template_source, page_target) = if let Some(name) = template_name {
        match get_template_by_name(&pool, &name).await {
            Ok(Some(tmpl)) => (tmpl.typst_source, tmpl.page_target),
            Ok(None) => {
                eprintln!("Template '{}' not found", name);
                return ExitCode::from(1);
            }
            Err(err) => {
                eprintln!("Internal error retrieving template: {}", err);
                return ExitCode::from(2);
            }
        }
    } else {
        match get_default_template(&pool).await {
            Ok(Some(tmpl)) => (tmpl.typst_source, tmpl.page_target),
            Ok(None) => (DEFAULT_TEMPLATE.to_string(), 1),
            Err(err) => {
                eprintln!("Internal error retrieving default template: {}", err);
                return ExitCode::from(2);
            }
        }
    };

    // Load vault snapshot
    let snapshot = match VaultSnapshot::load(&pool).await {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Internal error loading vault snapshot: {}", err);
            return ExitCode::from(2);
        }
    };

    // Run selection validation (VAL-1 to VAL-5, VAL-7)
    let mut warnings = match quire_core::validate(&selection, &snapshot) {
        Ok(w) => w,
        Err(errs) => {
            for err in &errs {
                eprintln!(
                    "Validation error [{}]: {} ({})",
                    err.code, err.message, err.path
                );
            }
            return ExitCode::from(1);
        }
    };

    // Resolve selection against snapshot
    let resolved_cv = resolve(&selection, &snapshot);

    // Render PDF
    let output = match render(&template_source, &resolved_cv) {
        Ok(out) => out,
        Err(err) => {
            eprintln!("Render error: {}", err.message);
            for diag in &err.diagnostics {
                eprintln!("  {}", diag.message);
            }
            return ExitCode::from(1);
        }
    };

    warnings.extend(output.warnings);

    // VAL-6: Check page count against template target
    if output.page_count > page_target as u32 {
        warnings.push(quire_core::Warning {
            code: "OVER_PAGE_TARGET".to_string(),
            message: format!(
                "Rendered CV has {} pages, exceeding template page target of {}",
                output.page_count, page_target
            ),
        });
    }

    // Print all warnings to stderr (CLI-1)
    for w in &warnings {
        eprintln!("Warning [{}]: {}", w.code, w.message);
    }

    // Write PDF to out_file
    if let Err(err) = std::fs::write(&out_file, &output.pdf) {
        eprintln!("Error writing PDF to '{}': {}", out_file.display(), err);
        return ExitCode::from(1);
    }

    // CLI-1 / SPEC 11: Human output on stdout, prints page count
    println!(
        "Rendered {} page(s) to {}",
        output.page_count,
        out_file.display()
    );
    ExitCode::SUCCESS
}

async fn run_finalise(artifact_id: String) -> ExitCode {
    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };
    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    let settings = quire_core::Settings::load(&paths).unwrap_or_default();
    let export_dir = settings.export_dir(&paths);
    let filename_template = &settings.export.filename;

    match quire_core::finalise_artifact_with_export(
        &pool,
        &artifact_id,
        Some(&export_dir),
        Some(filename_template),
    )
    .await
    {
        Ok(res) => {
            println!(
                "Finalised artifact {} for application {}",
                res.artifact.id, res.artifact.application_id
            );
            if let Some(path) = res.exported_path {
                println!("Exported PDF to {}", path.display());
            }
            if let Some(warning) = res.export_warning {
                eprintln!("Warning: {}", warning);
            }
            ExitCode::SUCCESS
        }
        Err(CoreError::NotFound(msg)) => {
            eprintln!("Not found: {}", msg);
            ExitCode::from(1)
        }
        Err(CoreError::Validation(msg)) => {
            eprintln!("Validation error: {}", msg);
            ExitCode::from(1)
        }
        Err(err) => {
            eprintln!("Internal error: {}", err);
            ExitCode::from(2)
        }
    }
}

async fn run_artifact_export(artifact_id: String, out: PathBuf) -> ExitCode {
    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };
    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    match quire_core::export_artifact_pdf(&pool, &artifact_id, &out).await {
        Ok(bytes_written) => {
            println!("Exported {} bytes to {}", bytes_written, out.display());
            ExitCode::SUCCESS
        }
        Err(CoreError::NotFound(msg)) => {
            eprintln!("Not found: {}", msg);
            ExitCode::from(1)
        }
        Err(err) => {
            eprintln!("Error exporting artifact: {}", err);
            ExitCode::from(1)
        }
    }
}

async fn run_app_add(
    company: String,
    role: String,
    jd_file: Option<PathBuf>,
    url: Option<String>,
) -> ExitCode {
    if jd_file.is_none() && url.is_none() {
        eprintln!("Error: either --jd-file <path> or --url <url> must be provided");
        return ExitCode::from(1);
    }

    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };
    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    let settings = quire_core::Settings::load(&paths).unwrap_or_default();

    let (jd_text, fetched_at) = if let Some(path) = jd_file {
        match std::fs::read_to_string(&path) {
            Ok(s) => (s, None),
            Err(err) => {
                eprintln!("Error reading jd file '{}': {}", path.display(), err);
                return ExitCode::from(1);
            }
        }
    } else if let Some(ref target_url) = url {
        let options = quire_core::FetchOptions {
            use_jina: settings.intake.use_jina,
            ..Default::default()
        };
        match quire_core::fetch_url_job_description(target_url, &options).await {
            Ok(fetched) => (fetched.text, Some(fetched.fetched_at)),
            Err(err) => {
                eprintln!(
                    "Error fetching job description from URL '{}': {}",
                    target_url, err
                );
                return ExitCode::from(1);
            }
        }
    } else {
        (String::new(), None)
    };

    match quire_core::intake_application_with_fetched_at(
        &pool,
        &company,
        &role,
        &jd_text,
        url.as_deref(),
        fetched_at.as_deref(),
    )
    .await
    {
        Ok(result) => {
            for warning in result.warnings {
                eprintln!("Warning: {}", warning);
            }
            println!("{}", result.application.id);
            ExitCode::SUCCESS
        }
        Err(CoreError::Validation(msg)) => {
            eprintln!("Validation error: {}", msg);
            ExitCode::from(1)
        }
        Err(err) => {
            eprintln!("Internal error: {}", err);
            ExitCode::from(2)
        }
    }
}

async fn run_app_list(json: bool) -> ExitCode {
    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };
    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };

    match quire_core::list_applications(&pool).await {
        Ok(apps) => {
            if json {
                match serde_json::to_string_pretty(&apps) {
                    Ok(json_str) => {
                        println!("{}", json_str);
                        ExitCode::SUCCESS
                    }
                    Err(err) => {
                        eprintln!("Internal error serializing JSON: {}", err);
                        ExitCode::from(2)
                    }
                }
            } else {
                if apps.is_empty() {
                    println!("No applications found.");
                } else {
                    println!(
                        "{:<36}  {:<20}  {:<24}  {:<10}  {:<8}",
                        "ID", "COMPANY", "ROLE", "STATUS", "ARTIFACT"
                    );
                    for app in apps {
                        println!(
                            "{:<36}  {:<20}  {:<24}  {:<10}  {:<8}",
                            app.id, app.company, app.role, app.status, app.latest_artifact_state
                        );
                    }
                }
                ExitCode::SUCCESS
            }
        }
        Err(err) => {
            eprintln!("Internal error: {}", err);
            ExitCode::from(2)
        }
    }
}

async fn run_generate(application_id: String, json: bool) -> ExitCode {
    let paths = match QuirePaths::resolve() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error resolving quire paths: {}", err);
            return ExitCode::from(2);
        }
    };
    let pool = match init_pool(&paths).await {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Internal error initializing database pool: {}", err);
            return ExitCode::from(2);
        }
    };
    let settings = quire_core::Settings::load(&paths).unwrap_or_default();

    // Verify application exists
    match quire_core::get_application(&pool, &application_id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            eprintln!("Error: application '{}' not found", application_id);
            return ExitCode::from(1);
        }
        Err(err) => {
            eprintln!("Database error: {}", err);
            return ExitCode::from(2);
        }
    }

    let mut runner = quire_agent::ClaudeRunner::new()
        .with_paths(paths.clone())
        .with_settings(settings.clone());
    if let Ok(cli_path) = std::env::var("QUIRE_CLAUDE_PATH") {
        runner = runner.with_cli_path(cli_path);
    }

    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let cancel = tokio_util::sync::CancellationToken::new();

    // Spawn progress handler to print events to stderr
    let progress_handle = tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            match ev {
                quire_agent::RunEvent::Started => eprintln!("Progress: Agent run started"),
                quire_agent::RunEvent::ToolCalled { name } => {
                    eprintln!("Progress: Tool called: {}", name)
                }
                quire_agent::RunEvent::Message(msg) => eprintln!("Progress: {}", msg),
                quire_agent::RunEvent::Finished => eprintln!("Progress: Agent run finished"),
            }
        }
    });

    let res = quire_agent::orchestrate_agent_run(
        &runner,
        &pool,
        &paths,
        &settings,
        &application_id,
        tx,
        cancel,
    )
    .await;

    let _ = progress_handle.await;

    match res {
        Ok(orch) => {
            if let Some(artifact) = orch.artifact {
                if json {
                    let out = serde_json::json!({
                        "artifact_id": artifact.id,
                        "run_id": orch.run_id,
                        "version": artifact.version,
                        "page_count": artifact.page_count,
                        "warnings": orch.warnings,
                    });
                    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
                } else {
                    println!("{}", artifact.id);
                    for w in &orch.warnings {
                        println!("Warning: [{}] {}", w.code, w.message);
                    }
                }
                ExitCode::SUCCESS
            } else {
                eprintln!("Error: run completed but no artifact was created");
                ExitCode::from(1)
            }
        }
        Err(err) => {
            eprintln!("Generate failed: {}", err);
            ExitCode::from(1)
        }
    }
}

async fn run_doctor(json: bool) -> ExitCode {
    struct CheckResult {
        name: &'static str,
        passed: bool,
        message: String,
    }

    let mut checks: Vec<CheckResult> = Vec::new();

    // 1. Data and config directories
    let paths_res = QuirePaths::resolve();
    match &paths_res {
        Ok(paths) => match paths.ensure_dirs() {
            Ok(()) => checks.push(CheckResult {
                name: "data_directory",
                passed: true,
                message: format!("Resolved at {}", paths.data_dir.display()),
            }),
            Err(e) => checks.push(CheckResult {
                name: "data_directory",
                passed: false,
                message: format!("Failed to ensure directories: {}", e),
            }),
        },
        Err(e) => checks.push(CheckResult {
            name: "data_directory",
            passed: false,
            message: format!("Failed to resolve paths: {}", e),
        }),
    }

    // 2. Database connection & version
    if let Ok(ref paths) = paths_res {
        match init_pool(paths).await {
            Ok(p) => match quire_core::data_version(&p).await {
                Ok(v) => {
                    checks.push(CheckResult {
                        name: "database",
                        passed: true,
                        message: format!(
                            "Connected (data_version {}) at {}",
                            v,
                            paths.db_path.display()
                        ),
                    });
                }
                Err(e) => checks.push(CheckResult {
                    name: "database",
                    passed: false,
                    message: format!("Database query error: {}", e),
                }),
            },
            Err(e) => checks.push(CheckResult {
                name: "database",
                passed: false,
                message: format!("Failed to init database: {}", e),
            }),
        }
    } else {
        checks.push(CheckResult {
            name: "database",
            passed: false,
            message: "Skipped (paths unresolved)".to_string(),
        });
    }

    // 3. Embedded fonts (INV-7, RENDER-4)
    let fonts = quire_core::embedded_fonts();
    let all_fonts_present = fonts.iter().all(|f| !f.is_empty());
    checks.push(CheckResult {
        name: "embedded_fonts",
        passed: all_fonts_present,
        message: if all_fonts_present {
            "4 embedded fonts loaded (Noto Sans Regular, Bold, Italic, BoldItalic)".to_string()
        } else {
            "Missing embedded font bytes".to_string()
        },
    });

    // 4. Default template compilation (RENDER-3)
    match quire_core::validate_template(quire_core::DEFAULT_TEMPLATE) {
        Ok(()) => checks.push(CheckResult {
            name: "default_template",
            passed: true,
            message: "Default template compiled successfully against full.json".to_string(),
        }),
        Err(e) => checks.push(CheckResult {
            name: "default_template",
            passed: false,
            message: format!("Default template compile error: {}", e),
        }),
    }

    // 5. Claude availability (AGENT-1)
    let settings = paths_res
        .as_ref()
        .ok()
        .and_then(|p| quire_core::Settings::load(p).ok())
        .unwrap_or_default();

    let mut runner = quire_agent::ClaudeRunner::new();
    if let Ok(ref paths) = paths_res {
        runner = runner.with_paths(paths.clone());
    }
    runner = runner.with_settings(settings);
    if let Ok(cli_path) = std::env::var("QUIRE_CLAUDE_PATH") {
        runner = runner.with_cli_path(cli_path);
    }

    match runner.check().await {
        Ok(info) => checks.push(CheckResult {
            name: "claude_cli",
            passed: true,
            message: format!("Found {} ({}) at {}", info.name, info.version, info.path),
        }),
        Err(e) => checks.push(CheckResult {
            name: "claude_cli",
            passed: false,
            message: format!("{}", e),
        }),
    }

    let all_passed = checks.iter().all(|c| c.passed);

    if json {
        let json_checks: Vec<_> = checks
            .into_iter()
            .map(|c| {
                serde_json::json!({
                    "name": c.name,
                    "passed": c.passed,
                    "message": c.message,
                })
            })
            .collect();
        let report = serde_json::json!({
            "all_passed": all_passed,
            "checks": json_checks,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        for c in &checks {
            let tag = if c.passed { "[PASS]" } else { "[FAIL]" };
            println!("{} {}: {}", tag, c.name, c.message);
        }
    }

    if all_passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// Outcome of installing the MCP server into the Claude configuration (SPEC 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallMcpOutcome {
    Created {
        path: PathBuf,
    },
    Added {
        path: PathBuf,
    },
    Updated {
        path: PathBuf,
        old_command: Option<String>,
        old_args: Option<Vec<String>>,
    },
    AlreadyUpToDate {
        path: PathBuf,
    },
}

/// Resolve the path to the Claude configuration file for MCP registration.
///
/// Priority:
/// 1. `QUIRE_CLAUDE_CONFIG_PATH` env var (explicit override)
/// 2. If `QUIRE_DATA_DIR` is set, `<QuirePaths.config_dir>/claude.json` to keep tests hermetic
/// 3. Standard user home directory `~/.claude.json`
pub fn resolve_claude_config_path() -> Result<PathBuf, String> {
    if let Ok(path_str) = std::env::var("QUIRE_CLAUDE_CONFIG_PATH") {
        let trimmed = path_str.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }

    if std::env::var("QUIRE_DATA_DIR").is_ok() {
        let paths = QuirePaths::resolve().map_err(|e| e.to_string())?;
        return Ok(paths.config_dir.join("claude.json"));
    }

    if let Some(base_dirs) = directories::BaseDirs::new() {
        Ok(base_dirs.home_dir().join(".claude.json"))
    } else {
        Err("failed to determine user home directory".to_string())
    }
}

/// Register the current binary with `--mcp` in the specified Claude JSON configuration.
///
/// Strictly idempotent: if `mcpServers.quire` already points to `exe_path` with `["--mcp"]`,
/// returns `InstallMcpOutcome::AlreadyUpToDate` without modifying the file.
pub fn install_mcp_to_config(
    config_path: &Path,
    exe_path: &str,
) -> Result<InstallMcpOutcome, String> {
    let desired_args = vec!["--mcp".to_string()];

    if !config_path.exists() {
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }

        let mut mcp_servers = serde_json::Map::new();
        mcp_servers.insert(
            "quire".to_string(),
            serde_json::json!({
                "command": exe_path,
                "args": desired_args,
            }),
        );

        let mut root = serde_json::Map::new();
        root.insert(
            "mcpServers".to_string(),
            serde_json::Value::Object(mcp_servers),
        );

        let json_str = serde_json::to_string_pretty(&serde_json::Value::Object(root))
            .map_err(|e| format!("failed to format JSON: {e}"))?;

        std::fs::write(config_path, format!("{json_str}\n"))
            .map_err(|e| format!("failed to write '{}': {e}", config_path.display()))?;

        return Ok(InstallMcpOutcome::Created {
            path: config_path.to_path_buf(),
        });
    }

    let content = std::fs::read_to_string(config_path)
        .map_err(|e| format!("failed to read '{}': {e}", config_path.display()))?;

    let mut root_val: serde_json::Value = if content.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(&content)
            .map_err(|e| format!("failed to parse '{}' as JSON: {e}", config_path.display()))?
    };

    let root_obj = root_val
        .as_object_mut()
        .ok_or_else(|| format!("'{}' root is not a JSON object", config_path.display()))?;

    let mcp_servers_val = root_obj
        .entry("mcpServers")
        .or_insert_with(|| serde_json::json!({}));

    let mcp_servers_obj = mcp_servers_val.as_object_mut().ok_or_else(|| {
        format!(
            "'mcpServers' in '{}' is not a JSON object",
            config_path.display()
        )
    })?;

    if let Some(existing_quire) = mcp_servers_obj.get("quire") {
        let existing_cmd = existing_quire.get("command").and_then(|v| v.as_str());
        let existing_args = existing_quire
            .get("args")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| item.as_str().map(String::from))
                    .collect::<Vec<_>>()
            });

        let cmd_matches = existing_cmd == Some(exe_path);
        let args_match = existing_args.as_deref() == Some(&["--mcp".to_string()][..]);

        if cmd_matches && args_match {
            return Ok(InstallMcpOutcome::AlreadyUpToDate {
                path: config_path.to_path_buf(),
            });
        }

        let old_command = existing_cmd.map(String::from);
        let old_args = existing_args;

        mcp_servers_obj.insert(
            "quire".to_string(),
            serde_json::json!({
                "command": exe_path,
                "args": desired_args,
            }),
        );

        let json_str = serde_json::to_string_pretty(&root_val)
            .map_err(|e| format!("failed to format JSON: {e}"))?;

        std::fs::write(config_path, format!("{json_str}\n"))
            .map_err(|e| format!("failed to write '{}': {e}", config_path.display()))?;

        Ok(InstallMcpOutcome::Updated {
            path: config_path.to_path_buf(),
            old_command,
            old_args,
        })
    } else {
        mcp_servers_obj.insert(
            "quire".to_string(),
            serde_json::json!({
                "command": exe_path,
                "args": desired_args,
            }),
        );

        let json_str = serde_json::to_string_pretty(&root_val)
            .map_err(|e| format!("failed to format JSON: {e}"))?;

        std::fs::write(config_path, format!("{json_str}\n"))
            .map_err(|e| format!("failed to write '{}': {e}", config_path.display()))?;

        Ok(InstallMcpOutcome::Added {
            path: config_path.to_path_buf(),
        })
    }
}

async fn run_install_mcp() -> ExitCode {
    let current_exe = match std::env::current_exe() {
        Ok(p) => match p.canonicalize() {
            Ok(cp) => cp,
            Err(_) => p,
        },
        Err(err) => {
            eprintln!("Error resolving current executable path: {}", err);
            return ExitCode::from(2);
        }
    };
    let exe_str = current_exe.to_string_lossy().to_string();

    let config_path = match resolve_claude_config_path() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Error resolving Claude configuration path: {}", err);
            return ExitCode::from(2);
        }
    };

    match install_mcp_to_config(&config_path, &exe_str) {
        Ok(outcome) => {
            match outcome {
                InstallMcpOutcome::Created { path } => {
                    println!(
                        "Created {} and registered Quire MCP server:\n  command: \"{}\"\n  args: [\"--mcp\"]",
                        path.display(),
                        exe_str
                    );
                }
                InstallMcpOutcome::Added { path } => {
                    println!(
                        "Updated {}: added Quire MCP server:\n  command: \"{}\"\n  args: [\"--mcp\"]",
                        path.display(),
                        exe_str
                    );
                }
                InstallMcpOutcome::Updated {
                    path,
                    old_command,
                    old_args,
                } => {
                    println!(
                        "Updated {}: modified Quire MCP server registration:\n  previous command: {:?}, args: {:?}\n  new command: \"{}\", args: [\"--mcp\"]",
                        path.display(),
                        old_command,
                        old_args,
                        exe_str
                    );
                }
                InstallMcpOutcome::AlreadyUpToDate { path } => {
                    println!(
                        "Quire MCP server is already up to date in {}:\n  command: \"{}\"\n  args: [\"--mcp\"]",
                        path.display(),
                        exe_str
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!(
                "Error updating Claude configuration '{}': {}",
                config_path.display(),
                err
            );
            ExitCode::from(1)
        }
    }
}
