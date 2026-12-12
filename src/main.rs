use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use lean_anything::commands::{self, App};
use lean_anything::mcp;

#[derive(Debug, Parser)]
#[command(
    name = "lean-anything",
    version,
    about = "Formalize documents into verified Lean 4 models"
)]
struct Cli {
    /// Print a content-addressed Evidence record.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Scaffold a Lake project that depends on LeanAnything.
    Init {
        path: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long)]
        lean_lib: Option<PathBuf>,
        #[arg(long)]
        force: bool,
        /// `core` (default, no Mathlib) or `mathlib`.
        #[arg(long, default_value = "core")]
        profile: String,
    },
    /// Parse a source document into a passage manifest.
    Ingest {
        source: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Elaborate a Lean file or project.
    Check {
        path: PathBuf,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Query tactic goals at a 1-based position.
    Goals {
        file: PathBuf,
        #[arg(long)]
        line: u32,
        #[arg(long)]
        column: u32,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Query the elaborator hover type at a 1-based position.
    Hover {
        file: PathBuf,
        #[arg(long)]
        line: u32,
        #[arg(long)]
        column: u32,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Run deterministic sorry, axiom, traceability, and faithfulness checks.
    Audit { project: PathBuf },
    /// Strict build, audit, and formalization.yaml contract.
    Gate { project: PathBuf },
    /// Serve the same tools over MCP stdio.
    Mcp,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match dispatch(cli) {
        Ok(Some(output)) => {
            commands::emit(&output.evidence, json);
            ExitCode::from(u8::try_from(output.exit_code).unwrap_or(2))
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            if json {
                let evidence = commands::error_evidence(&err);
                println!("{}", serde_json::to_string_pretty(&evidence).expect("json"));
            } else {
                eprintln!("error: {err}");
            }
            ExitCode::from(2)
        }
    }
}

fn dispatch(cli: Cli) -> lean_anything::error::Result<Option<commands::ToolOutput>> {
    let mut app = App::new();
    match cli.command {
        Commands::Init {
            path,
            name,
            lean_lib,
            force,
            profile,
        } => Ok(Some(commands::init_project(
            &path,
            &name,
            lean_lib.as_deref(),
            force,
            &profile,
        )?)),
        Commands::Ingest { source, out } => Ok(Some(commands::ingest(&source, out.as_deref())?)),
        Commands::Check { path, project } => {
            Ok(Some(commands::check(&mut app, &path, project.as_deref())?))
        }
        Commands::Goals {
            file,
            line,
            column,
            project,
        } => Ok(Some(commands::goals(
            &mut app,
            &file,
            line,
            column,
            project.as_deref(),
        )?)),
        Commands::Hover {
            file,
            line,
            column,
            project,
        } => Ok(Some(commands::hover(
            &mut app,
            &file,
            line,
            column,
            project.as_deref(),
        )?)),
        Commands::Audit { project } => Ok(Some(commands::audit(&project)?)),
        Commands::Gate { project } => Ok(Some(commands::gate(&project)?)),
        Commands::Mcp => {
            mcp::serve()?;
            Ok(None)
        }
    }
}
