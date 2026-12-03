//! Quire application: CLI and Tauri v2 desktop GUI.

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
    about = "Quire: local career profile (vault) and CV generator"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Run the MCP server on stdio
    #[arg(long)]
    mcp: bool,

    /// Expose profile/vault write and application-tracker MCP tools (requires --mcp, D-031)
    #[arg(long, default_value_t = false)]
    allow_vault_writes: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Import career profile (vault) from a TOML file (replaces current profile)
    Import {
        /// Path to the TOML file to import
        file: PathBuf,
    },
    /// Export career profile (vault) to a TOML file
    Export {
        /// Path to the destination TOML file
        file: PathBuf,
    },
    /// Auto-fill career profile from an unstructured resume/CV text file using an AI agent (D-029)
    Autofill {
        /// Path to the resume/CV text file
        file: PathBuf,

        /// Agent runner to use ("claude" or "agy"; defaults to settings.agent.runner)
        #[arg(long)]
        runner: Option<String>,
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
    /// Run the agent to generate a tailored CV draft for an application (SPEC 11, CLI-2, D-028)
    Generate {
        /// Application ID to generate CV for
        application_id: String,

        /// Agent runner override ("claude" or "agy")
        #[arg(long)]
        runner: Option<String>,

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
    /// Register quire --mcp with Claude Code and/or Antigravity (agy) for interactive use (SPEC 11, D-028)
    #[command(name = "install-mcp")]
    InstallMcp {
        /// Target agent CLI to register with ("claude", "agy", or "all"; defaults to "claude")
        #[arg(long)]
        runner: Option<String>,
    },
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

fn main() -> ExitCode {
    let cli = Cli::parse();

    // ARCH-3, INV-4: Run CLI subcommands and --mcp before any Tauri GUI initialization.
    // Launch desktop GUI only when invoked with no subcommand and without --mcp.
    if !cli.mcp && cli.command.is_none() {
        let paths = match QuirePaths::resolve() {
            Ok(p) => p,
            Err(err) => {
                eprintln!("Internal error resolving quire paths: {}", err);
                return ExitCode::from(2);
            }
        };
        return gui::launch_gui(paths);
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("Internal error initializing async runtime: {}", err);
            return ExitCode::from(2);
        }
    };

    rt.block_on(async move {
        // ARCH-3, INV-4, MCP-1: In --mcp mode, enter stdio MCP server before any GUI code
        if cli.mcp {
            return run_mcp(cli.allow_vault_writes).await;
        }

        match cli.command {
            Some(Commands::Import { file }) => run_import(file).await,
            Some(Commands::Export { file }) => run_export(file).await,
            Some(Commands::Autofill { file, runner }) => run_autofill(file, runner).await,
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
                runner,
                json,
            }) => run_generate(application_id, runner, json).await,
            Some(Commands::Doctor { json }) => run_doctor(json).await,
            Some(Commands::Artifact { command }) => match command {
                ArtifactCommands::Export { artifact_id, out } => {
                    run_artifact_export(artifact_id, out).await
                }
            },
            Some(Commands::InstallMcp { runner }) => run_install_mcp(runner).await,
            None => unreachable!("GUI mode handled before Tokio runtime startup"),
        }
    })
}

async fn run_mcp(allow_vault_writes: bool) -> ExitCode {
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

    match quire_mcp::run_stdio_server(pool, allow_vault_writes).await {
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
        Err(CoreError::Io(err)) => {
            // The only file written is --out, so an I/O error is a bad destination path.
            eprintln!(
                "Error writing '{}': {}. Choose a writable --out path.",
                out.display(),
                err
            );
            ExitCode::from(1)
        }
        Err(err) => {
            eprintln!("Error exporting artifact: {}", err);
            ExitCode::from(core_error_exit_code(&err))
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
            Ok(fetched) => match confirm_fetched_text(fetched.text) {
                Ok(Some(text)) => (text, Some(fetched.fetched_at)),
                Ok(None) => {
                    eprintln!(
                        "Not saved. Answer 'y' to save the fetched text, or pass --jd-file instead of fetching."
                    );
                    return ExitCode::from(1);
                }
                Err(err) => {
                    eprintln!("Error confirming the fetched job description: {err}");
                    return ExitCode::from(1);
                }
            },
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

/// INTAKE-3: show fetched text and ask whether to save, edit or discard it. Returns
/// `None` when the user declines or stdin is closed, so nothing is ever saved unconfirmed.
/// The preview and prompt go to stderr so stdout stays the application id (CLI-1).
fn confirm_fetched_text(mut text: String) -> std::io::Result<Option<String>> {
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    loop {
        eprintln!(
            "--- Fetched job description ({} characters) ---\n{}\n--- End of job description ---",
            text.chars().count(),
            text
        );
        eprint!("Save this job description? [y]es / [e]dit / [N]o: ");
        std::io::stderr().flush()?;
        let mut answer = String::new();
        if stdin.lock().read_line(&mut answer)? == 0 {
            return Ok(None);
        }
        match answer.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" => return Ok(Some(text)),
            "e" | "edit" => text = edit_in_editor(&text)?,
            _ => return Ok(None),
        }
    }
}

/// Open `text` in `$VISUAL`, `$EDITOR` or `vi` and return the edited contents (INTAKE-3).
fn edit_in_editor(text: &str) -> std::io::Result<String> {
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .unwrap_or_else(|_| "vi".to_string());
    let mut parts = editor.split_whitespace();
    let program = parts
        .next()
        .ok_or_else(|| std::io::Error::other("$EDITOR is empty; set it to an editor command"))?;
    let path = std::env::temp_dir().join(format!("quire-jd-{}.txt", quire_core::new_id()));
    std::fs::write(&path, text)?;
    let status = std::process::Command::new(program)
        .args(parts)
        .arg(&path)
        .status();
    let edited = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    let status = status?;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "editor '{editor}' exited with {status}"
        )));
    }
    edited
}

