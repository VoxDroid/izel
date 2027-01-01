//! Compilation session state and configuration.

use clap::Parser;
use std::path::PathBuf;

/// Frozen C-ABI runtime compatibility version for pre-1.0 / 1.0 release candidates.
pub const IZEL_RUNTIME_ABI_VERSION: &str = "1.0.0-rc1";

/// Normative language freeze specification identifier.
pub const IZEL_LANGUAGE_FREEZE_SPEC: &str = "izel-2026-v1.0-freeze";

/// The primary configuration for an Izel compilation session.
#[derive(Parser, Debug)]
#[command(name = "izelc", author, version, about, long_about = None)]
pub struct SessionOptions {
    /// The input file to compile.
    pub input: Option<PathBuf>,

    /// The output path for the compiled binary.
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Cross-compilation target triple.
    #[arg(long)]
    pub target: Option<String>,

    /// Emit specific IR or meta-information.
    #[arg(long)]
    pub emit: Option<String>,

    /// Optimize the output binary.
    #[arg(short = 'O', long, default_value = "0")]
    pub opt: String,

    /// Emit DWARF debug information (-g / --debug).
    #[arg(short = 'g', long)]
    pub debug: bool,

    /// Suppress non-essential status logs and stdout banners (-q / --quiet).
    #[arg(short = 'q', long)]
    pub quiet: bool,

    /// Explain a structured diagnostic code (e.g. --explain E0301 or W0009).
    #[arg(long)]
    pub explain: Option<String>,

    /// Print C-ABI runtime version and language freeze specification metadata.
    #[arg(long)]
    pub abi_version: bool,

    /// Exclude standard library.
    #[arg(long)]
    pub no_std: bool,

    /// Enforce strict effect annotation checks (enabled by default).
    #[arg(long)]
    pub check_effects: bool,

    /// Disable strict effect annotation checks.
    #[arg(long)]
    pub no_check_effects: bool,

    /// Run the code after compilation using JIT.
    #[arg(long)]
    pub run: bool,

    /// Discover and execute `@test` functions via JIT.
    #[arg(long)]
    pub test: bool,

    /// Only execute `@test` functions whose name contains this substring.
    #[arg(long)]
    pub test_filter: Option<String>,

    /// Discover and execute `@bench` functions via JIT with timing statistics.
    #[arg(long)]
    pub bench: bool,

    /// Only execute `@bench` functions whose name contains this substring.
    #[arg(long)]
    pub bench_filter: Option<String>,

    /// Number of measured iterations per `@bench` function (default: 100).
    #[arg(long, default_value_t = 100)]
    pub bench_iters: usize,

    /// Number of warmup iterations per `@bench` function before timing (default: 10).
    #[arg(long, default_value_t = 10)]
    pub bench_warmup: usize,

    /// Emit `@bench` results as structured JSON.
    #[arg(long)]
    pub bench_json: bool,

    /// Enable content-addressed incremental compilation artifact caching.
    #[arg(long)]
    pub incremental: bool,

    /// Directory for incremental compilation cache artifacts (default: .izel-cache).
    #[arg(long)]
    pub cache_dir: Option<PathBuf>,

    /// Enable runtime contract checking (inject @requires/@ensures assertions; enabled by default).
    #[arg(long)]
    pub check_contracts: bool,

    /// Disable runtime contract checking (@requires/@ensures assertions).
    #[arg(long)]
    pub no_check_contracts: bool,

    /// Retain witness checks in release-oriented builds.
    #[arg(long)]
    pub keep_witnesses: bool,

    /// Enable link-time optimization.
    #[arg(long)]
    pub lto: bool,

    /// Strip debug symbols from output.
    #[arg(long)]
    pub strip: bool,

    /// CPU model for target-specific code generation.
    #[arg(long)]
    pub target_cpu: Option<String>,

    /// Diagnostic output format.
    #[arg(long)]
    pub error_format: Option<String>,

    /// Language edition.
    #[arg(long, default_value = "2025")]
    pub edition: String,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(clap::Subcommand, Debug, Clone)]
pub enum Command {
    /// Format a source file
    Fmt {
        /// The file to format
        input: PathBuf,
        /// Check formatting without modifying the file (exits non-zero if unformatted)
        #[arg(long)]
        check: bool,
    },
    /// Start the language server
    Lsp,
    /// Resolve project dependencies
    Deps {
        /// Path to Izel.toml
        manifest_path: PathBuf,
    },
}

pub struct Session {
    pub options: SessionOptions,
}

impl SessionOptions {
    /// Returns true when effect checking is active (default: true, disabled by `--no-check-effects`).
    pub fn effects_checked(&self) -> bool {
        !self.no_check_effects
    }

    /// Returns true when runtime contract checking is active (default: true, disabled by `--no-check-contracts`).
    pub fn contracts_checked(&self) -> bool {
        !self.no_check_contracts || self.keep_witnesses
    }
}

impl Session {
    pub fn new(options: SessionOptions) -> Self {
        Self { options }
    }
}
