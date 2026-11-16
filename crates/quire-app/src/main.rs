//! Quire application: CLI and Dioxus desktop GUI.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use quire_core::{export_vault_to_toml, import_vault_from_toml, init_pool, CoreError, QuirePaths};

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
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Import { file }) => run_import(file).await,
        Some(Commands::Export { file }) => run_export(file).await,
        None => {
            if cli.mcp {
                eprintln!("MCP mode not yet implemented");
                ExitCode::from(1)
            } else {
                println!("Quire v{}", env!("CARGO_PKG_VERSION"));
                ExitCode::SUCCESS
            }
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