/// CLI-1: 1 for errors the user can fix (bad input, a missing item, a database that needs
/// a newer Quire), 2 for internal failures.
fn core_error_exit_code(err: &CoreError) -> u8 {
    match err {
        CoreError::NotFound(_)
        | CoreError::Validation(_)
        | CoreError::ReferencedByArtifact(_)
        | CoreError::NonAbsolutePath(_)
        | CoreError::NewerSchemaVersion { .. }
        | CoreError::Fetch(_) => 1,
        CoreError::ProjectDirsNotFound
        | CoreError::CreateDir { .. }
        | CoreError::Database(_)
        | CoreError::Migration(_)
        | CoreError::Io(_)
        | CoreError::Render(_) => 2,
    }
}

/// CLI-1 for `quire generate`: the user can fix a missing or logged-out `claude`, an unknown
/// application or template, and a run they cancelled. Agent misbehaviour (timeout, bad or
/// invalid output, crash) is not the user's input, so it counts as internal.
fn agent_error_exit_code(err: &quire_agent::AgentError) -> u8 {
    use quire_agent::AgentError;
    use quire_core::PipelineError;
    match err {
        AgentError::CliNotFound(_) | AgentError::NotLoggedIn(_) | AgentError::Cancelled { .. } => 1,
        AgentError::Core(e) | AgentError::Pipeline(PipelineError::Core(e)) => {
            core_error_exit_code(e)
        }
        AgentError::Pipeline(
            PipelineError::ApplicationNotFound(_) | PipelineError::TemplateNotFound(_),
        ) => 1,
        AgentError::Pipeline(
            PipelineError::Validation(_) | PipelineError::Render(_) | PipelineError::Database(_),
        )
        | AgentError::TimedOut { .. }
        | AgentError::ProcessFailed { .. }
        | AgentError::ParseError(_)
        | AgentError::MissingStructuredOutput(_)
        | AgentError::AgentReportedError(_)
        | AgentError::Io(_)
        | AgentError::Other(_) => 2,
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

async fn run_autofill(file: PathBuf, runner_override: Option<String>) -> ExitCode {
    let resume_text = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Error reading resume file '{}': {}", file.display(), err);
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
    let settings = quire_core::Settings::load(&paths).unwrap_or_default();
    let cancel = tokio_util::sync::CancellationToken::new();

    match quire_agent::autofill_profile_from_text(
        &pool,
        &paths,
        &settings,
        runner_override.as_deref(),
        &resume_text,
        cancel,
    )
    .await
    {
        Ok(summary) => {
            println!(
                "Auto-filled profile from {}: {} links, {} tags, {} skills, {} entries, {} highlights",
                file.display(),
                summary.links_count,
                summary.tags_count,
                summary.skills_count,
                summary.entries_count,
                summary.highlights_count
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Auto-fill failed: {}", err);
            ExitCode::from(agent_error_exit_code(&err))
        }
    }
}

async fn run_generate(
    application_id: String,
    runner_override: Option<String>,
    json: bool,
) -> ExitCode {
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

    let runner =
        quire_agent::AnyRunner::from_settings(&paths, &settings, runner_override.as_deref());

    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let cancel = tokio_util::sync::CancellationToken::new();

    // AGENT-9/AGENT-10: Ctrl-C cancels the run, so the runner kills the claude process
    // group and orchestration records the run as cancelled instead of leaving it running.
    let ctrl_c_cancel = cancel.clone();
    let ctrl_c_handle = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            eprintln!("Cancelling agent run...");
            ctrl_c_cancel.cancel();
        }
    });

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

    ctrl_c_handle.abort();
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
                ExitCode::from(2)
            }
        }
        Err(err) => {
            eprintln!("Generate failed: {}", err);
            ExitCode::from(agent_error_exit_code(&err))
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

    // 5. Claude & AGY availability (AGENT-1, D-028)
    let settings = paths_res
        .as_ref()
        .ok()
        .and_then(|p| quire_core::Settings::load(p).ok())
        .unwrap_or_default();

    let mut claude_runner = quire_agent::ClaudeRunner::new();
    if let Ok(ref paths) = paths_res {
        claude_runner = claude_runner.with_paths(paths.clone());
    }
    claude_runner = claude_runner.with_settings(settings.clone());
    if let Ok(cli_path) = std::env::var("QUIRE_CLAUDE_PATH") {
        claude_runner = claude_runner.with_cli_path(cli_path);
    }

    match claude_runner.check().await {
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

    // Check agy CLI when configured as the active runner or when QUIRE_AGY_PATH is set
    if settings.agent.runner == "agy" || std::env::var("QUIRE_AGY_PATH").is_ok() {
        let mut agy_runner = quire_agent::AgyRunner::new();
        if let Ok(ref paths) = paths_res {
            agy_runner = agy_runner.with_paths(paths.clone());
        }
        agy_runner = agy_runner.with_settings(settings);
        if let Ok(cli_path) = std::env::var("QUIRE_AGY_PATH") {
            agy_runner = agy_runner.with_cli_path(cli_path);
        }

        match agy_runner.check().await {
            Ok(info) => checks.push(CheckResult {
                name: "agy_cli",
                passed: true,
                message: format!("Found {} ({}) at {}", info.name, info.version, info.path),
            }),
            Err(e) => checks.push(CheckResult {
                name: "agy_cli",
                passed: false,
                message: format!("{}", e),
            }),
        }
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

/// Resolve the path to the Antigravity (`agy`) MCP configuration file (`mcp_config.json`, D-028).
///
/// Priority:
/// 1. `QUIRE_AGY_CONFIG_PATH` env var (explicit override)
/// 2. If `QUIRE_DATA_DIR` is set, `<QuirePaths.config_dir>/agy_mcp_config.json`
/// 3. Standard user home directory `~/.gemini/config/mcp_config.json`
pub fn resolve_agy_config_path() -> Result<PathBuf, String> {
    if let Ok(path_str) = std::env::var("QUIRE_AGY_CONFIG_PATH") {
        let trimmed = path_str.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }

    if std::env::var("QUIRE_DATA_DIR").is_ok() {
        let paths = QuirePaths::resolve().map_err(|e| e.to_string())?;
        return Ok(paths.config_dir.join("agy_mcp_config.json"));
    }

    if let Some(base_dirs) = directories::BaseDirs::new() {
        Ok(base_dirs
            .home_dir()
            .join(".gemini")
            .join("config")
            .join("mcp_config.json"))
    } else {
        Err("failed to determine user home directory".to_string())
    }
}

/// Read-only check whether `mcpServers.quire` is registered in `config_path`.
/// Never creates or modifies files.
pub(crate) fn is_mcp_installed_at(config_path: &Path) -> bool {
    if !config_path.exists() {
        return false;
    }
    let Ok(content) = std::fs::read_to_string(config_path) else {
        return false;
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&content) else {
        return false;
    };
    root.get("mcpServers")
        .and_then(|v| v.as_object())
        .and_then(|servers| servers.get("quire"))
        .and_then(|entry| entry.get("command"))
        .and_then(|cmd| cmd.as_str())
        .is_some_and(|cmd| !cmd.trim().is_empty())
}

/// Read-only check whether Quire MCP is registered for `"claude"` or `"agy"`.
pub(crate) fn is_mcp_installed_for_runner(runner: &str) -> bool {
    let path_res = match runner {
        "claude" => resolve_claude_config_path(),
        "agy" => resolve_agy_config_path(),
        _ => return false,
    };
    path_res.map(|p| is_mcp_installed_at(&p)).unwrap_or(false)
}

/// Result of registering Quire MCP for a single runner target.
#[derive(Debug, Clone)]
pub(crate) struct InstalledMcpTarget {
    pub path: PathBuf,
    pub outcome: InstallMcpOutcome,
}

/// Resolve the current `quire` executable path as a string.
pub(crate) fn current_quire_exe_string() -> Result<String, String> {
    let current_exe = std::env::current_exe()
        .map(|p| p.canonicalize().unwrap_or(p))
        .map_err(|err| format!("Error resolving current executable path: {err}"))?;
    Ok(current_exe.to_string_lossy().to_string())
}

/// Format a human-readable summary for a single MCP installation outcome.
pub(crate) fn format_install_outcome(outcome: &InstallMcpOutcome, exe_str: &str) -> String {
    match outcome {
        InstallMcpOutcome::Created { path } => format!(
            "Created {} and registered Quire MCP server:\n  command: \"{}\"\n  args: [\"--mcp\"]",
            path.display(),
            exe_str
        ),
        InstallMcpOutcome::Added { path } => format!(
            "Updated {}: added Quire MCP server:\n  command: \"{}\"\n  args: [\"--mcp\"]",
            path.display(),
            exe_str
        ),
        InstallMcpOutcome::Updated {
            path,
            old_command,
            old_args,
        } => format!(
            "Updated {}: modified Quire MCP server registration:\n  previous command: {:?}, args: {:?}\n  new command: \"{}\", args: [\"--mcp\"]",
            path.display(),
            old_command,
            old_args,
            exe_str
        ),
        InstallMcpOutcome::AlreadyUpToDate { path } => format!(
            "Quire MCP server is already up to date in {}:\n  command: \"{}\"\n  args: [\"--mcp\"]",
            path.display(),
            exe_str
        ),
    }
}

/// Shared MCP registration helper used by both `quire install-mcp` CLI and Tauri GUI commands.
///
/// Validates `target` is `"claude"`, `"agy"`, or `"all"`.
pub(crate) fn install_mcp_for_target(
    target: &str,
) -> Result<(String, Vec<InstalledMcpTarget>), (u8, String)> {
    let normalized = target.trim().to_ascii_lowercase();
    let install_claude = normalized == "claude" || normalized == "all";
    let install_agy = normalized == "agy" || normalized == "all";

    if !install_claude && !install_agy {
        return Err((
            1,
            format!(
                "unknown runner '{}'. Supported values: claude, agy, all",
                normalized
            ),
        ));
    }

    let exe_str = current_quire_exe_string().map_err(|e| (2, e))?;
    let mut results = Vec::new();

    if install_claude {
        let config_path = resolve_claude_config_path().map_err(|err| {
            (
                2,
                format!("Error resolving Claude configuration path: {err}"),
            )
        })?;
        let outcome = install_mcp_to_config(&config_path, &exe_str).map_err(|err| {
            (
                1,
                format!(
                    "Error updating Claude configuration '{}': {err}",
                    config_path.display()
                ),
            )
        })?;
        results.push(InstalledMcpTarget {
            path: config_path,
            outcome,
        });
    }

    if install_agy {
        let config_path = resolve_agy_config_path()
            .map_err(|err| (2, format!("Error resolving AGY configuration path: {err}")))?;
        let outcome = install_mcp_to_config(&config_path, &exe_str).map_err(|err| {
            (
                1,
                format!(
                    "Error updating AGY configuration '{}': {err}",
                    config_path.display()
                ),
            )
        })?;
        results.push(InstalledMcpTarget {
            path: config_path,
            outcome,
        });
    }

    Ok((exe_str, results))
}

async fn run_install_mcp(runner: Option<String>) -> ExitCode {
    let target = runner.as_deref().unwrap_or("claude");
    match install_mcp_for_target(target) {
        Ok((exe_str, results)) => {
            for item in &results {
                println!("{}", format_install_outcome(&item.outcome, &exe_str));
            }
            ExitCode::SUCCESS
        }
        Err((code, msg)) => {
            if msg.starts_with("Error ") {
                eprintln!("{msg}");
            } else {
                eprintln!("Error: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quire_agent::AgentError;

    // CLI-1: user-fixable errors exit 1.
    #[test]
    fn test_exit_code_user_errors_are_1() {
        assert_eq!(core_error_exit_code(&CoreError::NotFound("x".into())), 1);
        assert_eq!(core_error_exit_code(&CoreError::Validation("x".into())), 1);
        assert_eq!(
            agent_error_exit_code(&AgentError::CliNotFound("x".into())),
            1
        );
        assert_eq!(
            agent_error_exit_code(&AgentError::Cancelled { stderr_tail: None }),
            1
        );
        assert_eq!(
            agent_error_exit_code(&AgentError::Pipeline(
                quire_core::PipelineError::ApplicationNotFound("x".into())
            )),
            1
        );
    }

    // CLI-1: internal failures exit 2.
    #[test]
    fn test_exit_code_internal_errors_are_2() {
        assert_eq!(
            core_error_exit_code(&CoreError::Database(quire_core::sqlx::Error::PoolClosed)),
            2
        );
        assert_eq!(
            agent_error_exit_code(&AgentError::Core(CoreError::Io(std::io::Error::other("x")))),
            2
        );
        assert_eq!(
            agent_error_exit_code(&AgentError::TimedOut {
                timeout_secs: 1,
                stderr_tail: None
            }),
            2
        );
        assert_eq!(
            agent_error_exit_code(&AgentError::ParseError("x".into())),
            2
        );
    }
}
