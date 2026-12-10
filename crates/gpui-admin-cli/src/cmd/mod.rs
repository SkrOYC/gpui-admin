//! The command tree, flags, and exit-code discipline of the CLI contract
//! (`tech-spec/contracts/cli.md`). Human output goes to stderr; only
//! `--format json` payloads go to stdout.

mod check;
mod introspect;
mod scaffold;
mod showcase;

#[cfg(test)]
mod cli {
    mod tree;
}

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Exit codes (contract table).
pub(crate) mod exit {
    /// Success / no drift.
    pub const OK: u8 = 0;
    /// Usage or configuration error (bad flags, unreadable paths).
    pub const USAGE: u8 = 1;
    /// Schema Source unreachable or unreadable (introspect only).
    #[allow(dead_code)]
    pub const SOURCE: u8 = 2;
    /// Drift detected (`check`).
    #[allow(dead_code)]
    pub const DRIFT: u8 = 3;
    /// Refused overwrite of an Adopter-owned file (`scaffold` without `--force`).
    pub const REFUSED: u8 = 4;
}

/// gpui-admin: capture Schema Snapshots, scaffold declarations, and check drift.
#[derive(Debug, Parser)]
#[command(name = "gpui-admin", version, propagate_version = true)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Capture a Schema Snapshot from a Schema Source (the only online act).
    #[command(subcommand)]
    Introspect(Introspect),
    /// Write one-time, Adopter-owned declarations from the Snapshot.
    Scaffold(ScaffoldArgs),
    /// Dry-run drift report: Snapshot vs declarations.
    Check(CheckArgs),
    /// Contributor showcase backend (docker compose, ADR-008).
    #[command(subcommand)]
    Showcase(Showcase),
}

#[derive(Debug, Subcommand)]
pub(crate) enum Introspect {
    /// Read a PostgreSQL catalog.
    Postgres(PostgresArgs),
    /// Read an OpenAPI 3.0/3.1 document.
    Openapi(OpenapiArgs),
}

#[derive(Debug, Args)]
pub(crate) struct PostgresArgs {
    /// Connection URL; falls back to the PG* environment variables. Never persisted.
    #[arg(long, value_name = "CONNECTION_URL")]
    pub url: Option<String>,
    /// Database schema to read.
    #[arg(long, value_name = "NAME", default_value = "public")]
    pub schema: String,
    #[command(flatten)]
    pub selection: Selection,
}

#[derive(Debug, Args)]
pub(crate) struct OpenapiArgs {
    /// OpenAPI 3.0/3.1 document: a file path or an http:// URL.
    #[arg(long, value_name = "PATH|URL")]
    pub spec: String,
    #[command(flatten)]
    pub selection: Selection,
}

/// Resource selection and output, shared by both frontends.
#[derive(Debug, Args)]
pub(crate) struct Selection {
    /// Capture only Resources whose key matches a glob (repeatable).
    #[arg(long, value_name = "GLOB", num_args = 1..)]
    pub include: Vec<String>,
    /// Skip Resources whose key matches a glob (repeatable).
    #[arg(long, value_name = "GLOB", num_args = 1..)]
    pub exclude: Vec<String>,
    /// Snapshot file; overwritten without prompting (machine-owned artifact).
    #[arg(long, value_name = "PATH", default_value = "src/schema.rs")]
    pub out: PathBuf,
}

#[derive(Debug, Args)]
pub(crate) struct ScaffoldArgs {
    /// Snapshot type names to scaffold.
    #[arg(value_name = "RESOURCE", required_unless_present = "all")]
    pub resources: Vec<String>,
    /// Scaffold every Resource in the Snapshot.
    #[arg(long, conflicts_with = "resources")]
    pub all: bool,
    /// Snapshot to read.
    #[arg(long, value_name = "PATH", default_value = "src/schema.rs")]
    pub snapshot: PathBuf,
    /// Directory for the declarations, one file per Resource; never overwritten.
    #[arg(long, value_name = "PATH", default_value = "src/admin/")]
    pub out_dir: PathBuf,
    /// Explicitly overwrite an Adopter-owned file (prompts).
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub(crate) struct CheckArgs {
    /// Report format; the exit code carries the verdict.
    #[arg(long, value_enum, default_value_t = Format::Human)]
    pub format: Format,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Format {
    Human,
    Json,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Showcase {
    /// Start the showcase backend (compose up, waits for health).
    Up,
    /// Stop the showcase backend and remove its containers and volumes.
    Down,
    /// (Re)apply backends/showcase/init/showcase-backend.sql and the demo rows.
    Seed,
}

/// Parses `args` and runs the command, returning the contract exit code.
pub(crate) fn run<I, T>(args: I) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            eprint!("{}", error.render().ansi());
            return if error.use_stderr() {
                exit::USAGE
            } else {
                exit::OK
            };
        }
    };
    match cli.command {
        Command::Introspect(Introspect::Postgres(args)) => introspect::postgres(&args),
        Command::Introspect(Introspect::Openapi(args)) => introspect::openapi(&args),
        Command::Scaffold(args) => scaffold::run(&args),
        Command::Check(args) => check::run(&args),
        Command::Showcase(verb) => showcase::run(&verb),
    }
}

/// Reports a verb whose implementation lands in a later ticket.
pub(crate) fn not_yet_implemented(what: &str) -> u8 {
    eprintln!("gpui-admin: {what}: not yet implemented");
    exit::USAGE
}
