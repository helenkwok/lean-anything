use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use lean_anything::commands::{self, App};
use lean_anything::docling_bridge::IngestOptions;
use lean_anything::mcp;
use lean_anything::verify;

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
    /// Parse Markdown, DocLang (`.dclg`), DoclingDocument JSON, or a raw file via Docling.
    Ingest {
        source: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
        /// Force the Docling bridge (`docling`) or leave detection on (`auto`).
        #[arg(long)]
        converter: Option<String>,
        /// docling-serve base URL. Overrides `LEAN_ANYTHING_DOCLING_URL`.
        #[arg(long)]
        docling_url: Option<String>,
        /// `docling` executable. Overrides `LEAN_ANYTHING_DOCLING_BIN`.
        #[arg(long)]
        docling_bin: Option<PathBuf>,
        /// Artifact Docling should write: `doclang` (default) or `json`.
        #[arg(long, value_name = "doclang|json")]
        docling_to: Option<String>,
        /// SHA-256 cache directory. Defaults to `.lean-anything/cache/docling`.
        #[arg(long)]
        cache_dir: Option<PathBuf>,
        /// Convert again even when the cache has this file.
        #[arg(long)]
        refresh: bool,
        /// Seconds before a conversion is stopped. Defaults to 1800 for the CLI, 180 for a URL.
        #[arg(long, value_name = "SECONDS")]
        convert_timeout: Option<u64>,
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
    /// Check any Lake project: build, axioms of every theorem, tests, seeded mistakes, quotes.
    Verify {
        project: PathBuf,
        /// Check a throwaway copy of the committed HEAD; the project folder is not written to.
        #[arg(long)]
        clean: bool,
        /// Fail on build warnings.
        #[arg(long)]
        strict: bool,
        /// Also run every kernel bundled with Lean (4.35+), and `comparator.json` if there is one.
        #[arg(long)]
        kernels: bool,
        /// YAML list of the documents that rule records quote.
        #[arg(long)]
        sources: Option<PathBuf>,
        /// Also run this project script; repeatable. Relative to the project.
        #[arg(long = "script")]
        scripts: Vec<String>,
    },
    /// List the Lake projects under some folders and where their Lean versions disagree.
    Projects {
        #[arg(required = true)]
        roots: Vec<PathBuf>,
        /// How many folders deep to look.
        #[arg(long, default_value_t = 3)]
        depth: usize,
    },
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
        Commands::Ingest {
            source,
            out,
            converter,
            docling_url,
            docling_bin,
            docling_to,
            cache_dir,
            refresh,
            convert_timeout,
        } => Ok(Some(commands::ingest(
            &source,
            out.as_deref(),
            &IngestOptions {
                converter,
                docling_url,
                docling_bin: docling_bin.map(|path| path.display().to_string()),
                docling_to,
                cache_dir,
                refresh,
                timeout: convert_timeout,
            },
        )?)),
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
        Commands::Verify {
            project,
            clean,
            strict,
            kernels,
            sources,
            scripts,
        } => Ok(Some(verify::verify(
            &project,
            &verify::Options {
                clean,
                strict,
                kernels,
                sources,
                scripts,
            },
        )?)),
        Commands::Projects { roots, depth } => Ok(Some(verify::projects(&roots, depth)?)),
        Commands::Mcp => {
            mcp::serve()?;
            Ok(None)
        }
    }
}
